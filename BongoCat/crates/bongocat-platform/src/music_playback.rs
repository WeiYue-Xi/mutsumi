//! Observe playback, never audio samples or song metadata. All system queries
//! stay on one MTA worker. The render thread reads only a boolean.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSessionManager as MediaManager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackType,
    },
    Win32::{
        Foundation::CloseHandle,
        Media::Audio::{
            AudioSessionStateActive, DEVICE_STATE_ACTIVE, Endpoints::IAudioMeterInformation,
            IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
            eRender,
        },
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
    },
    core::{Interface, PWSTR, Result},
};

const POLL: Duration = Duration::from_millis(500);
const GAP: Duration = Duration::from_millis(1800);

pub struct MusicPlayback {
    playing: Arc<AtomicBool>,
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl MusicPlayback {
    pub fn start() -> Self {
        let playing = Arc::new(AtomicBool::new(false));
        let output = Arc::clone(&playing);
        let (stop, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("music-playback".into())
            .spawn(move || {
                // SAFETY: this dedicated thread owns its apartment and drops all
                // COM objects in observe before balancing the successful init.
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                    observe(&output, rx);
                    unsafe { RoUninitialize() };
                }
            })
            .ok();
        Self {
            playing,
            stop,
            worker,
        }
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
}

impl Drop for MusicPlayback {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn request_manager() -> Option<MediaManager> {
    // The system broker can be unavailable. Do not block shutdown or the
    // desktop-player fallback waiting indefinitely for its async response.
    let (tx, rx) = mpsc::channel();
    MediaManager::RequestAsync()
        .ok()?
        .when(move |result| {
            let _ = tx.send(result.ok());
        })
        .ok()?;
    rx.recv_timeout(Duration::from_millis(350)).ok().flatten()
}

#[derive(Default)]
struct PlaybackGate {
    last_playing: Option<Instant>,
}

impl PlaybackGate {
    fn observe(&mut self, now: Instant, detected: bool) -> bool {
        if detected {
            self.last_playing = Some(now);
        }
        self.last_playing
            .is_some_and(|last| now.saturating_duration_since(last) < GAP)
    }
}

fn observe(output: &AtomicBool, stop: mpsc::Receiver<()>) {
    let mut gate = PlaybackGate::default();
    let mut manager = None;
    let mut retry = Instant::now();
    // SAFETY: called on the MTA worker with the system MMDevice class.
    let devices: Result<IMMDeviceEnumerator> =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
    loop {
        if manager.is_none() && Instant::now() >= retry {
            manager = request_manager();
            retry = Instant::now() + Duration::from_secs(30);
        }
        let playing = match manager.as_ref().map(media_playing) {
            Some(Ok(value)) => value,
            Some(Err(_)) => {
                manager = None;
                false
            }
            None => false,
        } || devices
            .as_ref()
            .is_ok_and(|devices| player_output(devices).unwrap_or(false));
        output.store(gate.observe(Instant::now(), playing), Ordering::Relaxed);
        if !matches!(
            stop.recv_timeout(POLL),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}

fn media_playing(manager: &MediaManager) -> Result<bool> {
    let sessions = manager.GetSessions()?;
    for i in 0..sessions.Size()? {
        let Ok(session) = sessions.GetAt(i) else {
            continue;
        };
        let Ok(info) = session.GetPlaybackInfo() else {
            continue;
        };
        if info.PlaybackStatus().ok() != Some(Status::Playing) {
            continue;
        }
        let kind = info.PlaybackType().and_then(|v| v.Value()).ok();
        if kind == Some(MediaPlaybackType::Music)
            || (kind.is_none()
                && session
                    .SourceAppUserModelId()
                    .is_ok_and(|id| music_player(&id.to_string_lossy())))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn music_player(path: &str) -> bool {
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        name.strip_suffix(".exe").unwrap_or(&name),
        "qqmusic"
            | "qqmusicservice"
            | "qqmusicsvr"
            | "qqmusicexternal"
            | "qqmusicagent"
            | "cloudmusic"
            | "kugou"
            | "kwmusic"
            | "spotify"
            | "foobar2000"
            | "musicbee"
            | "applemusic"
    )
}

fn is_player_process(pid: u32) -> bool {
    // SAFETY: query the executable name with limited rights only. The owned
    // handle is closed on both outcomes and the local buffer is never logged.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let read = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        read.is_ok() && music_player(&String::from_utf16_lossy(&path[..len as usize]))
    }
}

// Some QQ Music versions do not publish a transport session. Look for a
// non-silent meter on that player's own session, including non-default outputs.
// A paused player can keep its stream active, so state alone is insufficient.
fn player_output(devices: &IMMDeviceEnumerator) -> Result<bool> {
    // SAFETY: all interfaces stay on their creating thread. Device/session
    // indices come from the same collections and hot unplug is recoverable.
    unsafe {
        let outputs = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..outputs.GetCount()? {
            let Ok(device) = outputs.Item(i) else {
                continue;
            };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(j) else {
                    continue;
                };
                if session.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(pid) = session
                    .cast::<IAudioSessionControl2>()
                    .and_then(|control| control.GetProcessId())
                else {
                    continue;
                };
                if pid != 0
                    && is_player_process(pid)
                    && let Ok(meter) = session.cast::<IAudioMeterInformation>()
                    && meter.GetPeakValue().is_ok_and(|peak| peak > 0.00001)
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an interactive Windows media session and audio service"]
    fn windows_playback_sources_are_readable() {
        // SAFETY: the test thread owns this apartment. Release both the
        // manager and the endpoint enumerator before uninitializing it.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
        let media = request_manager().as_ref().map(media_playing);
        let meters = unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        }
        .and_then(|devices| player_output(&devices));
        unsafe { RoUninitialize() };
        assert!(meters.is_ok(), "{meters:?}");
        if let Some(media) = &media {
            assert!(media.is_ok(), "{media:?}");
        }
        if let Some(path) = std::env::var_os("BONGOCAT_PLAYBACK_PROBE") {
            std::fs::write(
                path,
                format!("Transport {media:?}, player meter {meters:?}"),
            )
            .unwrap();
        }
        let monitor = MusicPlayback::start();
        assert!(monitor.worker.is_some());
        thread::sleep(POLL * 2);
        drop(monitor);
    }

    #[test]
    fn only_music_players_fall_back_to_output_meter() {
        for name in [
            r"C:\Program Files (x86)\Tencent\QQMusic\QQMusic.exe",
            "QQMusicSvr.exe",
            "QQMusicService.exe",
            "Spotify",
        ] {
            assert!(music_player(name));
        }
        for name in [
            "QQ.exe",
            "QQMusicUp.exe",
            "WeChat.exe",
            "chrome.exe",
            "bongocat-app.exe",
            r"C:\QQMusic\unknown.exe",
        ] {
            assert!(!music_player(name));
        }
    }

    #[test]
    fn short_gaps_between_tracks_do_not_end_a_performance() {
        let mut gate = PlaybackGate::default();
        let start = Instant::now();
        assert!(!gate.observe(start, false));
        assert!(gate.observe(start, true));
        assert!(gate.observe(start + POLL * 3, false));
        assert!(gate.observe(start + POLL * 4, true));
        assert!(!gate.observe(start + POLL * 4 + GAP, false));
    }
}

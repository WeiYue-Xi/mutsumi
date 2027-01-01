//! Observe playback, never audio samples or song metadata. All media queries
//! stay on one MTA worker. The render thread reads only a boolean.
use std::{
    sync::{
        Arc, Mutex,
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
    Win32::UI::{
        Input::KeyboardAndMouse::{
            VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
            VK_MEDIA_STOP, VK_SPACE,
        },
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
    Win32::{
        Media::Audio::{
            AudioSessionStateActive, DEVICE_STATE_ACTIVE, Endpoints::IAudioMeterInformation,
            IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
            eRender,
        },
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
    },
    core::{Interface, Result},
};

const POLL: Duration = Duration::from_millis(80);
const IDLE_POLL: Duration = Duration::from_millis(250);
const TRACK_GAP: Duration = Duration::from_secs(2);
const COMMAND_WINDOW: Duration = Duration::from_millis(450);

// The OS transport reports Paused/Stopped even between tracks. Correlate it
// with the existing raw-input stream, never infer a command from silence.
#[derive(Clone, Copy)]
enum PauseKey {
    Media,
    Space,
}

static PAUSE_KEY: Mutex<Option<(Instant, PauseKey)>> = Mutex::new(None);

pub(crate) fn media_key_down(key: u16) {
    let hint = match VIRTUAL_KEY(key) {
        VK_MEDIA_PLAY_PAUSE | VK_MEDIA_STOP => Some(PauseKey::Media),
        VK_MEDIA_NEXT_TRACK | VK_MEDIA_PREV_TRACK => None,
        VK_SPACE => Some(PauseKey::Space),
        _ => return,
    };
    if let Ok(mut last) = PAUSE_KEY.lock() {
        *last = hint.map(|key| (Instant::now(), key));
    }
}

fn manual_pause(now: Instant, source: Option<&'static str>) -> bool {
    let Some((at, key)) = PAUSE_KEY.lock().ok().and_then(|mut last| last.take()) else {
        return false;
    };
    now.saturating_duration_since(at) <= COMMAND_WINDOW
        && match key {
            PauseKey::Media => true,
            PauseKey::Space => {
                let mut pid = 0;
                // SAFETY: only resolve the foreground player on an interruption
                // accompanied by Space. The input thread never queries another app.
                unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
                source.is_some()
                    && crate::process_executable_name(pid).and_then(|name| music_player(&name))
                        == source
            }
        }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Playback {
    Playing(Option<&'static str>),
    Changing,
    Paused,
    #[default]
    Unknown,
}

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
    active: bool,
    gap_start: Option<Instant>,
    source: Option<&'static str>,
}

impl PlaybackGate {
    fn sample(&mut self, now: Instant, status: Playback) -> bool {
        // A play/pause key pressed during an established gap may be a
        // resume request. Only correlate a command with the initial loss.
        let manual = self.active
            && self.gap_start.is_none()
            && matches!(status, Playback::Paused | Playback::Unknown)
            && manual_pause(now, self.source);
        self.observe(now, status, manual)
    }

    fn observe(&mut self, now: Instant, detected: Playback, manual: bool) -> bool {
        if let Playback::Playing(source) = detected {
            self.active = true;
            self.source = source;
            self.gap_start = None;
        } else if self.active {
            // Start at the first interruption, not the previous 80 ms poll.
            // Paused → Stopped → Changing is one gap, with one deadline.
            let start = *self.gap_start.get_or_insert(now);
            if manual || now.saturating_duration_since(start) >= TRACK_GAP {
                *self = Self::default();
            }
        }
        self.active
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
        let mut paused_players = Vec::new();
        let mut status = match manager
            .as_ref()
            .map(|m| media_playing(m, gate.source, &mut paused_players))
        {
            Some(Ok(value)) => value,
            Some(Err(_)) => {
                manager = None;
                Playback::Unknown
            }
            None => Playback::Unknown,
        };
        // A paused player may still have buffered audio. Only a different
        // player's meter can override its explicit transport state.
        if !matches!(status, Playback::Playing(_))
            && let Ok(devices) = &devices
            && let Ok(Some(player)) = player_output(devices, &paused_players)
        {
            status = Playback::Playing(Some(player));
        }
        let active = gate.sample(Instant::now(), status);
        output.store(active, Ordering::Relaxed);
        if !matches!(
            stop.recv_timeout(if active { POLL } else { IDLE_POLL }),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}

fn transport_status(
    status: Status,
    player: Option<&'static str>,
    source: Option<&'static str>,
) -> Playback {
    match status {
        Status::Playing => Playback::Playing(player),
        // A pause in a different player should not cut a track change short.
        _ if source.is_some() && player != source => Playback::Unknown,
        Status::Changing => Playback::Changing,
        Status::Paused | Status::Stopped => Playback::Paused,
        _ => Playback::Unknown,
    }
}

fn media_playing(
    manager: &MediaManager,
    source: Option<&'static str>,
    paused: &mut Vec<&'static str>,
) -> Result<Playback> {
    let sessions = manager.GetSessions()?;
    let mut result = Playback::Unknown;
    for i in 0..sessions.Size()? {
        let Ok(session) = sessions.GetAt(i) else {
            continue;
        };
        let Ok(info) = session.GetPlaybackInfo() else {
            continue;
        };
        let kind = info.PlaybackType().and_then(|v| v.Value()).ok();
        let player = session
            .SourceAppUserModelId()
            .ok()
            .and_then(|id| music_player(&id.to_string_lossy()));
        if kind != Some(MediaPlaybackType::Music) && !(kind.is_none() && player.is_some()) {
            continue;
        }
        let Ok(status) = info.PlaybackStatus() else {
            continue;
        };
        if matches!(status, Status::Paused | Status::Stopped)
            && let Some(name) = player
        {
            paused.push(name);
        }
        match transport_status(status, player, source) {
            playing @ Playback::Playing(_) => return Ok(playing),
            Playback::Paused => result = Playback::Paused,
            Playback::Changing if result != Playback::Paused => result = Playback::Changing,
            _ => {}
        }
    }
    Ok(result)
}

fn music_player(path: &str) -> Option<&'static str> {
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    match stem {
        "qqmusic" | "qqmusicservice" | "qqmusicsvr" | "qqmusicexternal" | "qqmusicagent" => {
            Some("qqmusic")
        }
        _ => [
            "cloudmusic",
            "kugou",
            "kwmusic",
            "spotify",
            "foobar2000",
            "musicbee",
            "applemusic",
        ]
        .into_iter()
        .find(|&player| player == stem),
    }
}

// Some QQ Music versions do not publish a transport session. Look for a
// non-silent meter on that player's own session, including non-default outputs.
// A paused player can keep its stream active, so state alone is insufficient.
fn player_output(devices: &IMMDeviceEnumerator, paused: &[&str]) -> Result<Option<&'static str>> {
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
                    && let Ok(meter) = session.cast::<IAudioMeterInformation>()
                    && meter.GetPeakValue().is_ok_and(|peak| peak > 0.00001)
                    && let Some(player) =
                        crate::process_executable_name(pid).and_then(|name| music_player(&name))
                    && !paused.contains(&player)
                {
                    return Ok(Some(player));
                }
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod transition_test;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an interactive Windows media session and audio service"]
    fn windows_playback_sources_are_readable() {
        // SAFETY: the test thread owns this apartment. Release both the
        // manager and the endpoint enumerator before uninitializing it.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
        let media = request_manager()
            .as_ref()
            .map(|m| media_playing(m, None, &mut Vec::new()));
        let meters = unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        }
        .and_then(|devices| player_output(&devices, &[]));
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
            assert!(music_player(name).is_some());
        }
        for name in [
            "QQ.exe",
            "QQMusicUp.exe",
            "WeChat.exe",
            "chrome.exe",
            "bongocat-app.exe",
            r"C:\QQMusic\unknown.exe",
        ] {
            assert!(music_player(name).is_none());
        }
    }

    #[test]
    fn all_interruption_signals_hold_two_full_seconds_from_the_first_missed_sample() {
        let start = Instant::now();
        for first in [Playback::Paused, Playback::Unknown, Playback::Changing] {
            let mut gate = PlaybackGate::default();
            assert!(!gate.observe(start, first, false));
            assert!(gate.observe(start, Playback::Playing(Some("qqmusic")), false));
            let gap = start + POLL;
            assert!(gate.observe(gap, first, false));
            assert!(gate.observe(gap + POLL, Playback::Paused, false));
            assert!(gate.observe(gap + Duration::from_millis(1999), Playback::Unknown, false));
            assert!(!gate.observe(gap + Duration::from_secs(2), Playback::Changing, false));
            assert!(!gate.observe(gap + Duration::from_secs(3), Playback::Paused, false));
        }
    }

    #[test]
    fn resumed_playback_rearms_the_next_gap() {
        let mut gate = PlaybackGate::default();
        let start = Instant::now();
        let qq = music_player("QQMusic.exe");
        for (n, status, player) in [
            (0, Status::Playing, qq),
            (1, Status::Paused, qq),
            (2, Status::Stopped, qq),
            (3, Status::Paused, Some("spotify")),
            (24, Status::Changing, qq),
            (25, Status::Playing, qq),
            (26, Status::Stopped, qq),
            (50, Status::Paused, qq),
        ] {
            let sample = transport_status(status, player, gate.source);
            assert!(gate.observe(start + POLL * n, sample, false));
        }
        assert!(!gate.observe(start + POLL * 51, Playback::Paused, false));
    }

    #[test]
    fn transport_shortcuts_only_cancel_a_matching_interruption() {
        let mut gate = PlaybackGate::default();
        let song = Playback::Playing(Some("qqmusic"));
        assert!(gate.sample(Instant::now(), song));
        media_key_down(VK_MEDIA_PLAY_PAUSE.0);
        media_key_down(VK_MEDIA_NEXT_TRACK.0);
        assert!(gate.sample(Instant::now(), Playback::Paused));
        media_key_down(VK_MEDIA_PLAY_PAUSE.0);
        assert!(gate.sample(Instant::now(), Playback::Paused));
        assert!(gate.sample(Instant::now(), song));
        assert!(gate.sample(Instant::now() + Duration::from_secs(1), Playback::Paused));
        for key in [VK_MEDIA_PLAY_PAUSE, VK_MEDIA_STOP] {
            assert!(gate.sample(Instant::now(), song));
            media_key_down(key.0);
            assert!(!gate.sample(Instant::now(), Playback::Paused));
            assert!(!gate.sample(Instant::now(), Playback::Unknown));
        }
    }

    #[test]
    fn confirmed_pause_releases_immediately_and_does_not_restart_from_silence() {
        let mut gate = PlaybackGate::default();
        let start = Instant::now();
        assert_eq!(
            music_player("QQMusicService.exe"),
            music_player("QQMusic.exe")
        );
        let song = Playback::Playing(Some("qqmusic"));
        assert!(gate.observe(start, song, false));
        assert!(!gate.observe(start + POLL, Playback::Paused, true));
        assert!(!gate.observe(start + POLL * 2, Playback::Unknown, false));
        assert!(gate.observe(start + POLL * 3, song, false));
        assert!(gate.observe(start + POLL * 4, Playback::Changing, false));
        assert!(!gate.observe(start + POLL * 5, Playback::Paused, true));
    }
}

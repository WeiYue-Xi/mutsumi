//! Exercise the real Windows transport broker without playing any audio.
use super::{PlaybackGate, Status as Report, request_manager, transport_status};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::{
    Media::{MediaPlaybackStatus as Status, MediaPlaybackType, SystemMediaTransportControls},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize,
            RoUninitialize,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        },
    },
    core::{Result, factory, w},
};

struct TestWindow(HWND);

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: the test owns both the hidden HWND and the apartment.
        unsafe {
            if !self.0.is_invalid() {
                let _ = DestroyWindow(self.0);
            }
            RoUninitialize();
        }
    }
}

fn tick() {
    // SAFETY: pump only this test thread's queue, including broker callbacks.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    thread::sleep(Duration::from_millis(10));
}

#[test]
#[ignore = "requires an interactive Windows desktop and the media broker"]
fn music_playback_survives_a_real_paused_stopped_track_transition() -> Result<()> {
    // SAFETY: this test thread owns a dedicated MTA and a hidden system-class
    // window. No external handles or other players' controls are used.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let mut window = TestWindow(HWND::default());
    window.0 = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("BongoCat transition test"),
            Default::default(),
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )?
    };
    let manager = request_manager().expect("Windows media broker");
    let existing = manager.GetSessions()?;
    let mut exclude = Vec::new();
    for i in 0..existing.Size()? {
        exclude.push(existing.GetAt(i)?.SourceAppUserModelId()?);
    }
    let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    // SAFETY: the test owns the live window for the lifetime of the controls.
    let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(window.0)? };
    controls.SetIsEnabled(true)?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsStopEnabled(true)?;
    let updater = controls.DisplayUpdater()?;
    updater.SetType(MediaPlaybackType::Music)?;
    updater
        .MusicProperties()?
        .SetTitle(&"BongoCat test".into())?;
    updater.Update()?;
    controls.SetPlaybackStatus(Status::Playing)?;
    let start = Instant::now();
    let session = 'find: loop {
        let sessions = manager.GetSessions()?;
        for i in 0..sessions.Size()? {
            let candidate = sessions.GetAt(i)?;
            if !exclude.contains(&candidate.SourceAppUserModelId()?)
                && candidate.GetPlaybackInfo()?.PlaybackStatus()? == Report::Playing
            {
                break 'find candidate;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "test session was not detected"
        );
        tick();
    };
    let mut gate = PlaybackGate::default();
    let mut sample = || -> Result<(Report, bool)> {
        let status = session.GetPlaybackInfo()?.PlaybackStatus()?;
        let event = transport_status(status, None, None);
        Ok((status, gate.sample(Instant::now(), event)))
    };
    assert!(sample()?.1);
    for (state, expected, millis) in [
        (Status::Paused, Report::Paused, 700),
        (Status::Stopped, Report::Stopped, 800),
        (Status::Playing, Report::Playing, 500),
    ] {
        controls.SetPlaybackStatus(state)?;
        let since = Instant::now();
        let mut seen = false;
        while since.elapsed() < Duration::from_millis(millis) {
            tick();
            let (reported, playing) = sample()?;
            seen |= reported == expected;
            assert!(
                playing,
                "released during {state:?} at {:?}",
                since.elapsed()
            );
        }
        assert!(seen, "Windows never reported {state:?}");
    }
    controls.SetPlaybackStatus(Status::Paused)?;
    let since = Instant::now();
    while sample()?.1 && since.elapsed() < Duration::from_secs(4) {
        tick();
    }
    let elapsed = since.elapsed();
    controls.SetIsEnabled(false)?;
    eprintln!("Continuous through 1.5 s switch, final pause held for {elapsed:?}");
    assert!((2000..3000).contains(&elapsed.as_millis()));
    Ok(())
}

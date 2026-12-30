//! A walk is a sequence of short, eased trips at the user's chosen height.
//! Only the owner thread moves the HWND. No timer survives a hidden pet.

use super::*;
use bongocat_runtime::WalkSample;
use std::hash::{BuildHasher, RandomState};
use windows::Win32::{Graphics::Gdi::MonitorFromWindow, UI::Input::KeyboardAndMouse::GetCapture};

const MIN_PAUSE: Duration = Duration::from_secs(15);
const MAX_PAUSE: Duration = Duration::from_secs(45);
const RIGHT_TRIP_DIP: f64 = 180.0;

fn pause_for(choice: u64) -> Duration {
    let span_ms = (MAX_PAUSE - MIN_PAUSE).as_millis() as u64;
    MIN_PAUSE + Duration::from_millis(choice % (span_ms + 1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Lane {
    left: i32,
    right: i32,
    dpi: u32,
}

impl Lane {
    fn for_window(window: &OverlayWindow, width: u32) -> Option<Self> {
        // SAFETY: the HWND is live on this thread and the monitor is used only
        // for this synchronous query into initialized storage.
        unsafe {
            let monitor = MonitorFromWindow(window.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            Some(Self {
                left: info.rcWork.left,
                right: info.rcWork.right.saturating_sub_unsigned(width),
                dpi: GetDpiForWindow(window.hwnd),
            })
        }
    }
}

#[derive(Debug)]
struct Trip {
    start: Duration,
    duration: Duration,
    from: i32,
    to: i32,
}

impl Trip {
    fn progress(&self, now: Duration) -> f64 {
        let t =
            (now.saturating_sub(self.start).as_secs_f64() / self.duration.as_secs_f64()).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Roaming,
    RightRequested,
    WalkingRight,
}

#[derive(Default, Debug)]
pub(crate) struct Walk {
    mode: Mode,
    expected: Option<(OverlayWindowBounds, Lane)>,
    ready: Duration,
    trip: Option<Trip>,
}

impl Walk {
    fn schedule_next(&mut self, now: Duration) {
        self.mode = Mode::Roaming;
        self.trip = None;
        self.ready = now + pause_for(RandomState::new().hash_one(now));
    }

    /// The runtime has already cleared the walking pose. Keep an existing
    /// deadline so a 30-second daydream timer cannot starve longer pauses.
    pub(crate) fn daydream(&mut self, now: Duration) {
        if self.trip.is_some() {
            self.schedule_next(now);
        }
    }

    pub(crate) fn request_right(&mut self) {
        self.mode = Mode::RightRequested;
    }

    pub(crate) fn requested(&self) -> bool {
        matches!(self.mode, Mode::RightRequested | Mode::WalkingRight)
    }

    pub(crate) fn stop(&mut self, client: &RuntimeClient) {
        if self.trip.is_some() {
            client.set_walk_sample(None);
        }
        *self = Self::default();
    }

    pub(crate) fn update(
        &mut self,
        overlay: &NativeOverlay,
        client: &RuntimeClient,
        now: Duration,
        enabled: bool,
    ) -> Result<(), OverlayError> {
        if !enabled {
            self.stop(client);
            return Ok(());
        }
        let was_moving = self.trip.is_some();
        if let Err(error) = self.advance(&overlay.window, now) {
            // A failed origin change must not leave the previous foot raised.
            client.set_walk_sample(None);
            *self = Self::default();
            return Err(error);
        }
        if was_moving || self.trip.is_some() {
            client.set_walk_sample(self.sample(now, overlay.renderer.model_generation));
        }
        Ok(())
    }

    fn sample(&self, now: Duration, generation: u64) -> Option<WalkSample> {
        let trip = self.trip.as_ref()?;
        let (bounds, _) = self.expected?;
        // The square model is fitted to the shorter viewport side. Sample
        // before pixel rounding so even a subpixel step has a smooth pose.
        let travel = f64::from(trip.to) - f64::from(trip.from);
        let scale = f64::from(bounds.width.min(bounds.height));
        WalkSample::new(generation, travel / scale, trip.progress(now))
    }

    fn advance(&mut self, window: &OverlayWindow, now: Duration) -> Result<(), OverlayError> {
        let bounds = window.bounds()?;
        // SAFETY: GetCapture reads the calling thread's mouse capture. Native
        // caption drags can also block ticks, so step checks the live box too.
        if unsafe { GetCapture() } == window.hwnd {
            *self = Self::default();
            return Ok(());
        }
        let Some(lane) = Lane::for_window(window, bounds.width) else {
            *self = Self::default();
            return Ok(());
        };
        if let Some(next) = self.step(now, bounds, lane) {
            window.set_origin(next)?;
        }
        Ok(())
    }

    fn step(
        &mut self,
        now: Duration,
        bounds: OverlayWindowBounds,
        lane: Lane,
    ) -> Option<OverlayWindowBounds> {
        self.step_with_choice(now, bounds, lane, || RandomState::new().hash_one(now))
    }

    fn step_with_choice(
        &mut self,
        now: Duration,
        bounds: OverlayWindowBounds,
        lane: Lane,
        choose: impl FnOnce() -> u64,
    ) -> Option<OverlayWindowBounds> {
        if self.mode == Mode::RightRequested {
            // Start from the live window, including when interrupting a leftward
            // trip. A blocked command must never make the pet turn left.
            self.trip = None;
            self.expected = Some((bounds, lane));
            if bounds.x >= lane.right || lane.right <= lane.left || lane.dpi == 0 {
                self.schedule_next(now);
                return None;
            }
            self.mode = Mode::WalkingRight;
            self.ready = now;
        } else if self.expected != Some((bounds, lane)) {
            // A move, resize, DPI change or display change cancels the old route.
            self.expected = Some((bounds, lane));
            self.schedule_next(now);
            return None;
        }
        if now < self.ready || lane.right <= lane.left || lane.dpi == 0 {
            return None;
        }
        let trip = self.trip.get_or_insert_with(|| {
            let choice = choose();
            let scale = f64::from(lane.dpi) / 96.0;
            let distance_dip = if self.mode == Mode::WalkingRight {
                RIGHT_TRIP_DIP
            } else {
                (140 + choice % 221) as f64
            };
            let distance = (distance_dip * scale).round() as i32;
            let margin = (40.0 * scale) as i32;
            // Autonomous trips start inward near an edge. The menu command
            // can use the remaining space right up to the edge.
            let right = if self.mode == Mode::WalkingRight || bounds.x <= lane.left {
                true
            } else if bounds.x >= lane.right {
                false
            } else if bounds
                .x
                .abs_diff(lane.left)
                .min(bounds.x.abs_diff(lane.right))
                <= margin as u32
            {
                bounds.x.abs_diff(lane.left) < bounds.x.abs_diff(lane.right)
            } else {
                choice & 1 == 0
            };
            let to = if right {
                bounds.x.saturating_add(distance).min(lane.right)
            } else {
                bounds.x.saturating_sub(distance).max(lane.left)
            };
            Trip {
                start: now,
                duration: Duration::from_secs_f64(
                    (f64::from(to.abs_diff(bounds.x)) / (58.0 * scale)).max(0.5),
                ),
                from: bounds.x,
                to,
            }
        });
        let eased = trip.progress(now);
        let x = (f64::from(trip.from) + (f64::from(trip.to) - f64::from(trip.from)) * eased).round()
            as i32;
        if now.saturating_sub(trip.start) >= trip.duration {
            self.schedule_next(now);
        }
        let next = OverlayWindowBounds { x, ..bounds };
        self.expected = Some((next, lane));
        (next != bounds).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANE: Lane = Lane {
        left: -1920,
        right: -320,
        dpi: 96,
    };

    fn mutsumi() -> Arc<CommittedModel> {
        let catalog = PresetModelCatalog::open(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../model"),
            ModelPackageLimits::default(),
        )
        .unwrap();
        let model = catalog.load(&ModelId::parse("Mutsumi").unwrap()).unwrap();
        Arc::new(model)
    }

    fn read_pose(capture: &mut CoverCaptureSession) -> CapturedFrame {
        // Deliberately skip a frame. Even if the worker was evaluating when
        // we set the sample, a subsequent frame must contain the new pose.
        let target = capture.render_consumer.diagnostics().published + 2;
        let deadline = Instant::now() + RUNTIME_TIMEOUT;
        while capture.render_consumer.diagnostics().published < target {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let frame = capture.render_consumer.take_latest().unwrap();
        validate_render_snapshot(&frame.resources, &frame.snapshot).unwrap();
        capture.overlay.renderer.sync_frame(&frame).unwrap();
        capture.overlay.draw_capturing(false).unwrap()
    }

    fn shoe_heights(capture: &mut CoverCaptureSession) -> [usize; 2] {
        let frame = read_pose(capture);
        let size = capture.overlay.renderer.width as usize;
        soles(&frame, size, 0)
    }

    // In profile the shoes overlap. Measure their outside edges instead
    // of assigning every pixel on either side of the center to one leg.
    fn soles(frame: &CapturedFrame, size: usize, inset: usize) -> [usize; 2] {
        let mut bottom = [0; 2];
        for (i, pixel) in frame.pixels().chunks_exact(4).enumerate() {
            if pixel[3] > 128 && (i % size).abs_diff(size / 2) >= inset {
                bottom[usize::from(i % size >= size / 2)] = i / size;
            }
        }
        bottom
    }

    fn read_profile(
        capture: &mut CoverCaptureSession,
        right: bool,
        ground: usize,
    ) -> CapturedFrame {
        let frame = read_pose(capture);
        let size = capture.overlay.renderer.width as usize;
        // The single amber iris must be on the forward side, even with
        // horizontal mirror enabled. Frontal frames have two irises.
        let mut eyes = [0; 2];
        for (i, pixel) in frame.pixels().chunks_exact(4).enumerate() {
            let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
            if (size / 4..size * 35 / 100).contains(&(i / size))
                && a > 190
                && (101..242).contains(&r)
                && r.saturating_sub(b) > 55
                && r.saturating_sub(g) < 54
                && g.saturating_sub(b) > 14
            {
                eyes[usize::from(i % size >= size / 2)] += 1;
            }
        }
        assert!(
            eyes[usize::from(right)] > 2 && eyes[usize::from(!right)] == 0,
            "{eyes:?}"
        );
        let bottom = soles(&frame, size, 0).into_iter().max().unwrap();
        assert!(
            bottom.abs_diff(ground) <= 1,
            "sole={bottom} ground={ground}"
        );
        frame
    }

    #[test]
    #[ignore = "requires the private Mutsumi model alongside the repository"]
    fn mutsumi_guitar_moves_both_hands_and_clears_on_wake() {
        use bongocat_runtime::IdlePose;
        let mut capture = CoverCaptureSession::start(mutsumi()).unwrap();
        let client = capture.runtime.client();
        let generation = capture.overlay.renderer.model_generation;
        let size = capture.overlay.renderer.width as usize;
        let rest = shoe_heights(&mut capture);
        let pink = |frame: &CapturedFrame| {
            frame
                .pixels()
                .chunks_exact(4)
                .filter(|p| p[3] > 200 && p[0] > 200 && p[1] < 135 && p[2] > 130)
                .count()
        };
        let sample = |ms, capture: &mut CoverCaptureSession| {
            assert!(client.set_daydream(
                generation,
                Some(IdlePose::Guitar(Duration::from_millis(ms)))
            ));
            let frame = read_pose(capture);
            assert!(pink(&frame) > size * size / 100);
            assert_eq!(soles(&frame, size, 0), rest);
            // Track skin on the picking and fretting sides independently.
            let mut hands = [[0usize; 2]; 2];
            for (i, p) in frame.pixels().chunks_exact(4).enumerate() {
                let (x, y) = (i % size, i / size);
                if (size * 50 / 100..size * 72 / 100).contains(&y)
                    && p[3] > 220
                    && p[0] > 240
                    && (201..241).contains(&p[1])
                    && p[2] > 190
                {
                    let side = usize::from(x > size * 56 / 100);
                    hands[side][0] += if side == 0 { y } else { x };
                    hands[side][1] += 1;
                }
            }
            hands.map(|[sum, count]| {
                assert!(count > 0);
                sum / count
            })
        };
        let up = sample(560, &mut capture);
        let down = sample(800, &mut capture);
        let shifted = sample(1640, &mut capture);
        assert!(down[0] > up[0] + size / 40, "{up:?} {down:?}");
        assert!(shifted[1] > up[1] + size / 40, "{up:?} {shifted:?}");
        for ms in [4999, 5000, 5001, 60000, 3600000] {
            assert!(client.set_daydream(
                generation,
                Some(IdlePose::Music {
                    elapsed: Duration::from_millis(ms),
                    blend: Duration::from_millis(360),
                })
            ));
            let frame = read_pose(&mut capture);
            assert!(pink(&frame) > size * size / 100);
            assert_eq!(soles(&frame, size, 0), rest);
        }
        assert!(!client.set_daydream(generation, None));
        assert!(pink(&read_pose(&mut capture)) < size * size / 1000);
        assert_eq!(shoe_heights(&mut capture), rest);
        assert!(client.set_daydream(generation, Some(IdlePose::Desk(Duration::from_secs(1)))));
        assert!(pink(&read_pose(&mut capture)) < size * size / 1000);
        capture.finish().unwrap();
    }

    #[test]
    #[ignore = "requires the private Mutsumi model alongside the repository"]
    fn mutsumi_walk_daydream_lowers_the_head_sways_and_wakes_after_a_frame_gap() {
        let mut capture = CoverCaptureSession::start(mutsumi()).unwrap();
        let client = capture.runtime.client();
        let generation = capture.overlay.renderer.model_generation;
        let size = capture.overlay.renderer.width as usize;
        let rest = shoe_heights(&mut capture);
        let flower = |frame: &CapturedFrame| {
            let mut xs = Vec::new();
            for (i, p) in frame.pixels().chunks_exact(4).enumerate() {
                if i / size < size * 35 / 100
                    && p[3] > 150
                    && p[0] > 225
                    && p[1] > 150
                    && p[2] < 170
                {
                    xs.push(i % size);
                }
            }
            assert!(!xs.is_empty());
            xs.iter().sum::<usize>() / xs.len()
        };
        let mut centers = Vec::new();
        for ms in [500, 967, 1600, 2333, 3000, 3700, 4400] {
            assert!(client.set_daydream(
                generation,
                Some(bongocat_runtime::IdlePose::Desk(Duration::from_millis(ms)))
            ));
            let frame = read_pose(&mut capture);
            // The caption is above the flower, clear of the window edge.
            let rows =
                |a, b| &frame.pixels()[size * (size * a / 100) * 4..size * (size * b / 100) * 4];
            assert!(rows(0_usize, 4_usize).chunks_exact(4).all(|p| p[3] < 10));
            let ink = rows(9, 15)
                .chunks_exact(4)
                .filter(|p| p[3] > 200 && p[0] < 95 && p[1] < 95 && p[2] < 95)
                .count();
            assert!(ink > size * size / 1000, "missing caption at {ms}ms");
            // In the lowered pose the eyes are below the fringe and above
            // the blush. Each side should have a dark lid and no amber iris.
            let mut lids = [0; 2];
            for (i, p) in rows(63, 70).chunks_exact(4).enumerate() {
                let x = i % size;
                if !(size * 38 / 100..size * 64 / 100).contains(&x) {
                    continue;
                }
                if p[3] > 190 && p[0] < 75 && p[1] < 75 && p[2] < 75 {
                    lids[usize::from(x >= size / 2)] += 1;
                }
                assert!(
                    !(p[3] > 190
                        && (101..242).contains(&p[0])
                        && p[0].saturating_sub(p[2]) > 55
                        && p[1].saturating_sub(p[2]) > 14),
                    "visible iris at {ms}ms"
                );
            }
            assert!(lids.into_iter().all(|n| n > size * size / 4000), "{lids:?}");
            centers.push(flower(&frame));
        }
        for pair in centers.windows(2) {
            assert!(pair[0].abs_diff(pair[1]) > size / 50, "{centers:?}");
        }
        assert!(!client.set_daydream(generation, None));
        assert_eq!(shoe_heights(&mut capture), rest);
        assert!(!capture.overlay.window.is_visible());
        capture.finish().unwrap();
    }

    #[test]
    #[ignore = "requires the private Mutsumi model alongside the repository"]
    fn mutsumi_walk_lifts_alternate_shoes_and_returns_to_rest_after_skipped_frames() {
        let mut capture = CoverCaptureSession::start(mutsumi()).unwrap();
        let client = capture.runtime.client();
        let size = capture.overlay.renderer.width as usize;
        let generation = capture.overlay.renderer.model_generation;
        let rest = shoe_heights(&mut capture);
        assert!(rest[0] > size * 9 / 10 && rest[1] > size * 9 / 10);
        for distance in [0.44, -0.44] {
            for travel in [0.75, 1.25, 1.75, 2.25] {
                client.set_walk_sample(WalkSample::new(generation, distance, travel / 4.0));
                let frame = read_profile(&mut capture, distance > 0.0, rest[0]);
                let up = usize::from((travel.fract() < 0.5) == (distance > 0.0));
                let margin = if travel.fract() < 0.5 { 85 } else { 45 };
                let feet = soles(&frame, size, size * margin / 1000);
                assert!(
                    feet[up] > size * 9 / 10 && feet[up] + size / 80 < rest[up],
                    "feet={feet:?}, rest={rest:?}, travel={travel}"
                );
            }
        }
        client.set_walk_sample(None);
        assert_eq!(shoe_heights(&mut capture), rest);
        assert!(!capture.overlay.window.is_visible());
        capture.finish().unwrap();
    }

    #[test]
    #[ignore = "requires the private Mutsumi model alongside the repository"]
    fn mutsumi_walk_pauses_resumes_and_drops_the_old_pose_on_model_switch() {
        let model = mutsumi();
        let mut capture = CoverCaptureSession::start(Arc::clone(&model)).unwrap();
        let client = capture.runtime.client();
        let small = capture.overlay.window.bounds_for_scale(80).unwrap();
        capture.overlay.resize(small).unwrap();
        let mut walk = Walk::default();
        let toggle = |enabled| {
            let mut settings = client.snapshot().overlay_settings;
            settings.auto_walk = enabled;
            let sequence = client
                .send(RuntimeCommand::SetOverlaySettings(settings))
                .unwrap();
            client
                .wait_for_command(sequence, RUNTIME_TIMEOUT)
                .unwrap()
                .overlay_settings
                .auto_walk
        };
        for (round, mirror) in [false, true].into_iter().enumerate() {
            let sequence = client
                .send(RuntimeCommand::SetModelSettings(
                    bongocat_runtime::ModelSettings {
                        mirror,
                        ..Default::default()
                    },
                ))
                .unwrap();
            client.wait_for_command(sequence, RUNTIME_TIMEOUT).unwrap();
            let rest = shoe_heights(&mut capture);
            let enabled = toggle(true);
            let start = Duration::from_secs(round as u64 * 60);
            let origin = capture.overlay.window.bounds().unwrap();
            walk.update(&capture.overlay, &client, start, enabled)
                .unwrap();
            let departure = walk.ready;
            assert!((MIN_PAUSE..=MAX_PAUSE).contains(&(departure - start)));
            walk.update(&capture.overlay, &client, departure, enabled)
                .unwrap();
            assert_eq!(capture.overlay.window.bounds().unwrap(), origin);
            // Walk about half a step, even when the random route changes.
            let mut moved = origin;
            for ms in (25..=2000).step_by(25) {
                let now = departure + Duration::from_millis(ms);
                walk.update(&capture.overlay, &client, now, enabled)
                    .unwrap();
                moved = capture.overlay.window.bounds().unwrap();
                if moved.x.abs_diff(origin.x) >= origin.width / 25 {
                    break;
                }
            }
            assert_ne!(origin.x, moved.x);
            assert_eq!(origin.y, moved.y);
            read_profile(&mut capture, moved.x > origin.x, rest[0]);
            if !mirror {
                walk.update(
                    &capture.overlay,
                    &client,
                    departure + Duration::from_secs(3),
                    toggle(false),
                )
                .unwrap();
                assert_eq!(capture.overlay.window.bounds().unwrap(), moved);
                assert_eq!(shoe_heights(&mut capture), rest);
                continue;
            }
            // Replace the active model while the old generation is still
            // publishing a lifted foot. The new generation must start idle.
            let (token, frame) = prepare_switch_frame(
                &client,
                &capture.render_consumer,
                Arc::clone(&model),
                Arc::new(InputBindings::default()),
            )
            .unwrap();
            assert!(capture.overlay.renderer.sync_frame(&frame).unwrap());
            report_model_commit(
                &client,
                &capture.render_consumer,
                token,
                ModelCommitOutcome::Prepared,
            )
            .unwrap();
            assert_eq!(shoe_heights(&mut capture), rest);
            walk.stop(&client);
        }
        assert!(!capture.overlay.window.is_visible());
        capture.finish().unwrap();
    }

    #[test]
    fn moves_the_hidden_native_window_and_respects_pointer_capture() {
        let catalog = PresetModelCatalog::open(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models"),
            ModelPackageLimits::default(),
        )
        .unwrap();
        let model = catalog.load(&ModelId::parse("standard").unwrap()).unwrap();
        let mut capture = CoverCaptureSession::start(Arc::new(model)).unwrap();
        let small = capture.overlay.window.bounds_for_scale(50).unwrap();
        capture.overlay.resize(small).unwrap();
        let window = &capture.overlay.window;
        let start = window.bounds().unwrap();
        let mut walk = Walk::default();
        walk.advance(window, Duration::ZERO).unwrap();
        let departure = walk.ready;
        walk.advance(window, departure).unwrap();
        walk.advance(window, departure + Duration::from_secs(1))
            .unwrap();
        let moved = window.bounds().unwrap();
        assert_ne!(moved.x, start.x);
        assert_eq!(
            moved,
            OverlayWindowBounds {
                x: moved.x,
                ..start
            }
        );
        // SAFETY: this thread owns the hidden HWND and releases capture
        // synchronously without pumping messages or injecting pointer input.
        unsafe {
            let _ = SetCapture(window.hwnd);
        }
        let captured = departure + Duration::from_secs(2);
        let result = walk.advance(window, captured);
        unsafe {
            ReleaseCapture().unwrap();
        }
        result.unwrap();
        assert_eq!(window.bounds().unwrap(), moved);
        assert!(walk.trip.is_none());
        assert_eq!(walk.sample(captured, 1), None);
        capture.finish().unwrap();
    }

    #[test]
    #[ignore = "requires the private Mutsumi model alongside the repository"]
    fn mutsumi_walk_right_works_once_with_autonomous_walking_off() {
        let mut capture = CoverCaptureSession::start(mutsumi()).unwrap();
        let client = capture.runtime.client();
        assert!(!client.snapshot().overlay_settings.auto_walk);
        let small = capture.overlay.window.bounds_for_scale(80).unwrap();
        capture.overlay.resize(small).unwrap();
        let window = &capture.overlay.window;
        let lane = Lane::for_window(window, small.width).unwrap();
        window
            .set_origin(OverlayWindowBounds {
                x: lane.left,
                ..small
            })
            .unwrap();
        let start = window.bounds().unwrap();
        let rest = shoe_heights(&mut capture);
        let mut walk = Walk::default();
        walk.request_right();
        let tick = |ms, walk: &mut Walk, capture: &CoverCaptureSession| {
            let enabled = client.snapshot().overlay_settings.auto_walk || walk.requested();
            walk.update(
                &capture.overlay,
                &client,
                Duration::from_millis(ms),
                enabled,
            )
            .unwrap();
        };
        tick(0, &mut walk, &capture);
        tick(480, &mut walk, &capture);
        read_profile(&mut capture, true, rest[0]);
        assert!(capture.overlay.window.bounds().unwrap().x > start.x);
        tick(3200, &mut walk, &capture);
        let end = capture.overlay.window.bounds().unwrap();
        assert_eq!(end.y, start.y);
        assert_eq!(
            end.x,
            (start.x + (RIGHT_TRIP_DIP * f64::from(lane.dpi) / 96.0).round() as i32)
                .min(lane.right)
        );
        assert_eq!(shoe_heights(&mut capture), rest);
        tick(20000, &mut walk, &capture);
        assert_eq!(capture.overlay.window.bounds().unwrap(), end);
        assert!(!walk.requested() && walk.trip.is_none());
        assert!(!client.snapshot().overlay_settings.auto_walk);
        assert!(!capture.overlay.window.is_visible());
        capture.finish().unwrap();
    }

    #[test]
    fn quiet_pauses_cover_the_full_range_and_are_drawn_once_per_stop() {
        assert_eq!(pause_for(0), Duration::from_secs(15));
        assert_eq!(pause_for(15_000), Duration::from_secs(30));
        assert_eq!(pause_for(30_000), Duration::from_secs(45));
        let mut walk = Walk::default();
        let start = OverlayWindowBounds::new(-1200, 80, 280, 280);
        walk.step(Duration::ZERO, start, LANE);
        let departure = walk.ready;
        assert!((MIN_PAUSE..=MAX_PAUSE).contains(&departure));
        walk.step(departure - Duration::from_millis(1), start, LANE);
        assert_eq!(walk.ready, departure);
        assert!(walk.trip.is_none());
        walk.step(departure, start, LANE);
        let arrival = departure + walk.trip.as_ref().unwrap().duration;
        let end = walk.step(arrival, start, LANE).unwrap();
        assert!((MIN_PAUSE..=MAX_PAUSE).contains(&(walk.ready - arrival)));
        walk.request_right();
        walk.step(arrival, end, LANE);
        assert!(walk.trip.as_ref().unwrap().to > end.x);
    }

    #[test]
    fn daydream_counts_toward_the_pause_and_only_interrupts_an_active_trip_once() {
        let bounds = OverlayWindowBounds::new(-1200, 80, 280, 280);
        for wait in [32, 45] {
            let mut walk = Walk::default();
            walk.step(Duration::ZERO, bounds, LANE);
            walk.ready = Duration::from_secs(wait);
            for second in 30..35 {
                walk.daydream(Duration::from_secs(second));
                assert_eq!(walk.ready, Duration::from_secs(wait));
                assert!(walk.trip.is_none());
            }
            walk.step(Duration::from_secs(35), bounds, LANE);
            assert_eq!(walk.trip.is_some(), wait <= 35);
            let departure = Duration::from_secs(wait.max(35));
            walk.step(departure, bounds, LANE);
            assert!(walk.trip.is_some());
            let interrupted = departure + Duration::from_secs(1);
            walk.daydream(interrupted);
            assert!(walk.trip.is_none());
            let next = walk.ready;
            assert!((MIN_PAUSE..=MAX_PAUSE).contains(&(next - interrupted)));
            walk.daydream(interrupted + Duration::from_secs(1));
            assert_eq!(walk.ready, next);
        }
    }

    #[test]
    fn autonomous_trips_use_a_fresh_direction_from_the_first_step_after_placement() {
        for choice in [0, 1] {
            let mut walk = Walk::default();
            let mut bounds = OverlayWindowBounds::new(-1200, 80, 280, 280);
            walk.step(Duration::ZERO, bounds, LANE);
            for draw in [choice, 1 - choice, 1 - choice] {
                let now = walk.ready;
                walk.step_with_choice(now, bounds, LANE, || draw);
                let trip = walk.trip.as_ref().unwrap();
                assert_eq!(trip.to > bounds.x, draw == 0);
                let end = now + trip.duration;
                bounds = walk
                    .step_with_choice(end, bounds, LANE, || panic!("redrew mid-trip"))
                    .unwrap();
                assert!(walk.trip.is_none());
            }
        }
    }

    #[test]
    fn near_an_edge_autonomous_trips_override_an_outward_choice() {
        for (x, right) in [
            (LANE.left, true),
            (LANE.left + 10, true),
            (LANE.right - 10, false),
            (LANE.right, false),
        ] {
            let mut walk = Walk::default();
            let start = OverlayWindowBounds::new(x, 80, 280, 280);
            walk.step(Duration::ZERO, start, LANE);
            walk.step_with_choice(walk.ready, start, LANE, || u64::from(right));
            assert_eq!(walk.trip.as_ref().unwrap().to > x, right);
        }
    }

    #[test]
    fn right_request_stops_at_the_edge_and_never_becomes_a_left_trip() {
        for (x, dpi, end) in [
            (-1200, 96, -1020),
            (-1200, 144, -930),
            (LANE.right - 15, 96, LANE.right),
            (LANE.right, 96, LANE.right),
        ] {
            let mut walk = Walk::default();
            walk.request_right();
            let lane = Lane { dpi, ..LANE };
            let start = OverlayWindowBounds::new(x, 80, 280, 280);
            let mut bounds = start;
            for ms in (0..=4000).step_by(25) {
                if !walk.requested() {
                    break;
                }
                let next = walk
                    .step(Duration::from_millis(ms), bounds, lane)
                    .unwrap_or(bounds);
                assert!((bounds.x..=end).contains(&next.x));
                bounds = next;
            }
            assert_eq!(bounds, OverlayWindowBounds { x: end, ..start });
            assert!(!walk.requested());
            assert!(walk.trip.is_none());
        }
    }

    #[test]
    fn dragging_cancels_an_explicit_right_trip() {
        let mut walk = Walk::default();
        let start = OverlayWindowBounds::new(-1200, 80, 280, 280);
        walk.request_right();
        walk.step(Duration::ZERO, start, LANE);
        assert!(walk.trip.is_some());
        let moved = OverlayWindowBounds { x: -1400, ..start };
        assert_eq!(walk.step(Duration::from_secs(1), moved, LANE), None);
        assert!(walk.trip.is_none());
        assert!(!walk.requested());
    }

    #[test]
    fn turns_inward_at_both_edges_and_preserves_height_and_size() {
        for x in [LANE.left, LANE.right] {
            let mut walk = Walk::default();
            let mut bounds = OverlayWindowBounds::new(x, 80, 320, 460);
            walk.step(Duration::ZERO, bounds, LANE);
            let departure = walk.ready;
            for ms in (0..=2200).step_by(10) {
                if let Some(next) = walk.step(departure + Duration::from_millis(ms), bounds, LANE) {
                    assert!(ms > 0);
                    assert!((LANE.left..=LANE.right).contains(&next.x));
                    assert_eq!(next, OverlayWindowBounds::new(next.x, 80, 320, 460));
                    assert!(next.x.abs_diff(bounds.x) <= 1);
                    bounds = next;
                }
            }
            assert_ne!(x, bounds.x);
        }
    }

    #[test]
    fn a_drag_or_dpi_change_restarts_the_random_pause() {
        let mut walk = Walk::default();
        let start = OverlayWindowBounds::new(-800, 60, 320, 460);
        walk.step(Duration::ZERO, start, LANE);
        let departure = walk.ready;
        walk.step(departure, start, LANE);
        assert!(
            walk.step(departure + Duration::from_secs(1), start, LANE)
                .is_some()
        );
        let moved = OverlayWindowBounds::new(-900, 120, 320, 460);
        let drag = departure + Duration::from_secs(2);
        assert_eq!(walk.step(drag, moved, LANE), None);
        assert!((MIN_PAUSE..=MAX_PAUSE).contains(&(walk.ready - drag)));
        let change = walk.ready - Duration::from_secs(1);
        let scaled = Lane { dpi: 144, ..LANE };
        assert_eq!(walk.step(change, moved, scaled), None);
        assert!((MIN_PAUSE..=MAX_PAUSE).contains(&(walk.ready - change)));
        assert!(walk.trip.is_none());
    }

    #[test]
    fn positions_depend_on_time_instead_of_tick_count() {
        let start = OverlayWindowBounds::new(-800, 60, 320, 460);
        for fps in [15, 60, 240] {
            let mut walk = Walk {
                expected: Some((start, LANE)),
                trip: Some(Trip {
                    start: Duration::ZERO,
                    duration: Duration::from_secs(4),
                    from: -800,
                    to: -600,
                }),
                ..Default::default()
            };
            let mut bounds = start;
            for frame in 1..=4 * fps {
                let now = Duration::from_secs_f64(f64::from(frame) / f64::from(fps));
                bounds = walk.step(now, bounds, LANE).unwrap_or(bounds);
                if frame == 2 * fps {
                    assert_eq!(bounds.x, -700);
                    assert_eq!(walk.sample(now, 1), WalkSample::new(1, 200.0 / 320.0, 0.5));
                }
            }
            assert_eq!(bounds.x, -600);
            assert_eq!(walk.sample(Duration::from_secs(4), 1), None);
            assert!(walk.trip.is_none());
            assert_eq!(walk.step(Duration::from_secs(5), bounds, LANE), None);
        }
    }

    #[test]
    fn no_motion_when_the_window_is_wider_than_the_work_area() {
        let mut walk = Walk::default();
        let bounds = OverlayWindowBounds::new(0, 0, 3000, 500);
        let lane = Lane {
            left: 0,
            right: -1080,
            dpi: 144,
        };
        for second in [0, 2, 60] {
            assert_eq!(walk.step(Duration::from_secs(second), bounds, lane), None);
        }
    }
}

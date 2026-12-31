//! Count only time with a visible pet. Activity elsewhere on the desktop
//! belongs to IdleHide, not to this animation.
use super::*;
use crate::PetAction;
use bongocat_runtime::{DAYDREAM_DURATION, IdlePose};
use std::hash::{BuildHasher, RandomState};

const WAIT: Duration = Duration::from_secs(30);
const BLEND: Duration = Duration::from_millis(360);

#[derive(Default)]
struct Performance {
    start: Duration,
    release: Option<Duration>,
}

#[derive(Default)]
pub(crate) struct DaydreamClock {
    starts_at: Option<Duration>,
    action: Option<PetAction>,
    manual: bool,
    music: Option<Performance>,
}

impl DaydreamClock {
    pub(crate) fn play_now(&mut self, now: Duration, action: PetAction) {
        self.reset();
        self.starts_at = Some(now);
        self.action = Some(action);
        self.manual = true;
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn blocks_seating(&self, already_seated: bool) -> bool {
        // A menu performance keeps its starting posture. Desk rests need
        // the desktop even when requested from a sill.
        self.manual
            && !(already_seated
                && matches!(self.action, Some(PetAction::Guitar | PetAction::Juice)))
    }

    pub(super) fn seated(&mut self, now: Duration, playing: bool, mut seat: IdlePose) -> IdlePose {
        // Keep the music clock through seating and standing. Random desk
        // rests wait until she has left the edge.
        if let IdlePose::WindowSeat {
            music,
            elapsed: seated,
        } = &mut seat
        {
            let pose = self.pose(now, true, self.manual, playing);
            if let Some(IdlePose::Juice { elapsed, .. }) = pose {
                return IdlePose::Juice {
                    elapsed,
                    seat: Some(*seated),
                };
            }
            *music = pose.and_then(IdlePose::guitar_timing);
        }
        seat
    }

    pub(crate) fn touch(&mut self) {
        if self.music.is_none() {
            self.reset();
        }
    }

    pub(crate) fn pose(
        &mut self,
        now: Duration,
        visible: bool,
        available: bool,
        playing: bool,
    ) -> Option<IdlePose> {
        if !visible {
            self.reset();
            return None;
        }
        // A deliberate menu action takes precedence. Music otherwise interrupts
        // random rests and keeps its own phase through clicks and short gaps.
        if !self.manual && (playing || self.music.is_some()) {
            self.starts_at = None;
            self.action = None;
            let music = self.music.get_or_insert(Performance {
                start: now,
                release: None,
            });
            let elapsed = now.saturating_sub(music.start);
            let blend = if playing {
                music.release = None;
                elapsed.min(BLEND)
            } else {
                let release = *music.release.get_or_insert(now);
                let blend = BLEND
                    .min(release.saturating_sub(music.start))
                    // Preserve the 360 ms entrance curve but release twice as fast.
                    .saturating_sub(now.saturating_sub(release).saturating_mul(2));
                if blend.is_zero() {
                    self.music = None;
                    return self.observe(now, available);
                }
                blend
            };
            return Some(IdlePose::Music { elapsed, blend });
        }
        self.observe(now, available)
    }

    fn observe(&mut self, now: Duration, available: bool) -> Option<IdlePose> {
        self.observe_with(now, available, || RandomState::new().hash_one(now) & 1 == 0)
    }

    fn observe_with(
        &mut self,
        now: Duration,
        available: bool,
        choose_guitar: impl FnOnce() -> bool,
    ) -> Option<IdlePose> {
        if !available {
            self.reset();
            return None;
        }
        let starts_at = self
            .starts_at
            .get_or_insert_with(|| now.saturating_add(WAIT));
        // A walk may have carried us past the deadline. Start the full
        // animation on the first free frame, without skipping the transition.
        if self.action.is_none() && now >= *starts_at {
            *starts_at = now;
        }
        let elapsed = now.checked_sub(*starts_at)?;
        if elapsed >= DAYDREAM_DURATION {
            *starts_at = now.saturating_add(WAIT);
            self.action = None;
            self.manual = false;
            return None;
        }
        let action = self.action.get_or_insert_with(|| {
            if choose_guitar() {
                PetAction::Guitar
            } else {
                PetAction::Desk
            }
        });
        Some(match action {
            PetAction::Guitar => IdlePose::Guitar(elapsed),
            PetAction::Desk => IdlePose::Desk(elapsed),
            PetAction::Juice => IdlePose::Juice {
                elapsed,
                seat: None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn juice_keeps_a_manual_seat_then_yields_to_music() {
        let mut clock = DaydreamClock::default();
        clock.play_now(WAIT, PetAction::Juice);
        let seat = IdlePose::WindowSeat {
            elapsed: WAIT,
            music: None,
        };
        assert!(clock.blocks_seating(false));
        assert!(!clock.blocks_seating(true));
        assert_eq!(
            clock.seated(WAIT + BLEND, true, seat),
            IdlePose::Juice {
                elapsed: BLEND,
                seat: Some(WAIT)
            }
        );
        assert_eq!(clock.seated(WAIT + DAYDREAM_DURATION, true, seat), seat);
        assert!(matches!(
            clock.seated(WAIT + DAYDREAM_DURATION + BLEND, true, seat),
            IdlePose::WindowSeat { music: Some(_), .. }
        ));
        clock.play_now(WAIT, PetAction::Juice);
        clock.touch();
        assert_eq!(clock.pose(WAIT, true, true, false), None);
    }

    #[test]
    fn desktop_guitar_and_desk_rest_defer_seating() {
        let mut clock = DaydreamClock::default();
        clock.observe(Duration::ZERO, true);
        assert!(clock.observe(WAIT, true).is_some());
        assert!(!clock.blocks_seating(false));
        let seat = IdlePose::WindowSeat {
            elapsed: Duration::ZERO,
            music: None,
        };
        assert_eq!(clock.seated(WAIT, false, seat), seat);
        assert!(clock.action.is_none());
        clock.play_now(WAIT, PetAction::Guitar);
        assert!(clock.blocks_seating(false));
        assert!(clock.observe(WAIT + DAYDREAM_DURATION, true).is_none());
        assert!(!clock.blocks_seating(false));
        clock.play_now(WAIT, PetAction::Desk);
        assert!(clock.blocks_seating(true));
        assert!(clock.blocks_seating(false));
    }

    #[test]
    fn manual_guitar_keeps_the_seat_clock_through_release_and_replay() {
        let mut clock = DaydreamClock::default();
        let seat = |elapsed, music| IdlePose::WindowSeat { elapsed, music };
        let tail = Duration::from_millis(100);
        for start in [WAIT, WAIT + DAYDREAM_DURATION] {
            clock.play_now(start, PetAction::Guitar);
            for t in [
                Duration::ZERO,
                BLEND,
                DAYDREAM_DURATION - tail,
                DAYDREAM_DURATION,
            ] {
                let now = start + t;
                assert!(!clock.blocks_seating(true));
                let timing = (t < DAYDREAM_DURATION).then_some((t, t.min(DAYDREAM_DURATION - t)));
                assert_eq!(clock.seated(now, false, seat(now, None)), seat(now, timing));
            }
            assert!(!clock.blocks_seating(false));
        }
    }

    #[test]
    fn music_overrides_idle_and_keeps_playing_until_fade_and_new_wait() {
        let mut clock = DaydreamClock::default();
        clock.observe(Duration::ZERO, true);
        assert!(clock.observe(WAIT, true).is_some());
        let start = WAIT + Duration::from_secs(1);
        assert_eq!(
            clock.pose(start, true, true, true),
            Some(IdlePose::Music {
                elapsed: Duration::ZERO,
                blend: Duration::ZERO
            })
        );
        clock.touch();
        for secs in [5, 10, 60, 3600] {
            let elapsed = Duration::from_secs(secs);
            assert_eq!(
                clock.pose(start + elapsed, true, false, true),
                Some(IdlePose::Music {
                    elapsed,
                    blend: BLEND
                })
            );
        }
        let end = start + Duration::from_secs(3601);
        assert!(clock.pose(end, true, true, false).is_some());
        assert!(clock.pose(end + BLEND / 4, true, true, false).is_some());
        assert_eq!(clock.pose(end + BLEND / 2, true, true, false), None);
        assert_eq!(clock.pose(end + WAIT, true, true, false), None);
        assert!(clock.pose(end + BLEND + WAIT, true, true, false).is_some());
    }

    #[test]
    fn seated_pause_puts_the_guitar_away_in_180_ms_without_standing_up() {
        let mut clock = DaydreamClock::default();
        let pose = IdlePose::WindowSeat {
            elapsed: WAIT,
            music: None,
        };
        clock.seated(Duration::ZERO, true, pose);
        assert_ne!(clock.seated(WAIT, false, pose), pose);
        assert_ne!(
            clock.seated(WAIT + Duration::from_millis(90), false, pose),
            pose
        );
        assert_eq!(
            clock.seated(WAIT + Duration::from_millis(180), false, pose),
            pose
        );
    }

    #[test]
    fn music_yields_to_a_manual_rest_and_resets_when_hidden() {
        let mut clock = DaydreamClock::default();
        clock.play_now(Duration::ZERO, PetAction::Desk);
        assert_eq!(
            clock.pose(Duration::ZERO, true, true, true),
            Some(IdlePose::Desk(Duration::ZERO))
        );
        assert_eq!(clock.pose(DAYDREAM_DURATION, true, true, true), None);
        assert!(matches!(
            clock.pose(WAIT, true, true, true),
            Some(IdlePose::Music { .. })
        ));
        assert_eq!(clock.pose(WAIT, false, false, true), None);
        assert_eq!(clock.pose(WAIT, true, true, false), None);
    }

    #[test]
    fn manual_pose_can_start_immediately_switch_and_rearm() {
        let mut clock = DaydreamClock::default();
        clock.play_now(Duration::ZERO, PetAction::Guitar);
        assert_eq!(
            clock.observe(Duration::ZERO, true),
            Some(IdlePose::Guitar(Duration::ZERO))
        );
        let now = Duration::from_secs(1);
        clock.play_now(now, PetAction::Desk);
        assert_eq!(
            clock.observe(now, true),
            Some(IdlePose::Desk(Duration::ZERO))
        );
        assert_eq!(clock.observe(now + DAYDREAM_DURATION, true), None);
        assert_eq!(clock.observe(now + WAIT, true), None);
        assert!(
            clock
                .observe(now + DAYDREAM_DURATION + WAIT, true)
                .is_some()
        );
    }

    #[test]
    fn thirty_seconds_quiet_then_ten_seconds_rest_then_rearm() {
        let mut clock = DaydreamClock::default();
        let mut tick = |ms| clock.observe_with(Duration::from_millis(ms), true, || false);
        assert_eq!(tick(0), None);
        assert_eq!(tick(29_999), None);
        assert_eq!(tick(30_000), Some(IdlePose::Desk(Duration::ZERO)));
        assert_eq!(
            tick(39_999),
            Some(IdlePose::Desk(Duration::from_millis(9_999)))
        );
        assert_eq!(tick(40_000), None);
        assert_eq!(tick(69_999), None);
        assert_eq!(tick(70_000), Some(IdlePose::Desk(Duration::ZERO)));
    }

    #[test]
    fn choice_is_independent_per_idle_period_and_stable_across_frames() {
        let mut clock = DaydreamClock::default();
        let mut start = Duration::ZERO;
        clock.observe_with(start, true, || panic!("early draw"));
        for guitar in [true, true, false, true] {
            start += WAIT;
            let pose = if guitar {
                IdlePose::Guitar
            } else {
                IdlePose::Desk
            };
            assert_eq!(
                clock.observe_with(start, true, || guitar),
                Some(pose(Duration::ZERO))
            );
            let offset = Duration::from_secs(4);
            assert_eq!(
                clock.observe_with(start + offset, true, || panic!("redraw")),
                Some(pose(offset))
            );
            start += DAYDREAM_DURATION;
            assert_eq!(
                clock.observe_with(start, true, || panic!("early draw")),
                None
            );
        }
    }

    #[test]
    fn touching_or_hiding_the_pet_wakes_it_and_starts_a_new_wait() {
        let mut clock = DaydreamClock::default();
        clock.observe(Duration::ZERO, true);
        assert!(clock.observe(WAIT, true).is_some());
        clock.reset();
        assert_eq!(clock.observe(WAIT, true), None);
        assert!(clock.observe(WAIT * 2, true).is_some());
        assert_eq!(clock.observe(WAIT * 2, false), None);
        assert_eq!(clock.observe(WAIT * 5, true), None);
        assert!(clock.observe(WAIT * 6, true).is_some());
    }
}

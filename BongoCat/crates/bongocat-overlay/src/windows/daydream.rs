//! Count active pet time, including hover fades. Activity elsewhere on the desktop
//! belongs to IdleHide, not to this animation.
use super::*;
use crate::PetAction;
use bongocat_runtime::{DAYDREAM_DURATION, GardenStage, IdlePose};
use std::hash::{BuildHasher, RandomState};

const DESKTOP_ACTIONS: &[PetAction] = &[
    PetAction::Guitar,
    PetAction::Desk,
    PetAction::Juice,
    PetAction::ChairHug,
];
const SEATED_ACTIONS: &[PetAction] = &[PetAction::Guitar, PetAction::Juice];

const WAIT: Duration = Duration::from_secs(30);
const BLEND: Duration = Duration::from_millis(360);

#[derive(Default)]
struct Performance {
    start: Duration,
    release: Option<Duration>,
}

#[derive(Clone, Copy)]
enum Action {
    Pet(PetAction),
    Garden(GardenStage),
}

#[derive(Default)]
pub(crate) struct DaydreamClock {
    // Only explicit interactions invalidate pending replies, never a normal idle tick.
    pub(crate) interaction: u64,
    starts_at: Option<Duration>,
    action: Option<Action>,
    manual: bool,
    music: Option<Performance>,
}

impl DaydreamClock {
    pub(crate) fn play_now(&mut self, now: Duration, action: PetAction) {
        self.reset();
        self.interaction = self.interaction.wrapping_add(1);
        self.starts_at = Some(now);
        self.action = Some(Action::Pet(action));
        self.manual = true;
    }

    pub(crate) fn reset(&mut self) {
        *self = Self {
            interaction: self.interaction,
            ..Self::default()
        };
    }

    pub(super) fn blocks_seating(&self, already_seated: bool) -> bool {
        // A menu performance keeps its starting posture. Desk rests need
        // the desktop even when requested from a sill.
        self.manual
            && !(already_seated
                && matches!(
                    self.action,
                    Some(Action::Pet(PetAction::Guitar | PetAction::Juice))
                ))
    }

    pub(super) fn seated(
        &mut self,
        now: Duration,
        available: bool,
        playing: bool,
        mut seat: IdlePose,
    ) -> IdlePose {
        // Keep the seat clock independent from the shorter idle performance.
        if let IdlePose::WindowSeat {
            music,
            elapsed: seated,
        } = &mut seat
        {
            // A desktop rest cannot follow her onto a sill. Guitar and juice
            // can continue from the same frame if she sits down partway through.
            if self.action.is_some_and(
                |action| !matches!(action, Action::Pet(p) if SEATED_ACTIONS.contains(&p)),
            ) && !self.manual
            {
                self.reset();
            }
            let pose = self.pose_from(now, available || self.manual, playing, SEATED_ACTIONS);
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

    pub(super) fn start_garden(&mut self, stage: GardenStage) -> IdlePose {
        self.action = Some(Action::Garden(stage));
        IdlePose::Garden {
            stage,
            elapsed: Duration::ZERO,
        }
    }

    pub(super) fn automatic_desktop(&self) -> bool {
        !self.manual && self.music.is_none()
    }

    pub(crate) fn touch(&mut self) {
        self.interaction = self.interaction.wrapping_add(1);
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
        self.pose_from(now, available, playing, DESKTOP_ACTIONS)
    }

    fn pose_from(
        &mut self,
        now: Duration,
        available: bool,
        playing: bool,
        actions: &[PetAction],
    ) -> Option<IdlePose> {
        let choose = || actions[(RandomState::new().hash_one(now) % actions.len() as u64) as usize];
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
                    return self.observe_with(now, available, choose);
                }
                blend
            };
            return Some(IdlePose::Music { elapsed, blend });
        }
        self.observe_with(now, available, choose)
    }

    fn observe_with(
        &mut self,
        now: Duration,
        available: bool,
        choose_action: impl FnOnce() -> PetAction,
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
        let action = match *self
            .action
            .get_or_insert_with(|| Action::Pet(choose_action()))
        {
            Action::Pet(action) => action,
            Action::Garden(stage) => return Some(IdlePose::Garden { stage, elapsed }),
        };
        Some(match action {
            PetAction::ChairHug => IdlePose::ChairHug(elapsed),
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

    fn seat(now: Duration) -> IdlePose {
        IdlePose::WindowSeat {
            elapsed: now,
            music: None,
        }
    }

    #[test]
    fn garden_uses_the_same_duration_rearm_and_cancel_as_other_idles() {
        let mut clock = DaydreamClock::default();
        let stage = GardenStage::Water;
        for music in [false, true] {
            assert!(clock.pose(Duration::ZERO, true, true, false).is_none());
            assert!(clock.pose(WAIT, true, true, false).is_some());
            clock.start_garden(stage);
            let elapsed = DAYDREAM_DURATION - Duration::from_millis(1);
            assert_eq!(
                clock.pose(WAIT + elapsed, true, true, false),
                Some(IdlePose::Garden { stage, elapsed })
            );
            let end = WAIT + DAYDREAM_DURATION;
            assert!(clock.pose(end, true, true, false).is_none());
            assert!(clock.pose(end + WAIT - BLEND, true, true, false).is_none());
            assert!(clock.pose(end + WAIT, true, true, false).is_some());
            clock.start_garden(stage);
            if music {
                assert!(matches!(
                    clock.pose(end + WAIT + BLEND, true, true, true),
                    Some(IdlePose::Music { .. })
                ));
            } else {
                clock.touch();
                assert!(clock.pose(end + WAIT + BLEND, true, true, false).is_none());
            }
            clock.reset();
        }
    }

    #[test]
    fn quiet_seat_repeats_only_guitar_and_juice_without_standing() {
        let mut clock = DaydreamClock::default();
        assert_eq!(SEATED_ACTIONS, &[PetAction::Guitar, PetAction::Juice]);
        let mut start = Duration::ZERO;
        for _ in 0..8 {
            let deadline = start + WAIT;
            for t in [start, deadline - Duration::from_millis(1)] {
                assert_eq!(clock.seated(t, true, false, seat(t)), seat(t));
            }
            let first = clock.seated(deadline, true, false, seat(deadline));
            let now = deadline + BLEND;
            let next = clock.seated(now, true, false, seat(now));
            match first {
                IdlePose::WindowSeat {
                    music: Some((Duration::ZERO, Duration::ZERO)),
                    elapsed,
                } => {
                    assert_eq!(elapsed, deadline);
                    assert_eq!(
                        next,
                        IdlePose::WindowSeat {
                            elapsed: now,
                            music: Some((BLEND, BLEND))
                        }
                    );
                }
                IdlePose::Juice {
                    elapsed: Duration::ZERO,
                    seat: Some(elapsed),
                } => {
                    assert_eq!(elapsed, deadline);
                    assert_eq!(
                        next,
                        IdlePose::Juice {
                            elapsed: BLEND,
                            seat: Some(now)
                        }
                    );
                }
                other => panic!("unexpected seated idle pose {other:?}"),
            }
            assert!(!clock.manual && !clock.blocks_seating(true));
            start = deadline + DAYDREAM_DURATION;
            assert_eq!(clock.seated(start, true, false, seat(start)), seat(start));
        }
    }

    #[test]
    fn seated_idle_yields_to_music_then_waits_again() {
        let mut clock = DaydreamClock::default();
        clock.seated(Duration::ZERO, true, false, seat(Duration::ZERO));
        assert_ne!(clock.seated(WAIT, true, false, seat(WAIT)), seat(WAIT));
        let start = WAIT + BLEND;
        assert_eq!(
            clock.seated(start, true, true, seat(start)),
            IdlePose::WindowSeat {
                elapsed: start,
                music: Some((Duration::ZERO, Duration::ZERO))
            }
        );
        assert!(clock.action.is_none());
        let end = start + WAIT;
        clock.seated(end, true, false, seat(end));
        let released = end + BLEND / 2;
        assert_eq!(
            clock.seated(released, true, false, seat(released)),
            seat(released)
        );
        let next = released + WAIT;
        assert_eq!(
            clock.seated(end + WAIT, true, false, seat(end + WAIT)),
            seat(end + WAIT)
        );
        assert_ne!(clock.seated(next, true, false, seat(next)), seat(next));
    }

    #[test]
    fn seated_drag_or_menu_restarts_the_quiet_period() {
        let mut clock = DaydreamClock::default();
        clock.seated(Duration::ZERO, true, false, seat(Duration::ZERO));
        assert_eq!(clock.seated(WAIT, false, false, seat(WAIT)), seat(WAIT));
        assert_eq!(
            clock.seated(WAIT * 2, true, false, seat(WAIT * 2)),
            seat(WAIT * 2)
        );
        assert_ne!(
            clock.seated(WAIT * 3, true, false, seat(WAIT * 3)),
            seat(WAIT * 3)
        );
        clock.touch();
        assert_eq!(
            clock.seated(WAIT * 3 + BLEND, true, false, seat(WAIT * 3 + BLEND)),
            seat(WAIT * 3 + BLEND)
        );
    }

    #[test]
    fn chair_hug_is_desktop_only_and_music_or_seating_can_interrupt() {
        assert!(DESKTOP_ACTIONS.contains(&PetAction::ChairHug));
        assert!(!SEATED_ACTIONS.contains(&PetAction::ChairHug));
        for music in [false, true] {
            let mut clock = DaydreamClock::default();
            clock.pose(Duration::ZERO, true, true, false);
            assert_eq!(
                clock.observe_with(WAIT, true, || PetAction::ChairHug),
                Some(IdlePose::ChairHug(Duration::ZERO))
            );
            assert!(!clock.blocks_seating(false));
            if music {
                assert!(matches!(
                    clock.pose(WAIT + BLEND, true, true, true),
                    Some(IdlePose::Music { .. })
                ));
            } else {
                assert_eq!(
                    clock.seated(WAIT + BLEND, true, false, seat(BLEND)),
                    seat(BLEND)
                );
            }
            assert!(clock.action.is_none());
        }
    }

    #[test]
    fn pending_replies_yield_to_pointer_and_menu_actions_only() {
        let mut clock = DaydreamClock::default();
        clock.pose(WAIT, true, true, false);
        clock.pose(WAIT, true, false, false);
        assert_eq!(clock.interaction, 0);
        clock.touch();
        assert_eq!(clock.interaction, 1);
        clock.play_now(WAIT, PetAction::Guitar);
        clock.reset();
        assert_eq!(clock.interaction, 2);
    }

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
            clock.seated(WAIT + BLEND, true, true, seat),
            IdlePose::Juice {
                elapsed: BLEND,
                seat: Some(WAIT)
            }
        );
        assert_eq!(
            clock.seated(WAIT + DAYDREAM_DURATION, true, true, seat),
            seat
        );
        assert!(matches!(
            clock.seated(WAIT + DAYDREAM_DURATION + BLEND, true, true, seat),
            IdlePose::WindowSeat { music: Some(_), .. }
        ));
        clock.play_now(WAIT, PetAction::Juice);
        clock.touch();
        assert_eq!(clock.pose(WAIT, true, true, false), None);
    }

    #[test]
    fn desktop_guitar_and_desk_rest_defer_seating() {
        let mut clock = DaydreamClock::default();
        clock.observe_with(Duration::ZERO, true, || PetAction::Desk);
        assert_eq!(
            clock.observe_with(WAIT, true, || PetAction::Desk),
            Some(IdlePose::Desk(Duration::ZERO))
        );
        assert!(!clock.blocks_seating(false));
        let seat = IdlePose::WindowSeat {
            elapsed: Duration::ZERO,
            music: None,
        };
        assert_eq!(clock.seated(WAIT, true, false, seat), seat);
        assert!(clock.action.is_none());
        clock.play_now(WAIT, PetAction::Guitar);
        assert!(clock.blocks_seating(false));
        assert!(
            clock
                .pose(WAIT + DAYDREAM_DURATION, true, true, false)
                .is_none()
        );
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
                assert_eq!(
                    clock.seated(now, true, false, seat(now, None)),
                    seat(now, timing)
                );
            }
            assert!(!clock.blocks_seating(false));
        }
    }

    #[test]
    fn music_overrides_idle_and_keeps_playing_until_fade_and_new_wait() {
        let mut clock = DaydreamClock::default();
        clock.pose(Duration::ZERO, true, true, false);
        assert!(clock.pose(WAIT, true, true, false).is_some());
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
        clock.seated(Duration::ZERO, true, true, pose);
        assert_ne!(clock.seated(WAIT, true, false, pose), pose);
        assert_ne!(
            clock.seated(WAIT + Duration::from_millis(90), true, false, pose),
            pose
        );
        assert_eq!(
            clock.seated(WAIT + Duration::from_millis(180), true, false, pose),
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
            clock.pose(Duration::ZERO, true, true, false),
            Some(IdlePose::Guitar(Duration::ZERO))
        );
        let now = Duration::from_secs(1);
        clock.play_now(now, PetAction::Desk);
        assert_eq!(
            clock.pose(now, true, true, false),
            Some(IdlePose::Desk(Duration::ZERO))
        );
        assert_eq!(clock.pose(now + DAYDREAM_DURATION, true, true, false), None);
        assert_eq!(clock.pose(now + WAIT, true, true, false), None);
        assert!(
            clock
                .pose(now + DAYDREAM_DURATION + WAIT, true, true, false)
                .is_some()
        );
    }

    #[test]
    fn thirty_seconds_quiet_then_ten_seconds_rest_then_rearm() {
        let mut clock = DaydreamClock::default();
        let mut tick = |ms| clock.observe_with(Duration::from_millis(ms), true, || PetAction::Desk);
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
        for action in [
            PetAction::Guitar,
            PetAction::Juice,
            PetAction::Juice,
            PetAction::Desk,
            PetAction::ChairHug,
        ] {
            start += WAIT;
            let pose = |elapsed| match action {
                PetAction::ChairHug => IdlePose::ChairHug(elapsed),
                PetAction::Guitar => IdlePose::Guitar(elapsed),
                PetAction::Desk => IdlePose::Desk(elapsed),
                PetAction::Juice => IdlePose::Juice {
                    elapsed,
                    seat: None,
                },
            };
            assert_eq!(
                clock.observe_with(start, true, || action),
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
        clock.pose(Duration::ZERO, true, true, false);
        assert!(clock.pose(WAIT, true, true, false).is_some());
        clock.reset();
        assert_eq!(clock.pose(WAIT, true, true, false), None);
        assert!(clock.pose(WAIT * 2, true, true, false).is_some());
        assert_eq!(clock.pose(WAIT * 2, true, false, false), None);
        assert_eq!(clock.pose(WAIT * 5, true, true, false), None);
        assert!(clock.pose(WAIT * 6, true, true, false).is_some());
    }
}

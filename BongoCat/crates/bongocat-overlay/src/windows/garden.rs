//! The crop grows in the background. Only the regular desktop daydream
//! clock can start a visit, and it owns the visit's duration and cancellation.
use GardenStage::*;
use bongocat_runtime::{GardenStage, IdlePose};
use std::{
    hash::{BuildHasher, RandomState},
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Garden {
    crop: Option<Crop>,
}

struct Crop {
    last: Duration,
    remaining: Duration,
    completions: u64,
    pending: u8,
    sown: bool,
    next_nap: Option<Duration>,
}

fn interval(random: u64) -> Duration {
    Duration::from_secs(900 + random % 601)
}

impl Crop {
    fn advance(
        &mut self,
        now: Duration,
        (running, completed): (bool, u64),
        mut random: impl FnMut() -> u64,
    ) {
        let mut work = now.saturating_sub(self.last);
        self.last = now;
        let capacity = if self.next_nap.is_some() { 1 } else { 2 };
        let finished = completed.saturating_sub(self.completions).min(2) as u8;
        self.completions = completed;
        if finished > 0 {
            self.pending = (self.pending + finished).min(capacity);
            self.remaining = interval(random());
        } else if !running {
            while self.pending < capacity && work >= self.remaining {
                work -= self.remaining;
                self.pending += 1;
                self.remaining = interval(random());
            }
            if self.pending < capacity {
                self.remaining -= work;
            }
        }
    }

    fn visit(&self, now: Duration) -> GardenStage {
        match self.next_nap {
            _ if !self.sown => Sow,
            None if self.pending > 0 => Water,
            None => Wait,
            Some(_) if self.pending > 0 => Harvest,
            Some(due) if now >= due => Nap,
            Some(_) => Watch,
        }
    }
}

impl Garden {
    pub(super) fn tick(
        &mut self,
        now: Duration,
        ready: bool,
        pose: Option<IdlePose>,
        focus: (bool, u64),
    ) -> Option<GardenStage> {
        self.observe(now, ready, pose, focus, || RandomState::new().hash_one(now))
    }
    fn observe(
        &mut self,
        now: Duration,
        ready: bool,
        pose: Option<IdlePose>,
        focus: (bool, u64),
        mut random: impl FnMut() -> u64,
    ) -> Option<GardenStage> {
        if let Some(crop) = &mut self.crop {
            crop.advance(now, focus, &mut random);
            // Commit a milestone only once its main gesture was visible.
            // A drag or a song before that leaves it for another visit.
            if let Some(IdlePose::Garden { stage, elapsed }) = pose {
                if elapsed >= Duration::from_secs(4) {
                    match stage {
                        Sow => crop.sown = true,
                        Water if crop.next_nap.is_none() => {
                            crop.pending -= 1;
                            crop.next_nap = Some(now + Duration::from_secs(180));
                        }
                        Nap if crop.next_nap.is_some_and(|due| now >= due) => {
                            crop.next_nap = Some(now + Duration::from_secs(180));
                        }
                        Harvest => self.crop = None,
                        _ => {}
                    }
                }
                return None;
            }
        }
        if !ready
            || !matches!(
                pose,
                Some(
                    IdlePose::Guitar(Duration::ZERO)
                        | IdlePose::Desk(Duration::ZERO)
                        | IdlePose::ChairHug(Duration::ZERO)
                        | IdlePose::Juice {
                            elapsed: Duration::ZERO,
                            seat: None
                        }
                )
            )
            || !random().is_multiple_of(5)
        {
            return None;
        }
        let crop = self.crop.get_or_insert_with(|| Crop {
            last: now,
            remaining: interval(random()),
            completions: focus.1,
            pending: 0,
            sown: false,
            next_nap: None,
        });
        Some(crop.visit(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIRST: Option<IdlePose> = Some(IdlePose::Desk(Duration::ZERO));
    fn visit(g: &mut Garden, t: u64, focus: (bool, u64), stage: GardenStage) {
        let now = Duration::from_secs(t);
        assert_eq!(g.observe(now, true, FIRST, focus, || 0), Some(stage));
        for elapsed in [1, 4, 9].map(Duration::from_secs) {
            assert_eq!(
                g.observe(
                    now + elapsed,
                    true,
                    Some(IdlePose::Garden { stage, elapsed }),
                    focus,
                    || 0
                ),
                None
            );
        }
        assert_eq!(
            g.observe(now + Duration::from_secs(10), true, None, focus, || 0),
            None
        );
    }
    #[test]
    fn crop_never_occupies_the_desktop_between_short_visits() {
        assert_eq!(interval(600), Duration::from_secs(1500));
        let mut g = Garden::default();
        let focus = (false, 0);
        visit(&mut g, 0, focus, Sow);
        for t in 11..800 {
            assert_eq!(
                g.observe(Duration::from_secs(t), true, None, focus, || panic!()),
                None
            );
        }
        visit(&mut g, 800, focus, Wait);
        assert_eq!(
            g.observe(Duration::from_secs(900), true, None, focus, || 0),
            None
        );
        assert_eq!(
            g.observe(Duration::from_secs(920), true, FIRST, focus, || 1),
            None
        );
        visit(&mut g, 960, focus, Water);
        visit(&mut g, 1040, focus, Watch);
        visit(&mut g, 1160, focus, Nap);
        visit(&mut g, 1200, focus, Watch);
        visit(&mut g, 1800, focus, Harvest);
        assert!(g.crop.is_none());
    }
    #[test]
    fn focus_does_not_double_count_or_override_other_actions() {
        let mut g = Garden::default();
        visit(&mut g, 0, (true, 3), Sow);
        visit(&mut g, 1500, (true, 3), Wait);
        assert_eq!(
            g.observe(Duration::from_secs(1540), false, FIRST, (false, 4), || 0),
            None
        );
        visit(&mut g, 1600, (false, 4), Water);
        visit(&mut g, 1650, (false, 4), Watch);
        visit(&mut g, 1700, (false, 5), Harvest);
    }
    #[test]
    fn interrupted_gestures_keep_pending_milestones_for_later_rolls() {
        for focus in [(false, 0), (true, 2)] {
            let mut g = Garden::default();
            visit(&mut g, 0, (false, 0), Sow);
            assert_eq!(
                g.observe(Duration::from_secs(1810), false, None, focus, || 0),
                None
            );
            for (t, stage) in [(1850, Water), (1950, Harvest)] {
                assert_eq!(
                    g.observe(Duration::from_secs(t), true, FIRST, focus, || 0),
                    Some(stage)
                );
                assert_eq!(
                    g.observe(Duration::from_secs(t + 1), false, None, focus, || 0),
                    None
                );
                visit(&mut g, t + 50, focus, stage);
            }
            assert!(g.crop.is_none());
        }
    }
    #[test]
    fn only_roll_on_new_eligible_desktop_idles() {
        for roll in 0..5 {
            let mut g = Garden::default();
            for (ready, pose) in [
                (false, FIRST),
                (true, None),
                (true, Some(IdlePose::Desk(Duration::from_secs(2)))),
            ] {
                assert!(
                    g.observe(Duration::ZERO, ready, pose, (false, 0), || panic!())
                        .is_none()
                );
            }
            assert_eq!(
                g.observe(Duration::ZERO, true, FIRST, (false, 0), || roll)
                    .is_some(),
                roll == 0
            );
        }
    }
}

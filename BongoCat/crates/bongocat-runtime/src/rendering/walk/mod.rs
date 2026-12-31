//! A window reports distance, never joint angles. The runtime fits an integral
//! number of side-step pairs to each trip so both shoes land before a turn.

use super::Live2dModel;
use crate::IdlePose;
use bongocat_render::{DrawableId, RenderSnapshot};
use std::sync::{Arc, Mutex};

mod daydream;
mod hair;
mod profile;
mod rig;
pub(super) use rig::WalkRig;
#[cfg(test)]
mod tests;

#[derive(Clone, Default)]
pub(crate) struct WalkInput(Arc<Mutex<Slot>>);

#[derive(Default)]
struct Slot {
    rig: Option<u64>,
    outfit: bool,
    trip: Option<WalkSample>,
    rest: Option<IdlePose>,
    drag: [f32; 2],
}

impl WalkInput {
    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn bind(&self, rig: Option<u64>, outfit: bool) {
        *self.lock() = Slot {
            rig,
            outfit,
            ..Default::default()
        };
    }

    pub(crate) fn supports_outfit(&self, generation: u64) -> bool {
        let slot = self.lock();
        slot.outfit && slot.rig == Some(generation)
    }

    pub(crate) fn supports_daydream(&self, generation: u64) -> bool {
        self.lock().rig == Some(generation)
    }

    pub(crate) fn daydream(&self, generation: u64, pose: Option<IdlePose>) -> bool {
        let mut slot = self.lock();
        if slot.rig != Some(generation) {
            return false;
        }
        slot.rest = pose.filter(|p| {
            matches!(p, IdlePose::Music { .. } | IdlePose::WindowSeat { .. })
                || p.elapsed() < crate::DAYDREAM_DURATION
        });
        if slot.rest.is_some() {
            slot.trip = None;
        }
        slot.rest.is_some()
    }

    pub(crate) fn set(&self, sample: Option<WalkSample>) {
        self.lock().trip = sample;
    }

    pub(crate) fn drag_by(&self, generation: u64, delta: [f32; 2]) {
        let mut slot = self.lock();
        if slot.rig == Some(generation) && delta.iter().all(|v| v.is_finite()) {
            for (sum, d) in slot.drag.iter_mut().zip(delta) {
                *sum = (*sum + d).clamp(-1., 1.);
            }
        }
    }

    pub(super) fn sample(
        &self,
        generation: u64,
        mirror: bool,
    ) -> (Option<Pose>, Option<IdlePose>, [f32; 2]) {
        let mut slot = self.lock();
        let mut drag = [0.; 2];
        if slot.rig == Some(generation) {
            drag = std::mem::take(&mut slot.drag);
            if mirror {
                drag[0] = -drag[0];
            }
            if slot.rest.is_some() {
                return (None, slot.rest, drag);
            }
        }
        let trip = slot.trip;
        drop(slot);
        (
            trip.and_then(|sample| sample.pose(generation, mirror)),
            None,
            drag,
        )
    }
}

/// A point on the current horizontal trip, scoped to the model on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkSample {
    generation: u64,
    distance: f64,
    progress: f64,
}

impl WalkSample {
    /// Signed total travel in canvas widths and the eased fraction already
    /// travelled. Endpoints, a stationary window and invalid values mean idle.
    pub fn new(generation: u64, distance: f64, progress: f64) -> Option<Self> {
        // Even a one-pixel canvas cannot travel further than the full
        // span of the window owner's signed 32-bit coordinate space.
        (distance.abs() <= f64::from(u32::MAX)
            && distance != 0.0
            && progress > 0.0
            && progress < 1.0)
            .then_some(Self {
                generation,
                distance,
                progress,
            })
    }

    fn pose(self, generation: u64, mirror: bool) -> Option<Pose> {
        if self.generation != generation {
            return None;
        }
        // Keep every step the same size and limit the maximum leg spread.
        // One step is about 23 px at 80% desktop scale.
        let distance = self.distance.abs();
        let pairs = (distance / 0.164).round().max((distance / 0.204).ceil());
        let stride = (distance / (pairs * 2.0)) as f32;
        let direction = self.distance.signum() as f32 * if mirror { -1.0 } else { 1.0 };
        let phase = (self.progress * pairs).fract() * 2.0;
        let t = phase.fract() as f32;
        let opening = phase < 1.0;
        let fade = (self.progress.min(1.0 - self.progress) * pairs * 4.0).min(1.0) as f32;
        let weight = smooth(fade) * (stride / 0.055).min(1.0);
        // In screen space a shoe travels forward by two strides during
        // swing, then stays still. Subtract the window's own translation.
        let advance = 2.0 * smooth(t);
        let step = direction * stride;
        let arch = (4.0 * t * (1.0 - t)).powi(2);
        let lift = 0.036 * arch * weight;
        let lead = Foot {
            x: step * if opening { advance - t } else { 1.0 - t },
            lift: if opening { lift } else { 0.0 },
        };
        let trail = Foot {
            x: step * if opening { -t } else { advance - 1.0 - t },
            lift: if opening { 0.0 } else { lift },
        };
        let (left, right) = if direction > 0.0 {
            (trail, lead)
        } else {
            (lead, trail)
        };
        let transfer = if opening { -arch } else { arch };
        let (turn, profile) = profile::Step::sample(distance, self.progress);
        Some(Pose {
            turn,
            profile,
            left,
            right,
            look: direction * weight,
            sway: direction * (0.004 + 0.012 * transfer) * weight,
            dip: (0.002 + 0.009 * (1.0 - arch)) * weight,
            // A slight lag keeps the arms swinging through foot contact.
            swing: -direction * (std::f32::consts::PI * phase as f32 - 0.30).sin() * weight,
        })
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Foot {
    x: f32,
    lift: f32,
}

#[derive(Debug, PartialEq)]
pub(super) struct Pose {
    turn: f32,
    profile: Option<profile::Step>,
    left: Foot,
    right: Foot,
    pub(super) look: f32,
    sway: f32,
    dip: f32,
    swing: f32,
}

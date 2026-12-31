//! Inertia layered onto Core's live hair meshes, before outfit and pose
//! transforms. Never modify the face, hair clip, or the model parameters.
use super::*;
use std::time::Duration;

#[derive(Default)]
struct Spring {
    offset: f32,
    velocity: f32,
}

impl Spring {
    // Closed form of a damped spring. Use actual elapsed time, including
    // dropped frames, so the return swing is independent of the render rate.
    fn advance(&mut self, time: f32, frequency: f32, damping: f32) {
        let (sin, cos) = (frequency * time).sin_cos();
        let decay = (-damping * time).exp();
        let a = self.offset;
        let b = (self.velocity + damping * a) / frequency;
        self.offset = decay * (a * cos + b * sin);
        self.velocity = decay * frequency * (b * cos - a * sin) - damping * self.offset;
    }

    fn step(&mut self, movement: f32, dt: f32, rate: f32) -> f32 {
        if movement == 0. && self.offset == 0. && self.velocity == 0. {
            return 0.;
        }
        let damping = rate * 0.53;
        // Center the drag impulse in the interval between samples.
        self.advance(dt * 0.5, rate, damping);
        self.offset += movement * 0.34;
        self.velocity += movement * rate * 0.54;
        self.advance(dt * 0.5, rate, damping);
        if self.offset.abs() + self.velocity.abs() / rate < 0.00015 {
            *self = Self::default();
        }
        self.offset
    }
}

struct Layer {
    meshes: Vec<DrawableId>,
    root: f32,
    length: f32,
    range: f32,
    rate: f32,
    horizontal: Spring,
    vertical: Spring,
    moving: bool,
}

pub(super) struct Hair([Layer; 3]);

impl Hair {
    pub(super) fn bind(model: &Live2dModel) -> Self {
        let layer = |names: &[&str], root, length, range, rate| Layer {
            meshes: names
                .iter()
                .filter_map(|name| model.drawable_id(name))
                .collect(),
            root,
            length,
            range,
            rate,
            horizontal: Spring::default(),
            vertical: Spring::default(),
            moving: false,
        };
        Self([
            layer(&["hair_back"], 0.25, 0.51, 0.155, 14.),
            layer(&["hair_side_L", "hair_side_R"], 0.245, 0.26, 0.074, 19.),
            layer(&["hair_front"], 0.355, 0.14, 0.018, 25.),
        ])
    }

    pub(super) fn apply(
        &mut self,
        snapshot: &mut RenderSnapshot,
        [dx, dy]: [f32; 2],
        dt: Duration,
    ) {
        for layer in &mut self.0 {
            // The model's Y axis points up. Screen Y points down.
            let x = layer.horizontal.step(-dx, dt.as_secs_f32(), layer.rate);
            let y = layer.vertical.step(dy, dt.as_secs_f32(), layer.rate * 1.12);
            let moving = x != 0. || y != 0.;
            if !moving && !layer.moving {
                continue;
            }
            layer.moving = moving;
            let sway = layer.range * (x * 8.).tanh();
            let lift = layer.range * 0.32 * (y * 8.).tanh();
            for mesh in &mut snapshot.drawables {
                if !layer.meshes.contains(&mesh.id) {
                    continue;
                }
                // Send the final undeformed mesh too, even when Core itself
                // did not mark a parameter change on this frame.
                mesh.dynamic_flags.vertex_positions_changed = true;
                for v in &mut mesh.vertices {
                    let fall = ((layer.root - v.position[1]) / layer.length).clamp(0., 1.);
                    let weight = fall * fall;
                    // An arc shortens the vertical reach as the tips swing out.
                    v.position[0] += sway * weight;
                    v.position[1] += weight * (lift + fall * sway * sway * 0.65 / layer.length);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_is_consumed_once_and_follows_the_model_mirror() {
        let slot = WalkInput::default();
        slot.bind(Some(4), false);
        slot.drag_by(4, [0.25, -0.125]);
        slot.drag_by(4, [0.125, 0.]);
        slot.drag_by(4, [f32::NAN, 0.25]);
        slot.drag_by(3, [-1., 1.]);
        assert_eq!(slot.sample(4, true).2, [-0.375, -0.125]);
        assert_eq!(slot.sample(4, true).2, [0.; 2]);
        slot.drag_by(4, [1., 1.]);
        slot.bind(Some(5), false);
        assert_eq!(slot.sample(5, false).2, [0.; 2]);
    }

    #[test]
    fn a_fling_rebounds_and_settles_at_different_frame_rates() {
        let mut reference = None;
        for fps in [30, 60, 120] {
            let mut spring = Spring::default();
            let dt = 1. / fps as f32;
            for _ in 0..fps / 5 {
                spring.step(-3. * dt, dt, 14.);
            }
            assert!(spring.offset < -0.08);
            assert!((spring.offset - *reference.get_or_insert(spring.offset)).abs() < 0.003);
            let mut rebound = false;
            for _ in 0..fps * 2 {
                rebound |= spring.step(0., dt, 14.) > 0.01;
            }
            assert!(rebound);
            assert_eq!((spring.offset, spring.velocity), (0., 0.));
        }
    }
}

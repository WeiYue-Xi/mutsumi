//! Idle actions and sustained guitar. Pose the original Cubism layers so expressions,
//! uniform, hair and clip all belong to the same character as the walking rig.
use super::*;
use bongocat_render::{DrawableSnapshot, TextureId};
use std::time::Duration;

pub(super) mod garden;
mod guitar;
mod hands;
mod hug;
mod juice;
mod props;
mod stage;
pub(super) use stage::Stage;
pub(super) const STAGE_SCALE: f32 = 0.915;

pub(super) struct Daydream {
    texture: TextureId,
    torso: [DrawableId; 3],
    lower: [DrawableId; 3],
    eye_interiors: [DrawableId; 4],
    lashes: [DrawableId; 2],
    mouth: DrawableId,
    chair: Vec<DrawableSnapshot>,
    garden: Vec<(garden::Part, DrawableSnapshot)>,
    brows: [DrawableId; 2],
    art: Vec<DrawableSnapshot>,
    instrument: Vec<DrawableSnapshot>,
    drink: Vec<DrawableSnapshot>,
    hands: hands::Hands,
}

struct Lean {
    weight: f32,
    sin: f32,
    cos: f32,
    bob: f32,
}

impl Lean {
    fn at(elapsed: Duration) -> Self {
        let t = elapsed.as_secs_f32();
        let remaining = crate::DAYDREAM_DURATION
            .saturating_sub(elapsed)
            .as_secs_f32();
        let weight = smooth((t.min(remaining) / 0.36).clamp(0.0, 1.0));
        // The flower reaches its furthest tilt at frames 29, 70 and 111
        // of the 30 fps reference. Ease back more slowly, then hold still.
        let phase = (t * 30.0 - 29.0 + 11.0).rem_euclid(41.0) - 11.0;
        let tilt = smooth((1.0 - phase.abs() / if phase < 0.0 { 11.0 } else { 17.0 }).max(0.0));
        let (sin, cos) = (-0.045 - 0.088 * tilt).sin_cos();
        Self {
            weight,
            sin,
            cos,
            bob: -0.005 * tilt,
        }
    }

    fn head(&self, x: f32, y: f32) -> [f32; 2] {
        [
            x * self.cos - y * self.sin,
            x * self.sin + y * self.cos - 0.269 + self.bob,
        ]
    }
}

impl Daydream {
    pub(super) fn bind(model: &Live2dModel, snapshot: &RenderSnapshot) -> Option<Self> {
        let face = model.drawable_id("face_base")?;
        Some(Self {
            texture: snapshot.drawables.iter().find(|d| d.id == face)?.texture_id,
            torso: [
                model.drawable_id("neck")?,
                model.drawable_id("torso")?,
                model.drawable_id("ribbon")?,
            ],
            lower: [
                model.drawable_id("legs")?,
                model.drawable_id("skirt")?,
                model.drawable_id("prop_cucumber")?,
            ],
            eye_interiors: [
                model.drawable_id("eye_white_L")?,
                model.drawable_id("eye_white_R")?,
                model.drawable_id("pupil_L")?,
                model.drawable_id("pupil_R")?,
            ],
            lashes: [
                model.drawable_id("eyelash_L")?,
                model.drawable_id("eyelash_R")?,
            ],
            mouth: model.drawable_id("mouth")?,
            chair: Vec::new(),
            garden: Vec::new(),
            brows: [
                model.drawable_id("eyebrow_L")?,
                model.drawable_id("eyebrow_R")?,
            ],
            art: Vec::new(),
            instrument: Vec::new(),
            drink: Vec::new(),
            hands: hands::Hands::bind(model, snapshot)?,
        })
    }

    pub(super) fn prepare(&mut self, snapshot: &mut RenderSnapshot) {
        self.art = props::build(snapshot.drawables.len(), self.texture);
        self.instrument = guitar::build(snapshot.drawables.len() + self.art.len(), self.texture);
        self.drink = juice::build(
            snapshot.drawables.len() + self.art.len() + self.instrument.len(),
            self.texture,
        );
        let first =
            snapshot.drawables.len() + self.art.len() + self.instrument.len() + self.drink.len();
        self.chair = hug::chair(first, self.texture);
        let first = first + self.chair.len();
        self.garden = garden::art::build(first, self.texture);
        self.hands.prepare(first + self.garden.len(), self.texture);
        self.append(snapshot, None, None);
    }

    pub(super) fn append(
        &self,
        snapshot: &mut RenderSnapshot,
        rest: Option<IdlePose>,
        seat_scale: Option<f32>,
    ) {
        let start = snapshot.drawables.len();
        snapshot.drawables.extend_from_slice(&self.art);
        let split = snapshot.drawables.len();
        snapshot.drawables.extend_from_slice(&self.instrument);
        let playing = rest.and_then(guitar::Playing::for_pose);
        if let Some(guitar) = &playing {
            guitar.place(&mut snapshot.drawables[split..]);
        }
        let glass = snapshot.drawables.len();
        snapshot.drawables.extend_from_slice(&self.drink);
        let sip = rest.and_then(juice::Sip::from_pose);
        if let Some(sip) = &sip {
            sip.place(&mut snapshot.drawables[glass..]);
        }
        let back = snapshot.drawables.len();
        snapshot.drawables.extend_from_slice(&self.chair);
        if let Some(hug) = playing.as_ref().and_then(|g| g.hug) {
            for mesh in &mut snapshot.drawables[back..] {
                mesh.visible = hug.weight > 0.;
                mesh.opacity = smooth((hug.weight * 1.65).min(1.));
            }
        }
        snapshot
            .drawables
            .extend(self.garden.iter().map(|(_, mesh)| mesh.clone()));
        self.hands
            .append(snapshot, rest, playing.as_ref(), sip.as_ref(), seat_scale);
        let Some(IdlePose::Desk(t)) = rest else {
            return;
        };
        let lean = Lean::at(t);
        let caption = props::caption_weight(t);
        for part in &mut snapshot.drawables[start..split] {
            part.visible = true;
            part.opacity *= smooth((lean.weight * 2.0).min(1.0));
            part.dynamic_flags.visibility_changed = true;
            part.dynamic_flags.vertex_positions_changed = true;
            if part.render_order >= props::CAPTION {
                part.visible = caption > 0.0;
                part.opacity = caption;
                let mirror_text = snapshot.mirror_horizontal && part.render_order == props::LETTERS;
                for vertex in &mut part.vertices {
                    vertex.position =
                        props::caption_position(vertex.position, caption, mirror_text);
                }
                continue;
            }
            for vertex in &mut part.vertices {
                let [x, y] = vertex.position;
                if part.render_order >= props::FLOWER {
                    let [x, y] = lean.head(x * lean.weight, 0.47 + (y - 0.47) * lean.weight);
                    vertex.position = [x, y + 0.27 * (1.0 - lean.weight)];
                } else {
                    vertex.position[1] -= 0.021 * (1.0 - lean.weight);
                }
            }
        }
    }

    pub(super) fn draw(
        &self,
        snapshot: &mut RenderSnapshot,
        pose: IdlePose,
        left: DrawableId,
        right: DrawableId,
        hair: DrawableId,
    ) {
        let lean = Lean::at(pose.elapsed());
        let playing = guitar::Playing::for_pose(pose);
        let sip = juice::Sip::from_pose(pose);
        let w = sip.as_ref().map_or_else(
            || playing.as_ref().map_or(lean.weight, |g| g.weight),
            |s| s.weight,
        );
        let hug = playing.as_ref().and_then(|g| g.hug);
        let closed = if let Some(h) = hug {
            h.eyelids
        } else {
            sip.as_ref()
                .map_or_else(|| smooth((w / 0.75).min(1.)), |s| s.blink)
        };
        for part in &mut snapshot.drawables {
            part.dynamic_flags.vertex_positions_changed = true;
            let id = part.id;
            let interior = self.eye_interiors.contains(&id);
            let lash = self.lashes.contains(&id);
            if interior {
                part.opacity *= if hug.is_some() {
                    1. - smooth(((closed - 0.73) / 0.24).clamp(0., 1.))
                } else {
                    1.0 - closed
                };
                part.visible &= closed < 1.0;
                part.dynamic_flags.opacity_changed = true;
                part.dynamic_flags.visibility_changed = true;
            }
            if self.lower.contains(&id) && matches!(pose, IdlePose::Desk(_)) {
                // Sink behind the desk, keeping the skirt attached at the
                // waist without flattening the legs across the entire descent.
                part.opacity *= smooth(((1.0 - w) * 5.0).min(1.0));
                part.visible &= w < 1.0;
                for v in &mut part.vertices {
                    v.position[1] = (v.position[1] - 0.328 * w).max(-0.475);
                }
                continue;
            }
            let arm_side = if id == left {
                Some(-1.)
            } else if id == right {
                Some(1.)
            } else {
                None
            };
            if let Some(side) = arm_side {
                if hands::turned(w) {
                    part.visible = false;
                    part.dynamic_flags.visibility_changed = true;
                } else {
                    for v in &mut part.vertices {
                        v.position = if let Some(s) = &sip {
                            s.arm(v.position, side)
                        } else {
                            arm_position(v.position, side, w, playing.as_ref())
                        };
                    }
                }
                continue;
            }
            if self.lower.contains(&id) {
                if let Some(h) = hug
                    && id != self.lower[2]
                {
                    for v in &mut part.vertices {
                        v.position = h.lap(v.position, id == self.lower[0]);
                    }
                }
                if id == self.lower[2] {
                    part.opacity *= 1.0 - w;
                    part.visible &= w < 1.0;
                }
                continue;
            }
            for v in &mut part.vertices {
                let [mut x, mut y] = v.position;
                if interior || lash {
                    // Fold the eye white and iris into the lid, preserving
                    // the original tapered lashes along a relaxed curve.
                    let u = ((x.abs() - 0.077) / 0.05).clamp(-1.0, 1.0);
                    let lid = 0.162 + 0.018 * u * u;
                    let goal = if lash { lid + (y - 0.199) * 0.45 } else { lid };
                    y += (goal - y) * closed;
                    v.position[1] = y;
                }
                let target = if let Some(s) = &sip {
                    if id == self.mouth {
                        x *= 1. - 0.58 * s.lift;
                    }
                    if self.torso.contains(&id) {
                        [x, y]
                    } else {
                        s.head(x, y)
                    }
                } else if let Some(guitar) = &playing {
                    if let Some(h) = hug {
                        if self.brows.contains(&id) {
                            y += 0.002 - 0.27 * (x.abs() - 0.077);
                        } else if id == self.mouth {
                            x *= 0.77;
                            y += 0.002 - 11.0 * x * x;
                        } else if self.eye_interiors[2..].contains(&id) {
                            y -= 0.008 * (1. - closed);
                            x -= 0.004 * h.settle;
                        }
                    }
                    if self.torso.contains(&id) {
                        [x, y]
                    } else {
                        guitar.head(x, y)
                    }
                } else if self.torso.contains(&id) {
                    leaning_torso(x, y)
                } else {
                    if id == self.mouth {
                        x *= 0.55;
                        y = 0.112 + (y - 0.117) * 1.6;
                    }
                    if id == hair && y < 0.08 {
                        // Gather the long back hair above the desktop.
                        y = 0.08 + (y - 0.08) * 0.43;
                    }
                    lean.head(x * 1.19, (y - 0.08) * 1.19)
                };
                for (coord, goal) in v.position.iter_mut().zip(target) {
                    *coord += (goal - *coord) * w;
                }
            }
        }
    }
}

// The cuff and hand are one mesh. The same local axes are used for both
// actions and for the fingers drawn over the guitar neck.
fn sleeve_coordinates(x: f32, y: f32, side: f32) -> [f32; 2] {
    let outward = side * x - 0.074;
    let down = 0.04 - y;
    [0.56 * outward + 0.83 * down, 0.83 * outward - 0.56 * down]
}

fn arm_position(
    [x, y]: [f32; 2],
    side: f32,
    weight: f32,
    playing: Option<&guitar::Playing>,
) -> [f32; 2] {
    let [length, width] = sleeve_coordinates(x, y, side);
    let start = [x, y];
    // Keep the sleeve cap in the torso's coordinate system. The elbow
    // carries the reach, so changing frets cannot pull the shoulder loose.
    let shoulder = if playing.is_some() {
        start
    } else {
        leaning_torso(x, y)
    };
    let reach = smooth(((length - 0.01) / 0.078).clamp(0., 1.));
    let target = if let Some(guitar) = playing {
        guitar.arm(length, width, side)
    } else {
        folded_arm(length, width, side)
    };
    std::array::from_fn(|i| {
        let posed = shoulder[i] + (target[i] - shoulder[i]) * reach;
        start[i] + (posed - start[i]) * weight
    })
}

fn leaning_torso(x: f32, y: f32) -> [f32; 2] {
    [x * 1.14, y * 0.97 - 0.328]
}

fn folded_arm(length: f32, width: f32, side: f32) -> [f32; 2] {
    let bend = smooth(((length - 0.045) / 0.072).clamp(0.0, 1.0));
    let angle = 0.59 - 1.28 * bend;
    let (sin, cos) = angle.sin_cos();
    // Round the meeting point of the two sleeve segments while keeping
    // the elbow outside the body and the cuff over the desk.
    let upper = 0.084 + 0.785 * length;
    let lower = 0.081 + (hands::CUFF - length) * 0.9;
    let center = 0.5 * (upper + lower - (upper - lower).hypot(0.021));
    let width = width * (1.0 - 0.26 * bend);
    let x = center + width * cos;
    let y = -0.289 - 0.82 * length - 0.052 * bend * (1. - bend) + width * sin;
    [side * x, y]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shoulders_follow_the_torso_through_pose_transitions() {
        for side in [-1., 1.] {
            let p = [side * 0.074, 0.04];
            let leaned = leaning_torso(p[0], p[1]);
            for w in [0., 0.35, 0.36, 0.7, 1.] {
                let expected = std::array::from_fn(|i| p[i] + (leaned[i] - p[i]) * w);
                assert_eq!(arm_position(p, side, w, None), expected);
                for ms in [560, 800, 1640, 2980, 60000] {
                    let elapsed = Duration::from_millis(ms);
                    for pose in [
                        IdlePose::Guitar(elapsed),
                        IdlePose::Music {
                            elapsed,
                            blend: elapsed,
                        },
                    ] {
                        let playing = guitar::Playing::for_pose(pose).unwrap();
                        assert_eq!(arm_position(p, side, w, Some(&playing)), p);
                    }
                }
            }
        }
    }

    #[test]
    fn caption_pops_up_after_settling_and_stays_readable_when_mirrored() {
        let weight = |ms| props::caption_weight(Duration::from_millis(ms));
        assert_eq!(weight(300), 0.0);
        assert!(weight(400) > 0.0 && weight(400) < 1.0);
        assert_eq!(weight(600), 1.0);
        assert_eq!(weight(5000), 1.0);
        assert_eq!(weight(9400), 1.0);
        assert_eq!(weight(9700), 0.0);
        let layers = props::build(0, TextureId::new(0));
        let letters = layers.last().unwrap();
        assert_eq!(letters.render_order, props::LETTERS);
        let [center, _] = props::caption_position([0.0, 0.0], 1.0, false);
        for v in &letters.vertices {
            let [x, y] = props::caption_position(v.position, 1.0, false);
            let [mx, my] = props::caption_position(v.position, 1.0, true);
            // The final screen reflection flips both the local letter
            // position and the bubble centre. Their offset must be unchanged.
            assert!(((x - center) - (-mx + center)).abs() < 1e-6);
            assert_eq!(y, my);
            assert!((0.33..0.44).contains(&y));
        }
    }

    #[test]
    fn repeats_the_recorded_tilts_and_eases_in_and_out() {
        let lean = |ms| Lean::at(Duration::from_millis(ms));
        assert_eq!(lean(0).weight, 0.0);
        assert_eq!(lean(5000).weight, 1.0);
        assert_eq!(lean(10_000).weight, 0.0);
        for ms in [967, 2333, 3700, 5067, 6433, 7800, 9167] {
            let peak = lean(ms);
            assert_eq!(peak.weight, 1.0);
            assert!(peak.sin < lean(ms - 400).sin - 0.08);
            assert!(peak.sin < lean(ms + 580).sin - 0.08);
        }
    }
}

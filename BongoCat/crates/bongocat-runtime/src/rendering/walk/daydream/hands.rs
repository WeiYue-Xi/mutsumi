//! The stock texture is an open palm. Keep the uniform down to the cuff,
//! then use a dorsal view for resting, picking and fretting.
use super::*;
use bongocat_render::Vertex;
use guitar::{BODY, HANDS, strip};
use props::oval;

pub(super) const CUFF: f32 = 0.152;
const UPPER_ARM: f32 = 0.076;
const INK: [u8; 3] = [46, 34, 38];
const SKIN: [u8; 3] = [255, 239, 230];
const SHADE: [u8; 3] = [240, 195, 181];

const TURN: f32 = 0.36;

pub(super) fn turned(weight: f32) -> bool {
    weight >= TURN
}

// The window host places the sill 70% down the canvas. Work in outfit
// coordinates until the final bonnet scale, which is anchored at the soles.
#[derive(Clone, Copy)]
pub(super) struct Support {
    wrist_y: f32,
    contact: f32,
}

impl Support {
    pub(super) fn new(scale: Option<f32>, weight: f32) -> Option<Self> {
        let scale = scale?;
        (!turned(weight)).then(|| Self {
            wrist_y: (0.475 - 0.20) / scale - 0.475 + 0.031,
            contact: 1. - smooth(weight / TURN),
        })
    }

    fn sleeve(self, [x, y]: [f32; 2], side: f32) -> [f32; 2] {
        let [length, width] = sleeve_coordinates(x, y, side);
        let t = length / CUFF;
        let elbow = 4. * t * (1. - t);
        let angle = 0.59 - 0.28 * smooth(t.clamp(0., 1.));
        let (s, c) = angle.sin_cos();
        let reach = smooth(((length + 0.012) / 0.055).clamp(0., 1.));
        let target = [
            side * (0.074 + 0.115 * t + 0.008 * elbow + width * c),
            0.04 + (self.wrist_y - 0.038) * t + width * s,
        ];
        [x + (target[0] - x) * reach, y + (target[1] - y) * reach]
    }

    fn hand(self, [length, width]: [f32; 2], side: f32, wrist: [f32; 2]) -> [f32; 2] {
        // The heel rests on top, with the fingertips curling over the lip.
        // Bring the fingers together and turn them out as the hand rises.
        let lift = 1. - self.contact;
        let curl = (length - 32.).max(0.);
        let spread = 1.16 + 0.32 * (length / 65.).clamp(0., 1.);
        let outward = 0.60 * length - 0.43 * curl - width * spread;
        let down = 0.91 * length - 0.42 * curl + 0.13 * width;
        [
            wrist[0] + side * 0.001 * (outward + (0.56 * length - 0.48 * width - outward) * lift),
            wrist[1] - 0.001 * (down + (0.83 * length + 0.32 * width - down) * lift),
        ]
    }
}

pub(super) fn sleeve_point(
    point: [f32; 2],
    side: f32,
    weight: f32,
    playing: Option<&guitar::Playing>,
    sip: Option<&juice::Sip>,
    support: Option<Support>,
) -> [f32; 2] {
    let posed = if let Some(s) = sip {
        s.arm(point, side)
    } else if weight == 0. {
        point
    } else {
        arm_position(point, side, weight, playing)
    };
    if let Some(brace) = support {
        let planted = brace.sleeve(point, side);
        std::array::from_fn(|i| posed[i] + (planted[i] - point[i]) * brace.contact)
    } else {
        posed
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Desk,
    Pick,
    Fret,
}

pub(super) struct Hands {
    pub(super) sleeves: [[DrawableSnapshot; 2]; 2],
    art: Vec<(Grip, f32, DrawableSnapshot)>,
}

impl Hands {
    pub(super) fn bind(model: &Live2dModel, snapshot: &RenderSnapshot) -> Option<Self> {
        let sleeve = |name: &str, side| {
            let id = model.drawable_id(name)?;
            let sleeve = clip_sleeve(
                snapshot.drawables.iter().find(|d| d.id == id)?,
                side,
                CUFF,
                true,
            )?;
            Some([
                clip_sleeve(&sleeve, side, UPPER_ARM, true)?,
                clip_sleeve(&sleeve, side, UPPER_ARM, false)?,
            ])
        };
        Some(Self {
            sleeves: [sleeve("arm_R", -1.)?, sleeve("arm_L", 1.)?],
            art: Vec::new(),
        })
    }

    pub(super) fn prepare(&mut self, first: usize, texture: TextureId) {
        let mut next = first;
        for part in self.sleeves.iter_mut().flatten() {
            part.id = DrawableId::new(next);
            next += 1;
        }
        for (grip, side) in [
            (Grip::Desk, -1.),
            (Grip::Desk, 1.),
            (Grip::Pick, -1.),
            (Grip::Fret, 1.),
        ] {
            let mut layers = Vec::new();
            draw_hand(grip, next + self.art.len(), texture, &mut layers);
            self.art
                .extend(layers.into_iter().map(|part| (grip, side, part)));
        }
    }

    pub(super) fn append(
        &self,
        snapshot: &mut RenderSnapshot,
        pose: Option<IdlePose>,
        playing: Option<&guitar::Playing>,
        sip: Option<&juice::Sip>,
        seat_scale: Option<f32>,
    ) {
        let hugging = playing.is_some_and(|g| g.hug.is_some());
        let weight = match (pose, playing) {
            (_, Some(g)) => g.weight,
            (Some(IdlePose::Desk(t)), _) => Lean::at(t).weight,
            _ => sip.map_or(0., |s| s.weight),
        };
        let support = Support::new(seat_scale, weight);
        let clipped = turned(weight) || support.is_some();
        for (sleeve, side) in self.sleeves.iter().zip([-1., 1.]) {
            for (part, forearm) in sleeve.iter().zip([false, true]) {
                let mut mesh = part.clone();
                mesh.dynamic_flags.vertex_positions_changed = clipped;
                mesh.dynamic_flags.visibility_changed = true;
                if clipped {
                    mesh.visible = true;
                    // Keep the cap beneath the collar and front hair. Only the
                    // distal sleeve crosses the torso to reach the instrument.
                    if hugging && forearm {
                        mesh.render_order = hug::sleeve_order(side);
                    } else if forearm && (support.is_some() || playing.is_none() || side < 0.) {
                        mesh.render_order = HANDS + 8;
                    }
                    for v in &mut mesh.vertices {
                        v.position = sleeve_point(v.position, side, weight, playing, sip, support);
                    }
                }
                snapshot.drawables.push(mesh);
            }
        }
        for (grip, side, part) in &self.art {
            let mut mesh = part.clone();
            if let Some(brace) = support
                && *grip == Grip::Desk
            {
                mesh.visible = true;
                mesh.dynamic_flags.vertex_positions_changed = true;
                let wrist = sleeve_point(cuff(*side), *side, weight, playing, sip, support);
                for v in &mut mesh.vertices {
                    v.position = brace.hand(v.position, *side, wrist);
                }
            } else if sip.is_none()
                && turned(weight)
                && (*grip == Grip::Desk) == (playing.is_none() || hugging)
            {
                mesh.visible = true;
                mesh.dynamic_flags.vertex_positions_changed = true;
                let frame = Wrist::new(*side, weight, playing);
                for v in &mut mesh.vertices {
                    v.position = frame.point(v.position);
                }
            }
            snapshot.drawables.push(mesh);
        }
    }
}

// Use identical edge intersections and UVs on both sides of the cut.
pub(super) fn clip_sleeve(
    arm: &DrawableSnapshot,
    side: f32,
    cut: f32,
    proximal: bool,
) -> Option<DrawableSnapshot> {
    let mut mesh = arm.clone();
    mesh.visible = false;
    mesh.vertices.clear();
    mesh.indices.clear();
    let distance = |v: Vertex| sleeve_coordinates(v.position[0], v.position[1], side)[0] - cut;
    for tri in arm.indices.chunks_exact(3) {
        let base = u16::try_from(mesh.vertices.len()).ok()?;
        let mut a = arm.vertices[usize::from(tri[2])];
        for &index in tri {
            let b = arm.vertices[usize::from(index)];
            let (da, db) = (distance(a), distance(b));
            if (da < 0.) != (db < 0.) {
                let t = da / (da - db);
                let mix =
                    |a: [f32; 2], b: [f32; 2]| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
                mesh.vertices.push(Vertex {
                    position: mix(a.position, b.position),
                    uv: mix(a.uv, b.uv),
                });
            }
            if (db < 0.) == proximal {
                mesh.vertices.push(b);
            }
            a = b;
        }
        let end = u16::try_from(mesh.vertices.len()).ok()?;
        for i in (base.checked_add(2)?)..end {
            mesh.indices.extend([base, i - 1, i]);
        }
    }
    (!mesh.indices.is_empty()).then_some(mesh)
}

fn cuff(side: f32) -> [f32; 2] {
    [
        side * (0.074 + 0.56 * CUFF - 0.83 * 0.006),
        0.04 - 0.83 * CUFF - 0.56 * 0.006,
    ]
}

struct Wrist {
    center: [f32; 2],
    along: [f32; 2],
    across: [f32; 2],
}
impl Wrist {
    fn new(side: f32, weight: f32, playing: Option<&guitar::Playing>) -> Self {
        // Follow the actual cuff centre. Rotate the hand as a unit, rather
        // than shrinking it when the fretting arm reverses direction.
        let center = arm_position(cuff(side), side, weight, playing);
        let target = if let Some(g) = playing {
            let [x, y] = g.arm(0.184, -0.006, side);
            let [u, v] = g.arm(CUFF, -0.006, side);
            (side * (x - u)).atan2(v - y)
        } else {
            -1.19
        };
        let angle = 0.594 + (target - 0.594) * weight;
        let (s, c) = angle.sin_cos();
        let width = 0.001 * (0.44 + 0.56 * smooth(((weight - 0.36) / 0.38).clamp(0., 1.)));
        let depth = if playing.is_none() {
            1. - 0.24 * weight
        } else {
            1.
        };
        Self {
            center,
            along: [side * s * 0.001, -c * 0.001],
            across: [-side * c * width, -s * width * depth],
        }
    }
    fn point(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| self.center[i] + x * self.along[i] + y * self.across[i])
    }
}

pub(super) fn stroke(mesh: &mut DrawableSnapshot, [x, y]: [f32; 2], [u, v]: [f32; 2], radius: f32) {
    let half = (u - x).hypot(v - y) * 0.5;
    oval(
        mesh,
        [(u + x) * 0.5, (v + y) * 0.5],
        [half + radius, radius],
        (v - y).atan2(u - x),
        half,
    );
}

// Local coordinates are thousandths of the canvas, from wrist towards
// fingertips. Positive transverse coordinates always point to the thumb.
fn draw_hand(grip: Grip, first: usize, texture: TextureId, parts: &mut Vec<DrawableSnapshot>) {
    let layer = |parts: &mut Vec<DrawableSnapshot>, order, color| {
        let mut m = props::mesh(first + parts.len(), texture, order, color);
        m.dynamic_flags.visibility_changed = true;
        parts.push(m);
    };
    let fingers = match grip {
        Grip::Desk => [
            (32., 16., 58., 17.),
            (32., 5., 64., 5.),
            (32., -6., 60., -7.),
            (30., -16., 51., -19.),
        ],
        Grip::Pick => [
            (27., 13., 46., 12.),
            (27., 4., 46., 1.),
            (26., -6., 42., -9.),
            (23., -14., 36., -17.),
        ],
        Grip::Fret => [
            (27., 16., 57., 20.),
            (27., 5., 54., 7.),
            (27., -6., 48., -6.),
            (25., -16., 44., -19.),
        ],
    };
    // The thumb wraps around the back of the neck, below every string layer.
    if grip == Grip::Fret {
        for (order, color, r) in [(BODY - 2, INK, 8.), (BODY - 1, SHADE, 5.5)] {
            layer(parts, order, color);
            stroke(parts.last_mut().unwrap(), [20., 8.], [68., 2.], r);
        }
    }
    for (order, color, inset) in [(HANDS, INK, 0.), (HANDS + 1, SKIN, 2.6)] {
        layer(parts, order, color);
        let m = parts.last_mut().unwrap();
        let pad = inset as i16;
        let start = if grip == Grip::Fret { -1 } else { -6 };
        strip(
            m,
            &[
                [start, -19 + pad, 19 - pad],
                [5, -20 + pad, 20 - pad],
                [21, -24 + pad, 23 - pad],
                [29, -23 + pad, 23 - pad],
                [34 - pad, -20 + pad, 21 - pad],
                [37 - pad, -13, 14],
            ],
        );
        for (i, &(x, y, u, v)) in fingers.iter().enumerate() {
            let r = if i == 3 { 6.8 } else { 7.5 };
            stroke(m, [x, y], [u, v], r - inset);
        }
        if grip == Grip::Desk {
            stroke(m, [11., 14.], [34., 28.], 8. - inset);
            stroke(m, [30., 26.], [41., 28.], 7. - inset);
        }
    }
    layer(parts, HANDS + 2, SHADE);
    let shade = parts.last_mut().unwrap();
    strip(
        shade,
        &[[0, -16, 16], [2, -16, 15], [5, -14, 4], [7, -13, -11]],
    );
    if grip == Grip::Desk {
        oval(shade, [40., 28.], [3.4, 2.], 0., 0.);
    }
    for (x, y, u, v) in fingers {
        // Nail beds and the bent knuckle line face out, with no palm crease.
        oval(shade, [u - 1., v], [4., 3.2], (v - y).atan2(u - x), 0.);
        stroke(shade, [x - 2., y - 1.3], [x - 1., y + 1.2], 0.72);
    }
    layer(parts, HANDS + 3, [255, 221, 210]);
    let nails = parts.last_mut().unwrap();
    for (_, _, u, v) in fingers {
        oval(nails, [u - 0.2, v + 0.2], [3.2, 2.5], 0., 0.);
    }
    if grip == Grip::Pick {
        // The pick protrudes from between the curled index and the thumb.
        layer(parts, HANDS + 4, [53, 46, 64]);
        strip(
            parts.last_mut().unwrap(),
            &[[34, 4, 17], [43, 3, 19], [57, 12, 13]],
        );
        layer(parts, HANDS + 5, [144, 202, 174]);
        strip(
            parts.last_mut().unwrap(),
            &[[37, 7, 15], [43, 6, 16], [53, 12, 13]],
        );
        layer(parts, HANDS + 6, INK);
        strip(
            parts.last_mut().unwrap(),
            &[
                [17, 13, 21],
                [27, 9, 23],
                [37, 4, 20],
                [42, 4, 17],
                [46, 7, 14],
                [47, 9, 12],
            ],
        );
        layer(parts, HANDS + 7, SKIN);
        strip(
            parts.last_mut().unwrap(),
            &[
                [9, 2, 17],
                [17, 4, 20],
                [26, 11, 20],
                [37, 7, 17],
                [42, 7, 15],
                [44, 9, 13],
            ],
        );
        layer(parts, HANDS + 8, [246, 199, 185]);
        oval(parts.last_mut().unwrap(), [39., 11.], [3.7, 3.], -0.21, 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_hands_land_at_the_sill_and_release_for_props() {
        assert!(Support::new(None, 0.).is_none());
        for scale in [1., STAGE_SCALE] {
            let brace = Support::new(Some(scale), 0.).unwrap();
            assert!(Support::new(Some(scale), TURN).is_none());
            for side in [-1., 1.] {
                let wrist = brace.sleeve(cuff(side), side);
                let screen_y = |length| {
                    let [_, y] = brace.hand([length, 0.], side, wrist);
                    0.975 - (y + 0.475) * scale
                };
                assert!(screen_y(0.) < 0.68);
                assert!((screen_y(34.) - 0.70).abs() < 0.003);
                assert!((0.71..0.73).contains(&screen_y(64.)));
                let thumb = brace.hand([41., 28.], side, wrist);
                let little = brace.hand([51., -19.], side, wrist);
                assert!(side * thumb[0] > 0.15 && side * little[0] > side * thumb[0]);
            }
        }
    }

    fn arm_triangle() -> DrawableSnapshot {
        let mut arm = props::mesh(0, TextureId::new(0), 0, INK);
        for (x, y) in [(0.10, -0.02), (0.19, -0.16), (0.21, -0.10)] {
            arm.vertices.push(Vertex {
                position: [x, y],
                uv: [x, y + 0.5],
            });
        }
        arm.indices.extend([0, 1, 2]);
        arm
    }

    #[test]
    fn sleeve_segments_share_positions_and_uvs_at_the_seam() {
        let sleeve = clip_sleeve(&arm_triangle(), 1., CUFF, true).unwrap();
        let seam = |proximal| {
            let part = clip_sleeve(&sleeve, 1., UPPER_ARM, proximal).unwrap();
            part.vertices
                .iter()
                .filter(|v| {
                    let [x, y] = v.position;
                    (sleeve_coordinates(x, y, 1.)[0] - UPPER_ARM).abs() < 1e-6
                })
                .map(|v| (v.position, v.uv))
                .collect::<Vec<_>>()
        };
        let upper = seam(true);
        assert_eq!(upper.len(), 2);
        assert_eq!(upper, seam(false));
    }

    #[test]
    fn cuff_cut_removes_palm_and_interpolates_the_boundary() {
        let sleeve = clip_sleeve(&arm_triangle(), 1., CUFF, true).unwrap();
        assert_eq!(sleeve.indices.len(), 3);
        let mut seams = 0;
        for v in &sleeve.vertices {
            let [x, y] = v.position;
            let length = sleeve_coordinates(x, y, 1.)[0];
            assert!(length <= CUFF + 1e-6);
            seams += usize::from((length - CUFF).abs() < 1e-6);
            assert!((v.uv[0] - x).abs() < 1e-6 && (v.uv[1] - y - 0.5).abs() < 1e-6);
        }
        assert_eq!(seams, 2);
    }

    #[test]
    fn palm_down_hands_and_fretting_layers_follow_the_wrist() {
        for side in [-1., 1.] {
            let w = Wrist::new(side, 1., None);
            let thumb = w.point([41., 28.]);
            let pinky = w.point([51., -19.]);
            assert!(thumb[1] > pinky[1]);
            assert!(side * w.point([69., 5.])[0] > 0.);
        }
        let mut layers = Vec::new();
        draw_hand(Grip::Fret, 0, TextureId::new(0), &mut layers);
        assert!(layers[..2].iter().all(|m| m.render_order < BODY));
        assert!(layers[2..].iter().all(|m| m.render_order >= HANDS));
        for ms in [560, 800, 1640, 2980, 60000] {
            let elapsed = Duration::from_millis(ms);
            let guitar = guitar::Playing::for_pose(IdlePose::Music {
                elapsed,
                blend: elapsed,
            })
            .unwrap();
            let pick = Wrist::new(-1., 1., Some(&guitar));
            let fret = Wrist::new(1., 1., Some(&guitar));
            assert!(pick.point([39., 12.])[1] > pick.point([36., -17.])[1]);
            assert!(fret.point([57., 20.])[1] > fret.center[1]);
        }
    }
}

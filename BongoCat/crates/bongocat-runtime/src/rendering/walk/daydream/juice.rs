//! A two-sip gesture. All lengths in the glass artwork are thousandths of
//! the model canvas, relative to the middle of the tumbler.
use super::*;
use guitar::strip;
use hands::stroke;
use props::oval;

pub(super) struct Sip {
    pub(super) weight: f32,
    pub(super) lift: f32,
    pub(super) blink: f32,
    nod: f32,
    level: f32,
    flow: f32,
}

fn ease(t: f32, start: f32, end: f32) -> f32 {
    smooth(((t - start) / (end - start)).clamp(0., 1.))
}

impl Sip {
    pub(super) fn from_pose(pose: IdlePose) -> Option<Self> {
        let IdlePose::Juice { elapsed, .. } = pose else {
            return None;
        };
        let t = elapsed.as_secs_f32();
        let pulse = |a, b, c, d| ease(t, a, b) - ease(t, c, d);
        let lift = pulse(0.77, 1.57, 3.94, 4.72) + pulse(5.72, 6.52, 8.62, 9.38);
        let flow = pulse(1.59, 1.94, 3.52, 3.80) + pulse(6.54, 6.89, 8.20, 8.48);
        let swallow = pulse(3.97, 4.25, 4.34, 4.79) + pulse(8.65, 8.92, 9.04, 9.46);
        Some(Self {
            weight: pulse(0., 0.65, 9.40, 10.),
            lift,
            blink: pulse(4.05, 4.17, 4.26, 4.40) + pulse(8.78, 8.92, 9.07, 9.25),
            nod: -0.009 * lift + 0.008 * swallow + 0.0022 * flow * (t * 9.).sin(),
            level: 1. - 0.30 * ease(t, 1.75, 3.68) - 0.36 * ease(t, 6.69, 8.35),
            flow,
        })
    }

    pub(super) fn head(&self, x: f32, y: f32) -> [f32; 2] {
        [x, y + self.nod]
    }

    fn center_y(&self) -> f32 {
        -0.137 + 0.100 * self.lift + self.nod
    }

    // Follow the same elbow and cuff path for the two sets of sleeves.
    // The upper arm bends out to the side as the forearm turns inward.
    pub(super) fn arm(&self, [x, y]: [f32; 2], side: f32) -> [f32; 2] {
        let [length, width] = sleeve_coordinates(x, y, side);
        let bend = ease(length, 0.045, 0.111);
        let wrist = self.center_y() - 0.012;
        let elbow = -0.081 + 0.015 * self.lift;
        // Round the elbow by easing the change of direction over the seam.
        let distance = length - 0.076;
        let curve = 0.5 * (distance + distance.hypot(0.025));
        let upper = (length - curve) / 0.076;
        let lower = curve / (hands::CUFF - 0.076);
        let a = 0.074 + 0.089 * upper - 0.076 * lower;
        let b = 0.04 + (elbow - 0.04) * upper + (wrist - elbow) * lower;
        let angle = 0.59 - (1.39 + 0.87 * self.lift) * bend;
        let (sin, cos) = angle.sin_cos();
        let w = self.weight * ease(length, 0.005, 0.062);
        let width = width * (1. - 0.16 * bend);
        [
            x + (side * (a + width * cos) - x) * w,
            y + (b + width * sin - y) * w,
        ]
    }

    pub(super) fn place(&self, meshes: &mut [DrawableSnapshot]) {
        for m in meshes {
            let order = m.render_order;
            let hand = order >= FINGERS;
            let opacity = if hand {
                f32::from(hands::turned(self.weight))
            } else {
                ease(self.weight, 0.23, 0.82)
            };
            m.visible = opacity > 0.;
            m.opacity *= opacity;
            m.dynamic_flags.visibility_changed = true;
            m.dynamic_flags.vertex_positions_changed = true;
            m.dynamic_flags.opacity_changed = true;
            if !m.visible {
                continue;
            }
            let side = if order >= FINGERS + 10 { 1. } else { -1. };
            let wrist = self.arm([side * 0.154, -0.090], side);
            let (sin, cos) = (side * (1. - ease(self.weight, 0.36, 0.90)) * 1.03).sin_cos();
            for v in &mut m.vertices {
                let [mut x, mut y] = v.position;
                if hand {
                    let dx = x - side * 87.;
                    let dy = y + 12.;
                    v.position = [
                        wrist[0] + (dx * cos - dy * sin) * 0.001,
                        wrist[1] + (dx * sin + dy * cos) * 0.001,
                    ];
                    continue;
                } else if (LIQUID..=SURFACE).contains(&order) {
                    let displacement = 103. * (1. - self.level);
                    let drop = if order == SURFACE {
                        displacement
                    } else {
                        displacement * ((y + 58.) / 103.).clamp(0., 1.)
                    };
                    x *= 1. - drop * 0.0015;
                    y -= drop;
                } else if order == FLOW {
                    m.opacity = opacity * self.flow;
                }
                v.position = [
                    x * 0.001,
                    self.center_y() + y * 0.001 - 0.044 * (1. - self.weight),
                ];
            }
        }
    }
}

const LIQUID: i32 = 180;
const SURFACE: i32 = 182;
const FLOW: i32 = 186;
const FINGERS: i32 = 200;

pub(super) fn build(first: usize, texture: TextureId) -> Vec<DrawableSnapshot> {
    let mut parts = Vec::new();
    let mut layer = |order, color, opacity, draw: &dyn Fn(&mut DrawableSnapshot)| {
        let mut m = props::mesh(first + parts.len(), texture, order, color);
        m.dynamic_flags.visibility_changed = true;
        m.opacity = opacity;
        draw(&mut m);
        parts.push(m);
    };
    let ink = [78, 54, 51];
    let cream = [255, 248, 213];
    let white = [255, 255, 250];
    // Plain glass of mango juice with a deeper golden layer at the base.
    layer(174, [196, 230, 239], 0.72, &|m| {
        strip(
            m,
            &[[-69, 60, 66], [-55, -68, 67], [55, -68, 67], [69, 60, 66]],
        );
        oval(m, [0., -66.], [55., 9.], 0., 0.);
    });
    layer(175, ink, 1., &|m| {
        for side in [-1., 1.] {
            stroke(m, [side * 69., 65.], [side * 55., -65.], 3.);
        }
        oval(m, [0., -66.], [58., 11.], 0., 0.);
        oval(m, [0., 66.], [73., 12.], 0., 0.);
    });
    layer(176, [200, 224, 226], 1., &|m| {
        oval(m, [0., -65.], [52., 7.], 0., 0.);
        oval(m, [0., 66.], [67., 7.], 0., 0.);
    });
    layer(LIQUID, [238, 142, 14], 1., &|m| {
        strip(
            m,
            &[[-62, 44, 45], [-50, -57, 45], [50, -57, 45], [62, 44, 45]],
        );
        oval(m, [0., -56.], [50., 8.], 0., 0.);
    });
    layer(LIQUID + 1, [255, 195, 31], 1., &|m| {
        strip(
            m,
            &[[-61, 44, 45], [-48, -49, 45], [46, -49, 45], [56, 44, 45]],
        );
        oval(m, [0., -48.], [47., 7.], 0., 0.);
    });
    layer(SURFACE, [255, 231, 116], 1., &|m| {
        oval(m, [0., 45.], [62., 8.], 0., 0.)
    });
    // A clear elbow straw fills with juice during each sip.
    let straw = |m: &mut DrawableSnapshot, r| {
        stroke(m, [14., 47.], [36., 119.], r);
        stroke(m, [36., 119.], [35., 128.], r);
        stroke(m, [35., 128.], [2., 153.], r);
    };
    layer(183, ink, 1., &|m| straw(m, 9.));
    layer(184, cream, 1., &|m| straw(m, 5.8));
    layer(185, [166, 90, 36], 0.19, &|m| {
        stroke(m, [-15., -51.], [15., 48.], 5.)
    });
    layer(FLOW, [255, 194, 25], 1., &|m| straw(m, 4.8));
    layer(187, white, 0.90, &|m| {
        stroke(m, [-57., 66.], [-16., 62.], 2.5);
        stroke(m, [-49., 47.], [-46., 22.], 3.);
        stroke(m, [39., -30.], [37., -47.], 3.);
        for (x, y, r) in [(-29., -31., 4.), (-17., -45., 2.5), (23., -37., 3.)] {
            oval(m, [x, y], [r, r], 0., 0.);
        }
    });
    for (side, order) in [(-1., FINGERS), (1., FINGERS + 10)] {
        let palm = |m: &mut DrawableSnapshot, pad: f32| {
            oval(m, [side * 76., -11.], [23. + pad, 27. + pad], 0., 0.);
            stroke(m, [side * 76., 3.], [side * 61., 19.], 8. + pad);
        };
        layer(order, [55, 38, 43], 1., &|m| palm(m, 3.6));
        layer(order + 1, [255, 235, 222], 1., &|m| palm(m, 0.));
        for (i, (y, x, dy)) in [
            (5., 45., -4.),
            (-7., 40., -3.),
            (-19., 43., -1.),
            (-30., 50., 1.),
        ]
        .into_iter()
        .enumerate()
        {
            let finger =
                |m: &mut DrawableSnapshot, r| stroke(m, [side * 69., y], [side * x, y + dy], r);
            let z = order + 2 + i as i32 * 2;
            layer(z, [116, 72, 67], 1., &|m| finger(m, 8.2));
            layer(z + 1, [255, 240, 228], 1., &|m| {
                finger(m, 5.9);
                oval(m, [side * 69., y], [9., 5.7], 0., 0.);
            });
        }
    }
    parts
}

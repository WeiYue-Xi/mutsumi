//! A standing performance using the original sleeves and facial meshes.
//! Instrument coordinates run from the bridge toward the nut along the strings.
use super::*;
use bongocat_render::Vertex;
use props::oval;
use std::f32::consts::TAU;

pub(super) const BODY: i32 = 140;
pub(super) const HANDS: i32 = 160;
const NOTE: i32 = 170;
const SCALE: f32 = 0.00146;

pub(super) struct Playing {
    sin: f32,
    cos: f32,
    nod: f32,
    stroke: f32,
    fret: f32,
    time: f32,
    pub(super) weight: f32,
    pub(super) hug: Option<hug::Hug>,
}

impl Playing {
    pub(super) fn for_pose(pose: IdlePose) -> Option<Self> {
        if let IdlePose::ChairHug(elapsed) = pose {
            let hug = hug::Hug::at(elapsed);
            let (sin, cos) = hug.angle.sin_cos();
            return Some(Self {
                sin,
                cos,
                nod: 0.,
                stroke: 0.,
                fret: 0.,
                time: 0.,
                weight: hug.weight,
                hug: Some(hug),
            });
        }
        let (elapsed, blend) = pose.guitar_timing()?;
        // Keep the phases small even when music has played for hours.
        let seconds = elapsed.as_secs_f64();
        let beat = ((seconds % 4.) as f32 - 0.40) * TAU * 1.75;
        let time = (seconds % (8. / 1.75)) as f32;
        let nod = (beat - 0.35).sin();
        let (sin, cos) = (0.306 + 0.019 * nod).sin_cos();
        let shift = |at: f32| smooth(((time - at) / 0.19).clamp(0., 1.));
        Some(Self {
            sin,
            cos,
            nod,
            hug: None,
            stroke: (beat + 0.2 * (2.0 * beat).sin()).sin(),
            fret: 202. + 35. * shift(1.31) - 48. * shift(2.42) + 29. * shift(3.61)
                - 16. * shift(4.25),
            time: (seconds % 1.42) as f32,
            weight: smooth((blend.as_secs_f32() / 0.36).clamp(0., 1.)),
        })
    }

    fn point(&self, x: f32, y: f32) -> [f32; 2] {
        let [bx, by] = self
            .hug
            .map_or([-0.109, -0.154 + 0.003 * self.nod], |hug| hug.bridge());
        [
            bx + SCALE * (x * self.cos - y * self.sin),
            by + SCALE * (x * self.sin + y * self.cos),
        ]
    }

    pub(super) fn head(&self, x: f32, y: f32) -> [f32; 2] {
        if let Some(hug) = self.hug {
            return hug.head(x, y);
        }
        let (sin, cos) = (0.045 + 0.035 * self.nod).sin_cos();
        [
            x * cos - (y - 0.074) * sin,
            0.069 + x * sin + (y - 0.074) * cos - 0.005 * self.nod,
        ]
    }

    pub(super) fn arm(&self, length: f32, width: f32, side: f32) -> [f32; 2] {
        if let Some(hug) = self.hug {
            return hug.arm(length, width, side);
        }
        let picking = side < 0.;
        let (elbow, palm, angle) = if picking {
            (
                [-0.164, -0.061 + self.stroke * 0.009],
                self.point(32. + 4. * self.stroke, 7. + 16. * self.stroke),
                -0.89 - 0.23 * self.stroke,
            )
        } else {
            (
                [0.123 + (self.fret - 200.) * 0.00046, -0.123],
                self.point(self.fret, -7.),
                2.70,
            )
        };
        let (s, c) = f32::sin_cos(angle);
        let curl = smooth(((length - 0.19) / 0.042).clamp(0., 1.));
        let hand = (length - 0.194)
            * if picking {
                0.74 - 0.18 * curl
            } else {
                0.69 - 0.19 * curl
            };
        let bend = smooth(((length - 0.069) / 0.083).clamp(0., 1.));
        let along = length / 0.115;
        let upper = [
            side * 0.074 + (elbow[0] - side * 0.074) * along,
            0.04 + (elbow[1] - 0.04) * along,
        ];
        let lower = [palm[0] + side * hand * s, palm[1] - hand * c];
        let turn = if picking { 0.62 } else { 0.28 };
        let (cross_y, cross_x) = (turn + (angle - turn) * bend).sin_cos();
        let w = width * (1. - 0.32 * bend - 0.08 * curl);
        [
            upper[0] + (lower[0] - upper[0]) * bend + side * w * cross_x,
            upper[1] + (lower[1] - upper[1]) * bend + w * cross_y,
        ]
    }

    pub(super) fn place(&self, art: &mut [DrawableSnapshot]) {
        for mesh in art {
            let w = self.weight;
            mesh.opacity = w;
            mesh.visible = w > 0.;
            mesh.dynamic_flags.visibility_changed = true;
            mesh.dynamic_flags.vertex_positions_changed = true;
            mesh.dynamic_flags.opacity_changed = true;
            if mesh.render_order >= NOTE {
                if self.hug.is_some() {
                    mesh.visible = false;
                    mesh.opacity = 0.;
                    continue;
                }
                let i = mesh.render_order - NOTE;
                let phase = (self.time / 1.42 + i as f32 * 0.51).fract();
                let side = if i == 0 { -1. } else { 1. };
                mesh.opacity *= (phase * TAU * 0.5).sin();
                for v in &mut mesh.vertices {
                    let [x, y] = v.position;
                    v.position = [
                        side * (0.307 + 0.044 * phase) + 0.018 * (phase * TAU).sin() + x * 0.001,
                        0.093 + 0.27 * phase + y * 0.001,
                    ];
                }
            } else {
                for v in &mut mesh.vertices {
                    let [x, y] = v.position;
                    v.position = self.point(x, y);
                    v.position[1] -= 0.085 * (1. - w);
                }
            }
        }
    }
}

// Each strip follows a pair of outlines at successive stations along the
// neck. Separate sections model the deep cutaways between the horns.
pub(super) fn strip(mesh: &mut DrawableSnapshot, stations: &[[i16; 3]]) {
    for (i, station) in stations.iter().enumerate() {
        let [x, lo, hi] = station.map(f32::from);
        let n = mesh.vertices.len() as u16;
        for y in [lo, hi] {
            mesh.vertices.push(Vertex {
                position: [x, y],
                uv: [0.6, 0.58],
            });
        }
        if i != 0 {
            mesh.indices.extend([n - 2, n - 1, n, n, n - 1, n + 1]);
        }
    }
}

fn rect(m: &mut DrawableSnapshot, x: i16, y: i16, w: i16, h: i16) {
    strip(m, &[[x, y, y + h], [x + w, y, y + h]]);
}

fn dot(m: &mut DrawableSnapshot, x: f32, y: f32, r: f32) {
    oval(m, [x, y], [r, r], 0., 0.);
}

fn outline(m: &mut DrawableSnapshot, pad: i16) {
    let mut segment = |points: &[[i16; 3]]| {
        let band = points
            .iter()
            .map(|&[x, lo, hi]| [x, lo - pad, hi + pad])
            .collect::<Vec<_>>();
        strip(m, &band);
    };
    segment(&[
        [-64 - pad, -5, 7],
        [-62, -30, 30],
        [-57, -48, 48],
        [-49, -59, 59],
        [-39, -66, 66],
        [-24, -71, 71],
        [-8, -72, 72],
        [10, -69, 69],
        [35, -60, 60],
        [52, -55, 55],
        [66, -53, 53],
        [77, -54, 54],
        [85, -55, 56],
        [89, -24, 57],
        [93, -19, 57],
        [100, -16, 25],
        [107, -15, 15],
    ]);
    segment(&[
        [85, 40, 56],
        [98, 27, 58],
        [110, 24, 60],
        [120, 26, 63],
        [132, 29, 65],
        [141, 38, 64],
        [147, 47, 60],
        [149 + pad, 53, 55],
    ]);
    segment(&[
        [77, -54, -34],
        [87, -56, -23],
        [94, -56, -22],
        [101, -56, -25],
        [110, -50, -32],
        [116, -46, -39],
        [117 + pad, -44, -41],
    ]);
}

pub(super) fn build(first: usize, texture: TextureId) -> Vec<DrawableSnapshot> {
    let mut art = Vec::new();
    let mut layer = |order, color, draw: fn(&mut DrawableSnapshot)| {
        let mut m = props::mesh(first + art.len(), texture, order, color);
        draw(&mut m);
        art.push(m);
    };
    // Schecter AC-EX-7-AveMujica/Mortis/SIG: pink glitter, pearl guard,
    // maple fingerboard, two black humbuckers and seven inline machines.
    layer(BODY, [56, 34, 51], |m| outline(m, 3));
    layer(BODY + 1, [183, 54, 97], |m| outline(m, 0));
    layer(BODY + 2, [234, 104, 151], |m| {
        strip(
            m,
            &[
                [-60, -14, 15],
                [-54, -36, 46],
                [-43, -53, 59],
                [-24, -63, 68],
                [-4, -65, 69],
                [24, -56, 62],
                [54, -47, 51],
                [78, -45, 51],
                [84, -46, 53],
                [91, -19, 53],
                [97, -14, 27],
                [104, -12, 16],
            ],
        );
        strip(
            m,
            &[
                [81, 36, 51],
                [100, 30, 55],
                [118, 27, 59],
                [139, 40, 60],
                [146, 52, 56],
            ],
        );
        strip(m, &[[82, -46, -30], [96, -51, -25], [115, -43, -40]]);
    });
    layer(BODY + 3, [255, 183, 206], |m| {
        strip(
            m,
            &[
                [-56, 38, 39],
                [-44, 51, 57],
                [-25, 61, 68],
                [-8, 65, 69],
                [13, 64, 65],
            ],
        );
        for i in 0..112 {
            let x = (i * 83 % 137) as f32 - 51.;
            let y = ((i * 37 + i * i * 11) % 91) as f32 - 45.;
            dot(m, x, y, if i % 5 == 0 { 1.6 } else { 0.8 });
        }
    });
    layer(BODY + 4, [255, 250, 229], |m| {
        strip(
            m,
            &[
                [53, -43, 32],
                [60, -43, 33],
                [77, -44, 28],
                [84, -45, 24],
                [90, -18, 20],
            ],
        );
        strip(m, &[[88, -46, -23], [100, -48, -29], [111, -43, -39]]);
        for (x, y) in [(-29., 43.), (24., 50.), (-40., -30.)] {
            oval(m, [x, y], [1.4, 6.], 0., 0.);
            oval(m, [x, y], [5., 1.2], 0., 0.);
        }
    });
    layer(BODY + 5, [50, 35, 36], |m| {
        strip(
            m,
            &[
                [75, -19, 19],
                [307, -13, 13],
                [318, -21, 20],
                [348, -18, 14],
                [382, -24, 6],
                [393, -21, 2],
                [395, -10, -4],
            ],
        );
        for k in 0..7 {
            let x = 318. + k as f32 * 10.;
            let y = 24. - k as f32 * 2.1;
            oval(m, [x, y], [4.3, 6.5], -0.16, 0.);
        }
    });
    layer(BODY + 6, [224, 158, 84], |m| {
        strip(
            m,
            &[
                [76, -16, 16],
                [309, -11, 11],
                [318, -18, 17],
                [349, -15, 11],
                [382, -21, 3],
                [391, -18, -1],
                [392, -11, -6],
            ],
        );
    });
    layer(BODY + 7, [255, 210, 133], |m| {
        strip(m, &[[78, -10, 15], [307, -7, 10]])
    });
    layer(BODY + 8, [102, 68, 53], |m| {
        for k in 0..24 {
            let x = 308. * 2_f32.powf(-(k as f32) / 12.);
            let h = 11. + (308. - x) * 0.021;
            oval(m, [x, 0.], [0.88, h], 0., 0.);
            if [3, 5, 7, 9, 15, 17, 19, 21].contains(&k) {
                dot(m, x + 5., 0., 2.6);
            }
        }
        dot(m, 159., 0., 8.);
    });
    layer(BODY + 8, [255, 210, 133], |m| dot(m, 156., 0., 6.));
    layer(BODY + 9, [40, 33, 44], |m| {
        for x in [22, 64] {
            rect(m, x - 7, -21, 15, 42);
        }
        rect(m, -8, -20, 14, 40);
        for (x, y) in [(20., -33.), (-10., -56.)] {
            dot(m, x, y, 6.7);
        }
        oval(m, [35., -48.], [13., 1.7], 0.94, 0.);
        dot(m, 34., -49., 3.5);
        for k in 0..7 {
            dot(m, 318. + k as f32 * 10., 10. - k as f32 * 3., 3.4);
        }
    });
    layer(BODY + 10, [175, 166, 176], |m| {
        for k in 0..7 {
            let y = (k - 3) * 5;
            rect(m, -7, y - 1, 11, 3);
            for x in [19, 25, 61, 67] {
                dot(m, x as f32, y as f32, 1.15);
            }
            dot(m, 318. + k as f32 * 10., 24. - k as f32 * 2.1, 2.6);
        }
        dot(m, 21., -32., 4.);
        dot(m, -9., -55., 4.);
    });
    layer(BODY + 11, [255, 246, 215], |m| {
        for k in -3..=3 {
            let y = k as f32;
            let offset = y * 4.6;
            let n = m.vertices.len() as u16;
            for x in [0., 308.] {
                let center = if x == 0. { offset } else { y * 2.95 };
                for edge in [-0.43, 0.43] {
                    m.vertices.push(Vertex {
                        position: [x, center + edge],
                        uv: [0.6, 0.58],
                    });
                }
            }
            m.indices.extend([n, n + 1, n + 2, n + 2, n + 1, n + 3]);
        }
        rect(m, 306, -11, 3, 22);
        dot(m, 22., -30., 1.9);
        dot(m, -8., -53., 1.9);
    });
    let note = |m: &mut DrawableSnapshot| {
        oval(m, [-5., -10.], [12., 8.], 0.35, 0.);
        rect(m, 1, -9, 6, 37);
        strip(m, &[[6, 18, 28], [13, 13, 22], [20, 10, 15]]);
    };
    layer(NOTE, [208, 73, 123], note);
    layer(NOTE + 1, [76, 139, 119], note);
    art
}

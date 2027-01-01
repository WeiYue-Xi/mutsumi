//! A quiet embrace. The hands, guitar and chin settle together while the
//! stool stays planted and the feet hang clear of the floor.
use super::*;
use props::oval;

#[derive(Clone, Copy)]
pub(super) struct Hug {
    pub weight: f32,
    pub eyelids: f32,
    pub breath: f32,
    pub settle: f32,
    pub angle: f32,
    ankle: f32,
}

impl Hug {
    pub fn at(elapsed: Duration) -> Self {
        let t = elapsed.as_secs_f32();
        let left = crate::DAYDREAM_DURATION
            .saturating_sub(elapsed)
            .as_secs_f32();
        let ease = |x: f32| smooth(x.clamp(0., 1.));
        let weight = ease(t.min(left) / 0.82);
        let settle = ease((t - 0.58) / 1.13) * ease((left - 0.44) / 1.1);
        let breath = 0.004 * (t * 1.87).sin() - 0.002 * (t * 3.74).sin();
        let blink = |at: f32| ease((t - at) / 0.14) * ease((at + 0.47 - t) / 0.21);
        let eyelids = weight * (0.215 + 0.105 * settle + 0.68 * (blink(2.72) + blink(7.31)));
        Self {
            weight,
            eyelids,
            settle,
            breath,
            angle: 0.29 + 0.19 * weight + 0.044 * settle + breath,
            ankle: 0.007 * (t * 2.35).sin() * (-0.27 * t).exp() + 0.002 * (t * 1.6).sin(),
        }
    }

    pub fn head(&self, x: f32, y: f32) -> [f32; 2] {
        let (s, c) = (0.105 + 0.038 * self.settle - 0.75 * self.breath).sin_cos();
        let dy = y - 0.081;
        [
            x * c - dy * s - 0.018,
            0.054 - 0.016 * self.settle + self.breath + x * s + dy * c * 0.965,
        ]
    }

    pub fn bridge(&self) -> [f32; 2] {
        [
            -0.108 + 0.009 * self.settle,
            -0.135 + 0.006 * self.settle + self.breath * 0.6,
        ]
    }

    // Both forearms turn across the instrument. The wrist tangent also
    // orients the corresponding open hand, so neither hand strums.
    pub fn arm(&self, length: f32, width: f32, side: f32) -> [f32; 2] {
        let high = side < 0.;
        let h = 0.006 * self.settle + 0.6 * self.breath;
        let (elbow, wrist) = if high {
            ([-0.207, -0.054 + h], [-0.025, -0.048 + h])
        } else {
            ([0.141, -0.118 + h], [-0.02, -0.095 + h])
        };
        let bend = smooth(((length - 0.039) / 0.074).clamp(0., 1.));
        let d = length - 0.076;
        let lower = (d + d.hypot(0.021)) * 0.5 / 0.076;
        let upper = length / 0.076 - lower;
        let rot = 0.59 - (if high { 2.32 } else { 2.21 }) * bend;
        let (s, c) = rot.sin_cos();
        let w = width * (1. - 0.17 * bend);
        let shoulder = side * 0.074;
        [
            shoulder + (elbow[0] - shoulder) * upper + (wrist[0] - elbow[0]) * lower + side * w * c,
            0.04 + (elbow[1] - 0.04) * upper + (wrist[1] - elbow[1]) * lower + w * s,
        ]
    }

    pub fn lap(&self, [x, y]: [f32; 2], leg: bool) -> [f32; 2] {
        let hem = smooth(((-y - 0.102) / 0.158).clamp(0., 1.));
        let (dx, dy) = if leg {
            let shin = smooth(((-y - 0.203) / 0.163).clamp(0., 1.));
            (
                -0.083 * hem + (0.047 + self.ankle) * shin - 0.009 * x.signum(),
                0.054 * hem + (0.06 - 0.004 * x.signum()) * shin,
            )
        } else {
            (
                -0.038 * hem + x * 0.115 * hem,
                hem * (0.053 + 0.011 * (x / 0.15).powi(2)),
            )
        };
        [x + dx * self.weight, y + dy * self.weight]
    }
}

// The forearms overlap the guitar, with the hands above both sleeves.
pub(super) fn sleeve_order(side: f32) -> i32 {
    guitar::HANDS - if side < 0. { 1 } else { 2 }
}

pub(super) fn chair(first: usize, texture: TextureId) -> Vec<DrawableSnapshot> {
    let mut parts = Vec::new();
    let mut layer = |color, draw: fn(&mut DrawableSnapshot)| {
        let mut mesh = props::mesh(
            first + parts.len(),
            texture,
            -20 + parts.len() as i32,
            color,
        );
        mesh.dynamic_flags.visibility_changed = true;
        mesh.dynamic_flags.opacity_changed = true;
        draw(&mut mesh);
        parts.push(mesh);
    };
    let ink = [42, 36, 47];
    fn tubes(m: &mut DrawableSnapshot, r: f32, offset: f32) {
        for ([x, y], [u, v]) in [
            ([-0.129, -0.208], [-0.166, -0.465]),
            ([0.15, -0.206], [0.195, -0.465]),
            ([-0.071, -0.198], [-0.085, -0.424]),
            ([0.103, -0.198], [0.124, -0.424]),
            ([0.15, -0.2], [0.259, -0.177]),
            ([0.259, -0.177], [0.284, -0.06]),
            ([-0.083, -0.183], [-0.094, -0.053]),
            ([-0.151, -0.365], [0.178, -0.365]),
        ] {
            hands::stroke(m, [x + offset, y], [u + offset, v], r);
        }
    }
    layer(ink, |m| tubes(m, 0.009, 0.));
    layer([112, 112, 126], |m| tubes(m, 0.005, 0.));
    layer([205, 204, 209], |m| tubes(m, 0.0018, -0.0022));
    layer(ink, |m| {
        for (x, y) in [
            (-0.166, -0.465),
            (0.195, -0.465),
            (-0.085, -0.424),
            (0.124, -0.424),
        ] {
            oval(m, [x, y], [0.011, 0.01], 0., 0.002);
        }
        oval(m, [0.123, -0.075], [0.198, 0.064], 0.035, 0.14);
        oval(m, [0.008, -0.193], [0.185, 0.037], 0., 0.146);
    });
    layer([75, 68, 79], |m| {
        oval(m, [0.123, -0.075], [0.191, 0.057], 0.035, 0.14);
        oval(m, [0.008, -0.193], [0.178, 0.03], 0., 0.146);
    });
    layer([96, 88, 99], |m| {
        oval(m, [0.123, -0.061], [0.186, 0.041], 0.035, 0.146);
        oval(m, [0.008, -0.183], [0.176, 0.02], 0., 0.138);
    });
    layer([158, 147, 152], |m| {
        oval(m, [0.272, -0.02], [0.024, 0.0024], -0.054, 0.009);
        oval(m, [0.286, -0.08], [0.0065; 2], 0., 0.);
        oval(m, [0.153, -0.183], [0.021, 0.0026], 0., 0.01);
    });
    parts
}

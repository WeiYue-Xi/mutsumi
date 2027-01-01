//! Static mesh templates. Each shape keeps its index buffer across all phases.
use super::*;
use Part::*;
use guitar::strip;
type Rgb = [u8; 3];
const INK: Rgb = [48, 37, 39];
const SKIN: Rgb = [255, 238, 227];
const SHADE: Rgb = [239, 192, 174];
const GREEN: Rgb = [52, 89, 24];
const EDGE: Rgb = [38, 71, 85];
const BLUE: Rgb = [164, 211, 234];
const LIGHT: Rgb = [221, 246, 255];
const WATER: Rgb = [85, 160, 194];

fn dot(m: &mut DrawableSnapshot, x: f32, y: f32, r: f32) {
    oval(m, [x, y], [r, r], 0., 0.);
}
fn ellipse(m: &mut DrawableSnapshot, x: f32, y: f32, w: f32, h: f32) {
    oval(m, [x, y], [w, h], 0., 0.);
}
struct Brush {
    first: usize,
    texture: TextureId,
    meshes: Vec<(Part, DrawableSnapshot)>,
}
impl Brush {
    fn layer(&mut self, part: Part, order: i32, rgb: Rgb) -> &mut DrawableSnapshot {
        let mut m = props::mesh(self.first + self.meshes.len(), self.texture, order, rgb);
        m.dynamic_flags.visibility_changed = true;
        m.dynamic_flags.opacity_changed = true;
        self.meshes.push((part, m));
        &mut self.meshes.last_mut().unwrap().1
    }
    fn legs(&mut self) {
        for dressed in [false, true] {
            let p = Shoe(dressed);
            for (z, c, pad) in [
                (2, INK, 0.),
                (3, if dressed { [36, 34, 40] } else { [126, 92, 75] }, 5.),
            ] {
                oval(
                    self.layer(p, z, c),
                    [-247., 407.],
                    [58. - pad, 33. - pad],
                    -0.56,
                    14.,
                );
            }
            stroke(
                self.layer(
                    p,
                    4,
                    if dressed {
                        [209, 173, 91]
                    } else {
                        [77, 56, 50]
                    },
                ),
                [-270., 390.],
                [-249., 430.],
                3.,
            );
        }
        for (z, c, pad) in [(3, INK, 0.), (4, [52, 50, 58], 4.)] {
            stroke(
                self.layer(Knees, z, c),
                [-230., 408.],
                [-80., 421.],
                31. - pad,
            );
        }
        for (i, (x, y)) in [(-1., 401.), (-81., 406.)].into_iter().enumerate() {
            let z = 5 + i as i32 * 3;
            for (dz, c, pad) in [(0, INK, 0.), (1, SHADE, 4.), (2, SKIN, 6.)] {
                oval(
                    self.layer(Knees, z + dz, c),
                    [x, y - if dz == 2 { 4. } else { 0. }],
                    [67. - pad, 49. - pad],
                    -0.08,
                    4.,
                );
            }
        }
    }

    fn pot(&mut self) {
        let m = self.layer(Pot, 34, [101, 55, 33]);
        strip(
            m,
            &[
                [113, 297, 317],
                [134, 296, 438],
                [149, 295, 451],
                [315, 295, 451],
                [330, 295, 438],
                [351, 297, 317],
            ],
        );
        ellipse(m, 232., 438., 98., 24.);
        let m = self.layer(Pot, 35, [211, 127, 79]);
        strip(
            m,
            &[
                [118, 296, 316],
                [139, 296, 438],
                [151, 296, 448],
                [313, 296, 448],
                [325, 296, 438],
                [346, 296, 316],
            ],
        );
        ellipse(m, 232., 436., 93., 21.);
        oval(
            self.layer(Pot, 36, [230, 147, 93]),
            [218., 395.],
            [76., 48.],
            0.,
            31.,
        );
        ellipse(self.layer(Pot, 37, [174, 95, 53]), 232., 338., 106., 31.);
        let rim = self.layer(Pot, 38, [98, 54, 34]);
        ellipse(rim, 232., 292., 127., 38.);
        ellipse(rim, 232., 326., 124., 35.);
        strip(
            rim,
            &[
                [105, 291, 303],
                [108, 289, 330],
                [356, 289, 330],
                [359, 291, 303],
            ],
        );
        let m = self.layer(Pot, 39, [231, 146, 91]);
        strip(
            m,
            &[
                [110, 293, 303],
                [113, 292, 329],
                [351, 292, 329],
                [354, 293, 303],
            ],
        );
        ellipse(m, 232., 325., 119., 31.);
        ellipse(self.layer(Pot, 40, [255, 190, 127]), 232., 292., 122., 33.);
        ellipse(self.layer(Pot, 41, [116, 62, 35]), 232., 292., 108., 26.);
        let soil = self.layer(Pot, 42, [99, 62, 42]);
        ellipse(soil, 232., 294., 105., 22.);
        for (x, y) in [
            (156., 288.),
            (181., 281.),
            (210., 281.),
            (254., 280.),
            (292., 284.),
            (312., 286.),
        ] {
            ellipse(soil, x, y, 17., 7.);
        }
        ellipse(self.layer(Soil, 43, [56, 34, 27]), 232., 295., 86., 18.);
        let m = self.layer(Pot, 44, [64, 40, 29]);
        for (x, y) in [
            (163., 293.),
            (190., 301.),
            (196., 285.),
            (268., 304.),
            (287., 289.),
            (247., 285.),
            (304., 299.),
        ] {
            ellipse(m, x, y, 6., 2.8);
        }
        for (z, c, r) in [
            (74, INK, 0.),
            (75, [248, 218, 153], 4.),
            (76, [255, 243, 195], 8.),
        ] {
            oval(
                self.layer(Seed, z, c),
                [0., 0.],
                [14. - r, 25. - r],
                0.1,
                0.,
            );
        }
    }

    fn watering(&mut self) {
        for (z, c, pad) in [(85, EDGE, 0.), (86, BLUE, 4.)] {
            let m = self.layer(Can, z, c);
            let mut prev = [-46., -29.];
            for i in 1..=14 {
                let a = i as f32 * std::f32::consts::PI / 14.;
                let next = [-46. - 58. * a.sin(), 13. - 42. * a.cos()];
                stroke(m, prev, next, 12. - pad);
                prev = next;
            }
            let k = pad as i16;
            strip(m, &[[45, 9 + k, 53 - k], [270, -30 + k, 3 - k]]);
            oval(m, [0., 4.], [80. - pad, 63. - pad], 0.35, 19.);
            let n = m.vertices.len();
            strip(m, &[[-75 + k, -48, 51], [75 - k, -48, 51]]);
            for v in &mut m.vertices[n..] {
                v.position = at(v.position, [0., 1.], 0.35, 1.);
            }
            oval(m, [16., -44.], [76. - pad, 21. - pad], 0.35, 0.);
            oval(m, [-18., 52.], [75. - pad, 19. - pad], 0.35, 0.);
            oval(m, [269., -19.], [21. - pad, 29. - pad], -0.45, 0.);
        }
        oval(
            self.layer(Can, 87, [66, 135, 169]),
            [16., -44.],
            [65., 12.],
            0.35,
            0.,
        );
        let m = self.layer(Can, 88, LIGHT);
        stroke(m, [-50., -47.], [-73., 15.], 3.);
        stroke(m, [81., 10.], [236., -15.], 2.);
        let holes = self.layer(Can, 89, [71, 140, 174]);
        for (x, y) in [
            (261., -31.),
            (272., -30.),
            (265., -18.),
            (277., -16.),
            (273., -6.),
        ] {
            dot(holes, x, y, 2.9);
        }
        for i in 0..3 {
            let p = Drop(i);
            for (z, c, pad) in [(98, WATER, 0.), (99, [165, 224, 249], 3.)] {
                let m = self.layer(p, z, c);
                dot(m, 0., 1., 10. - pad);
                let r = pad as i16;
                strip(m, &[[-10 + r, 1, 2], [0, -17 + 2 * r, 3], [10 - r, 1, 2]]);
            }
            ellipse(self.layer(p, 100, [255; 3]), -3., 1., 2., 4.);
        }
        for (z, c, pad) in [(98, WATER, 0.), (99, LIGHT, 2.)] {
            let m = self.layer(Splash, z, c);
            ellipse(m, 0., 0., 15. - pad, 5. - pad);
            for dx in [-1., 0., 1.] {
                stroke(
                    m,
                    [dx * 11., 0.],
                    [dx * 17., -13. - 4. * (1. - dx.abs())],
                    3.6 - pad,
                );
            }
            for d in [-1., 0., 1.] {
                dot(self.layer(Spray(d), z, c), 0., 0., 4.8 - pad);
            }
        }
    }
    fn leaves(&mut self) {
        let stem = self.layer(Left, 51, GREEN);
        stroke(stem, [0., 46.], [0., 0.], 7.);
        stroke(
            self.layer(Left, 52, [130, 185, 52]),
            [0., 46.],
            [0., 0.],
            3.,
        );
        for part in [Left, Right] {
            for (z, c, pad) in [(53, GREEN, 0.), (54, [152, 206, 53], 4.)] {
                oval(
                    self.layer(part, z, c),
                    [30., -15.],
                    [36. - pad, 16. - pad],
                    -0.46,
                    0.,
                );
            }
            stroke(
                self.layer(part, 55, [107, 156, 30]),
                [3., -1.],
                [43., -21.],
                1.7,
            );
        }
        for (z, c, r) in [(45, [95, 63, 31], 7.), (46, [218, 179, 99], 4.)] {
            stroke(self.layer(Vine, z, c), [243., 289.], [265., -135.], r);
        }
        for (z, c, r) in [(47, GREEN, 6.), (48, [129, 177, 50], 2.8)] {
            let m = self.layer(Vine, z, c);
            for pair in [
                [232., 291.],
                [222., 204.],
                [258., 116.],
                [236., 49.],
                [273., -32.],
                [255., -93.],
            ]
            .windows(2)
            {
                stroke(m, pair[0], pair[1], r);
            }
            for (x, y, d) in [
                (220., 198., -1.),
                (249., 155., 1.),
                (245., 60., -1.),
                (256., 1., 1.),
                (255., -75., 1.),
            ] {
                stroke(m, [x, y], [x + d * 46., y - 30.], r);
            }
        }
        for (x, y, d) in [
            (164., 165., -1.),
            (305., 133., 1.),
            (190., 28., -1.),
            (308., -18., 1.),
            (300., -103., 1.),
        ] {
            for (z, c, pad) in [(49, GREEN, 0.), (50, [108, 171, 53], 3.)] {
                let m = self.layer(Vine, z, c);
                oval(m, [x, y], [44. - pad, 26. - pad], 0.49 * d, 0.);
                oval(
                    m,
                    [x + 4. * d, y - 15.],
                    [36. - pad, 19. - pad],
                    -0.15 * d,
                    0.,
                );
                oval(
                    m,
                    [x - 7. * d, y + 12.],
                    [30. - pad, 18. - pad],
                    0.81 * d,
                    0.,
                );
            }
            let m = self.layer(Vine, 51, [67, 118, 34]);
            for i in [-1., 0., 1.] {
                stroke(
                    m,
                    [x - d * 26., y - 12.],
                    [x + 23. * d, y + 4. + 19. * i],
                    1.9,
                );
            }
        }
        for (x, y) in [(248., -51.), (285., 174.)] {
            for (z, c, pad) in [(56, [148, 92, 28], 0.), (57, [255, 223, 81], 2.)] {
                let m = self.layer(Bloom, z, c);
                for i in 0..5 {
                    let a = i as f32 * 1.256637;
                    oval(
                        m,
                        [x + a.cos() * 15., y + a.sin() * 15.],
                        [15. - pad, 10. - pad],
                        a,
                        0.,
                    );
                }
            }
            dot(self.layer(Bloom, 58, [235, 145, 38]), x, y, 7.);
        }
        stroke(self.layer(Fruit, 59, GREEN), [284., -4.], [333., 19.], 4.);
        for part in [Fruit, Reward] {
            let z = if part == Fruit { 60 } else { 86 };
            let pos = |p| {
                if part == Fruit {
                    at(p, [335., 68.], 1.47, 0.74)
                } else {
                    p
                }
            };
            for (k, c, r) in [(0, [30, 66, 25], 29.), (1, [53, 125, 45], 25.)] {
                let m = self.layer(part, z + k, c);
                for pair in [[-59., -3.], [-37., 3.], [12., 6.], [61., -5.]].windows(2) {
                    stroke(
                        m,
                        pos(pair[0]),
                        pos(pair[1]),
                        if part == Fruit { r * 0.74 } else { r },
                    );
                }
            }
            let m = self.layer(part, z + 2, [126, 183, 69]);
            stroke(m, pos([-44., -11.]), pos([8., -8.]), 3.1);
            for i in 0..8 {
                let [x, y] = pos([i as f32 * 17. - 57., if i % 2 == 0 { 4. } else { 14. }]);
                dot(m, x, y, 2.2);
            }
        }
        for s in [-1., 1.] {
            let m = self.layer(Glint(s), 111, [255, 211, 82]);
            strip(
                m,
                &[
                    [-14, 0, 1],
                    [-4, -4, 4],
                    [0, -20, 20],
                    [4, -4, 4],
                    [14, 0, 1],
                ],
            );
        }
    }
    fn nap_bubble(&mut self) {
        for (z, color, pad) in [(112, [150, 150, 153], 0.), (113, [252, 250, 246], 4.)] {
            let m = self.layer(Bubble, z, color);
            ellipse(m, 0., 0., 54. - pad, 36. - pad);
            dot(m, -42., 36., 8. - pad * 0.6);
        }
        let letters = self.layer(Bubble, 114, [106, 107, 116]);
        for (x, y, w, h) in [(-18., 6., 10., 9.), (13., -4., 12., 15.)] {
            let a = [x - w, y - h];
            let b = [x + w, y - h - 2.];
            let c = [x - w, y + h + 2.];
            let d = [x + w, y + h];
            stroke(letters, a, b, 3.);
            stroke(letters, b, c, 3.);
            stroke(letters, c, d, 3.);
        }
    }

    fn basket(&mut self) {
        const WICKER: Rgb = [117, 73, 39];
        for (z, c, pad) in [(63, WICKER, 0), (64, [222, 166, 91], 4)] {
            let m = self.layer(Basket, z, c);
            strip(
                m,
                &[
                    [343 + pad, 380, 385],
                    [358 + pad, 380, 446 - pad],
                    [467 - pad, 380, 446 - pad],
                    [482 - pad, 380, 385],
                ],
            );
            ellipse(m, 412., 445., 54. - f32::from(pad), 15. - f32::from(pad));
            ellipse(m, 412., 381., 70. - f32::from(pad), 22. - f32::from(pad));
        }
        ellipse(self.layer(Basket, 65, [95, 60, 30]), 412., 378., 62., 14.);
        for (x, y) in [(379., 374.), (422., 378.)] {
            let a = [x, y];
            let b = [x + 38., y - 67.];
            for (z, c, r) in [(66, GREEN, 19.), (67, [69, 135, 39], 15.)] {
                stroke(self.layer(Basket, z, c), a, b, r);
            }
            let shine = self.layer(Basket, 68, [157, 197, 85]);
            stroke(shine, [x + 6., y - 26.], [x + 25., y - 58.], 2.4);
            dot(shine, x + 32., y - 44., 2.);
            dot(shine, x + 23., y - 32., 2.);
        }
        let reed = self.layer(Basket, 69, [153, 98, 53]);
        for i in -2..=2 {
            let x = i as f32;
            stroke(
                reed,
                [412. + 26. * x, 390.],
                [412. + 18. * x, 454. - 2. * x * x],
                2.3,
            );
        }
        for (y, r, z, c, thick) in [
            (410., 61., 69, WICKER, 2.),
            (427., 57., 69, WICKER, 2.),
            (380., 66., 70, WICKER, 8.),
            (380., 66., 71, [250, 198, 116], 4.5),
        ] {
            let m = self.layer(Basket, z, c);
            let mut last = [412. - r, y];
            for i in 1..=12 {
                let u = i as f32 / 6. - 1.;
                let p = [412. + r * u, y + 15. * (1. - u * u)];
                stroke(m, last, p, thick);
                last = p;
            }
        }
    }

    fn hands(&mut self) {
        for side in [-1., 1.] {
            let p = Hand(side);
            for (z, c, pad) in [(103, INK, 0.), (104, SKIN, 3.4)] {
                let m = self.layer(p, z, c);
                oval(m, [-6., 0.], [28. - pad, 27. - pad], 0., 4.);
                for i in 0..4 {
                    let y = i as f32 * 11. - 16.;
                    stroke(
                        m,
                        [0., y],
                        [21. - (i as f32 - 1.).abs() * 3., y + side * 3.],
                        8.5 - pad,
                    );
                }
                stroke(m, [-16., -15. * side], [3., -26. * side], 10. - pad);
            }
            let m = self.layer(p, 105, [181, 119, 95]);
            for y in [-10., 1., 12.] {
                stroke(m, [8., y], [19., y + side * 2.], 1.3);
            }
        }
    }
}
pub(in crate::rendering::walk::daydream) fn build(
    first: usize,
    texture: TextureId,
) -> Vec<(Part, DrawableSnapshot)> {
    let mut b = Brush {
        first,
        texture,
        meshes: Vec::new(),
    };
    b.legs();
    b.pot();
    b.watering();
    b.leaves();
    b.hands();
    b.nap_bubble();
    b.basket();
    b.meshes
}

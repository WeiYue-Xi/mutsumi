//! Poses use thousandths of the canvas, +y down. The pot and knees never
//! inherit the head bob, arm rotation, or the outfit's bonnet correction.
use super::*;
use crate::GardenStage::{self, Harvest, Nap, Sow, Wait, Water};
use hands::stroke;
use props::oval;
#[path = "garden_art.rs"]
pub(super) mod art;
type Point = [f32; 2];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    Knees,
    Shoe(bool),
    Pot,
    Soil,
    Seed,
    Left,
    Right,
    Vine,
    Bloom,
    Fruit,
    Reward,
    Basket,
    Bubble,
    Hand(f32),
    Can,
    Drop(usize),
    Splash,
    Spray(f32),
    Glint(f32),
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn at([x, y]: Point, [u, v]: Point, angle: f32, scale: f32) -> Point {
    let (s, c) = angle.sin_cos();
    [u + (c * x - s * y) * scale, v + (s * x + c * y) * scale]
}
fn ease(t: f32, a: f32, b: f32) -> f32 {
    smooth(((t - a) / (b - a)).clamp(0., 1.))
}
fn pulse(t: f32, a: f32, b: f32, c: f32) -> f32 {
    ease(t, a, b) - ease(t, b, c)
}
fn screen([x, y]: Point) -> Point {
    [x * 0.001, -y * 0.001]
}

const ROOT: Point = [232., 285.];
const CAN: Point = [-18., 156.];
const LEAF: Point = [232., 237.];
const IMPACT: Point = [38., -21.];
const RELEASE: [f32; 3] = [0.81, 0.895, 1.006];
const HIT: [f32; 3] = [1.03, 1.14, 1.25];
fn angle(t: f32) -> f32 {
    (-16. + 8. * ease(t, 0.08, 0.51) + 10. * ease(t, 0.51, 0.85) - 18. * ease(t, 1.04, 1.32))
        .to_radians()
}
fn spout(t: f32) -> Point {
    at([282., -4.], CAN, angle(t), 1.)
}

#[derive(Default)]
struct Watch {
    cheek: f32,
    closed: f32,
    sleep: f32,
    rise: f32,
}

impl Watch {
    fn at(stage: GardenStage, t: f32) -> Self {
        match stage {
            Water | GardenStage::Watch => Self {
                cheek: ease(
                    t,
                    if stage == Water { 3.65 } else { 0.75 },
                    if stage == Water { 4.95 } else { 1.95 },
                ) - ease(t, 8.1, 9.2),
                ..Self::default()
            },
            Nap => {
                let sleep = ease(t, 2.35, 3.3) - ease(t, 7.7, 8.6);
                Self {
                    closed: 0.55 * (ease(t, 1., 1.9) - ease(t, 8.6, 9.2)) + 0.45 * sleep,
                    sleep,
                    rise: 0.5 - 0.5 * ((t - 3.5) * std::f32::consts::FRAC_PI_2).cos(),
                    ..Self::default()
                }
            }
            _ => Self::default(),
        }
    }
}

pub(in crate::rendering::walk) struct Garden {
    stage: GardenStage,
    t: f32,
    pour: f32,
    bend: f32,
    growth: f32,
    breath: f32,
    watch: Watch,
    lean: f32,
    pat: f32,
    lift: f32,
    weight: f32,
}

impl Garden {
    pub(in crate::rendering::walk) fn new(stage: GardenStage, elapsed: Duration) -> Self {
        let t = elapsed.as_secs_f32();
        let pour = if stage == Water {
            (t - 0.9).clamp(0., 1.9)
        } else {
            0.
        };
        let watch = Watch::at(stage, t);
        let lean = match stage {
            Water => 1. - ease(t, 0., 0.75) + ease(t, 2.72, 3.6),
            Harvest => 1. - ease(t, 1.35, 2.65),
            _ => 1.,
        };
        let bend = HIT
            .iter()
            .enumerate()
            .map(|(i, &h)| (0.075 + i as f32 * 0.033) * pulse(pour, h, h + 0.062, h + 0.29))
            .sum::<f32>()
            - 0.036 * pulse(pour, 1.48, 1.57, 1.75);
        // Each stage restarts its local clock. Only sowing drives the pat and nod.
        let pat = if stage == Sow {
            pulse(t, 1.52, 1.89, 2.22) + pulse(t, 2.22, 2.56, 2.93)
        } else {
            0.
        };
        let left = crate::DAYDREAM_DURATION
            .saturating_sub(elapsed)
            .as_secs_f32();
        let weight = ease(t, 0., 0.62) * ease(left, 0., 0.75);
        Self {
            stage,
            t,
            pour,
            bend,
            pat,
            weight,
            growth: ease(t, 0.12, 1.05),
            breath: (1.5 - 3. * watch.rise) * watch.sleep,
            watch,
            lean,
            lift: ease(t, 1.35, 2.65),
        }
    }

    // The water, right leaf and splash all share the same contact point.
    fn leaf(&self, p: Point, side: f32) -> Point {
        let [x, y] = at(
            [side * p[0], p[1]],
            LEAF,
            if side > 0. { self.bend } else { 0. },
            1.,
        );
        mix(
            ROOT,
            [x, y],
            if self.stage == Water { self.growth } else { 1. },
        )
    }

    fn reward(&self, p: Point) -> Point {
        let k = self.lift;
        let center = mix([162., 156.], [-38., 144. + self.breath], k);
        at(
            p,
            [center[0], center[1] - 29. * k * (1. - k)],
            -1.52 + 0.78 * k,
            1.,
        )
    }

    fn hand(&self, side: f32) -> (Point, f32) {
        let t = self.t;
        let low = side < 0.;
        let rest = if low {
            (
                mix([107., 285.], [-63., 20.], self.watch.cheek),
                0.53 - 1.9 * self.watch.cheek,
            )
        } else {
            ([164., 263.], 0.45)
        };
        match self.stage {
            Wait | Nap | GardenStage::Watch => rest,
            Sow if low => rest,
            Sow => {
                let touch = ease(t, 1.18, 1.72);
                let back = ease(t, 2.94, 3.74);
                let y = 165. + self.breath + 34. * ease(t, 0.65, 1.03);
                let p = mix([216., y], [199., 237. + 40. * self.pat], touch);
                (
                    mix(p, rest.0, back),
                    1.15 * (1. - touch) + 0.1 * touch + 0.35 * back,
                )
            }
            Water => {
                let k = ease(t, 0., 0.75) - ease(t, 2.72, 3.6);
                let a = angle(self.pour);
                let p = at(if low { [-97., -19.] } else { [33., 63.] }, CAN, a, 1.);
                (
                    mix(rest.0, p, k),
                    rest.1 + (if low { 0.15 } else { 2.94 } + a - rest.1) * k,
                )
            }
            Harvest => {
                let k = ease(t, 0.38, 1.45);
                let p = self.reward(if low { [-41., 9.] } else { [45., 14.] });
                (
                    mix(rest.0, p, k),
                    rest.1 + (if low { -0.62 } else { -2.1 } - rest.1) * k,
                )
            }
        }
    }

    fn arm(&self, side: f32) -> [Point; 3] {
        let (hand, a) = self.hand(side);
        let wrist = at([-18., 0.], hand, a, 1.);
        let low = side < 0.;
        // Move the shoulder with the upper body. Share the reach between
        // both sleeve segments instead of stretching only the forearm.
        let from = [
            -84. + side * 67. + (64. - side * 9.) * self.lean,
            89. + (28. + side * 10.) * self.lean,
        ];
        let folded = if low {
            [-196. + (wrist[0] + 100.) * 0.21, wrist[1] * 0.46 + 114.]
        } else {
            [99. + wrist[0] * 0.26, 130. + wrist[1] * 0.32]
        };
        let mid = mix(from, wrist, 0.5);
        let reaching = if low {
            mix(
                [mid[0] - 26., mid[1] + 35.],
                [-119., 179.],
                self.watch.cheek,
            )
        } else {
            [mid[0] + 12., mid[1] - 15.]
        };
        [from, mix(folded, reaching, self.lean), wrist]
    }

    fn sleeve(&self, point: Point, side: f32) -> Point {
        let [len, width] = sleeve_coordinates(point[0], point[1], side);
        let t = len / hands::CUFF;
        let [from, elbow, wrist] = self.arm(side);
        let d = t - 0.5;
        let fillet = (d + d.hypot(0.084)) * 0.5;
        let p: Point = std::array::from_fn(|i| {
            from[i] + 2. * (t - fillet) * (elbow[i] - from[i]) + 2. * fillet * (wrist[i] - elbow[i])
        });
        let normal = |p: Point, q: Point| {
            let dx = q[0] - p[0];
            let dy = q[1] - p[1];
            let len = dx.hypot(dy).max(1.);
            [dy / len, -dx / len]
        };
        let b = ease(t, 0.26, 0.74);
        let n = mix(normal(from, elbow), normal(elbow, wrist), b);
        let w = side * (width * 1000. + 5.) * (1. - 0.09 * b);
        screen([p[0] + w * n[0], p[1] + w * n[1]])
    }

    fn head(&self, [x, y]: Point) -> Point {
        let tilt = if self.stage == Harvest {
            0.084 - 0.13 * self.lift
        } else {
            0.084 + 0.024 * self.pat
        };
        let tilt = tilt + 0.058 * self.watch.cheek + 0.042 * self.watch.sleep;
        let dy = 0.072 - y;
        let p = at(
            [x * 1000., dy * 1000.],
            [
                -59. + 56. * self.lean + 17. * self.watch.cheek,
                44. + 19. * self.lean
                    + 6. * self.pat
                    + self.breath
                    + 12. * self.watch.cheek
                    + 31. * self.watch.sleep,
            ],
            tilt,
            1.02,
        );
        screen(p)
    }

    fn dress([x, y]: Point) -> Point {
        let hem = ease(-y, 0.105, 0.27);
        [
            x * (1. + 0.14 * hem) - 0.084 - 0.012 * hem,
            y - 0.114 - 0.019 * hem + 0.015 * hem * (x / 0.14).powi(2),
        ]
    }

    fn place(&self, part: Part, p: Point) -> Point {
        let t = self.t;
        match part {
            Part::Bubble => [p[0] + 316., p[1] - 301. - 27. * self.watch.rise],
            Part::Seed => [
                p[0] + 232.,
                p[1] + 203. + 25. * ease(t, 0.65, 1.03) + 67. * ease(t, 1., 1.43),
            ],
            Part::Hand(side) => {
                let (center, a) = self.hand(side);
                let open = if side < 0. {
                    0.55 * self.watch.cheek
                } else if self.stage == Sow {
                    ease(t, 1.1, 1.6) - ease(t, 2.96, 3.74)
                } else {
                    0.
                };
                at(
                    [p[0] * (1. + 0.52 * open), p[1] * (1. - 0.34 * open)],
                    center,
                    a,
                    1.,
                )
            }
            Part::Left => self.leaf(p, -1.),
            Part::Right => self.leaf(p, 1.),
            Part::Vine | Part::Bloom | Part::Fruit => {
                [p[0], ROOT[1] + (p[1] - ROOT[1]) * self.growth]
            }
            Part::Can => at(
                p,
                CAN,
                angle(if self.stage == Water { self.pour } else { 0. }),
                1.,
            ),
            Part::Reward => self.reward(p),
            Part::Drop(i) => {
                let u = self.pour;
                let fraction = ((u - RELEASE[i]) / (HIT[i] - RELEASE[i])).clamp(0., 1.);
                let start = spout(u.min(RELEASE[i]));
                let hit = self.leaf(IMPACT, 1.);
                let [x, y] = mix(start, hit, fraction);
                let y = y - (hit[1] - start[1]) * 0.68 * fraction * (1. - fraction);
                at(
                    p,
                    [x, y],
                    0.,
                    0.85 * if i == 0 { ease(u, 0.29, 0.52) } else { 1. },
                )
            }
            Part::Splash => at(p, self.leaf(IMPACT, 1.), self.bend, 1.),
            Part::Spray(dir) => {
                let v = ((self.pour - 1.25) / 0.25).clamp(0., 1.);
                at(
                    [p[0] + dir * (6. + 29. * v), p[1] - 7. - 110. * v * (1. - v)],
                    self.leaf(IMPACT, 1.),
                    0.,
                    1.,
                )
            }
            Part::Glint(side) => at(
                p,
                [-37. + side * 119., 91. - 9. * (t * 3.).sin()],
                t * 0.64,
                1.,
            ),
            _ => p,
        }
    }

    fn opacity(&self, part: Part, stage_outfit: bool) -> f32 {
        let t = self.t;
        let u = self.pour;
        let visible = match part {
            Part::Shoe(dressed) => f32::from(dressed == stage_outfit),
            Part::Soil => match self.stage {
                Sow => 0.4 * ease(t, 1.32, 2.9),
                Wait => 0.4,
                Water => 0.4 + 0.6 * ease(t, 1.1, 1.65),
                Harvest | Nap | GardenStage::Watch => 1.,
            },
            Part::Seed => {
                if self.stage == Sow {
                    ease(t, 0.54, 0.7) * (1. - ease(t, 1.27, 1.43))
                } else {
                    0.
                }
            }
            Part::Left | Part::Right => {
                if self.stage == Water {
                    self.growth
                } else if matches!(self.stage, Nap | GardenStage::Watch) {
                    1.
                } else if self.stage == Harvest {
                    1. - self.growth
                } else {
                    0.
                }
            }
            Part::Can if self.stage == Water => ease(t, 0.3, 0.74) - ease(t, 2.72, 3.15),
            Part::Bubble => self.watch.sleep * (0.88 - 0.58 * self.watch.rise),
            Part::Basket if self.stage == Harvest => ease(t, 1.95, 2.75),
            Part::Drop(i) if self.stage == Water => {
                f32::from(u >= if i == 0 { 0.29 } else { RELEASE[i] } && u < HIT[i])
            }
            Part::Splash if self.stage == Water => HIT
                .iter()
                .map(|h| pulse(u, *h, *h + 0.06, *h + 0.22))
                .fold(0., f32::max),
            Part::Spray(_) if self.stage == Water => pulse(u, 1.25, 1.31, 1.5),
            Part::Vine if self.stage == Harvest => self.growth,
            Part::Bloom | Part::Fruit | Part::Reward if self.stage == Harvest => ease(t, 0.82, 1.4),
            Part::Glint(_) if self.stage == Harvest => {
                pulse(t, 2.6, 2.96, 3.42) + pulse(t, 3.55, 3.94, 4.45)
            }
            Part::Hand(_) | Part::Knees | Part::Pot => 1.,
            _ => 0.,
        };
        match part {
            Part::Hand(_) => f32::from(self.weight >= 0.1),
            Part::Knees | Part::Shoe(_) => visible * ease(self.weight, 0.36, 0.69),
            _ => visible * self.weight,
        }
    }
}

impl Daydream {
    pub(in crate::rendering::walk) fn grow(
        &self,
        snapshot: &mut RenderSnapshot,
        g: &Garden,
        stage: Option<&Stage>,
        arms: [DrawableId; 2],
    ) {
        let w = g.weight;
        let dressed = stage.is_some();
        let time = (g.t + if g.stage == Harvest { 1.3 } else { 0. }) % 4.8;
        let blink = pulse(time, 2.9, 3.03, 3.24).max(g.watch.closed);
        for m in &mut snapshot.drawables {
            let id = m.id;
            let outfit = stage.and_then(|s| s.part(id));
            let sleeve = match outfit {
                Some(stage::Part::Sleeve(side, forearm)) => Some((side, forearm)),
                _ if !dressed => self
                    .hands
                    .sleeves
                    .iter()
                    .enumerate()
                    .find_map(|(i, parts)| {
                        parts
                            .iter()
                            .position(|p| p.id == id)
                            .map(|j| (if i == 0 { -1. } else { 1. }, j == 1))
                    }),
                _ => None,
            };
            if let Some((side, forearm)) = sleeve {
                m.visible = dressed || w >= 0.1;
                m.dynamic_flags.visibility_changed = true;
                m.dynamic_flags.vertex_positions_changed = true;
                m.dynamic_flags.opacity_changed = true;
                m.opacity = 1.;
                if forearm {
                    m.render_order = if side < 0. { 82 } else { 83 };
                } else if side < 0. {
                    m.render_order = 30;
                }
                for v in &mut m.vertices {
                    let [x, y] = v.position;
                    let base = if dressed {
                        [x / STAGE_SCALE, (y + 0.475) / STAGE_SCALE - 0.475]
                    } else {
                        [x, y]
                    };
                    v.position = mix(v.position, g.sleeve(base, side), w);
                }
                continue;
            }
            if !m.visible {
                continue;
            }
            if self.lower[0] == id
                || self.lower[2] == id
                || arms.contains(&id)
                || matches!(outfit, Some(stage::Part::Leg(_) | stage::Part::Palm(_)))
            {
                let leg = id == self.lower[0] || matches!(outfit, Some(stage::Part::Leg(_)));
                if leg {
                    let fold = ease(w, 0., 0.65);
                    for v in &mut m.vertices {
                        let [x, y] = v.position;
                        let shin = ease(-y, 0.22, 0.45);
                        v.position = [
                            x - fold * (0.045 + 0.166 * shin),
                            y + fold * (0.03 * shin - 0.08 * (1. - shin)),
                        ];
                    }
                    m.dynamic_flags.vertex_positions_changed = true;
                    m.opacity *= 1. - ease(w, 0.33, 0.63);
                    m.visible = w < 0.63;
                } else {
                    m.visible = w < 0.1;
                }
                m.dynamic_flags.opacity_changed = true;
                m.dynamic_flags.visibility_changed = true;
                continue;
            }
            let dress = self.torso.contains(&id)
                || self.lower[1] == id
                || matches!(outfit, Some(stage::Part::Dress));
            let eye = self.eye_interiors.contains(&id);
            let lash = self.lashes.contains(&id);
            if eye {
                m.opacity *= 1. - ease(blink, 0.68, 1.) * w;
                m.dynamic_flags.opacity_changed = true;
            }
            m.dynamic_flags.vertex_positions_changed = true;
            for v in &mut m.vertices {
                let [mut x, mut y] = v.position;
                if dressed {
                    x /= STAGE_SCALE;
                    y = (y + 0.475) / STAGE_SCALE - 0.475;
                }
                let target = if dress {
                    let mut torso = Garden::dress([x, y]);
                    let shoulder = ease(y, -0.15, 0.045);
                    torso[0] += (0.055 * g.lean + 0.011 * g.watch.cheek) * shoulder;
                    torso[1] -= 0.001
                        * ((22. + 155. * x) * g.lean + 6. * g.watch.sleep + g.breath)
                        * shoulder;
                    torso
                } else {
                    if eye || lash {
                        let u = ((x.abs() - 0.077) / 0.05).clamp(-1., 1.);
                        let lid =
                            0.162 + 0.017 * u * u + if lash { (y - 0.199) * 0.45 } else { 0. };
                        y += (lid - y) * blink;
                    }
                    if self.eye_interiors[2..].contains(&id) {
                        x += (0.009 + 0.009 * g.watch.cheek) * (1. - blink);
                        y -= 0.009 * (1. - blink);
                    }
                    if id == self.mouth && g.stage == Harvest {
                        y += g.lift * (30. * x * x - 0.003);
                        x *= 1. + 0.46 * g.lift;
                    }
                    g.head([x, y])
                };
                v.position = mix(v.position, target, w);
            }
        }
        for (part, template) in &self.garden {
            let m = &mut snapshot.drawables[template.id.index()];
            let opacity = g.opacity(*part, dressed);
            if opacity <= 0. {
                continue;
            }
            m.visible = true;
            m.opacity = opacity;
            m.dynamic_flags.vertex_positions_changed = true;
            for v in &mut m.vertices {
                let mut p = g.place(*part, v.position);
                if *part == Part::Bubble && snapshot.mirror_horizontal {
                    // Keep the lettering readable on the right, clear of the mirrored hair.
                    p[0] = -p[0];
                }
                if let Part::Hand(side) = *part {
                    let scale = if dressed { STAGE_SCALE } else { 1. };
                    let [x, y] = v.position;
                    let start = at(
                        [x, y],
                        [side * 164. * scale, 475. - 370. * scale],
                        if side < 0. { 2.18 } else { 0.98 },
                        scale,
                    );
                    p = mix(start, p, w);
                }
                v.position = screen(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_visits_settle_and_clear_and_keep_sleeves_proportional() {
        for stage in [Sow, Wait, Water, GardenStage::Watch, Nap, Harvest] {
            for ms in (0..=10000).step_by(25) {
                let g = Garden::new(stage, Duration::from_millis(ms));
                if ms == 0 || ms == 10000 {
                    assert_eq!(g.weight, 0.);
                    assert_eq!(g.opacity(Part::Pot, false), 0.);
                }
                for side in [-1., 1.] {
                    let [a, b, c] = g.arm(side);
                    let len = |p: Point, q: Point| (p[0] - q[0]).hypot(p[1] - q[1]);
                    let upper = len(a, b);
                    let lower = len(b, c);
                    assert!(
                        upper < 170. && lower < 170. && upper + lower < 280.,
                        "{stage:?} {ms} {side} arm {upper} + {lower}"
                    );
                }
            }
        }
    }

    #[test]
    fn short_nap_keeps_hands_seedling_and_knees_still() {
        let nap = |ms| Garden::new(Nap, Duration::from_millis(ms));
        let tired = nap(2100);
        let asleep = nap(3500);
        let inhale = nap(5500);
        assert!((0.35..0.8).contains(&tired.watch.closed));
        for g in [&asleep, &inhale] {
            assert_eq!(g.watch.closed, 1.);
            for part in [
                Part::Knees,
                Part::Pot,
                Part::Left,
                Part::Right,
                Part::Hand(-1.),
                Part::Hand(1.),
            ] {
                assert_eq!(g.place(part, IMPACT), tired.place(part, IMPACT));
            }
            assert_eq!(g.opacity(Part::Can, false), 0.);
        }
        assert!(inhale.opacity(Part::Bubble, false) < asleep.opacity(Part::Bubble, false));
        assert!(inhale.place(Part::Bubble, ROOT)[1] < asleep.place(Part::Bubble, ROOT)[1]);
        let dy = inhale.head([0., 0.072])[1] - asleep.head([0., 0.072])[1];
        assert!((0.002..=0.004).contains(&dy));
        assert_eq!(nap(9250).watch.closed, 0.);
    }

    #[test]
    fn soil_pats_only_move_the_head_during_sowing() {
        // The pivot isolates the vertical nod from the harvest head tilt.
        let pivot = [0., 0.072];
        for ms in [1890, 2560] {
            let time = Duration::from_millis(ms);
            let sow = Garden::new(Sow, time);
            let water = Garden::new(Water, time);
            let harvest = Garden::new(Harvest, time);
            assert!(sow.pat > 0.99);
            assert!(sow.head(pivot)[1] < -0.068);
            for pose in [water, harvest] {
                assert_eq!(pose.pat, 0.);
                assert!(
                    (pose.head(pivot)[1] + (44. + 19. * pose.lean + pose.breath) * 0.001).abs()
                        < 1e-6
                );
            }
        }
    }

    #[test]
    fn leaf_returns_to_rest_and_splash_follows_impact() {
        for t in [1030, 1140, 1250, 1310, 1900] {
            let g = Garden::new(Water, Duration::from_millis(t + 900));
            assert_eq!(g.place(Part::Splash, [0.; 2]), g.place(Part::Right, IMPACT));
            assert_eq!(g.place(Part::Pot, ROOT), ROOT);
            if t == 1310 {
                assert!(g.bend > 0.1);
            }
            if t == 1900 {
                assert_eq!(g.bend, 0.);
                assert_eq!(angle(g.pour), angle(0.));
            }
        }
    }
}

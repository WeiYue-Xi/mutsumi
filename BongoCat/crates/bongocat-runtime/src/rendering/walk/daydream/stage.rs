//! The costume is a second set of skinned meshes. Both outfits keep the same
//! buffers for the lifetime of the model, even across a mid-stride change.
use super::*;
use bongocat_render::{RenderResources, TextureAsset, Vertex};
use std::path::Path;

pub(in crate::rendering::walk) struct Stage {
    face: DrawableId,
    clip: DrawableId,
    uniform: Vec<DrawableId>,
    front: Vec<(Part, DrawableSnapshot)>,
    profile: profile::Profile,
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Dress,
    Leg(f32),
    Sleeve(f32, bool),
    Palm(f32),
    Bonnet,
    Pin,
}

pub(in crate::rendering::walk) struct Anchor {
    chin: [f32; 2],
    pin: [f32; 2],
}

// The UVs below belong to one pair of atlases. Never partially activate a
// costume, or bind a different file that happens to have the same name.
fn atlas(name: &str, id: TextureId, size: u64, expected: u32) -> Option<TextureAsset> {
    let load = |root: &Path| {
        let path = root.join("stage").join(name);
        if path.metadata().ok()?.len() != size {
            return None;
        }
        let data = std::fs::read(&path).ok()?;
        let sum = data.iter().fold(0x811c9dc5_u32, |sum, &byte| {
            (sum ^ u32::from(byte)).wrapping_mul(16_777_619)
        });
        (sum == expected).then_some(TextureAsset {
            id,
            path,
            width: 1536,
            height: 1024,
        })
    };
    let asset = std::env::current_exe().ok().and_then(|p| load(p.parent()?));
    #[cfg(debug_assertions)]
    let asset = asset.or_else(|| {
        load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/live2d/mutsumi"))
    });
    asset
}

// Grid rows are joints for the skirt, elbow and knee. The transparent
// gutters prevent neighbouring sprites bleeding into the mip levels.
fn panel(
    texture: TextureId,
    order: i32,
    [x, y, w, h]: [f32; 4],
    rows: u16,
    position: impl Fn(f32, f32) -> [f32; 2],
) -> DrawableSnapshot {
    let mut m = props::mesh(0, texture, order, [0; 3]);
    m.multiply_color = [1.; 4];
    m.dynamic_flags.visibility_changed = true;
    for row in 0..=rows {
        let t = f32::from(row) / f32::from(rows);
        for col in 0..=4 {
            let u = col as f32 / 4.;
            let k = m.vertices.len() as u16;
            m.vertices.push(Vertex {
                position: position(u, t),
                uv: [(x + w * u) / 1536., 1. - (y + h * t) / 1024.],
            });
            if row > 0 && col > 0 {
                m.indices.extend([k - 6, k - 5, k, k - 6, k, k - 1]);
            }
        }
    }
    m
}

fn side_view(start: usize, clothes: TextureId, side: TextureId) -> profile::Profile {
    // The same hip and sole coordinates as the uniform profile
    // let both use the two-bone leg solver and alternate planted feet.
    let leg = || {
        panel(clothes, 0, [834., 560., 172., 450.], 32, |u, t| {
            [721. + u * 119., 624. + t * 297.]
        })
    };
    let arm = || {
        panel(side, 0, [1130., 356., 220., 530.], 6, |u, t| {
            [747. + u * 116., 438. + t * 265.]
        })
    };
    let body = panel(side, 0, [245., 0., 596., 1024.], 30, |u, t| {
        // The profile drawing has a taller bodice than the front rig.
        // Match the chin and hem heights through the turn.
        let width = 470. - 155. * smooth(((t - 0.42) / 0.42).clamp(0., 1.));
        [
            796. + (u - 0.42) * width,
            30. + 800. * t.min(0.5) + 600. * (t - 0.5).max(0.),
        ]
    });
    let mut layers = [leg(), arm(), leg(), body, arm()];
    for (i, part) in layers.iter_mut().enumerate() {
        part.id = DrawableId::new(start + i);
        part.render_order = i as i32;
        if i < 2 {
            part.multiply_color = [0.74, 0.74, 0.78, 1.];
        }
    }
    profile::Profile::from_layers(layers, 470.)
}

impl Stage {
    pub(super) fn part(&self, id: DrawableId) -> Option<Part> {
        self.front
            .iter()
            .find(|(_, m)| m.id == id)
            .map(|(part, _)| *part)
    }

    pub(in crate::rendering::walk) fn seated_point(
        &self,
        id: DrawableId,
        [x, y]: [f32; 2],
        time: f32,
    ) -> [f32; 2] {
        let Some((part, _)) = self.front.iter().find(|(_, m)| m.id == id) else {
            return [x, y];
        };
        // Stage vertices already include the bonnet's uniform scale.
        let point = [x / STAGE_SCALE, (y + 0.475) / STAGE_SCALE - 0.475];
        let [u, v] = match *part {
            Part::Leg(side) => rig::seated_leg(point, side, time),
            Part::Dress => rig::seated_skirt(point),
            _ => return [x, y],
        };
        [u * STAGE_SCALE, (v + 0.475) * STAGE_SCALE - 0.475]
    }

    pub(in crate::rendering::walk) fn prepare(
        model: &Live2dModel,
        snapshot: &RenderSnapshot,
        resources: &mut Arc<RenderResources>,
        dream: &Daydream,
    ) -> Option<Self> {
        let index = resources.textures.len();
        let clothes = TextureId::new(index);
        let side_texture = TextureId::new(index + 1);
        let assets = [
            atlas("parts.png", clothes, 1_637_381, 0xcdf9d1b5)?,
            atlas("profile.png", side_texture, 1_472_339, 0xa936c9bf)?,
        ];
        let face = model.drawable_id("face_base")?;
        let clip = model.drawable_id("hair_clip")?;
        let mut uniform = [
            "torso",
            "ribbon",
            "skirt",
            "legs",
            "arm_R",
            "arm_L",
            "hair_clip",
        ]
        .map(|name| model.drawable_id(name))
        .into_iter()
        .collect::<Option<Vec<_>>>()?;
        uniform.extend(dream.hands.sleeves.iter().flatten().map(|m| m.id));
        let mut front = Vec::new();
        front.push((
            Part::Dress,
            panel(clothes, 6, [170., 8., 514., 520.], 28, |u, t| {
                // Broaden the yoke to overlap the sleeve caps beneath the lace.
                let width = 0.385 - 0.042 * smooth(((t - 0.17) / 0.34).clamp(0., 1.));
                [(u - 0.5) * width, 0.104 - t * 0.383]
            }),
        ));
        for (name, side) in [("arm_R", -1.), ("arm_L", 1.)] {
            front.push((
                Part::Leg(side),
                panel(clothes, 2, [554., 559., 130., 454.], 24, |u, t| {
                    [side * (0.05 + (u - 0.5) * 0.095), -0.180 - t * 0.302]
                }),
            ));
            let id = model.drawable_id(name)?;
            let arm = snapshot.drawables.iter().find(|m| m.id == id)?;
            let palm = hands::clip_sleeve(arm, side, hands::CUFF, false)?;
            front.push((Part::Palm(side), palm));
            // The seam cuts through the elbow ruffle. Keep the shoulder
            // behind the collar and let the wrist cross the guitar body.
            for (distal, top, height) in [(false, 564., 185.), (true, 749., 245.)] {
                let mesh = panel(
                    clothes,
                    if distal { 7 } else { 5 },
                    [148., top, 258., height],
                    16,
                    |u, t| {
                        let length = (top + height * t - 574.) / 410. * 0.188 - 0.026;
                        let width = (u - 0.5) * 0.126 - 0.004;
                        [
                            side * (0.074 + 0.56 * length + 0.83 * width),
                            0.04 - 0.83 * length + 0.56 * width,
                        ]
                    },
                );
                front.push((Part::Sleeve(side, distal), mesh));
            }
        }
        front.push((
            Part::Bonnet,
            panel(clothes, 23, [837., 44., 572., 402.], 4, |u, t| {
                [(u - 0.5) * 0.478, 0.485 - t * 0.273]
            }),
        ));
        front.push((
            Part::Pin,
            panel(clothes, 24, [1190., 723., 184., 52.], 1, |u, t| {
                let x = (u - 0.5) * 0.05;
                [x - 0.035, -0.003 + x * 0.35 - (t - 0.5) * 0.016]
            }),
        ));
        let start = snapshot.drawables.len();
        for (i, (_, m)) in front.iter_mut().enumerate() {
            m.id = DrawableId::new(start + i);
            m.dynamic_flags.visibility_changed = true;
        }
        let profile = side_view(start + front.len(), clothes, side_texture);
        Arc::make_mut(resources).textures.extend(assets);
        Some(Self {
            face,
            clip,
            uniform,
            front,
            profile,
        })
    }

    pub(in crate::rendering::walk) fn anchor(&self, snapshot: &RenderSnapshot) -> Anchor {
        let bounds = |id| {
            let mesh = snapshot
                .drawables
                .iter()
                .find(|m| m.id == id)
                .expect("bound head mesh");
            let mut lo = [f32::INFINITY; 2];
            let mut hi = [f32::NEG_INFINITY; 2];
            for v in &mesh.vertices {
                for i in 0..2 {
                    lo[i] = lo[i].min(v.position[i]);
                    hi[i] = hi[i].max(v.position[i]);
                }
            }
            [(lo[0] + hi[0]) * 0.5, lo[1], (lo[1] + hi[1]) * 0.5]
        };
        let [x, y, _] = bounds(self.face);
        let [px, _, py] = bounds(self.clip);
        Anchor {
            chin: [x, y],
            pin: [px, py],
        }
    }

    pub(in crate::rendering::walk) fn append(
        &self,
        snapshot: &mut RenderSnapshot,
        anchor: Option<Anchor>,
        pose: Option<&Pose>,
        rest: Option<IdlePose>,
        seated: bool,
    ) {
        let start = snapshot.drawables.len();
        snapshot
            .drawables
            .extend(self.front.iter().map(|(_, m)| m.clone()));
        let Some(anchor) = anchor else {
            self.profile.hide(snapshot);
            return;
        };
        if let Some(p) = pose
            && let Some(step) = &p.profile
        {
            self.profile.draw(snapshot, step, p.look.signum());
            return;
        }
        for m in &mut snapshot.drawables[..start] {
            if self.uniform.contains(&m.id) {
                m.visible = false;
                m.dynamic_flags.visibility_changed = true;
            }
        }
        let playing = rest.and_then(guitar::Playing::for_pose);
        let sip = rest.and_then(juice::Sip::from_pose);
        let lean = rest.map(|p| Lean::at(p.elapsed()));
        let weight = sip.as_ref().map_or_else(
            || {
                playing
                    .as_ref()
                    .map_or_else(|| lean.as_ref().map_or(0., |l| l.weight), |g| g.weight)
            },
            |s| s.weight,
        );
        let support = hands::Support::new(seated.then_some(STAGE_SCALE), weight);
        let desk = matches!(rest, Some(IdlePose::Desk(_)));
        let hug = playing.as_ref().and_then(|g| g.hug);
        for ((part, _), mesh) in self.front.iter().zip(&mut snapshot.drawables[start..]) {
            mesh.visible = true;
            mesh.dynamic_flags.vertex_positions_changed = true;
            match *part {
                Part::Palm(_) if seated || hands::turned(weight) => mesh.visible = false,
                Part::Leg(_) if desk => {
                    mesh.opacity = smooth(((1. - weight) * 5.).clamp(0., 1.));
                    mesh.visible = mesh.opacity > 0.;
                }
                Part::Sleeve(side, true) if hands::turned(weight) && hug.is_some() => {
                    mesh.render_order = hug::sleeve_order(side);
                }
                Part::Sleeve(side, true)
                    if support.is_some()
                        || (hands::turned(weight) && (desk || sip.is_some() || side < 0.)) =>
                {
                    mesh.render_order = guitar::HANDS + 8;
                }
                _ => {}
            }
            for v in &mut mesh.vertices {
                let [x, y] = v.position;
                v.position = match *part {
                    Part::Bonnet | Part::Pin => {
                        let [cx, cy] = if matches!(part, Part::Bonnet) {
                            anchor.chin
                        } else {
                            anchor.pin
                        };
                        let start = [x + cx, y + cy];
                        let [u, w] = start;
                        let target = if let Some(s) = &sip {
                            s.head(u, w)
                        } else if let Some(g) = &playing {
                            g.head(u, w)
                        } else if let Some(l) = &lean {
                            l.head(u * 1.19, (w - 0.08) * 1.19)
                        } else {
                            start
                        };
                        std::array::from_fn(|i| start[i] + weight * (target[i] - start[i]))
                    }
                    Part::Palm(side) | Part::Sleeve(side, _) => hands::sleeve_point(
                        [x, y],
                        side,
                        weight,
                        playing.as_ref(),
                        sip.as_ref(),
                        support,
                    ),
                    Part::Dress if desk => {
                        let [u, w] = leaning_torso(x, y);
                        [x + weight * (u - x), (y + weight * (w - y)).max(-0.475)]
                    }
                    Part::Leg(_) if desk => [x, (y - 0.328 * weight).max(-0.475)],
                    Part::Dress | Part::Leg(_) => {
                        hug.map_or([x, y], |h| h.lap([x, y], matches!(part, Part::Leg(_))))
                    }
                };
                if let Some(p) = pose {
                    v.position = walk_point(*part, v.position, p);
                }
            }
        }
        // Make room for the bonnet without changing the window or the sole line.
        let scale = if desk {
            STAGE_SCALE + (1. - STAGE_SCALE) * weight
        } else {
            STAGE_SCALE
        };
        for m in &mut snapshot.drawables {
            if !m.visible {
                continue;
            }
            m.dynamic_flags.vertex_positions_changed = true;
            for v in &mut m.vertices {
                v.position[0] *= scale;
                v.position[1] = (v.position[1] + 0.475) * scale - 0.475;
            }
        }
        self.profile.hide(snapshot);
    }
}

fn walk_point(part: Part, [mut x, mut y]: [f32; 2], p: &Pose) -> [f32; 2] {
    let turn = p.turn;
    match part {
        Part::Leg(side) => return p.leg([x, y], side > 0., turn),
        Part::Palm(side) | Part::Sleeve(side, _) => {
            let (s, c) = (p.swing * 0.17 - side * turn * 0.48).sin_cos();
            let pivot = side * 0.074;
            (x, y) = (
                pivot + c * (x - pivot) - s * (y - 0.039),
                0.039 + s * (x - pivot) + c * (y - 0.039),
            );
        }
        Part::Dress => [x, y] = p.skirt([x, y]),
        _ => {}
    }
    [x * (1. - 0.14 * turn) + p.sway, y - p.dip]
}

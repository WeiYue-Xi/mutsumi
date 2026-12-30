//! The supplied Mutsumi export has no walk parameters. Its single legs
//! ArtMesh contains two disconnected islands, each with a rigid shoe.

use super::*;

pub(in crate::rendering) struct WalkRig {
    profile: Option<profile::Profile>,
    daydream: Option<daydream::Daydream>,
    legs: DrawableId,
    torso: DrawableId,
    left_arm: DrawableId,
    right_arm: DrawableId,
    skirt: DrawableId,
    prop: DrawableId,
    hair_back: DrawableId,
    features: Vec<DrawableId>,
    right_leg: Vec<bool>,
    walking: bool,
}

impl WalkRig {
    pub(in crate::rendering) fn supports_daydream(&self) -> bool {
        self.daydream.is_some()
    }

    pub(in crate::rendering) fn bind(
        model: &Live2dModel,
        snapshot: &mut RenderSnapshot,
        resources: &mut Arc<bongocat_render::RenderResources>,
    ) -> Option<Self> {
        // The joint coordinates below belong to this centered 2048 px export.
        // Refuse other layouts and joined legs, even when names happen to match.
        let c = snapshot.canvas;
        if c.width != 2048.0
            || c.height != 2048.0
            || c.pixels_per_unit != 2048.0
            || c.origin_x != 1024.0
            || c.origin_y != 1024.0
        {
            return None;
        }
        model.drawable_id("hair_clip")?;
        model.drawable_id("face_base")?;
        let torso = model.drawable_id("torso")?;
        let legs = model.drawable_id("legs")?;
        let mesh = snapshot.drawables.iter().find(|d| d.id == legs)?;
        // The inner outlines are at x=1024 and x=1026 in the source. Bind
        // once, before animation can carry a foot across the center line.
        let right_leg: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| v.position[0] > 1.0 / 2048.0)
            .collect();
        if !right_leg.contains(&true)
            || !right_leg.contains(&false)
            || mesh.indices.chunks_exact(3).any(|tri| {
                let side = right_leg[usize::from(tri[0])];
                tri[1..].iter().any(|&i| right_leg[usize::from(i)] != side)
            })
        {
            return None;
        }
        let mut rig = Self {
            legs,
            torso,
            // Sides here are in unmirrored screen space.
            left_arm: model.drawable_id("arm_R")?,
            right_arm: model.drawable_id("arm_L")?,
            skirt: model.drawable_id("skirt")?,
            prop: model.drawable_id("prop_cucumber")?,
            hair_back: model.drawable_id("hair_back")?,
            features: [
                "eyebrow_L",
                "eyebrow_R",
                "eyelash_L",
                "eyelash_R",
                "eye_white_L",
                "eye_white_R",
                "pupil_L",
                "pupil_R",
                "mouth",
            ]
            .into_iter()
            .map(|name| model.drawable_id(name))
            .collect::<Option<_>>()?,
            right_leg,
            walking: false,
            daydream: daydream::Daydream::bind(model, snapshot),
            profile: profile::Profile::prepare(snapshot, resources),
        };
        soften_uniform(snapshot, torso);
        if let Some(daydream) = &mut rig.daydream {
            daydream.prepare(snapshot);
        }
        Some(rig)
    }

    pub(in crate::rendering) fn apply(
        &mut self,
        snapshot: &mut RenderSnapshot,
        pose: Option<&Pose>,
        rest: Option<IdlePose>,
    ) {
        soften_uniform(snapshot, self.torso);
        if let Some(daydream) = &self.daydream
            && let Some(t) = rest
        {
            self.walking = true;
            daydream.draw(snapshot, t, self.left_arm, self.right_arm, self.hair_back);
            if let Some(profile) = &self.profile {
                profile.hide(snapshot);
            }
        } else if let Some(profile) = &self.profile
            && let Some(p) = pose
            && let Some(step) = &p.profile
        {
            self.walking = true;
            profile.draw(snapshot, step, p.look.signum());
        } else {
            self.apply_front(snapshot, pose);
            if let Some(profile) = &self.profile {
                profile.hide(snapshot);
            }
        }
        if let Some(daydream) = &self.daydream {
            daydream.append(snapshot, rest);
        }
    }

    fn apply_front(&mut self, snapshot: &mut RenderSnapshot, pose: Option<&Pose>) {
        // Each snapshot is freshly evaluated by Core. The first resting
        // snapshot also needs to replace the GPU's last walking vertices.
        if pose.is_none() && !self.walking {
            return;
        }
        self.walking = pose.is_some();
        for mesh in &mut snapshot.drawables {
            mesh.dynamic_flags.vertex_positions_changed = true;
            let Some(p) = pose else { continue };
            // Gather the arms and feet and lead the turn with the gaze.
            let turn = if self.profile.is_some() { p.turn } else { 0.0 };
            let facing = turn * p.look.signum();
            if mesh.id == self.legs {
                for (v, &right) in mesh.vertices.iter_mut().zip(&self.right_leg) {
                    let foot = if right { &p.right } else { &p.left };
                    // Blend from the hip under the skirt to the ankle. Below
                    // the ankle, translate the entire shoe without stretching.
                    let weight = ((-v.position[1] - 0.23) / 0.17).clamp(0.0, 1.0);
                    let bend = 4.0 * weight * (1.0 - weight) * foot.lift;
                    v.position[0] +=
                        p.sway * (1.0 - weight) + foot.x * weight + p.look * bend * 0.45;
                    v.position[0] += if right { -0.03 } else { 0.03 } * turn;
                    v.position[1] += foot.lift * weight - p.dip * (1.0 - weight);
                }
                continue;
            }
            let shoulder = if mesh.id == self.left_arm {
                Some(-1.0)
            } else if mesh.id == self.right_arm || mesh.id == self.prop {
                Some(1.0)
            } else {
                None
            };
            let rotation = shoulder.map(|side| {
                let (sin, cos) = (p.swing * 0.17 - side * turn * 0.48).sin_cos();
                (side * 0.074, sin, cos)
            });
            let facial_feature = self.features.contains(&mesh.id);
            for v in &mut mesh.vertices {
                let [x, y] = v.position;
                if let Some((pivot, sin, cos)) = rotation {
                    v.position[0] = pivot + cos * (x - pivot) - sin * (y - 0.039);
                    v.position[1] = 0.039 + sin * (x - pivot) + cos * (y - 0.039);
                } else if facial_feature {
                    // Project the eyes, masks, brows and mouth together as the
                    // face turns. Keep the hair clip on its original side.
                    v.position[0] += 0.017 * p.look - 0.065 * x * p.look * p.look;
                    v.position[0] += 0.046 * facing - 0.31 * turn * x;
                } else if mesh.id == self.hair_back {
                    // Let the tips trail the direction of travel, anchoring the crown.
                    let fall = ((0.24 - y) / 0.44).clamp(0.0, 1.0);
                    v.position[0] -= 0.028 * p.look * fall * fall;
                    v.position[0] -= 0.064 * facing * fall;
                } else if mesh.id == self.skirt {
                    let hem = ((-y - 0.09) / 0.17).clamp(0.0, 1.0);
                    v.position[0] -= 0.75 * p.sway * hem;
                    let side = (0.5 + 4.0 * x).clamp(0.0, 1.0);
                    v.position[1] +=
                        0.35 * hem * (p.left.lift * (1.0 - side) + p.right.lift * side);
                }
                v.position[0] *= 1.0 - 0.14 * turn;
                v.position[0] += p.sway;
                v.position[1] -= p.dip;
            }
        }
    }
}

// Apply to the first frame and every fresh Core snapshot before posing.
// The separate side-view walking sheet already has a smooth outline.
fn soften_uniform(snapshot: &mut RenderSnapshot, torso: DrawableId) {
    if let Some(shirt) = snapshot.drawables.iter_mut().find(|mesh| mesh.id == torso) {
        round_side_seams(&mut shirt.vertices);
    }
}

fn round_side_seams(vertices: &mut [bongocat_render::Vertex]) {
    const ATLAS: f32 = 2048.;
    // The uniform occupies 0.863 atlas pixels per source canvas pixel.
    const PACK_SCALE: f32 = 0.863;
    // Only use the control points from this export. Check both seam locations
    // in the atlas, since a repacked model can keep the same vertex count.
    let matches = |i: usize, x: f32, y: f32| {
        let [u, v] = vertices[i].uv;
        (u * ATLAS - x).abs() < 0.5 && ((1. - v) * ATLAS - y).abs() < 0.5
    };
    if vertices.len() != 101 || !matches(27, 1469.6, 1414.3) || !matches(9, 1794., 1438.5) {
        return;
    }
    // Align each pair across the ink stroke so the inset rounds the outline
    // without thinning it. Left/right (outer, inner), atlas row, inset in pixels.
    for (left, right, row, inset) in [
        ([28, 60], [8, 41], 1417., 1.),
        ([27, 59], [9, 42], 1437., 9.),
        ([26, 58], [10, 43], 1454., 5.),
        ([25, 57], [11, 44], 1495., 0.),
    ] {
        let atlas_v = 1. - row / ATLAS;
        for (pair, side) in [(left, -1.), (right, 1.)] {
            for i in pair {
                let v = &mut vertices[i];
                v.position[1] += (atlas_v - v.uv[1]) / PACK_SCALE;
                v.uv[1] = atlas_v;
                v.position[0] -= side * inset / (ATLAS * PACK_SCALE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bongocat_render::Vertex;

    #[test]
    fn uniform_inset_is_symmetric_and_only_affects_the_matching_atlas() {
        let mut shirt = [Vertex {
            position: [0.; 2],
            uv: [0.; 2],
        }; 101];
        shirt[27].uv = [1469.6 / 2048., 1. - 1414.3 / 2048.];
        let unmatched = shirt;
        round_side_seams(&mut shirt);
        assert_eq!(shirt, unmatched);

        shirt[9].uv = [1794. / 2048., 1. - 1438.5 / 2048.];
        round_side_seams(&mut shirt);
        let inset = shirt[27].position[0];
        assert!(inset > shirt[28].position[0] && inset > shirt[26].position[0]);
        assert_eq!(inset, -shirt[9].position[0]);
        assert_eq!(shirt[27].uv[1], shirt[9].uv[1]);
        assert_eq!(shirt[59].position[0], inset);
        assert_eq!(shirt[42].position[0], -inset);
        assert_eq!(shirt[0], unmatched[0]);
        assert_eq!(shirt[15], unmatched[15]);
    }
}

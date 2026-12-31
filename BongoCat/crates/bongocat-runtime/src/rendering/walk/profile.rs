//! Profile walk for the supplied left-facing turnaround. All dimensions below
//! are in sheet pixels except the travel sample and foot targets (canvas units).
use super::*;
use bongocat_render::{
    BlendMode, DrawableDynamicFlags, DrawableSnapshot, RenderResources, TextureAsset, TextureId,
};
use std::path::Path;

mod mesh;

const SCALE: f32 = 930.0;
const CENTER: f32 = 796.0;
const SOLE: f32 = 912.0;
const GROUND: f32 = -0.475;

#[derive(Debug, PartialEq)]
pub(super) struct Step {
    pub(super) near: Foot,
    pub(super) far: Foot,
    bob: f32,
}

impl Step {
    pub(super) fn sample(distance: f64, progress: f64) -> (f32, Option<Self>) {
        // Stay frontal for tiny corrections and use the original turn at both
        // ends. The first and last swings each take half a stride of travel.
        let count = (distance / 0.11).round().max(1.0);
        let travel = progress * count;
        if distance < 0.065 {
            return (0.0, None);
        }
        let turn = travel.min(count - travel) / 0.085;
        if turn < 1.0 {
            return (smooth(turn as f32), None);
        }
        let index = (travel + 0.5).floor();
        let start = (index - 1.0).max(0.0);
        let end = (index + 1.0).min(count);
        let t = ((2.0 * travel - index - start) / (end - start)) as f32;
        let stride = (distance / count) as f32;
        let arch = (4.0 * t * (1.0 - t)).powi(2);
        let moving = Foot {
            x: ((start - travel) as f32 + (end - start) as f32 * smooth(t)) * stride,
            lift: 0.038 * arch * if end - start < 2.0 { 0.7 } else { 1.0 },
        };
        let support = Foot {
            x: (index - travel) as f32 * stride,
            lift: 0.0,
        };
        let (near, far) = if index % 2.0 == 0.0 {
            (moving, support)
        } else {
            (support, moving)
        };
        (
            1.0,
            Some(Self {
                near,
                far,
                bob: 6.0 * (1.0 - arch),
            }),
        )
    }
}

pub(super) struct Profile {
    parts: Vec<DrawableSnapshot>,
    shoulder_y: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Layer {
    FarLeg,
    FarArm,
    NearLeg,
    Body,
    NearArm,
}

use Layer::*;
const ORDER: [Layer; 5] = [FarLeg, FarArm, NearLeg, Body, NearArm];

fn sheet(path: &Path, id: TextureId) -> Option<TextureAsset> {
    // Only the original sheet matches these UVs. A different or incomplete
    // companion file must leave the ordinary Live2D rig usable.
    if path.metadata().ok()?.len() != 1_175_844 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let checksum = bytes.iter().fold(0x811c9dc5_u32, |sum, &byte| {
        (sum ^ u32::from(byte)).wrapping_mul(16_777_619)
    });
    (checksum == 0xf94b99ce).then(|| TextureAsset {
        id,
        path: path.to_owned(),
        width: 1672,
        height: 941,
    })
}

impl Profile {
    pub(super) fn from_layers(parts: [DrawableSnapshot; 5], shoulder_y: f32) -> Self {
        Self {
            parts: parts.into(),
            shoulder_y,
        }
    }

    pub(super) fn prepare(
        snapshot: &mut RenderSnapshot,
        resources: &mut Arc<RenderResources>,
    ) -> Option<Self> {
        let texture = TextureId::new(resources.textures.len());
        let path = std::env::current_exe()
            .ok()?
            .with_file_name("mutsumi-turnaround.png");
        let asset = sheet(&path, texture);
        #[cfg(debug_assertions)]
        let asset = asset.or_else(|| {
            sheet(
                &Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../assets/live2d/mutsumi/mutsumi-turnaround.png"),
                texture,
            )
        });
        let asset = asset?;
        Arc::make_mut(resources).textures.push(asset);
        let mut parts = Vec::new();
        // Draw the distant limbs behind the uniform, darkening them slightly.
        for (i, layer) in ORDER.into_iter().enumerate() {
            let shade = if matches!(layer, FarLeg | FarArm) {
                0.77
            } else {
                1.0
            };
            let mut part = DrawableSnapshot {
                id: DrawableId::new(snapshot.drawables.len() + i),
                dynamic_flags: DrawableDynamicFlags::default(),
                render_order: i as i32,
                visible: false,
                texture_id: texture,
                opacity: 1.0,
                blend_mode: BlendMode::Normal,
                double_sided: true,
                inverted_mask: false,
                multiply_color: [shade, shade, shade, 1.0],
                screen_color: [0.0; 4],
                masks: Vec::new(),
                vertices: Vec::new(),
                indices: Vec::new(),
            };
            match layer {
                FarLeg | NearLeg => mesh::strip(&mut part, mesh::LEG),
                FarArm | NearArm => mesh::strip(&mut part, mesh::ARM),
                Body => {
                    mesh::strip(&mut part, mesh::BODY);
                    mesh::details(&mut part);
                }
            }
            parts.push(part);
        }
        let profile = Self {
            parts,
            shoulder_y: 410.,
        };
        profile.hide(snapshot);
        Some(profile)
    }

    pub(super) fn hide(&self, snapshot: &mut RenderSnapshot) {
        snapshot.drawables.extend_from_slice(&self.parts);
    }

    pub(super) fn draw(&self, snapshot: &mut RenderSnapshot, step: &Step, direction: f32) {
        for part in &mut snapshot.drawables {
            part.visible = false;
            part.dynamic_flags.visibility_changed = true;
        }
        let swing = ((step.near.x - step.far.x) * 3.55).clamp(-0.45, 0.45);
        let (sin, cos) = swing.sin_cos();
        let near = Leg::new(step.near, step.bob);
        let far = Leg::new(step.far, step.bob);
        for (layer, mut part) in ORDER.into_iter().zip(self.parts.iter().cloned()) {
            part.visible = true;
            part.dynamic_flags.visibility_changed = true;
            part.dynamic_flags.vertex_positions_changed = true;
            let sin = if layer == FarArm { sin } else { -sin };
            for v in &mut part.vertices {
                let [x, y] = v.position;
                let [x, y] = match layer {
                    NearLeg => near.position(x, y),
                    FarLeg => far.position(x, y),
                    NearArm | FarArm => [
                        805.0 + cos * (x - 805.0) - sin * (y - self.shoulder_y),
                        self.shoulder_y
                            + sin * (x - 805.0)
                            + cos * (y - self.shoulder_y)
                            + step.bob,
                    ],
                    Body => {
                        let hair = ((x - 844.0) / 35.0).clamp(0.0, 1.0)
                            * ((y - 225.0) / 385.0).clamp(0.0, 1.0).powi(2);
                        let hem = ((y - 540.0) / 125.0).clamp(0.0, 1.0);
                        [
                            x + hair * (14.0 + 16.0 * swing) + hem * 4.0,
                            y + step.bob - hem * (788.0 - x).max(0.0) * 0.06,
                        ]
                    }
                };
                v.position = [
                    direction * (CENTER - x) / SCALE,
                    GROUND + (SOLE - y) / SCALE,
                ];
            }
            snapshot.drawables.push(part);
        }
    }
}

#[cfg(test)]
#[test]
fn ignores_absent_and_mismatched_profile_art() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mutsumi-turnaround.png");
    let id = TextureId::new(1);
    assert!(sheet(&path, id).is_none());
    std::fs::File::create(&path)
        .unwrap()
        .set_len(1_175_844)
        .unwrap();
    assert!(sheet(&path, id).is_none());
}

// Two bones from the hip under the skirt to the ankle. The knee folds toward
// the toe. The whole shoe translates rigidly with the ankle below the sock.
struct Leg {
    hip: [f32; 2],
    knee: [f32; 2],
    ankle: [f32; 2],
}

impl Leg {
    fn new(foot: Foot, bob: f32) -> Self {
        let dx = -foot.x * SCALE;
        let lift = foot.lift * SCALE;
        let dy = 230.0 - lift - bob;
        let length = dx.hypot(dy);
        let bend = (115.0_f32.powi(2) - (0.5 * length).powi(2)).max(0.0).sqrt();
        Self {
            hip: [0.0, bob],
            knee: [
                dx * 0.5 - bend * dy / length,
                (bob - lift) * 0.5 + bend * dx / length,
            ],
            ankle: [dx, -lift],
        }
    }

    fn position(&self, x: f32, y: f32) -> [f32; 2] {
        let t = ((y - 610.0) / 115.0).clamp(0.0, 2.0);
        let (a, b, w) = if t < 1.0 {
            (self.hip, self.knee, t)
        } else {
            (self.knee, self.ankle, t - 1.0)
        };
        // Round the join over the three rows nearest the knee.
        let w = if t < 1.0 {
            w + 0.65 * w.powi(3) * (1.0 - w)
        } else {
            w - 0.65 * (1.0 - w).powi(3) * w
        };
        [x + a[0] + (b[0] - a[0]) * w, y + a[1] + (b[1] - a[1]) * w]
    }
}

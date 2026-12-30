//! Small coloured meshes on the same atlas as the face. The ink outline,
//! petal fills and desk edge keep a fixed topology across all poses.
use super::*;
use bongocat_render::{BlendMode, DrawableDynamicFlags, Vertex};
use std::f32::consts::TAU;

pub(super) const DESK: i32 = 100;
pub(super) const FLOWER: i32 = 120;
pub(super) const CAPTION: i32 = 130;
pub(super) const LETTERS: i32 = CAPTION + 2;

// The thought bubble grows from the dot nearest the head. Its local origin
// is the centre of the lettering, not the pivot of the swaying flower.
pub(super) fn caption_weight(elapsed: Duration) -> f32 {
    let remaining = crate::DAYDREAM_DURATION.saturating_sub(elapsed);
    smooth(((elapsed.min(remaining).as_secs_f32() - 0.32) / 0.18).clamp(0.0, 1.0))
}

pub(super) fn caption_position([x, y]: [f32; 2], weight: f32, mirror: bool) -> [f32; 2] {
    // Counter the renderer's final reflection locally so "saki" reads left
    // to right on either side of the flower.
    let scale = 0.55 + 0.45 * weight;
    let dx = if mirror { -x } else { x };
    [-0.152 + dx * scale, 0.246 + (0.137 + y) * scale]
}

pub(super) fn mesh(id: usize, texture: TextureId, order: i32, color: [u8; 3]) -> DrawableSnapshot {
    let [r, g, b] = color.map(|c| f32::from(c) / 255.0);
    DrawableSnapshot {
        id: DrawableId::new(id),
        dynamic_flags: DrawableDynamicFlags::default(),
        render_order: order,
        visible: false,
        texture_id: texture,
        opacity: 1.0,
        blend_mode: BlendMode::Normal,
        double_sided: true,
        inverted_mask: false,
        multiply_color: [0.0, 0.0, 0.0, 1.0],
        screen_color: [r, g, b, 0.0],
        masks: Vec::new(),
        vertices: Vec::new(),
        indices: Vec::new(),
    }
}

pub(super) fn build(first: usize, texture: TextureId) -> Vec<DrawableSnapshot> {
    let mut parts = Vec::new();
    let mut layer = |order, color: [u8; 3], draw: fn(&mut DrawableSnapshot)| {
        let mut part = mesh(first + parts.len(), texture, order, color);
        draw(&mut part);
        parts.push(part);
    };

    layer(DESK, [76, 48, 45], |m| {
        oval(m, [0., -0.45], [0.283, 0.028], 0., 0.208)
    });
    layer(DESK + 1, [171, 103, 76], |m| {
        oval(m, [0., -0.45], [0.277, 0.022], 0., 0.21)
    });
    layer(DESK + 2, [241, 191, 140], |m| {
        oval(m, [0., -0.442], [0.277, 0.014], 0., 0.21)
    });
    layer(DESK + 3, [204, 141, 105], |m| {
        oval(m, [0., -0.446], [0.133, 0.009], 0., 0.)
    });
    layer(DESK + 4, [255, 225, 171], |m| {
        oval(m, [-0.196, -0.441], [0.047, 0.003], 0., 0.);
        oval(m, [0.218, -0.442], [0.024, 0.003], 0., 0.);
    });
    layer(FLOWER, [73, 86, 49], |m| {
        oval(m, [0., 0.487], [0.008, 0.047], -0.15, 0.);
        oval(m, [-0.019, 0.477], [0.029, 0.013], -0.52, 0.);
        oval(m, [0.021, 0.485], [0.026, 0.012], 0.49, 0.);
    });
    layer(FLOWER + 1, [151, 186, 100], |m| {
        oval(m, [0., 0.487], [0.003, 0.044], -0.15, 0.);
        oval(m, [-0.019, 0.477], [0.024, 0.008], -0.52, 0.);
        oval(m, [0.021, 0.485], [0.021, 0.007], 0.49, 0.);
    });
    layer(FLOWER + 2, [122, 78, 40], |m| petals(m, 0.033, 0.038));
    layer(FLOWER + 3, [245, 176, 72], |m| petals(m, 0.029, 0.034));
    layer(FLOWER + 4, [255, 221, 119], |m| petals(m, 0.026, 0.031));
    layer(FLOWER + 5, [183, 105, 32], |m| {
        oval(m, [0.007, 0.534], [0.025, 0.025], 0., 0.)
    });
    layer(FLOWER + 6, [255, 244, 180], |m| {
        oval(m, [0.007, 0.534], [0.021, 0.021], 0., 0.)
    });
    layer(FLOWER + 7, [226, 151, 42], |m| {
        oval(m, [0.007, 0.534], [0.011, 0.011], 0., 0.)
    });
    layer(CAPTION, [65, 76, 60], |m| bubble(m, 0.0));
    layer(CAPTION + 1, [255, 253, 238], |m| bubble(m, 0.005));
    layer(LETTERS, [57, 60, 48], saki);
    parts
}

fn bubble(m: &mut DrawableSnapshot, inset: f32) {
    oval(m, [0., 0.], [0.146 - inset, 0.066 - inset], 0., 0.08);
    for (x, y, r) in [(0.019, -0.094, 0.019), (0.044, -0.129, 0.012)] {
        oval(m, [x, y], [r - inset; 2], 0., 0.);
    }
}

// Fixed lowercase lettering in thousandths of the canvas. Short round-ended
// strokes keep the caption independent of installed fonts and UI scaling.
fn saki(m: &mut DrawableSnapshot) {
    let mut stroke = |points: &[[i16; 2]]| {
        for pair in points.windows(2) {
            let [x, y] = pair[0].map(f32::from);
            let [u, v] = pair[1].map(f32::from);
            let half = (u - x).hypot(v - y) * 0.0005;
            oval(
                m,
                [(x + u) * 0.0005, (y + v) * 0.0005],
                [half + 0.0055, 0.0055],
                (v - y).atan2(u - x),
                half,
            );
        }
    };
    stroke(&[
        [-55, 10],
        [-63, 14],
        [-76, 14],
        [-85, 10],
        [-87, 4],
        [-84, -2],
        [-77, -5],
        [-63, -8],
        [-56, -11],
        [-53, -17],
        [-56, -24],
        [-65, -28],
        [-79, -28],
        [-88, -23],
    ]);
    stroke(&[[5, 13], [5, -28]]);
    stroke(&[
        [5, 0],
        [0, 9],
        [-9, 14],
        [-19, 14],
        [-28, 9],
        [-33, 0],
        [-33, -14],
        [-28, -23],
        [-19, -28],
        [-9, -28],
        [0, -23],
        [5, -14],
    ]);
    stroke(&[[29, 34], [29, -28]]);
    stroke(&[[30, -11], [61, 14]]);
    stroke(&[[42, -2], [63, -28]]);
    stroke(&[[85, 13], [85, -28]]);
    oval(m, [0.085, 0.032], [0.007; 2], 0., 0.);
}

fn petals(m: &mut DrawableSnapshot, width: f32, height: f32) {
    for i in 0..5 {
        let angle = i as f32 * TAU / 5.0 - 0.24;
        let (sin, cos) = angle.sin_cos();
        oval(
            m,
            [0.007 - 0.037 * sin, 0.534 + 0.037 * cos],
            [width, height],
            angle,
            0.,
        );
    }
}

pub(super) fn oval(
    m: &mut DrawableSnapshot,
    center: [f32; 2],
    radii: [f32; 2],
    angle: f32,
    flat: f32,
) {
    let first = m.vertices.len() as u16;
    let (sin, cos) = angle.sin_cos();
    // Stroke caps are only a few pixels across at desktop scale.
    let segments = if m.render_order >= LETTERS { 12 } else { 32 };
    for i in 0..segments {
        let (s, c) = (i as f32 * TAU / f32::from(segments)).sin_cos();
        let x = (radii[0] - flat) * c + flat * c.signum();
        let y = radii[1] * s;
        m.vertices.push(Vertex {
            position: [center[0] + cos * x - sin * y, center[1] + sin * x + cos * y],
            // Opaque interior of face_base on the matching 2048px atlas.
            uv: [0.6, 0.58],
        });
        if i >= 2 {
            m.indices.extend([first, first + i - 1, first + i]);
        }
    }
}

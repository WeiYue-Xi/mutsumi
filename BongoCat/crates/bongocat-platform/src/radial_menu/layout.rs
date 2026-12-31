//! Keep the character fixed. Size each fan against the space on its open
//! side, including the hover glow and shadow at both ends of every arc.
use super::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub(super) struct Row {
    count: usize,
    radius: f32,
    start: f32,
    sweep: f32,
}

pub(super) struct Layout {
    pub(super) origin: POINT,
    pub(super) side: i32,
    pub(super) scale: f32,
    pub(super) center: (f32, f32),
    pub(super) rows: Vec<Row>,
}

impl Layout {
    pub(super) fn fit(pet: RECT, work: RECT, dpi: u32, count: usize) -> Self {
        let x = (pet.left + (pet.right - pet.left) / 2).clamp(work.left, work.right);
        let y = (pet.top + (pet.bottom - pet.top) / 2).clamp(work.top, work.bottom);
        let (left, right) = (x - work.left, work.right - x);
        let (top, bottom) = (y - work.top, work.bottom - y);
        let span = (left + right).min(top + bottom);
        let scale = (dpi.max(96) as f32 / 96.).min(span as f32 / 432.);
        let size = (pet.right - pet.left).max(pet.bottom - pet.top) as f32;
        let radius = (size * 0.46 + 34. * scale).clamp(166. * scale, 204. * scale);
        let half = (radius + 50. * scale).ceil() as i32;
        let dx = left.min(right);
        let dy = top.min(bottom);
        if dx.min(dy) >= half
            && pet.left > work.left
            && pet.right < work.right
            && pet.top > work.top
            && pet.bottom < work.bottom
        {
            return Self {
                origin: POINT {
                    x: x - half,
                    y: y - half,
                },
                side: 2 * half,
                scale,
                center: (half as f32, half as f32),
                rows: vec![Row {
                    count,
                    radius,
                    start: -FRAC_PI_2,
                    sweep: TAU,
                }],
            };
        }

        // Aim away from the closest edge. If the adjacent edge would
        // squeeze the buttons too much, use the inward quadrant instead.
        let vertical = dy <= dx;
        let room = if vertical {
            dx.min(top.max(bottom))
        } else {
            dy.min(left.max(right))
        }
        .min(span / 2);
        let inner = (radius / scale).max(182.);
        let edge_extent = inner + if count > 6 { 94. } else { 0. } + 50.;
        let edge_scale = scale.min(room as f32 / edge_extent);
        let corner_inner = inner.max(202.);
        let corner_extent = corner_inner + if count > 6 { 188. } else { 94. } + 50.;
        let corner_room = left.max(right).min(top.max(bottom));
        let corner_scale = scale.min(corner_room as f32 / corner_extent);
        let corner = edge_scale < corner_scale * 0.86;
        let (scale, radius, extent) = if corner {
            (corner_scale, corner_inner, corner_extent)
        } else {
            (edge_scale, inner, edge_extent)
        };
        let reach = ((extent * scale).ceil() as i32).min(if corner { corner_room } else { room });
        let side = if corner { reach } else { 2 * reach };
        let toward_right = left <= right;
        let toward_bottom = top <= bottom;
        let origin = POINT {
            x: (if vertical && !corner {
                x - reach
            } else if toward_right {
                x
            } else {
                x - side
            })
            .clamp(work.left, work.right - side),
            y: (if !vertical && !corner {
                y - reach
            } else if toward_bottom {
                y
            } else {
                y - side
            })
            .clamp(work.top, work.bottom - side),
        };
        let horizontal_axis = if toward_right { 0. } else { PI };
        let vertical_axis = if toward_bottom { FRAC_PI_2 } else { -FRAC_PI_2 };
        let axis = if corner {
            if toward_right {
                vertical_axis / 2.
            } else {
                PI - vertical_axis / 2.
            }
        } else if vertical {
            vertical_axis
        } else {
            horizontal_axis
        };
        let mut rows = Vec::with_capacity(3);
        let mut add = |n: usize, degrees: f32| {
            let half_angle = degrees.to_radians();
            rows.push(Row {
                count: n,
                radius: (radius + rows.len() as f32 * 94.) * scale,
                start: axis - half_angle,
                sweep: 2. * half_angle,
            });
        };
        match (corner, count) {
            (true, 0..=6) => {
                add(count / 2, 29.);
                add(count.div_ceil(2), 32.);
            }
            (true, _) => {
                add(3, 29.);
                add((count - 3) / 2, 32.);
                add((count - 3).div_ceil(2), 34.);
            }
            (false, 0..=6) => add(count, 73.),
            (false, _) => {
                add(count / 2, 73.);
                add(count.div_ceil(2), 78.);
            }
        }
        Self {
            origin,
            side,
            scale,
            center: ((x - origin.x) as f32, (y - origin.y) as f32),
            rows,
        }
    }

    pub(super) fn point(&self, mut index: usize, progress: f32) -> (f32, f32) {
        for row in &self.rows {
            if index < row.count {
                let intervals = if row.sweep == TAU {
                    row.count
                } else {
                    row.count - 1
                };
                return row.point(
                    self.center,
                    index as f32 / intervals.max(1) as f32,
                    progress,
                );
            }
            index -= row.count;
        }
        unreachable!("button index outside the menu")
    }
}

impl Row {
    pub(super) fn point(&self, (x, y): (f32, f32), fraction: f32, progress: f32) -> (f32, f32) {
        let angle = self.start + self.sweep * fraction;
        let travel = if self.sweep == TAU && self.count < 12 {
            0.16
        } else {
            0.06
        };
        let r = self.radius * (1. - travel * (1. - progress));
        (x + angle.cos() * r, y + angle.sin() * r)
    }
}

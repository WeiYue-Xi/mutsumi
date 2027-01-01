//! Paint into a premultiplied BGRA DIB. GDI draws only the opaque label
//! interiors, so antialiased edges and the transparent center stay intact.
use super::*;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

pub(super) struct Surface {
    pub(super) dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u8,
    side: i32,
}

impl Surface {
    pub(super) fn new(side: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: this top-down 32-bit section has a four-byte aligned stride.
        // The memory DC selects only this bitmap until Drop restores its original.
        unsafe {
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DeleteObject(bitmap.into());
                return Err(windows::core::Error::from_thread());
            }
            let previous = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels: bits.cast(),
                side,
            })
        }
    }

    pub(super) fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: unique borrow of the live section. Flush queued GDI writes
        // before CPU access, and never call GDI with the slice outstanding.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, self.side as usize * self.side as usize * 4)
        }
    }

    fn label(&mut self, item: &Item, x: f32, y: f32, scale: f32, hover: bool) {
        let mut text: Vec<u16> = item.label.encode_utf16().collect();
        let mut rect = RECT {
            left: (x - 28. * scale).round() as i32,
            right: (x + 28. * scale).round() as i32,
            top: (y + 4. * scale).round() as i32,
            bottom: (y + 22. * scale).round() as i32,
        };
        // SAFETY: the DC and UTF-16 buffer are live for all synchronous calls.
        // Restore each selected font before releasing it.
        unsafe {
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, COLORREF(if hover { 0xffffff } else { 0x443524 }));
            let min = (9. * scale).round() as i32;
            for size in (min..=(13. * scale).round() as i32).rev() {
                let font = CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    0,
                    w!("Microsoft YaHei UI"),
                );
                let old = SelectObject(self.dc, font.into());
                let mut extent = SIZE::default();
                let _ = GetTextExtentPoint32W(self.dc, &text, &mut extent);
                let fits = extent.cx <= rect.right - rect.left || size == min;
                if fits {
                    DrawTextW(
                        self.dc,
                        &mut text,
                        &mut rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
                SelectObject(self.dc, old);
                let _ = DeleteObject(font.into());
                if fits {
                    break;
                }
            }
        }
        // TextOut clears the alpha byte on written pixels.
        let side = self.side;
        let bytes = self.bytes();
        for row in rect.top..rect.bottom {
            for col in rect.left..rect.right {
                bytes[((row * side + col) * 4 + 3) as usize] = 255;
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: every handle here belongs to this section and is released once.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub(super) fn color(rgb: u32, alpha: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, alpha);
    p
}

fn icon(action: Action) -> PathBuilder {
    let mut p = PathBuilder::new();
    let line = |p: &mut PathBuilder, points: &[(f32, f32)]| {
        p.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            p.line_to(x, y);
        }
    };
    match action {
        Action::ToggleAutoSit => {
            p.push_circle(10., 4., 2.3);
            line(&mut p, &[(10., 9.), (10., 14.), (17., 14.), (19., 21.)]);
            line(&mut p, &[(3., 17.), (14., 17.), (14., 22.)]);
            line(&mut p, &[(10., 9.), (5., 14.)]);
        }
        Action::ToggleOutfit => {
            // A small hanger, kept open above the shoulders.
            p.move_to(9., 6.);
            p.cubic_to(9., 1.5, 15., 1.5, 15., 6.);
            p.quad_to(15., 8., 12., 9.);
            p.line_to(12., 11.);
            line(
                &mut p,
                &[
                    (12., 11.),
                    (22., 17.),
                    (22., 19.),
                    (2., 19.),
                    (2., 17.),
                    (12., 11.),
                ],
            );
        }
        Action::PlayGuitar => {
            p.move_to(13., 6.);
            p.cubic_to(9., 4., 9., 9., 6., 9.);
            p.cubic_to(-1., 10., 3., 23., 10., 21.);
            p.cubic_to(15., 20., 13., 16., 16., 15.);
            p.quad_to(20., 13., 17., 10.);
            line(
                &mut p,
                &[
                    (12., 12.),
                    (20., 4.),
                    (22., 4.),
                    (22., 2.),
                    (19., 2.),
                    (18., 4.),
                    (11., 11.),
                ],
            );
            p.push_circle(10., 13., 1.6);
            line(&mut p, &[(6., 15.), (8., 17.)]);
        }
        Action::DrinkJuice => {
            line(
                &mut p,
                &[(4., 8.), (20., 8.), (18., 22.), (6., 22.), (4., 8.)],
            );
            line(&mut p, &[(12., 13.), (15., 3.), (21., 2.)]);
            p.move_to(5., 13.);
            p.cubic_to(10., 10., 13., 16., 19., 13.);
        }
        Action::RestAtDesk => {
            p.move_to(15., 3.);
            p.cubic_to(1., 3., 0., 21., 13., 21.);
            p.quad_to(20., 21., 22., 13.);
            p.cubic_to(14., 17., 9., 8., 15., 3.);
            line(&mut p, &[(18., 4.), (22., 4.), (18., 9.), (22., 9.)]);
        }
        Action::WalkRight => {
            line(&mut p, &[(3., 12.), (21., 12.)]);
            line(&mut p, &[(14., 5.), (21., 12.), (14., 19.)]);
            line(&mut p, &[(5., 7.), (9., 7.)]);
            line(&mut p, &[(5., 17.), (9., 17.)]);
        }
        Action::ToggleAutoWalk => {
            p.push_circle(14., 3.5, 1.8);
            line(
                &mut p,
                &[(5., 12.), (7., 8.), (12., 7.), (16., 12.), (20., 12.)],
            );
            line(&mut p, &[(12., 7.), (10., 14.), (15., 17.), (17., 22.)]);
            line(&mut p, &[(9., 17.), (5., 22.)]);
        }
        Action::ToggleAlwaysOnTop => {
            line(
                &mut p,
                &[(10., 5.), (19., 14.), (21., 12.), (12., 3.), (10., 5.)],
            );
            line(
                &mut p,
                &[
                    (12., 7.),
                    (8., 10.),
                    (4., 10.),
                    (14., 20.),
                    (14., 16.),
                    (17., 12.),
                ],
            );
            line(&mut p, &[(9., 15.), (3., 21.)]);
        }
        Action::ToggleOverlayVisibility => {
            p.move_to(2., 12.);
            p.quad_to(6., 5., 12., 5.);
            p.quad_to(18., 5., 22., 12.);
            p.quad_to(18., 19., 12., 19.);
            p.quad_to(6., 19., 2., 12.);
            p.push_circle(12., 12., 3.);
            line(&mut p, &[(3., 3.), (21., 21.)]);
        }
        Action::OpenChat => {
            p.move_to(7., 3.);
            p.line_to(17., 3.);
            p.quad_to(22., 3., 22., 8.);
            p.line_to(22., 14.);
            p.quad_to(22., 18., 17., 18.);
            p.line_to(11., 18.);
            p.line_to(5., 22.);
            p.line_to(6., 18.);
            p.quad_to(2., 18., 2., 14.);
            p.line_to(2., 8.);
            p.quad_to(2., 3., 7., 3.);
            for x in [7., 12., 17.] {
                p.push_circle(x, 10.5, 0.55);
            }
        }
        Action::OpenSettings => {
            p.push_circle(12., 12., 3.);
            for i in 0..32 {
                let angle = (i as f32 - 0.5) * std::f32::consts::TAU / 32.;
                let r = if i % 4 < 2 { 10.5 } else { 8. };
                let (x, y) = (12. + r * angle.cos(), 12. + r * angle.sin());
                if i == 0 {
                    p.move_to(x, y);
                } else {
                    p.line_to(x, y);
                }
            }
            p.close();
        }
        Action::Quit => {
            line(&mut p, &[(12., 2.), (12., 12.)]);
            p.move_to(6.5, 5.5);
            p.cubic_to(-0.5, 11., 3.5, 22., 12., 22.);
            p.cubic_to(20.5, 22., 24.5, 11., 17.5, 5.5);
        }
        _ => {}
    }
    p
}

fn draw(s: &State) -> Result<Surface> {
    let layout = &s.layout;
    let side = layout.side as u32;
    let mut surface = Surface::new(layout.side)?;
    let pixels = surface.bytes();
    pixels.fill(0);
    let mut canvas = PixmapMut::from_bytes(pixels, side, side).expect("32-bit DIB");
    let scale = layout.scale;
    let mut links = PathBuilder::new();
    for row in &layout.rows {
        let (x, y) = row.point(layout.center, 0., s.progress.get());
        links.move_to(x, y);
        for i in 1..=128 {
            let (x, y) = row.point(layout.center, i as f32 / 128., s.progress.get());
            links.line_to(x, y);
        }
    }
    let ring = links.finish().expect("menu has at least one row");
    for (width, paint) in [(3., color(0x224847, 65)), (1.5, color(0xd4ffef, 215))] {
        canvas.stroke_path(
            &ring,
            &paint,
            &Stroke {
                width: width * scale,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }
    for (index, item) in s.buttons.iter().enumerate() {
        let (x, y) = layout.point(index, s.progress.get());
        let hot = s.hover.get() == Some(index);
        let mut circle = |dx: f32, dy: f32, r: f32, paint: Paint| {
            let path = PathBuilder::from_circle(x + dx * scale, y + dy * scale, r * scale).unwrap();
            canvas.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        };
        let r = if hot { 40. } else { 37. };
        for blur in [6., 4., 2.] {
            circle(0., 3., r + blur, color(0x0d3531, 20));
        }
        circle(0., 0., r, color(0xffffff, 255));
        circle(
            0.,
            0.,
            r - 1.6,
            color(
                if hot {
                    0x167265
                } else if item.active {
                    0xb6f0d9
                } else {
                    0xf8fffc
                },
                255,
            ),
        );
        if item.active {
            circle(25., -25., 9., color(0xffffff, 255));
            circle(25., -25., 7.5, color(0x177767, 255));
            let mut check = PathBuilder::new();
            check.move_to(21.5, -25.);
            check.line_to(24., -22.5);
            check.line_to(28.5, -27.5);
            canvas.stroke_path(
                &check.finish().unwrap(),
                &color(0xffffff, 255),
                &Stroke {
                    width: 1.8,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                },
                Transform::from_row(scale, 0., 0., scale, x, y),
                None,
            );
        }
        let ink = if hot {
            0xffffff
        } else {
            match item.action {
                Action::PlayGuitar => 0x9e5368,
                Action::DrinkJuice => 0xb26419,
                Action::Quit => 0xb04444,
                Action::ToggleOutfit => 0x926423,
                Action::ToggleAutoSit => 0x346c83,
                Action::RestAtDesk => 0x65589a,
                _ => 0x166b61,
            }
        };
        canvas.stroke_path(
            &icon(item.action).finish().expect("radial action icon"),
            &color(ink, 255),
            &Stroke {
                width: 1.95,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            },
            Transform::from_row(scale, 0., 0., scale, x - 12. * scale, y - 23. * scale),
            None,
        );
    }
    for (index, item) in s.buttons.iter().enumerate() {
        let (x, y) = layout.point(index, s.progress.get());
        surface.label(item, x, y, scale, s.hover.get() == Some(index));
    }
    Ok(surface)
}

pub(super) fn present(hwnd: HWND, s: &State) -> Result<()> {
    let surface = draw(s)?;
    let size = SIZE {
        cx: surface.side,
        cy: surface.side,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: (128. + 127. * s.progress.get()) as u8,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: UpdateLayeredWindow copies the complete bitmap synchronously.
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            Some(&s.layout.origin),
            Some(&size),
            Some(surface.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
}

#[cfg(test)]
pub(super) fn preview(s: &State) -> Vec<u8> {
    let mut surface = draw(s).unwrap();
    let mut rgba = surface.bytes().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        let alpha = pixel[3] as u32;
        for c in &mut pixel[..3] {
            *c = (u32::from(*c) * 255)
                .checked_div(alpha)
                .unwrap_or(0)
                .min(255) as u8;
        }
    }
    rgba
}

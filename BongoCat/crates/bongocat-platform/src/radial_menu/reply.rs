use super::paint::{Surface, color};
use tiny_skia::{FillRule, PathBuilder, PixmapMut, Stroke, Transform};
// A click-through preview owned by the model window. The complete answer
// stays in the chat view. Repaint only when switching sides or DPI.
use super::*;
use std::time::Duration;

pub(crate) struct ReplyBubble {
    hwnd: HWND,
    owner: HWND,
    text: Vec<u16>,
    started: Instant,
    last: Option<(POINT, bool, u32)>,
}

fn position(pet: RECT, work: RECT, size: SIZE) -> (POINT, bool) {
    let room = work.right - pet.right;
    let right = room >= size.cx || room >= pet.left - work.left;
    let x = if right { pet.right } else { pet.left - size.cx };
    let y = pet.top + (pet.bottom - pet.top) / 4 - size.cy / 2;
    (
        POINT {
            x: x.clamp(work.left, (work.right - size.cx).max(work.left)),
            y: y.clamp(work.top, (work.bottom - size.cy).max(work.top)),
        },
        right,
    )
}

impl ReplyBubble {
    pub(crate) fn open(handle: Win32WindowHandle, answer: &str) -> Result<Self> {
        let owner = HWND(handle.hwnd.get() as *mut _);
        let mut chars = answer
            .split_whitespace()
            .flat_map(|s| s.chars().chain([' ']));
        let mut text = chars.by_ref().take(52).collect::<String>();
        if chars.next().is_some() {
            text.push('…');
        }
        // SAFETY: this UI thread owns the overlay and its non-activating popup.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                Some(owner),
                None,
                None,
                None,
            )?;
            let mut bubble = Self {
                hwnd,
                owner,
                text: text.encode_utf16().collect(),
                started: Instant::now(),
                last: None,
            };
            bubble.place()?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(bubble)
        }
    }
    pub(crate) fn update(&mut self) -> bool {
        self.started.elapsed() < Duration::from_secs(12) && self.place().is_ok()
    }
    fn place(&mut self) -> Result<()> {
        // SAFETY: check ownership before each update since an overlay replacement
        // destroys owned HWNDs synchronously. All output structs live through each call.
        unsafe {
            if GetWindow(self.hwnd, GW_OWNER)? != self.owner
                || !IsWindowVisible(self.owner).as_bool()
            {
                return Err(E_FAIL.into());
            }
            let mut pet = RECT::default();
            GetWindowRect(self.owner, &mut pet)?;
            let mut r = RECT::default();
            if GetWindowRgnBox(self.owner, &mut r).0 > NULLREGION.0 {
                pet.right = pet.left + r.right;
                pet.bottom = pet.top + r.bottom;
                pet.left += r.left;
                pet.top += r.top;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(self.owner, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .ok()?;
            let dpi = GetDpiForWindow(self.owner).clamp(96, 384);
            let scale = dpi as f32 / 96.;
            let size = SIZE {
                cx: (296. * scale).ceil() as i32,
                cy: (96. * scale).ceil() as i32,
            };
            let (origin, right) = position(pet, info.rcWork, size);
            if self
                .last
                .is_none_or(|(_, side, d)| side != right || d != dpi)
            {
                let surface = render(&mut self.text, right, size.cx, scale)?;
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&origin),
                    Some(&size),
                    Some(surface.dc),
                    Some(&POINT::default()),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )?;
            } else if self.last.is_some_and(|(p, _, _)| p != origin) {
                SetWindowPos(
                    self.hwnd,
                    None,
                    origin.x,
                    origin.y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                )?;
            }
            self.last = Some((origin, right, dpi));
            Ok(())
        }
    }
}

impl Drop for ReplyBubble {
    fn drop(&mut self) {
        // SAFETY: never destroy a stale handle after the owner has gone away.
        unsafe {
            if GetWindow(self.hwnd, GW_OWNER) == Ok(self.owner) {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn render(text: &mut [u16], right: bool, side: i32, scale: f32) -> Result<Surface> {
    let mut surface = Surface::new(side)?;
    let mut p = PathBuilder::new();
    p.move_to(32., 3.);
    p.line_to(266., 3.);
    p.quad_to(282., 3., 282., 19.);
    p.line_to(282., 77.);
    p.quad_to(282., 93., 266., 93.);
    p.line_to(32., 93.);
    p.quad_to(14., 93., 14., 77.);
    p.line_to(14., 56.);
    p.line_to(3., 48.);
    p.line_to(14., 40.);
    p.line_to(14., 19.);
    p.quad_to(14., 3., 32., 3.);
    p.close();
    let path = p.finish().ok_or(E_FAIL)?;
    let transform = if right {
        Transform::from_scale(scale, scale)
    } else {
        Transform::from_row(-scale, 0., 0., scale, 296. * scale, 0.)
    };
    let mut pixels =
        PixmapMut::from_bytes(surface.bytes(), side as u32, side as u32).ok_or(E_FAIL)?;
    pixels.fill_path(
        &path,
        &color(0xf4fff9, 255),
        FillRule::Winding,
        transform,
        None,
    );
    pixels.stroke_path(
        &path,
        &color(0x6fa597, 255),
        &Stroke {
            width: 1.6,
            ..Default::default()
        },
        transform,
        None,
    );
    let px = |n: f32| (n * scale).round() as i32;
    let mut rect = RECT {
        left: px(28.),
        right: px(268.),
        top: px(11.),
        bottom: px(85.),
    };
    // SAFETY: the live section contains the whole clipped text rectangle. GDI
    // consumes the UTF-16 slice synchronously. Restore the DC before freeing the font.
    unsafe {
        let font = CreateFontW(
            -px(15.),
            0,
            0,
            0,
            500,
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
        let old = SelectObject(surface.dc, font.into());
        SetBkMode(surface.dc, TRANSPARENT);
        SetTextColor(surface.dc, COLORREF(0x453526));
        let flags = DT_WORDBREAK | DT_NOPREFIX;
        let mut measure = rect;
        let height = DrawTextW(surface.dc, text, &mut measure, flags | DT_CALCRECT);
        rect.top += ((rect.bottom - rect.top - height) / 2).max(0);
        DrawTextW(surface.dc, text, &mut rect, flags | DT_END_ELLIPSIS);
        SelectObject(surface.dc, old);
        let _ = DeleteObject(font.into());
    }
    let bytes = surface.bytes();
    for y in rect.top..rect.bottom {
        for x in rect.left..rect.right {
            bytes[((y * side + x) * 4 + 3) as usize] = 255;
        }
    }
    Ok(surface)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_inside_each_corner_and_points_toward_pet() {
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for x in [-1920, -100] {
            for y in [0, 980] {
                let pet = RECT {
                    left: x,
                    top: y,
                    right: x + 100,
                    bottom: y + 100,
                };
                let size = SIZE { cx: 370, cy: 120 };
                let (p, right) = position(pet, work, size);
                assert_eq!(right, x == -1920);
                assert!(
                    p.x >= work.left
                        && p.x + size.cx <= work.right
                        && p.y >= 0
                        && p.y + size.cy <= 1080
                );
            }
        }
    }
    #[test]
    #[ignore = "briefly opens a native non-activating preview"]
    fn follows_owner_without_focus_then_disappears() {
        // SAFETY: the test thread creates and releases its own temporary HWND.
        unsafe {
            let owner = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                100,
                200,
                100,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = ShowWindow(owner, SW_SHOWNOACTIVATE);
            let before = GetForegroundWindow();
            let handle =
                Win32WindowHandle::new(std::num::NonZeroIsize::new(owner.0 as isize).unwrap());
            let mut bubble = ReplyBubble::open(handle, "嗯，我在。").unwrap();
            assert!(IsWindowVisible(bubble.hwnd).as_bool());
            assert_eq!(GetForegroundWindow(), before);
            let old = bubble.last.unwrap().0;
            SetWindowPos(
                owner,
                None,
                200,
                270,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
            )
            .unwrap();
            assert!(bubble.update());
            assert_ne!(bubble.last.unwrap().0, old);
            DestroyWindow(owner).unwrap();
            assert!(!bubble.update());
            assert!(!IsWindow(Some(bubble.hwnd)).as_bool());
        }
    }
}

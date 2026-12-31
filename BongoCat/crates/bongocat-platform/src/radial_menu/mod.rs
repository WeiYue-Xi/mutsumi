//! A short-lived, owned layered window. The UI thread keeps pumping the normal
//! overlay loop while the menu is open. Only the opening animation has a timer.
use crate::{SystemMenuAction as Action, SystemMenuPresentation};
use raw_window_handle::Win32WindowHandle;
use std::{cell::Cell, sync::mpsc::Sender, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

mod paint;
#[cfg(test)]
mod tests;

struct Item {
    action: Action,
    label: String,
    active: bool,
}

fn items(p: &SystemMenuPresentation, poses: bool, outfit: Option<bool>) -> Vec<Item> {
    let l = &p.radial;
    let mut buttons = Vec::new();
    let mut push = |action, label: &String, active| {
        buttons.push(Item {
            action,
            label: label.clone(),
            active,
        })
    };
    if p.walk_right_available {
        if poses {
            push(Action::PlayGuitar, &l.guitar, false);
            push(Action::RestAtDesk, &l.desk, false);
            push(Action::DrinkJuice, &l.juice, false);
        }
        if let Some(active) = outfit {
            push(Action::ToggleOutfit, &l.outfit, active);
        }
        if poses {
            push(Action::ToggleAutoSit, &l.auto_sit, p.auto_sit_enabled);
        }
        push(Action::WalkRight, &l.right, false);
        push(Action::ToggleAutoWalk, &l.roam, p.auto_walk_enabled);
    }
    push(Action::OpenSettings, &l.settings, false);
    push(Action::Quit, &l.quit, false);
    push(Action::ToggleOverlayVisibility, &l.hide, false);
    push(Action::ToggleAlwaysOnTop, &l.pin, p.always_on_top_enabled);
    buttons
}

struct Layout {
    origin: POINT,
    side: i32,
    scale: f32,
    radius: f32,
}

impl Layout {
    fn fit(pet: RECT, work: RECT, dpi: u32) -> Self {
        let span = (work.right - work.left).min(work.bottom - work.top);
        let scale = (dpi.max(96) as f32 / 96.).min(span as f32 / 432.);
        let size = (pet.right - pet.left).min(pet.bottom - pet.top) as f32;
        let radius = (size * 0.46 + 34. * scale)
            .clamp(166. * scale, 204. * scale)
            .min(span as f32 / 2. - 50. * scale);
        let side = ((radius + 50. * scale).ceil() as i32 * 2).min(span);
        let origin = POINT {
            x: (pet.left + (pet.right - pet.left - side) / 2).clamp(work.left, work.right - side),
            y: (pet.top + (pet.bottom - pet.top - side) / 2).clamp(work.top, work.bottom - side),
        };
        Self {
            origin,
            side,
            scale,
            radius,
        }
    }

    fn point(&self, index: usize, count: usize, progress: f32) -> (f32, f32) {
        let angle = index as f32 * std::f32::consts::TAU / count as f32;
        let r = self.radius * (0.84 + 0.16 * progress);
        let c = self.side as f32 / 2.;
        (c + angle.sin() * r, c - angle.cos() * r)
    }
}

struct State {
    layout: Layout,
    buttons: Vec<Item>,
    sender: Sender<Action>,
    started: Instant,
    progress: Cell<f32>,
    hover: Cell<Option<usize>>,
    pressed: Cell<Option<usize>>,
    closed: Cell<bool>,
    destroyed: Cell<bool>,
}

impl State {
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.buttons.len()).find(|&index| {
            let (cx, cy) = self
                .layout
                .point(index, self.buttons.len(), self.progress.get());
            (cx - x).hypot(cy - y) <= 38. * self.layout.scale
        })
    }

    fn finish(&self, hwnd: HWND, selected: Option<usize>) {
        if self.closed.replace(true) {
            return;
        }
        // SAFETY: the UI thread owns this popup. Marking closed first makes
        // synchronous capture and activation callbacks idempotent.
        unsafe {
            let _ = KillTimer(Some(hwnd), 1);
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        if let Some(item) = selected.and_then(|index| self.buttons.get(index)) {
            let _ = self.sender.send(item.action);
        }
    }

    fn highlight(&self, hwnd: HWND, index: Option<usize>) {
        if self.hover.replace(index) != index && paint::present(hwnd, self).is_err() {
            self.finish(hwnd, None);
        }
    }
}

pub(crate) struct RadialMenu {
    hwnd: HWND,
    state: Box<State>,
}

impl RadialMenu {
    pub(crate) fn closed(&self) -> bool {
        self.state.closed.get()
    }

    pub(crate) fn open(
        handle: Win32WindowHandle,
        presentation: &SystemMenuPresentation,
        poses: bool,
        outfit: Option<bool>,
        sender: Sender<Action>,
    ) -> Result<Self> {
        let owner = HWND(handle.hwnd.get() as *mut _);
        // SAFETY: the borrowed overlay HWND is live on the calling UI thread.
        // The owned popup is destroyed automatically if the owner is replaced.
        unsafe {
            let mut pet = RECT::default();
            GetWindowRect(owner, &mut pet)?;
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .ok()?;
            if info.rcWork.right <= info.rcWork.left || info.rcWork.bottom <= info.rcWork.top {
                return Err(E_INVALIDARG.into());
            }
            let layout = Layout::fit(pet, info.rcWork, GetDpiForWindow(owner));
            let class = w!("BongoCat.RadialMenu");
            let instance = GetModuleHandleW(None)?.into();
            if RegisterClassW(&WNDCLASSW {
                hInstance: instance,
                lpszClassName: class,
                lpfnWndProc: Some(window_proc),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            }) == 0
                && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
            {
                return Err(windows::core::Error::from_thread());
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class,
                w!(""),
                WS_POPUP,
                layout.origin.x,
                layout.origin.y,
                layout.side,
                layout.side,
                Some(owner),
                None,
                Some(instance),
                None,
            )?;
            let menu = Self {
                hwnd,
                state: Box::new(State {
                    layout,
                    buttons: items(presentation, poses, outfit),
                    sender,
                    started: Instant::now(),
                    progress: Cell::new(0.),
                    hover: Cell::new(None),
                    pressed: Cell::new(None),
                    closed: Cell::new(false),
                    destroyed: Cell::new(false),
                }),
            };
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                std::ptr::from_ref(&*menu.state) as isize,
            );
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            paint::present(hwnd, &menu.state)?;
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            SetCapture(hwnd);
            if GetCapture() != hwnd || SetTimer(Some(hwnd), 1, 16, None) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            Ok(menu)
        }
    }
}

impl Drop for RadialMenu {
    fn drop(&mut self) {
        if !self.state.destroyed.get() {
            // SAFETY: state remains allocated through synchronous destruction.
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                if GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: installed only for this class, after creation and before show.
    // The owning Box is stable until Drop detaches it. Callbacks only use
    // shared references and Cells because user32 can reenter this procedure.
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State).as_ref() };
    if let Some(s) = state {
        if msg == WM_NCDESTROY {
            s.destroyed.set(true);
            s.closed.set(true);
        } else if !s.closed.get() {
            let hit = || s.hit(lp.0 as i16 as f32, (lp.0 >> 16) as i16 as f32);
            match msg {
                WM_TIMER if wp.0 == 1 => {
                    let t = (s.started.elapsed().as_secs_f32() / 0.16).min(1.);
                    s.progress.set(1. - (1. - t).powi(3));
                    if t >= 1. {
                        // SAFETY: only this window's opening timer is removed.
                        let _ = unsafe { KillTimer(Some(hwnd), 1) };
                    }
                    if paint::present(hwnd, s).is_err() {
                        s.finish(hwnd, None);
                    }
                    return LRESULT(0);
                }
                WM_MOUSEMOVE => {
                    s.highlight(hwnd, hit());
                    return LRESULT(0);
                }
                WM_LBUTTONDOWN => {
                    s.pressed.set(hit());
                    if s.pressed.get().is_none() {
                        s.finish(hwnd, None);
                    }
                    return LRESULT(0);
                }
                WM_LBUTTONUP => {
                    s.finish(hwnd, hit().filter(|i| Some(*i) == s.pressed.get()));
                    return LRESULT(0);
                }
                WM_KEYDOWN => {
                    let count = s.buttons.len();
                    match VIRTUAL_KEY(wp.0 as u16) {
                        VK_ESCAPE => s.finish(hwnd, None),
                        VK_RETURN | VK_SPACE => s.finish(hwnd, s.hover.get()),
                        VK_LEFT | VK_UP => s.highlight(
                            hwnd,
                            Some((s.hover.get().unwrap_or(0) + count - 1) % count),
                        ),
                        VK_TAB | VK_RIGHT | VK_DOWN => {
                            s.highlight(hwnd, Some(s.hover.get().map_or(0, |i| (i + 1) % count)))
                        }
                        _ => {}
                    }
                    return LRESULT(0);
                }
                WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_CAPTURECHANGED | WM_CANCELMODE | WM_CLOSE => {
                    s.finish(hwnd, None);
                    return LRESULT(0);
                }
                WM_ACTIVATE if wp.0 as u16 == WA_INACTIVE as u16 => s.finish(hwnd, None),
                _ => {}
            }
        }
    }
    // SAFETY: unhandled messages go to user32 unchanged.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

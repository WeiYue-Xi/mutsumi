//! Anchor the seated rig to the visible frame, not the invisible resize border.
//! All HWND queries and movement stay on the overlay owner thread.
use super::*;
use bongocat_runtime::IdlePose;
use windows::Win32::{
    Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, VK_LBUTTON, VK_RBUTTON},
    UI::WindowsAndMessaging::{
        GA_ROOTOWNER, GetAncestor, GetClassNameW, GetDesktopWindow, GetShellWindow,
        GetSystemMetrics, GetWindowThreadProcessId, IsZoomed, SM_SWAPBUTTON, WS_CAPTION,
    },
};

fn shell_process(name: &str) -> bool {
    [
        "StartMenuExperienceHost.exe",
        "ShellExperienceHost.exe",
        "SearchHost.exe",
        "SearchApp.exe",
    ]
    .iter()
    .any(|s| name.eq_ignore_ascii_case(s))
}

// Start and Search can look like normal unowned windows. Check their host,
// not a translated title or a class shared with ordinary packaged apps.
fn shell_surface(hwnd: HWND, pid: u32) -> bool {
    // A flyout and the application underneath it may both be checked on
    // every frame. Cache both so this never opens process handles per tick.
    type CachedWindow = (HWND, u32, bool);
    thread_local! {
        static RECENT: std::cell::Cell<[Option<CachedWindow>; 2]> = const { std::cell::Cell::new([None; 2]) };
    }
    let recent = RECENT.get();
    for (win, owner, shell) in recent.into_iter().flatten() {
        if (win, owner) == (hwnd, pid) {
            return shell;
        }
    }
    let mut class = [0u16; 64];
    // SAFETY: user32 copies the class into the supplied local buffer.
    let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    let shell = matches!(
        String::from_utf16_lossy(&class[..len]).as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Shell.StartMenu"
    ) || bongocat_platform::process_executable_name(pid)
        .is_some_and(|name| shell_process(&name));
    RECENT.set([Some((hwnd, pid, shell)), recent[0]]);
    shell
}

// Resolve menu focus before changing hosts. Rejecting a tool window
// after the switch would send the seated pet back to the desktop.
fn seat_host(hwnd: HWND) -> Option<HWND> {
    if hwnd.is_invalid() {
        return None;
    }
    // SAFETY: these are synchronous user32 queries. No borrowed handle is
    // retained beyond the same validation used for a normal foreground HWND.
    unsafe {
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        let tool = ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE);
        if !tool {
            let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
            if ex.contains(WS_EX_APPWINDOW)
                || !style.contains(WS_POPUP)
                || style.contains(WS_CAPTION)
            {
                return Some(hwnd);
            }
        }
        let owner = GetAncestor(hwnd, GA_ROOTOWNER);
        if owner.is_invalid() || owner == hwnd {
            // Many normal borderless applications have WS_POPUP too.
            return (!tool).then_some(hwnd);
        }
        if IsWindowVisible(owner).as_bool() {
            Some(owner)
        } else {
            // An independent borderless app may have a hidden helper owner.
            (!tool).then_some(hwnd)
        }
    }
}

// A maximized or fullscreen window cannot host a seat, but it can cover one.
// Use the same DWM bounds for both decisions, excluding invisible resize borders.
fn visible_frame(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    let mut cloaked = 0u32;
    // SAFETY: DWM writes to fixed-size local values. A disappearing window
    // also fails the synchronous user32 fallback.
    unsafe {
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return None;
        }
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
        .is_err()
        {
            GetWindowRect(hwnd, &mut rect).ok()?;
        }
    }
    Some(rect)
}

struct SillProbe {
    host: HWND,
    point: POINT,
    exposed: bool,
}

impl SillProbe {
    fn contains_point(&self, rect: RECT) -> bool {
        (rect.left..rect.right).contains(&self.point.x)
            && (rect.top..rect.bottom).contains(&self.point.y)
    }

    fn covered_by(&self, hwnd: HWND) -> bool {
        let mut pid = 0;
        // SAFETY: synchronous queries only. Use DWM coordinates throughout:
        // GetWindowRect can be virtualized at a different DPI.
        unsafe {
            IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && hwnd != GetDesktopWindow()
                && hwnd != GetShellWindow()
                && seat_host(hwnd) == Some(hwnd)
                && visible_frame(hwnd).is_some_and(|frame| self.contains_point(frame))
                && GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0
                && !shell_surface(hwnd, pid)
        }
    }
}

unsafe extern "system" fn probe_sill(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: EnumWindows borrows the stack probe for this call only.
    let probe = unsafe { &mut *(data.0 as *mut SillProbe) };
    if hwnd == probe.host {
        probe.exposed = true;
        return BOOL(0);
    }
    BOOL::from(!probe.covered_by(hwnd))
}

#[derive(Clone, Copy)]
pub(super) struct Edge {
    hwnd: HWND,
    left: i32,
    right: i32,
    top: i32,
    monitor: RECT,
}

impl Edge {
    const MIN_CANVAS_PX: u32 = 64;

    fn read(hwnd: HWND) -> Option<Self> {
        let mut pid = 0;
        // SAFETY: these queries copy into local storage, never retain a pointer
        // and tolerate a foreign window disappearing between successive calls.
        unsafe {
            if hwnd.is_invalid()
                || hwnd == GetDesktopWindow()
                || hwnd == GetShellWindow()
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || IsZoomed(hwnd).as_bool()
                || GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0
                || pid == std::process::id()
                || seat_host(hwnd) != Some(hwnd)
            {
                return None;
            }
            if shell_surface(hwnd, pid) {
                return None;
            }
            let rect = visible_frame(hwnd)?;
            let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            Self::visible(hwnd, rect, info.rcWork)
        }
    }

    fn visible(hwnd: HWND, rect: RECT, monitor: RECT) -> Option<Self> {
        // A restored window may touch the top of the work area. Only a
        // window covering the whole work area counts as borderless fullscreen.
        if rect.left <= monitor.left
            && rect.right >= monitor.right
            && rect.top <= monitor.top
            && rect.bottom >= monitor.bottom
        {
            return None;
        }
        let left = rect.left.max(monitor.left);
        let right = rect.right.min(monitor.right);
        (right - left >= 100
            && rect.bottom - rect.top >= 60
            && rect.top >= monitor.top
            && rect.top < monitor.bottom)
            .then_some(Self {
                hwnd,
                left,
                right,
                top: rect.top,
                monitor,
            })
    }

    // The seated hips are 70% down the unscaled canvas. Keep the HWND at
    // the user's zoom so following a moving sill never feeds back into sizing.
    fn above_sill(height: u32) -> i32 {
        (height as i32 * 7 + 5) / 10
    }

    pub(super) fn scale(self, height: u32) -> f32 {
        // Leave a visible, draggable pet even with no gap above the window.
        let room = (self.top - self.monitor.top) as f32;
        (room / Self::above_sill(height) as f32)
            .max(Self::MIN_CANVAS_PX as f32 / height as f32)
            .min(1.0)
    }

    fn has_seat_room(self, height: u32) -> bool {
        self.top - self.monitor.top >= Self::above_sill(height.min(Self::MIN_CANVAS_PX))
    }

    fn place(self, pet: OverlayWindowBounds, fraction: f64) -> OverlayWindowBounds {
        let y = (self.top - Self::above_sill(pet.height)).max(self.monitor.top);
        let width = pet.width as i32;
        let center = self.left + (f64::from(self.right - self.left) * fraction).round() as i32;
        let x = (center - width / 2).clamp(
            self.monitor.left,
            (self.monitor.right - width).max(self.monitor.left),
        );
        OverlayWindowBounds { x, y, ..pet }
    }

    fn exposed_position(
        self,
        pet: OverlayWindowBounds,
        fraction: f64,
    ) -> Option<OverlayWindowBounds> {
        let next = self.place(pet, fraction);
        // Walk front to back only as far as the host. The pet itself is a
        // nonactivating popup, so a plain WindowFromPoint would hit the pet.
        let mut probe = SillProbe {
            host: self.hwnd,
            point: POINT {
                x: next.x + next.width as i32 / 2,
                y: self.top + 1,
            },
            exposed: false,
        };
        // SAFETY: the callback runs synchronously and retains no pointers.
        let _ = unsafe { EnumWindows(Some(probe_sill), LPARAM((&raw mut probe) as isize)) };
        probe.exposed.then_some(next)
    }

    // Keep the current sill while sliding horizontally. A deliberate vertical
    // pull releases it, even if the pointer is still near the title bar.
    pub(super) fn slide(self, pet: OverlayWindowBounds) -> Option<OverlayWindowBounds> {
        let center = pet.x + pet.width as i32 / 2;
        if !(self.left..self.right).contains(&center) {
            return None;
        }
        let target = self.place(pet, self.fraction(pet));
        let tolerance = (pet.height / 10).clamp(12, 28);
        (pet.y.abs_diff(target.y) <= tolerance).then_some(target)
    }

    fn fraction(self, pet: OverlayWindowBounds) -> f64 {
        f64::from(pet.x + pet.width as i32 / 2 - self.left) / f64::from(self.right - self.left)
    }

    fn near(self, pet: OverlayWindowBounds, pointer: POINT) -> Option<f64> {
        let h = pet.height as i32;
        let x = pet.x + pet.width as i32 / 2;
        let near = (h / 9).clamp(14, 52);
        let touches = (self.top - (pet.y + h * 7 / 10)).abs() <= near
            || (self.top - (pet.y + h * 97 / 100)).abs() <= near
            || ((self.top - pointer.y).abs() <= near
                && (self.left..self.right).contains(&pointer.x));
        (touches && (self.left..self.right).contains(&x)).then(|| self.fraction(pet))
    }
}

struct DropSearch {
    pet: OverlayWindowBounds,
    pointer: POINT,
    found: Option<(Edge, f64)>,
}

unsafe extern "system" fn find_edge(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: EnumWindows borrows this search only during its synchronous call.
    let search = unsafe { &mut *(data.0 as *mut DropSearch) };
    if let Some(edge) = Edge::read(hwnd)
        && let Some(fraction) = edge.near(search.pet, search.pointer)
    {
        search.found = Some((edge, fraction));
        return BOOL(0);
    }
    BOOL(1)
}

fn dropped_on(
    pet: OverlayWindowBounds,
    current: Option<Edge>,
    foreground: HWND,
) -> Option<(Edge, f64)> {
    // The seated host takes precedence over background windows under the
    // cursor. Never rescan for a different sill during a horizontal slide.
    if let Some(edge) = current.and_then(|e| Edge::read(e.hwnd))
        && let Some(slid) = edge.slide(pet)
    {
        return Some((edge, edge.fraction(slid)));
    }
    if let Some(edge) = Edge::read(foreground)
        && let Some(f) = edge.near(pet, current_cursor_position())
    {
        return Some((edge, f));
    }
    let mut search = DropSearch {
        pet,
        pointer: current_cursor_position(),
        found: None,
    };
    // SAFETY: the callback runs on this thread and never stores this pointer.
    let _ = unsafe { EnumWindows(Some(find_edge), LPARAM((&raw mut search) as isize)) };
    search.found
}

// A single owner makes at most one move per frame. The pointer offset stays
// fixed in screen pixels, even when the visible silhouette changes underneath.
#[derive(Clone, Copy)]
pub(super) struct SeatDrag {
    grip: POINT,
    from_seat: bool,
    moved: bool,
    released: Option<POINT>,
}

impl SeatDrag {
    pub(super) fn new(grip: POINT, from_seat: bool) -> Self {
        Self {
            grip,
            from_seat,
            moved: false,
            released: None,
        }
    }

    pub(super) fn finish(&mut self, point: POINT) {
        self.released.get_or_insert(point);
    }

    fn sample(&mut self) -> POINT {
        if let Some(point) = self.released {
            return point;
        }
        let point = current_cursor_position();
        // A nonactivating window may miss mouse-up over another process.
        // SAFETY: both queries read current input state on the window thread.
        let down = unsafe {
            let key = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
                VK_LBUTTON
            } else {
                VK_RBUTTON
            };
            GetAsyncKeyState(i32::from(key.0)) < 0
        };
        if !down {
            self.finish(point);
        }
        point
    }

    fn position(&mut self, pet: OverlayWindowBounds, pointer: POINT) -> OverlayWindowBounds {
        let x = pointer.x - self.grip.x;
        let y = pointer.y - self.grip.y;
        self.moved |= x.abs_diff(pet.x) > 3 || y.abs_diff(pet.y) > 3;
        if self.moved {
            OverlayWindowBounds { x, y, ..pet }
        } else {
            pet
        }
    }
}

pub(super) fn release_capture(hwnd: HWND) {
    // SAFETY: only release capture if our live HWND still owns it.
    unsafe {
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
}

#[derive(Default)]
pub(crate) struct WindowSeat {
    home: Option<(i32, i32)>,
    manual: Option<(HWND, f64)>,
    foreground: Option<HWND>,
    drop_foreground: Option<HWND>,
    automatic: bool,
    detached: Option<HWND>,
    since: Duration,
}

impl WindowSeat {
    pub(super) fn desktop_bounds(&self, mut pet: OverlayWindowBounds) -> OverlayWindowBounds {
        if let Some((x, y)) = self.home {
            pet.x = x;
            pet.y = y;
        }
        pet
    }

    pub(super) fn leave(&mut self, window: &mut OverlayWindow) -> Result<(), OverlayError> {
        if window._state.seat_drag.take().is_some() {
            release_capture(window.hwnd);
        }
        window._state.seat_edge = None;
        if self.home.is_some() {
            let pet = window.bounds()?;
            window.set_origin(self.desktop_bounds(pet))?;
        }
        *self = Self::default();
        Ok(())
    }

    // Ignore brief gaps in activation and shell flyouts. They must neither
    // steal a seat nor undo an explicit drag away from the current window.
    fn observe_focus(&mut self, candidate: Option<HWND>) -> HWND {
        if let Some(hwnd) = candidate
            && self.foreground != Some(hwnd)
        {
            self.foreground = Some(hwnd);
            if self.drop_foreground != Some(hwnd) {
                self.drop_foreground = None;
            }
            if self.detached != Some(hwnd) {
                self.detached = None;
            }
        }
        self.foreground.unwrap_or_default()
    }

    // Proximity matters only on a manual drop. Always resolve automatic
    // placement from the new host, including on a different display.
    fn follow(&self, foreground: HWND) -> Option<(HWND, f64)> {
        if let Some((hwnd, fraction)) = self.manual
            && (!self.automatic || hwnd == foreground || self.drop_foreground == Some(foreground))
        {
            return Some((hwnd, fraction));
        }
        (self.automatic && self.detached.is_none() && !foreground.is_invalid())
            .then_some((foreground, 0.5))
    }

    fn pose(&self, now: Duration) -> Option<IdlePose> {
        self.home.map(|_| IdlePose::WindowSeat {
            elapsed: now.saturating_sub(self.since),
            music: None,
        })
    }

    fn move_drag(
        &mut self,
        window: &mut OverlayWindow,
        mut drag: SeatDrag,
        point: POINT,
        foreground: HWND,
    ) -> Result<(), OverlayError> {
        let pet = window.bounds()?;
        let free = drag.position(pet, point);
        let next = if !drag.from_seat {
            free
        } else if let Some(edge) = window._state.seat_edge
            && let Some(slide) = edge.slide(free)
        {
            if drag.moved {
                self.manual = Some((edge.hwnd, edge.fraction(slide)));
                self.drop_foreground = Some(foreground);
            }
            slide
        } else {
            // Detach once. No desktop-origin restore or new edge search
            // until the user has completed this drag.
            self.home = None;
            self.manual = None;
            self.drop_foreground = None;
            self.detached = Some(foreground);
            window._state.seat_edge = None;
            free
        };
        if next != pet {
            window.set_origin(next)?;
        }
        if drag.released.is_some() {
            window._state.seat_drag = None;
            // Only a standing drag should search for a sill on release.
            // Pulling away from a seat must never snap back in the same drag.
            window._state.dropped = drag.moved && !drag.from_seat;
            window._state.daydream.touch();
            release_capture(window.hwnd);
        } else if let Some(live) = &mut window._state.seat_drag {
            // SetWindowPos may have delivered capture loss synchronously.
            live.moved = drag.moved;
        }
        Ok(())
    }

    pub(super) fn update(
        &mut self,
        window: &mut OverlayWindow,
        now: Duration,
        auto: bool,
        paused: bool,
    ) -> Result<Option<IdlePose>, OverlayError> {
        // SAFETY: the foreign handle is queried only, never activated or owned.
        let candidate = seat_host(unsafe { GetForegroundWindow() }).unwrap_or_default();
        let mut pid = 0;
        // SAFETY: user32 writes just the owner PID to local storage.
        let valid = !candidate.is_invalid()
            && unsafe { GetWindowThreadProcessId(candidate, Some(&mut pid)) } != 0
            && pid != std::process::id()
            && !shell_surface(candidate, pid);
        let foreground = self.observe_focus(valid.then_some(candidate));
        if let Some(mut drag) = window._state.seat_drag {
            let point = drag.sample();
            self.move_drag(window, drag, point, foreground)?;
            return Ok(self.pose(now));
        }
        if paused {
            return Ok(self.pose(now));
        }
        let dropped = std::mem::take(&mut window._state.dropped);
        if self.automatic != auto {
            self.manual = None;
        }
        self.automatic = auto;
        if !auto || dropped {
            self.detached = None;
        }
        let pet = window.bounds()?;
        let target = if dropped {
            dropped_on(pet, window._state.seat_edge, foreground)
        } else {
            self.follow(foreground)
                .and_then(|(hwnd, fraction)| Edge::read(hwnd).map(|edge| (edge, fraction)))
        };
        self.apply_target(window, now, pet, target, dropped, foreground)
    }

    fn apply_target(
        &mut self,
        window: &mut OverlayWindow,
        now: Duration,
        pet: OverlayWindowBounds,
        target: Option<(Edge, f64)>,
        dropped: bool,
        foreground: HWND,
    ) -> Result<Option<IdlePose>, OverlayError> {
        let placement = target.and_then(|(edge, fraction)| {
            // A snapped split-screen window can be restored (not IsZoomed)
            // yet have no room above its title bar. Never jump to it on
            // focus change. A deliberate drop or live seat can still fit
            // down to the minimum scale as the user moves the window.
            let following = window
                ._state
                .seat_edge
                .is_some_and(|old| old.hwnd == edge.hwnd);
            if !dropped && !following && !edge.has_seat_room(pet.height) {
                return None;
            }
            edge.exposed_position(pet, fraction)
                .map(|next| (edge, fraction, next))
        });
        if dropped {
            self.manual = placement.map(|(edge, f, _)| (edge.hwnd, f));
            self.drop_foreground = Some(foreground);
            if placement.is_none() {
                // Pulling her away is an explicit placement. Don't snap back
                // until another app takes focus or automatic seating is reset.
                self.home = None;
                self.detached = Some(foreground);
            }
        }
        let Some((edge, _, next)) = placement else {
            window._state.seat_edge = None;
            if self.home.is_some() {
                // Remember the last horizontal position through maximize/restore.
                let auto = self.automatic;
                let saved = self.manual.filter(|_| auto);
                self.leave(window)?;
                self.manual = saved;
                self.automatic = auto;
            }
            return Ok(None);
        };
        window._state.seat_edge = Some(edge);
        if next != pet {
            window.set_origin(next)?;
        }
        if self.home.is_none() {
            self.home = Some((pet.x, pet.y));
            self.since = now;
        }
        Ok(self.pose(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    const WINDOW: RECT = RECT {
        left: -1600,
        top: 300,
        right: -800,
        bottom: 900,
    };

    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_LBUTTONUP, WM_MOVING};

    fn hidden_pet() -> OverlayWindow {
        OverlayWindow::create(
            OverlaySessionOptions {
                window_mode: false,
                keep_inside_screen: false,
                ..Default::default()
            },
            CanvasInfo {
                width: 2048.,
                height: 2048.,
                origin_x: 1024.,
                origin_y: 1024.,
                pixels_per_unit: 2048.,
            },
            Some(OverlayWindowBounds::new(100, 100, 200, 200)),
            None,
            None,
        )
        .unwrap()
    }

    fn seated_pet() -> (OverlayWindow, WindowSeat) {
        let mut window = hidden_pet();
        let seat = attach(&mut window);
        (window, seat)
    }

    fn attach(window: &mut OverlayWindow) -> WindowSeat {
        let pet = window.bounds().unwrap();
        let edge = Edge {
            hwnd: HWND::default(),
            left: pet.x - 100,
            right: pet.x + 500,
            top: pet.y + (pet.height as i32 * 7 + 5) / 10,
            monitor: RECT {
                left: pet.x - 300,
                right: pet.x + 800,
                top: pet.y - 100,
                bottom: pet.y + 800,
            },
        };
        window._state.seat_edge = Some(edge);
        WindowSeat {
            home: Some((0, 0)),
            automatic: true,
            ..Default::default()
        }
    }

    fn mouse(window: &OverlayWindow, message: u32, x: i32, y: i32) {
        let point = LPARAM(((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize);
        // SAFETY: only packed mouse coordinates are dispatched to the private HWND.
        unsafe {
            SendMessageW(
                window.hwnd,
                message,
                Some(WPARAM(HTCAPTION as usize)),
                Some(point),
            );
        }
    }

    #[test]
    fn standing_drag_updates_live_and_only_drops_after_real_travel() {
        let mut window = hidden_pet();
        window._state.live_pet_drag = true;
        let mut seat = WindowSeat::default();
        let start = window.bounds().unwrap();
        for dx in [2, 68] {
            mouse(&window, WM_NCLBUTTONDOWN, start.x + 50, start.y + 65);
            let grip = window._state.seat_drag.unwrap();
            seat.move_drag(
                &mut window,
                grip,
                POINT {
                    x: start.x + dx + 50,
                    y: start.y + 65,
                },
                HWND::default(),
            )
            .unwrap();
            assert_eq!(
                window.bounds().unwrap().x,
                start.x + if dx > 3 { dx } else { 0 }
            );
            assert_eq!(window._state.last_bounds, Some(window.bounds().unwrap()));
            assert!(!window._state.dropped);
            mouse(&window, WM_LBUTTONUP, 50, 65);
            seat.update(&mut window, Duration::from_secs(2), true, true)
                .unwrap();
            assert!(window._state.seat_drag.is_none());
            assert_eq!(window._state.dropped, dx > 3);
        }
    }

    #[test]
    fn captured_slide_uses_one_position_and_keeps_the_seated_clock_running() {
        let (mut window, mut seat) = seated_pet();
        let start = window.bounds().unwrap();
        mouse(&window, WM_NCLBUTTONDOWN, start.x + 80, start.y + 60);
        for (dx, dy) in [(0, 0), (18, 3), (44, -6), (72, 6), (96, 0)] {
            let drag = window._state.seat_drag.unwrap();
            seat.move_drag(
                &mut window,
                drag,
                POINT {
                    x: start.x + 80 + dx,
                    y: start.y + 60 + dy,
                },
                HWND::default(),
            )
            .unwrap();
            assert_eq!(
                window.bounds().unwrap(),
                OverlayWindowBounds {
                    x: start.x + dx,
                    ..start
                }
            );
            assert!(
                matches!(seat.pose(Duration::from_secs(3)),Some(IdlePose::WindowSeat{elapsed,..}) if elapsed==Duration::from_secs(3))
            );
        }
        mouse(&window, WM_LBUTTONUP, 80, 60);
        assert!(
            seat.update(&mut window, Duration::from_secs(4), true, true)
                .unwrap()
                .is_some()
        );
        assert!(window._state.seat_drag.is_none());
        assert_eq!(window.bounds().unwrap().x, start.x + 96);
        assert!(!window._state.dropped);
    }

    #[test]
    fn leaving_the_sill_stands_up_before_release_and_never_snaps_back() {
        for (dx, dy) in [(0, 60), (0, -55), (450, 0)] {
            let (mut window, mut seat) = seated_pet();
            let start = window.bounds().unwrap();
            mouse(&window, WM_NCLBUTTONDOWN, start.x + 90, start.y + 70);
            let drag = window._state.seat_drag.unwrap();
            seat.move_drag(
                &mut window,
                drag,
                POINT {
                    x: start.x + 90 + dx,
                    y: start.y + 70 + dy,
                },
                HWND::default(),
            )
            .unwrap();
            assert_eq!(seat.pose(Duration::from_secs(1)), None);
            assert!(window._state.seat_drag.is_some());
            assert_eq!(
                window.bounds().unwrap(),
                OverlayWindowBounds {
                    x: start.x + dx,
                    y: start.y + dy,
                    ..start
                }
            );
            // Returning near the threshold during the same drag must not
            // alternate between a seated frame and a standing frame.
            let drag = window._state.seat_drag.unwrap();
            seat.move_drag(
                &mut window,
                drag,
                POINT {
                    x: start.x + 95,
                    y: start.y + 74,
                },
                HWND::default(),
            )
            .unwrap();
            assert_eq!(seat.pose(Duration::from_secs(2)), None);
            mouse(&window, WM_LBUTTONUP, 90, 70);
            assert_eq!(
                seat.update(&mut window, Duration::from_secs(3), true, true)
                    .unwrap(),
                None
            );
            assert!(!window._state.dropped && window._state.seat_drag.is_none());
            assert_eq!(
                window.bounds().unwrap(),
                OverlayWindowBounds {
                    x: start.x + 5,
                    y: start.y + 4,
                    ..start
                }
            );
            assert_eq!(
                seat.desktop_bounds(window.bounds().unwrap()),
                window.bounds().unwrap()
            );
        }
    }

    #[test]
    #[ignore = "requires the private Mutsumi model and stage atlas"]
    fn drag_frames_stay_visible_and_switch_to_standing_only_once() {
        use super::super::auto_walk::tests::{mutsumi, read_pose};
        use bongocat_runtime::ModelSettings;
        let mut capture = CoverCaptureSession::start(mutsumi()).unwrap();
        let client = capture.runtime.client();
        let generation = capture.overlay.renderer.model_generation;
        let bounds = capture.overlay.window.bounds_for_scale(60).unwrap();
        capture.overlay.resize(bounds).unwrap();
        for dressed in [false, true] {
            let seq = client
                .send(RuntimeCommand::SetModelSettings(ModelSettings {
                    mutsumi_stage_outfit: dressed,
                    ..Default::default()
                }))
                .unwrap();
            client.wait_for_command(seq, RUNTIME_TIMEOUT).unwrap();
            let mut seat = attach(&mut capture.overlay.window);
            let start = capture.overlay.window.bounds().unwrap();
            let n = start.height as usize;
            mouse(
                &capture.overlay.window,
                WM_NCLBUTTONDOWN,
                start.x + 90,
                start.y + 80,
            );
            for (i, dy) in [0, 3, -4, 1, 4, 72, 6, 0, 36].into_iter().enumerate() {
                let window = &mut capture.overlay.window;
                let drag = window._state.seat_drag.unwrap();
                seat.move_drag(
                    window,
                    drag,
                    POINT {
                        x: start.x + 90 + 8 * i as i32,
                        y: start.y + 80 + dy,
                    },
                    HWND::default(),
                )
                .unwrap();
                let pose = seat.pose(Duration::from_millis(150 * i as u64));
                assert_eq!(client.set_daydream(generation, pose), i < 5);
                let frame = read_pose(&mut capture);
                capture.overlay.sync_hit_region().unwrap();
                let pixels = frame.pixels();
                let bottom = pixels.chunks_exact(4).rposition(|p| p[3] > 128).unwrap() / n;
                assert_eq!(
                    bottom > n * 95 / 100,
                    i >= 5,
                    "outfit={dressed} frame={i} sole={bottom}"
                );
                assert!(pixels.chunks_exact(4).filter(|p| p[3] > 128).count() > n * n / 8);
                assert!(capture.overlay.window._state.seat_drag.is_some());
            }
            mouse(&capture.overlay.window, WM_LBUTTONUP, 90, 80);
            assert_eq!(
                seat.update(
                    &mut capture.overlay.window,
                    Duration::from_secs(2),
                    true,
                    true
                )
                .unwrap(),
                None
            );
        }
        capture.finish().unwrap();
    }

    #[test]
    fn only_a_completed_native_move_queues_a_drop() {
        let mut window = hidden_pet();
        window._state.seat_edge = Edge::visible(HWND::default(), WINDOW, SCREEN);
        let mut rect = RECT {
            left: -1412,
            top: 145,
            right: -1212,
            bottom: 345,
        };
        // SAFETY: this is a private hidden HWND, and the proposed move
        // rectangle lives through the synchronous call on the owner thread.
        unsafe {
            SendMessageW(window.hwnd, WM_EXITSIZEMOVE, None, None);
            assert!(!window._state.dropped);
            SendMessageW(window.hwnd, WM_ENTERSIZEMOVE, None, None);
            SendMessageW(
                window.hwnd,
                WM_MOVING,
                None,
                Some(LPARAM((&raw mut rect) as isize)),
            );
            assert_eq!(
                (rect.left, rect.top, rect.right, rect.bottom),
                (-1412, 160, -1212, 360)
            );
            assert!(!window._state.dropped);
            SendMessageW(window.hwnd, WM_EXITSIZEMOVE, None, None);
        }
        assert!(window._state.dropped && !window._state.moving);
    }

    #[test]
    #[ignore = "briefly shows nonactivating test windows to check their Z order"]
    fn a_covered_manual_seat_stands_up_and_cannot_be_selected_through_a_window() {
        let mut pet = hidden_pet();
        let home = pet.bounds().unwrap();
        // SAFETY: these private popups are confined to this test thread.
        // The owned player menu is destroyed with its host.
        unsafe {
            let popup = |owner, extra| {
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST | extra,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    260,
                    260,
                    360,
                    120,
                    owner,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                hwnd
            };
            let host = popup(None, WS_EX_APPWINDOW);
            let edge = Edge::visible(
                host,
                visible_frame(host).unwrap(),
                RECT {
                    left: 0,
                    top: 0,
                    right: 4096,
                    bottom: 4096,
                },
            )
            .unwrap();
            let mut seat = WindowSeat::default();
            let drop = Some((edge, 0.75));
            let now = Duration::from_secs(3);
            // Minimize the old host and focus a split-screen window.
            // Use the same real HWND for probing, with the work area
            // starting at the window's top to simulate the split.
            let flush = Edge {
                monitor: RECT {
                    top: edge.top,
                    ..edge.monitor
                },
                ..edge
            };
            let mut auto = WindowSeat {
                automatic: true,
                ..Default::default()
            };
            let mut follow = |edge| {
                let bounds = pet.bounds().unwrap();
                auto.apply_target(&mut pet, now, bounds, Some((edge, 0.5)), false, host)
                    .unwrap()
            };
            assert!(follow(flush).is_none());
            assert!(follow(edge).is_some());
            assert!(follow(flush).is_some());
            assert!(
                follow(Edge {
                    hwnd: HWND::default(),
                    ..flush
                })
                .is_none()
            );
            assert_eq!(pet.bounds().unwrap(), home);
            assert!(pet._state.seat_edge.is_none());
            assert!(
                seat.apply_target(&mut pet, now, home, drop, true, host)
                    .unwrap()
                    .is_some()
            );
            let seated = pet.bounds().unwrap();
            assert_eq!(seat.follow(host), Some((host, 0.75)));
            let menu = popup(Some(host), WS_EX_TOOLWINDOW);
            assert_eq!(edge.exposed_position(home, 0.75), Some(seated));
            DestroyWindow(menu).unwrap();
            let other = popup(None, WS_EX_APPWINDOW);
            let overlap = |x| {
                SetWindowPos(other, Some(HWND_TOPMOST), x, 210, 210, 190, SWP_NOACTIVATE).unwrap();
            };
            // A change of focus, or covering the left side only, is harmless.
            overlap(240);
            assert_eq!(seat.follow(other), Some((host, 0.75)));
            assert!(edge.exposed_position(home, 0.25).is_none());
            assert!(
                seat.apply_target(&mut pet, now, seated, drop, false, other)
                    .unwrap()
                    .is_some()
            );
            assert_eq!(pet.bounds().unwrap(), seated);
            // Moving the same window across the seat requires no focus change.
            overlap(410);
            assert_eq!(
                seat.apply_target(&mut pet, now, seated, drop, false, other)
                    .unwrap(),
                None
            );
            assert_eq!(pet.bounds().unwrap(), home);
            assert!(pet._state.seat_edge.is_none());
            assert!(seat.follow(other).is_none());
            assert_eq!(
                seat.apply_target(&mut pet, now, home, drop, true, other)
                    .unwrap(),
                None
            );
            assert!(seat.manual.is_none());
            // A lower window at the very same coordinates cannot cover the edge.
            SetWindowPos(
                host,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE,
            )
            .unwrap();
            assert_eq!(edge.exposed_position(home, 0.75), Some(seated));
            DestroyWindow(other).unwrap();
            DestroyWindow(host).unwrap();
        }
    }

    #[test]
    fn owned_player_menu_keeps_the_application_seat_and_drag_state() {
        // SAFETY: these are private windows on this thread. The owner is
        // shown without activation, and destroying it also destroys the popups.
        unsafe {
            let create = |owner, ex, style| {
                CreateWindowExW(
                    ex,
                    w!("STATIC"),
                    w!("seat test"),
                    style,
                    0,
                    0,
                    138,
                    202,
                    owner,
                    None,
                    None,
                    None,
                )
                .unwrap()
            };
            let app = create(None, WINDOW_EX_STYLE::default(), WS_OVERLAPPEDWINDOW);
            let _ = ShowWindow(app, SW_SHOWNOACTIVATE);
            let menu = create(Some(app), WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP);
            let nested = create(Some(menu), WS_EX_TOOLWINDOW, WS_POPUP);
            let borderless = create(Some(app), WINDOW_EX_STYLE::default(), WS_POPUP);
            let separate = create(Some(app), WS_EX_APPWINDOW, WS_POPUP);
            let mut seat = WindowSeat {
                automatic: true,
                ..Default::default()
            };
            seat.observe_focus(Some(app));
            seat.manual = Some((app, 0.28));
            for hwnd in [menu, nested, app, borderless, app] {
                assert_eq!(seat_host(hwnd), Some(app));
                let focus = seat.observe_focus(seat_host(hwnd));
                assert_eq!(seat.follow(focus), Some((app, 0.28)));
            }
            seat.manual = None;
            seat.detached = Some(app);
            for hwnd in [menu, app] {
                let focus = seat.observe_focus(seat_host(hwnd));
                assert_eq!(seat.follow(focus), None);
            }
            assert_eq!(seat_host(separate), Some(separate));
            DestroyWindow(app).unwrap();
        }
    }

    #[test]
    fn start_menu_and_activation_gaps_preserve_manual_position_and_detachment() {
        for name in [
            "StartMenuExperienceHost.exe",
            "SHELLEXPERIENCEHOST.EXE",
            "SearchHost.exe",
        ] {
            assert!(shell_process(name));
        }
        assert!(!shell_process("explorer.exe"));
        assert!(!shell_process("ApplicationFrameHost.exe"));
        let app = HWND(10usize as _);
        let other = HWND(20usize as _);
        let mut seat = WindowSeat {
            automatic: true,
            ..Default::default()
        };
        seat.observe_focus(Some(app));
        seat.manual = Some((app, 0.25));
        let focus = seat.observe_focus(None);
        assert_eq!(seat.follow(focus), Some((app, 0.25)));
        seat.manual = None;
        seat.detached = Some(app);
        for candidate in [None, Some(app)] {
            let focus = seat.observe_focus(candidate);
            assert_eq!(seat.follow(focus), None);
        }
        let focus = seat.observe_focus(Some(other));
        assert_eq!(seat.follow(focus), Some((other, 0.5)));
    }

    #[test]
    fn foreground_switch_crosses_distant_edges_and_keeps_the_original_zoom() {
        let a = HWND(10usize as _);
        let b = HWND(20usize as _);
        let mut seat = WindowSeat {
            automatic: true,
            ..Default::default()
        };
        seat.observe_focus(Some(a));
        seat.manual = Some((a, 0.25));
        seat.drop_foreground = Some(a);
        let left = Edge::visible(a, WINDOW, SCREEN).unwrap();
        let right = Edge::visible(
            b,
            RECT {
                left: 2650,
                right: 3650,
                top: 0,
                bottom: 800,
            },
            RECT {
                left: 1920,
                right: 3840,
                top: 0,
                bottom: 1080,
            },
        )
        .unwrap();
        let pet = left.place(OverlayWindowBounds::new(0, 0, 200, 200), 0.25);
        assert!(right.near(pet, POINT::default()).is_none());
        let focus = seat.observe_focus(Some(b));
        let (host, fraction) = seat.follow(focus).unwrap();
        assert_eq!(host, right.hwnd);
        let moved = right.place(pet, fraction);
        assert_eq!(moved, OverlayWindowBounds::new(3050, 0, 200, 200));
        let focus = seat.observe_focus(Some(a));
        let (host, fraction) = seat.follow(focus).unwrap();
        assert_eq!(host, left.hwnd);
        assert_eq!(left.place(moved, fraction), pet);
        seat.automatic = false;
        let focus = seat.observe_focus(Some(b));
        assert_eq!(seat.follow(focus), Some((a, 0.25)));
    }

    #[test]
    fn fullscreen_and_offscreen_edges_are_ignored() {
        for r in [
            SCREEN,
            RECT {
                top: -120,
                ..WINDOW
            },
            RECT {
                left: 100,
                right: 900,
                ..WINDOW
            },
            RECT {
                top: 1040,
                bottom: 1500,
                ..WINDOW
            },
        ] {
            assert!(Edge::visible(HWND::default(), r, SCREEN).is_none());
        }
    }

    #[test]
    fn edge_follows_the_window_and_keeps_the_hips_on_its_top_after_zoom() {
        for (x, y, h) in [(-1600, 300, 300), (-1510, 350, 420), (-1300, 246, 350)] {
            let rect = RECT {
                left: x,
                top: y,
                right: x + 800,
                ..WINDOW
            };
            let edge = Edge::visible(HWND::default(), rect, SCREEN).unwrap();
            let b = edge.place(OverlayWindowBounds::new(0, 0, h, h), 0.5);
            assert_eq!(b.x + h as i32 / 2, x + 400);
            assert!(b.y >= SCREEN.top);
            assert!((b.y as f64 + 0.7 * f64::from(h) - f64::from(y)).abs() <= 0.51);
            assert_eq!(b.height, h);
        }
    }

    #[test]
    fn sliding_preserves_the_zoom_and_horizontal_drop_position() {
        let edge = Edge::visible(HWND::default(), RECT { top: 170, ..WINDOW }, SCREEN).unwrap();
        for x in [-1550, -1210, -940] {
            let pet = OverlayWindowBounds::new(x, -5, 232, 232);
            let snapped = edge.slide(pet).unwrap();
            assert_eq!(snapped, OverlayWindowBounds::new(x, 8, 232, 232));
            assert_eq!(edge.place(pet, edge.fraction(snapped)), snapped);
            assert!(edge.slide(OverlayWindowBounds { y: 80, ..pet }).is_none());
            let high = Edge { top: 90, ..edge };
            let slid = high.slide(pet).unwrap();
            assert_eq!(
                slid,
                OverlayWindowBounds {
                    y: SCREEN.top,
                    ..pet
                }
            );
            assert_eq!(high.place(pet, high.fraction(slid)), slid);
            assert!(high.scale(slid.height) < 1.0);
        }
    }

    #[test]
    fn moving_the_sill_up_and_back_fits_the_gap_without_changing_zoom() {
        let monitor = RECT {
            top: -480,
            ..SCREEN
        };
        let mut edge = Edge::visible(HWND::default(), WINDOW, monitor).unwrap();
        for height in [100, 235, 350, 800] {
            let mut pet = OverlayWindowBounds::new(0, 0, height, height);
            let above = Edge::above_sill(height);
            for gap in (0..=above + 10).rev().chain(0..=above + 10) {
                edge.top = monitor.top + gap;
                pet = edge.place(pet, 0.35);
                assert_eq!(pet.x + height as i32 / 2, -1320);
                assert_eq!(pet.height, height);
                let scale = edge.scale(pet.height);
                assert!(pet.y >= monitor.top && scale <= 1.0);
                assert_eq!(scale == 1.0, gap >= above);
                let visible = height as f32 * scale;
                if gap >= 45 {
                    assert!((pet.y as f32 + 0.7 * visible - edge.top as f32).abs() <= 0.51);
                } else {
                    assert!((visible - 64.0).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    #[ignore = "requires the private Mutsumi model and stage atlas"]
    fn seated_music_pixels_and_hit_region_shrink_and_recover_together() {
        use super::super::auto_walk::tests::{mutsumi, read_pose};
        use bongocat_runtime::ModelSettings;
        let mut capture = CoverCaptureSession::start(mutsumi()).unwrap();
        let client = capture.runtime.client();
        let generation = capture.overlay.renderer.model_generation;
        let bounds = capture.overlay.window.bounds_for_scale(67).unwrap();
        capture.overlay.resize(bounds).unwrap();
        let n = capture.overlay.renderer.height;
        let edge = Edge::visible(HWND::default(), WINDOW, SCREEN).unwrap();
        for dressed in [false, true] {
            let seq = client
                .send(RuntimeCommand::SetModelSettings(ModelSettings {
                    mutsumi_stage_outfit: dressed,
                    ..Default::default()
                }))
                .unwrap();
            client.wait_for_command(seq, RUNTIME_TIMEOUT).unwrap();
            assert!(client.set_daydream(
                generation,
                Some(IdlePose::WindowSeat {
                    elapsed: Duration::from_secs(12),
                    music: Some((Duration::from_secs(12), Duration::from_secs(1))),
                })
            ));
            let full = Edge::above_sill(n);
            for gap in [full, full / 2, 0, full / 2, full] {
                let current = Edge { top: gap, ..edge };
                capture.overlay.window._state.seat_edge = Some(current);
                let frame = read_pose(&mut capture);
                capture.overlay.sync_hit_region().unwrap();
                let region = &capture.overlay.window._state.hit_region;
                let mut bottom = 0;
                for (i, p) in frame.pixels().chunks_exact(4).enumerate() {
                    let (x, y) = (i as i32 % n as i32, i as i32 / n as i32);
                    assert_eq!(region.contains(x, y), p[3] != 0);
                    if p[3] > 128 {
                        bottom = y;
                    }
                }
                let ratio = bottom as f32 / (n as f32 * current.scale(n));
                assert!((0.8..0.97).contains(&ratio), "gap={gap} sole={ratio}");
                assert_eq!(capture.overlay.renderer.height, n);
            }
        }
        capture.finish().unwrap();
    }

    #[test]
    fn dropping_near_an_edge_preserves_the_horizontal_drop_position() {
        let edge = Edge::visible(HWND::default(), WINDOW, SCREEN).unwrap();
        let pet = OverlayWindowBounds::new(-1500, 106, 200, 200);
        let pointer = POINT { x: -1400, y: 190 };
        let f = edge.near(pet, pointer).unwrap();
        assert_eq!(f, 0.25);
        assert_eq!(edge.place(pet, f).x, pet.x);
        assert!(
            edge.near(OverlayWindowBounds { y: 470, ..pet }, pointer)
                .is_none()
        );
        assert!(
            edge.near(OverlayWindowBounds { x: -700, ..pet }, pointer)
                .is_none()
        );
        assert!(
            edge.near(
                OverlayWindowBounds { y: 235, ..pet },
                POINT { x: -1400, y: 302 }
            )
            .is_some()
        );
    }
}

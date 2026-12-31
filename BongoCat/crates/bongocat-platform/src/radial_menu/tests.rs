use super::*;
use crate::RadialLabels;
use std::sync::mpsc::{Receiver, channel};

fn presentation() -> SystemMenuPresentation {
    SystemMenuPresentation {
        title: String::new(),
        tooltip: String::new(),
        open_settings: String::new(),
        model_window: String::new(),
        walk_right: String::new(),
        walk_right_available: true,
        auto_walk_enabled: true,
        auto_sit_enabled: true,
        radial: RadialLabels {
            outfit: "换装".into(),
            auto_sit: "自动坐窗沿".into(),
            guitar: "弹吉他".into(),
            desk: "趴桌".into(),
            juice: "喝果汁".into(),
            chat: "AI 聊天".into(),
            right: "向右走".into(),
            roam: "自主散步".into(),
            pin: "置顶".into(),
            hide: "隐藏".into(),
            settings: "设置".into(),
            quit: "退出".into(),
        },
        hide_overlay: String::new(),
        click_through: String::new(),
        always_on_top: String::new(),
        hide_on_pointer_hover: String::new(),
        check_for_updates: String::new(),
        quit: String::new(),
        overlay_visible: true,
        click_through_enabled: false,
        always_on_top_enabled: true,
        hide_on_pointer_hover_enabled: false,
        update_check_available: false,
    }
}

fn fixture(dpi: u32) -> (State, Receiver<Action>) {
    let (sender, receiver) = channel();
    let layout = Layout::fit(
        RECT {
            left: 700,
            top: 400,
            right: 963,
            bottom: 663,
        },
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi,
        12,
    );
    (
        State {
            layout,
            buttons: items(&presentation(), true, Some(false)),
            sender,
            started: Instant::now(),
            progress: Cell::new(1.),
            hover: Cell::new(None),
            pressed: Cell::new(None),
            closed: Cell::new(false),
            destroyed: Cell::new(false),
        },
        receiver,
    )
}

#[test]
fn available_actions_follow_model_and_window_mode() {
    let mut p = presentation();
    let all = items(&p, true, Some(false));
    assert_eq!(all.len(), 12);
    assert_eq!(all[11].action, Action::OpenChat);
    assert_eq!(all[2].action, Action::DrinkJuice);
    assert_eq!(all[2].label, "喝果汁");
    assert_eq!(all[8].action, Action::Quit);
    assert_eq!(all[8].label, "退出");
    assert_eq!(items(&p, true, None).len(), 11);
    assert!(
        items(&p, true, Some(true))
            .iter()
            .any(|item| item.action == Action::ToggleOutfit && item.active)
    );
    assert_eq!(
        all.iter()
            .filter(|b| b.active)
            .map(|b| b.action)
            .collect::<Vec<_>>(),
        [
            Action::ToggleAutoSit,
            Action::ToggleAutoWalk,
            Action::ToggleAlwaysOnTop
        ]
    );
    let basic = items(&p, false, None);
    assert_eq!(basic.len(), 6);
    assert_eq!(basic[0].action, Action::WalkRight);
    p.walk_right_available = false;
    assert_eq!(items(&p, true, Some(true)).len(), 4);
}

#[test]
fn fans_keep_their_anchor_and_clear_all_edges_throughout_opening() {
    let (mut s, _rx) = fixture(96);
    for (width, height) in [(800, 600), (2560, 1400), (900, 1600)] {
        let work = RECT {
            left: -width,
            top: -height,
            right: 0,
            bottom: 0,
        };
        for dpi in [96, 120, 144, 192] {
            for count in [4, 6, 9, 10, 11, 12] {
                s.buttons = items(&presentation(), true, Some(false));
                s.buttons.truncate(count);
                for x in [-width, -width + 131, -width / 2, -131, 0] {
                    for y in [-height, -height + 64, -height / 2, -64, 0] {
                        let pet = RECT {
                            left: x - 131,
                            top: y - 64,
                            right: x + 131,
                            bottom: y + 64,
                        };
                        s.layout = Layout::fit(pet, work, dpi, count);
                        let l = &s.layout;
                        assert_eq!(l.origin.x + l.center.0 as i32, x);
                        assert_eq!(l.origin.y + l.center.1 as i32, y);
                        assert!(l.origin.x >= work.left && l.origin.x + l.side <= work.right);
                        assert!(l.origin.y >= work.top && l.origin.y + l.side <= work.bottom);
                        for progress in [0., 0.5, 1.] {
                            s.progress.set(progress);
                            assert_eq!(s.hit(l.center.0, l.center.1), None);
                            for i in 0..count {
                                let (cx, cy) = l.point(i, progress);
                                let margin = 49. * l.scale - 0.01;
                                for v in [cx, cy] {
                                    assert!(
                                        (margin..=l.side as f32 - margin).contains(&v),
                                        "clipped at {x},{y}, {dpi} dpi, {count} buttons, {i}: {v} in {}",
                                        l.side
                                    );
                                }
                                assert_eq!(s.hit(cx, cy), Some(i));
                                for j in 0..i {
                                    let (px, py) = l.point(j, progress);
                                    assert!((cx - px).hypot(cy - py) > 76. * l.scale);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_top_edge_opens_down_and_a_corner_opens_diagonally() {
    let (mut s, _rx) = fixture(120);
    assert_eq!(s.layout.rows.len(), 1);
    let work = RECT {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1400,
    };
    for (name, x, rows) in [("top", 1280, 2), ("corner", 130, 3)] {
        let pet = RECT {
            left: x - 130,
            top: 14,
            right: x + 130,
            bottom: 250,
        };
        s.layout = Layout::fit(pet, work, 120, s.buttons.len());
        let l = &s.layout;
        assert_eq!(l.rows.len(), rows);
        let side = l.side as u32;
        let pixels = paint::preview(&s);
        for i in 0..s.buttons.len() {
            let (cx, cy) = l.point(i, 1.);
            assert!(cy > l.center.1);
            assert!(rows == 2 || cx > l.center.0);
            assert_eq!(
                pixels[((cy as u32 * side + cx as u32) * 4 + 3) as usize],
                255
            );
        }
        if let Some(dir) = std::env::var_os("BONGOCAT_FAN_PREVIEW_DIR") {
            let path = std::path::PathBuf::from(dir).join(format!("menu-{name}.png"));
            image::save_buffer(path, &pixels, side, side, image::ColorType::Rgba8).unwrap();
        }
    }
}

#[test]
fn circles_fit_negative_monitors_and_have_separate_hit_targets() {
    let (mut s, _rx) = fixture(96);
    for dpi in [96, 120, 144, 192] {
        for width in [800, 1920] {
            let work = RECT {
                left: -width,
                top: -600,
                right: 0,
                bottom: 0,
            };
            for (left, top) in [(-width, -600), (-263, -263), (-width, -263), (-263, -600)] {
                s.layout = Layout::fit(
                    RECT {
                        left,
                        top,
                        right: left + 263,
                        bottom: top + 263,
                    },
                    work,
                    dpi,
                    12,
                );
                let l = &s.layout;
                assert!(l.origin.x >= work.left && l.origin.x + l.side <= work.right);
                assert!(l.origin.y >= work.top && l.origin.y + l.side <= work.bottom);
                assert_eq!(s.hit(l.center.0, l.center.1), None);
                for progress in [0., 1.] {
                    s.progress.set(progress);
                    for i in 0..12 {
                        let (x, y) = l.point(i, progress);
                        let (nx, ny) = l.point((i + 1) % 12, progress);
                        assert!((x - nx).hypot(y - ny) > 76. * l.scale);
                        assert_eq!(s.hit(x, y), Some(i));
                    }
                }
            }
        }
    }
}

#[test]
fn layered_surface_has_a_clear_center_and_opaque_actions() {
    let (s, _rx) = fixture(144);
    s.hover.set(Some(0));
    let side = s.layout.side as u32;
    let pixels = paint::preview(&s);
    let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
    assert_eq!(alpha(side / 2, side / 2), 0);
    for i in 0..12 {
        let (x, y) = s.layout.point(i, 1.);
        assert_eq!(alpha(x as u32, y as u32), 255);
    }
    if let Some(path) = std::env::var_os("BONGOCAT_RADIAL_PREVIEW") {
        image::save_buffer(path, &pixels, side, side, image::ColorType::Rgba8).unwrap();
    }
}

#[test]
fn hidden_window_dispatches_a_single_action_and_releases_state() {
    for (index, expected) in [
        (0, Action::PlayGuitar),
        (2, Action::DrinkJuice),
        (8, Action::Quit),
        (11, Action::OpenChat),
    ] {
        check_click(index, expected);
    }
}

fn check_click(index: usize, expected: Action) {
    let (s, rx) = fixture(96);
    let (x, y) = s.layout.point(index, 1.);
    let pos = LPARAM(((y as isize) << 16) | x as isize);
    // SAFETY: a private, hidden window owned and destroyed on the test thread.
    unsafe {
        let class = w!("BongoCat.RadialMenu.Test");
        let instance = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(window_proc),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
        .unwrap();
        let menu = RadialMenu {
            hwnd,
            state: Box::new(s),
        };
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            std::ptr::from_ref(&*menu.state) as isize,
        );
        paint::present(hwnd, &menu.state).unwrap();
        for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONUP] {
            SendMessageW(hwnd, msg, None, Some(pos));
        }
        assert!(menu.closed());
        assert_eq!(rx.try_recv(), Ok(expected));
        assert!(rx.try_recv().is_err());
        drop(menu);
        assert!(!IsWindow(Some(hwnd)).as_bool());
    }
}

#[test]
#[ignore = "briefly opens a real Windows popup and captures the mouse"]
fn owned_popup_releases_capture_on_escape_click_and_owner_shutdown() {
    // SAFETY: both windows belong to this test thread. Use messages directed
    // only at the owned popup and never move the physical cursor.
    unsafe {
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            400,
            320,
            263,
            263,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(owner.0 as isize).unwrap());
        for n in 0..6 {
            if n == 4 {
                // Simulate the reduced seated silhouette at the top left.
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                GetMonitorInfoW(
                    MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                    &mut info,
                )
                .ok()
                .unwrap();
                SetWindowPos(
                    owner,
                    None,
                    info.rcWork.left,
                    info.rcWork.top,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                )
                .unwrap();
                let region = CreateRectRgn(100, 4, 175, 60);
                assert_ne!(SetWindowRgn(owner, Some(region), false), 0);
            }
            let (sender, rx) = channel();
            let menu =
                RadialMenu::open(handle, &presentation(), true, Some(false), sender).unwrap();
            let hwnd = menu.hwnd;
            assert_eq!(GetCapture(), hwnd);
            assert_eq!(GetWindow(hwnd, GW_OWNER).unwrap(), owner);
            assert!(IsWindowVisible(hwnd).as_bool());
            let key =
                |k: VIRTUAL_KEY| SendMessageW(hwnd, WM_KEYDOWN, Some(WPARAM(k.0 as usize)), None);
            match n {
                0 => {
                    key(VK_ESCAPE);
                }
                1 => {
                    key(VK_RIGHT);
                    key(VK_RIGHT);
                    key(VK_RETURN);
                    assert_eq!(rx.try_recv(), Ok(Action::RestAtDesk));
                }
                2 => {
                    for _ in 0..4 {
                        key(VK_RIGHT);
                    }
                    key(VK_RETURN);
                    assert_eq!(rx.try_recv(), Ok(Action::ToggleOutfit));
                }
                3 => {
                    SendMessageW(hwnd, WM_LBUTTONDOWN, None, None);
                }
                4 => {
                    let layout = &menu.state.layout;
                    let mut pet = RECT::default();
                    GetWindowRect(owner, &mut pet).unwrap();
                    assert_eq!(layout.rows.len(), 3);
                    assert_eq!(layout.origin.x + layout.center.0 as i32, pet.left + 131);
                    assert_eq!(layout.origin.y + layout.center.1 as i32, pet.top + 32);
                    let (x, y) = layout.point(2, menu.state.progress.get());
                    let at = LPARAM(((y as isize) << 16) | x as isize);
                    SendMessageW(hwnd, WM_LBUTTONDOWN, None, Some(at));
                    SendMessageW(hwnd, WM_LBUTTONUP, None, Some(at));
                    assert_eq!(rx.try_recv(), Ok(Action::DrinkJuice));
                }
                _ => {
                    DestroyWindow(owner).unwrap();
                }
            }
            assert!(menu.closed());
            assert_ne!(GetCapture(), hwnd);
            assert!(rx.try_recv().is_err());
        }
    }
}

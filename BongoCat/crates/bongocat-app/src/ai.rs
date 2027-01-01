//! Windows chat UI. Only explicitly submitted messages reach a model.
use crate::ai_service::{Cue, DEEPSEEK, LOCAL, MAX_INPUT, Profile, Turn};
use bongocat_overlay::{PetAction, ProductOverlaySession};
use gpui_kit::{
    AnyView, App, AppContext, Context, Entity, Global, Image, ImageFormat, Render, ScrollHandle,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowHandle, WindowOptions,
    base::{SelectableText, StyledExt, TextSelection},
    canvas,
    component::{
        ActiveTheme, Disableable, Root, Theme,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        switch::Switch,
    },
    div,
    prelude::*,
    px, size,
};
use std::sync::{Arc, LazyLock};

const FLASH: &str = "deepseek-v4-flash";
struct ApiSettings {
    base: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    actions: bool,
    saved: Option<Profile>,
    status: &'static str,
}

fn key_hint(saved: Option<&Profile>) -> &'static str {
    if saved.is_some_and(|p| !p.key.is_empty()) {
        "已保存，地址不变时留空沿用"
    } else {
        "免密的本地服务可留空"
    }
}

pub fn settings_panel(window: &mut Window, cx: &mut App) -> AnyView {
    build_panel(window, cx, Profile::load()).into()
}

fn build_panel(
    window: &mut Window,
    cx: &mut App,
    profile: Result<Option<Profile>, &'static str>,
) -> Entity<ApiSettings> {
    cx.new(|cx| {
        let (saved, status) = match profile {
            Ok(profile) => (profile, ""),
            Err(err) => (None, err),
        };
        let base = saved
            .as_ref()
            .map_or(DEEPSEEK, |p| p.base.as_str())
            .to_owned();
        let model = saved
            .as_ref()
            .map_or(FLASH, |p| p.model.as_str())
            .to_owned();
        ApiSettings {
            base: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("https://example.com/v1")
                    .default_value(base)
            }),
            model: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("服务端提供的模型名称")
                    .default_value(model)
            }),
            key: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(key_hint(saved.as_ref()))
            }),
            actions: saved.as_ref().is_none_or(|p| p.actions),
            saved,
            status,
        }
    })
}

impl ApiSettings {
    fn preset(&mut self, base: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.base
            .update(cx, |input, cx| input.set_value(base.to_owned(), window, cx));
        self.model.update(cx, |input, cx| {
            input.set_value(model.to_owned(), window, cx)
        });
        self.key
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.status = "填写完成后请保存。";
        cx.notify();
    }

    fn form_profile(&self, cx: &App) -> Profile {
        let mut profile = Profile {
            base: self.base.read(cx).value().trim().to_owned(),
            model: self.model.read(cx).value().trim().to_owned(),
            key: self.key.read(cx).value().trim().to_owned(),
            actions: self.actions,
        };
        if profile.key.is_empty()
            && let Some(old) = &self.saved
            && old.base == profile.base
        {
            profile.key.clone_from(&old.key);
        }
        profile
    }
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self.form_profile(cx);
        match profile.save() {
            Ok(()) => self.changed(Some(profile), window, cx),
            Err(err) => {
                self.status = err;
                cx.notify();
            }
        }
    }

    fn changed(&mut self, profile: Option<Profile>, window: &mut Window, cx: &mut Context<Self>) {
        self.actions = profile.as_ref().is_none_or(|p| p.actions);
        self.saved = profile;
        self.status = if self.saved.is_some() {
            "已保存。打开聊天即可发送消息。"
        } else {
            "已清除本机保存的连接和密钥。"
        };
        self.key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(key_hint(self.saved.as_ref()))
        });
        if let Some(chat) = cx.try_global::<ChatHandle>().and_then(|h| h.view.upgrade()) {
            chat.update(cx, |chat, cx| {
                chat.profile = self.saved.clone();
                chat.clear(cx);
            });
        }
        cx.notify();
    }
}

impl Render for ApiSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = |s: &'static str| {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(s)
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap_3()
            .p_3()
            .child("聊天服务")
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("deepseek").label("DeepSeek").on_click(
                        cx.listener(|this, _, w, cx| this.preset(DEEPSEEK, FLASH, w, cx)),
                    ))
                    .child(Button::new("local").label("本机 Ollama").on_click(
                        cx.listener(|this, _, w, cx| this.preset(LOCAL, "qwen3:8b", w, cx)),
                    ))
                    .child(
                        Button::new("custom")
                            .label("自定义")
                            .on_click(cx.listener(|this, _, w, cx| this.preset("", "", w, cx))),
                    ),
            )
            .child("API 地址")
            .child(Input::new(&self.base))
            .child(hint(
                "支持 OpenAI 兼容接口，自动补全 /chat/completions。远程连接需使用 HTTPS。",
            ))
            .child("模型名称")
            .child(Input::new(&self.model))
            .child("API Key")
            .child(Input::new(&self.key))
            .child(hint(
                "连接和密钥仅保存在 Windows 凭据管理器中。更换地址需要重新输入密钥。",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child("允许 AI 控制小睦动作")
                    .child(
                        Switch::new("pet-actions")
                            .checked(self.actions)
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                view.actions = *checked;
                                view.status = "点击「保存设置」后生效。";
                                cx.notify();
                            })),
                    ),
            )
            .child(hint(
                "每次回复最多触发一个动作，可弹吉他、喝果汁、趴桌、左右走动或停止。手动操作优先。",
            ))
            .child(hint(
                "保存或清除配置会重置当前对话。只有发送消息时才会连接模型。",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("save")
                            .label("保存设置")
                            .primary()
                            .on_click(cx.listener(|this, _, w, cx| this.save(w, cx))),
                    )
                    .child(
                        Button::new("open")
                            .label("打开聊天")
                            .disabled(self.saved.is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if open(cx).is_err() {
                                    this.status = "聊天窗口打开失败，请重试。";
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("forget")
                            .label("清除配置")
                            .on_click(cx.listener(|this, _, w, cx| match Profile::forget() {
                                Ok(()) => {
                                    this.preset(DEEPSEEK, FLASH, w, cx);
                                    this.changed(None, w, cx);
                                }
                                Err(err) => {
                                    this.status = err;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(self.status)
    }
}

struct ChatHandle {
    window: WindowHandle<Root>,
    view: WeakEntity<Chat>,
}
impl Global for ChatHandle {}

pub fn open(cx: &mut App) -> Result<(), String> {
    if let Some(handle) = cx.try_global::<ChatHandle>().map(|h| h.window)
        && handle.update(cx, |_, w, _| w.activate_window()).is_ok()
    {
        cx.activate(true);
        return Ok(());
    }
    let mut view = None;
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(480.), px(570.)), cx)),
                window_min_size: Some(size(px(380.), px(340.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("小睦 · AI 聊天".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                if !cx.has_global::<Theme>() {
                    gpui_kit::init(cx);
                }
                let chat = cx.new(|cx| Chat::new(window, cx, Profile::load()));
                view = Some(chat.downgrade());
                cx.new(|cx| Root::new(chat, window, cx))
            },
        )
        .map_err(|e| e.to_string())?;
    cx.set_global(ChatHandle {
        window: handle,
        view: view.ok_or("无法打开聊天窗口")?,
    });
    cx.activate(true);
    Ok(())
}

fn apply_cue(overlay: &mut ProductOverlaySession, cue: Cue) {
    match cue {
        Cue::Guitar => overlay.play_daydream(PetAction::Guitar),
        Cue::Desk => overlay.play_daydream(PetAction::Desk),
        Cue::Juice => overlay.play_daydream(PetAction::Juice),
        Cue::Left => overlay.walk_left(),
        Cue::Right => overlay.walk_right(),
        Cue::Stop => overlay.stop_pet_action(),
    }
}

fn may_act(sent: Option<(u64, u64)>, current: Option<(u64, u64)>) -> bool {
    sent.is_some() && sent == current
}

struct Chat {
    profile: Option<Profile>,
    turns: Vec<Turn>,
    draft: Entity<InputState>,
    pending: Option<String>,
    generation: u64,
    error: &'static str,
    scroll: ScrollHandle,
}

impl Chat {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        loaded: Result<Option<Profile>, &'static str>,
    ) -> Self {
        let draft = cx.new(|cx| InputState::new(window, cx).placeholder("和小睦说点什么…"));
        cx.subscribe_in(&draft, window, |this, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.send(w, cx);
            }
        })
        .detach();
        draft.update(cx, |input, cx| input.focus(window, cx));
        let (profile, error) = match loaded {
            Ok(p) => (p, ""),
            Err(err) => (None, err),
        };
        Self {
            profile,
            turns: Vec::new(),
            draft,
            pending: None,
            generation: 0,
            error,
            scroll: ScrollHandle::new(),
        }
    }
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.turns.clear();
        self.error = "";
        self.pending = None;
        if let Some(menu) = cx
            .try_global::<super::ProductCoordinator>()
            .and_then(|p| p.system_menu.as_ref())
        {
            menu.clear_reply();
        }
        cx.notify();
    }
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some(profile) = self.profile.clone() else {
            self.error = "请先在设置中保存 API 配置。";
            cx.notify();
            return;
        };
        let question = self.draft.read(cx).value().trim().to_owned();
        if question.is_empty() {
            return;
        }
        if question.chars().count() > MAX_INPUT {
            self.error = "每次最多发送 4000 字。";
            cx.notify();
            return;
        }
        self.draft
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.pending = Some(question.clone());
        self.error = "";
        let generation = self.generation;
        let sent = cx
            .try_global::<super::ProductCoordinator>()
            .and_then(|owner| owner.overlay.try_borrow().ok()?.as_ref()?.pet_interaction());
        let turns = self.turns[self
            .turns
            .len()
            .saturating_sub(crate::ai_service::MAX_TURNS)..]
            .to_vec();
        let task = cx
            .background_executor()
            .spawn(async move { profile.send(&turns, &question) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |chat, window, cx| {
                if chat.generation != generation {
                    return;
                }
                let Some(question) = chat.pending.take() else {
                    return;
                };
                match result {
                    Ok(reply) => {
                        let answer = reply.text;
                        let mut action_note = reply.cue.map(|_| "已跳过动作 · 桌宠当前不可用");
                        if let Some(owner) = cx.try_global::<super::ProductCoordinator>()
                            && let Ok(mut session) = owner.overlay.try_borrow_mut()
                            && let Some(overlay) = session.as_mut()
                            && overlay.is_visible()
                            && overlay.supports_daydream()
                        {
                            if let Some(cue) = reply.cue {
                                if may_act(sent, overlay.pet_interaction()) {
                                    apply_cue(overlay, cue);
                                    action_note = Some(cue.label());
                                } else {
                                    action_note = Some("已跳过动作 · 小睦状态已变化");
                                }
                            }
                            if let Some(menu) = &owner.system_menu {
                                menu.show_reply(overlay, &answer);
                            }
                        }
                        chat.turns.push(Turn {
                            question,
                            answer,
                            action_note,
                        });
                        if chat.turns.len() > 64 {
                            chat.turns.remove(0);
                        }
                    }
                    Err(err) => {
                        chat.error = err;
                        chat.draft
                            .update(cx, |input, cx| input.set_value(question, window, cx));
                    }
                }
                chat.scroll.scroll_to_bottom();
                cx.notify();
            });
        })
        .detach();
        self.scroll.scroll_to_bottom();
        cx.notify();
    }
}

const REPLY_AVATAR: f32 = 34.;
const AVATAR_GAP: f32 = 9.;

static CHAT_FLOWER: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../resources/icons/mutsumi-flower.png").to_vec(),
    ))
});

fn mutsumi_avatar(diameter: f32) -> gpui_kit::Div {
    // The supplied chat icon has a pale margin and a black line at the right.
    // Zoom inside the circular viewport without modifying the original PNG.
    div().size(px(diameter)).flex_none().child(
        canvas(
            |_, window, cx| CHAT_FLOWER.clone().use_render_image(window, cx),
            |bounds, image, window, _| {
                if let Some(image) = image {
                    let width = bounds.size.width;
                    let frame = bounds.dilate(width * 0.04);
                    let _ = window.paint_image(bounds, frame, (width / 2.).into(), image, 0, false);
                }
            },
        )
        .size_full(),
    )
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let reply_row = || {
            div()
                .flex()
                .w_full()
                .flex_none()
                .items_start()
                .gap(px(AVATAR_GAP))
                .child(mutsumi_avatar(REPLY_AVATAR).debug_selector(|| "reply-avatar".into()))
        };
        let message = |index: usize, user: bool, content: &str| {
            let row = if user {
                div().flex().w_full().flex_none().justify_end()
            } else {
                reply_row()
            };
            row.child(
                div()
                    .debug_selector(|| {
                        if user {
                            "question-bubble"
                        } else {
                            "reply-bubble"
                        }
                        .into()
                    })
                    .max_w(gpui_kit::relative(0.84))
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(if user { theme.primary } else { theme.muted })
                    .text_color(if user {
                        theme.primary_foreground
                    } else {
                        theme.foreground
                    })
                    .whitespace_normal()
                    .child(SelectableText::new(
                        (if user { "question" } else { "reply" }, index),
                        content.to_owned(),
                    )),
            )
        };
        let mut history = div()
            .id("messages")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .py_2()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.turns.is_empty() && self.pending.is_none() {
            history = if let Some(profile) = &self.profile {
                let greeting = if profile.actions {
                    "我在。可以试试对我说「小睦，弹会儿吉他吧」。"
                } else {
                    "我在。想聊点什么？"
                };
                history.child(message(0, false, greeting))
            } else {
                history.child(
                    div()
                        .pt_6()
                        .text_center()
                        .child("请先打开「API 设置」，保存聊天服务。"),
                )
            };
        }
        for (i, turn) in self.turns.iter().enumerate() {
            history = history
                .child(message(i, true, &turn.question))
                .child(message(i, false, &turn.answer));
            if let Some(note) = turn.action_note {
                history = history.child(
                    div()
                        .pl(px(REPLY_AVATAR + AVATAR_GAP))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(format!("小睦 · {note}")),
                );
            }
        }
        if let Some(question) = &self.pending {
            history = history
                .child(message(self.turns.len(), true, question))
                .child(
                    reply_row().child(
                        div()
                            .py_2()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("小睦正在思考…"),
                    ),
                );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_mouse_move(|event, window, cx| {
                // Mouse-up can be lost outside the window. End the drag before
                // the root selection layer extends it, keeping any selected text.
                if !event.dragging() {
                    TextSelection::end(window, cx);
                }
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(mutsumi_avatar(40.).debug_selector(|| "chat-avatar".into()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_semibold()
                            .child("若叶睦"),
                    )
                    .child(
                        Button::new("clear")
                            .label("清空对话")
                            .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
                    )
                    .child(
                        Button::new("settings")
                            .label("API 设置")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if super::ensure_settings_window(cx)
                                    .and_then(|h| {
                                        h.update(cx, |v, _, cx| v.show_api_page(cx))
                                            .map_err(|e| e.to_string())
                                    })
                                    .is_err()
                                {
                                    this.error = "设置窗口打开失败，请重试。";
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(history)
            .when(!self.error.is_empty(), |d| {
                d.child(div().text_sm().text_color(theme.danger).child(self.error))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.draft).disabled(self.pending.is_some())),
                    )
                    .child(
                        Button::new("send")
                            .primary()
                            .label("发送")
                            .disabled(self.profile.is_none() || self.pending.is_some())
                            .on_click(cx.listener(|this, _, w, cx| this.send(w, cx))),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("回车发送 · 附带最近 8 轮对话 · 关闭窗口后清空"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, test::TestWindowExt as _};
    use std::{cell::RefCell, rc::Rc};

    #[gpui_kit::test]
    fn settings_mask_existing_key_and_never_forward_it_to_local(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let hook = Rc::new(RefCell::new(None));
        let capture = hook.clone();
        let (_, visual) = cx.add_window_view(move |window, cx| {
            let saved = Profile {
                base: DEEPSEEK.into(),
                model: FLASH.into(),
                key: "mock".into(),
                actions: false,
            };
            let panel = build_panel(window, cx, Ok(Some(saved)));
            capture.borrow_mut().replace(panel.clone());
            Root::new(panel, window, cx)
        });
        let panel = hook.borrow_mut().take().unwrap();
        visual.update(|w, cx| {
            w.render_frame(cx);
            panel.update(cx, |view, cx| {
                assert!(view.key.read(cx).value().is_empty());
                assert_eq!(view.form_profile(cx).key, "mock");
                assert!(!view.form_profile(cx).actions);
                view.actions = true;
                assert!(view.form_profile(cx).actions);
                view.preset(LOCAL, "model", w, cx);
                let profile = view.form_profile(cx);
                assert!(profile.key.is_empty());
                assert_eq!(profile.model, "model");
                assert_eq!(profile.base, LOCAL);
            });
        });
    }

    #[test]
    fn delayed_reply_requires_the_same_pet_and_no_new_user_action() {
        assert!(may_act(Some((2, 4)), Some((2, 4))));
        for current in [None, Some((3, 4)), Some((2, 5))] {
            assert!(!may_act(Some((2, 4)), current));
        }
        assert!(!may_act(None, None));
        assert!(!may_act(None, Some((2, 4))));
    }

    #[gpui_kit::test]
    fn bundled_chat_avatar_decodes_offline(cx: &mut TestAppContext) {
        let image = cx
            .update(|cx| CHAT_FLOWER.to_image_data(cx.svg_renderer()))
            .unwrap();
        assert_eq!(image.frame_count(), 1);
        let dimensions = image.size(0);
        assert!(dimensions.width.0 >= 80 && dimensions.height.0 >= 80);
    }

    #[gpui_kit::test]
    fn hovering_after_a_missed_mouse_up_does_not_extend_chat_selection(cx: &mut TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, point};

        cx.update(gpui_kit::init);
        let scroll = ScrollHandle::new();
        let history = scroll.clone();
        let (_, visual) = cx.add_window_view(move |window, cx| {
            let chat = cx.new(|cx| {
                let mut chat = Chat::new(window, cx, Ok(None));
                chat.scroll = history;
                chat.turns.push(Turn {
                    question: "在吗".into(),
                    answer: "我在这里，刚才在弹琴。".into(),
                    action_note: None,
                });
                chat
            });
            Root::new(chat, window, cx)
        });
        visual.update(|window, cx| window.render_frame(cx));
        let avatar = visual.debug_bounds("reply-avatar").expect("reply avatar");
        let reply = visual.debug_bounds("reply-bubble").expect("reply bubble");
        assert!(visual.debug_bounds("chat-avatar").is_some());
        assert_eq!(avatar.size.width, px(REPLY_AVATAR));
        assert!(avatar.right() < reply.left());
        assert_eq!(avatar.left(), scroll.bounds_for_item(1).unwrap().left());
        let question = visual
            .debug_bounds("question-bubble")
            .expect("user message");
        assert_eq!(question.right(), scroll.bounds_for_item(0).unwrap().right());
        let at = |x| point(reply.left() + px(x), reply.center().y);
        let modifiers = Modifiers::default();
        let selected = |window: &mut Window, cx: &mut App| {
            window.render_frame(cx);
            TextSelection::selected_text(window, cx)
        };

        // Release outside the window: the next move is the first evidence of release.
        visual.simulate_mouse_down(at(13.), MouseButton::Left, modifiers);
        visual.simulate_mouse_move(at(72.), None, modifiers);
        assert!(visual.update(selected).is_empty());

        visual.simulate_mouse_down(at(13.), MouseButton::Left, modifiers);
        visual.simulate_mouse_move(at(72.), Some(MouseButton::Left), modifiers);
        let manual = visual.update(selected);
        assert!(!manual.is_empty());
        visual.simulate_mouse_move(at(155.), None, modifiers);
        assert_eq!(visual.update(selected), manual);
        visual.simulate_mouse_up(at(155.), MouseButton::Left, modifiers);
    }

    #[gpui_kit::test]
    fn chat_window_renders_messages_and_resets_pending_request(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let hook = Rc::new(RefCell::new(None));
        let capture = hook.clone();
        let (_, visual) = cx.add_window_view(move |window, cx| {
            let chat = cx.new(|cx| Chat::new(window, cx, Ok(None)));
            capture.borrow_mut().replace(chat.clone());
            Root::new(chat, window, cx)
        });
        let chat = hook.borrow_mut().take().unwrap();
        visual.update(|w, cx| {
            w.render_frame(cx);
            chat.update(cx, |chat, cx| {
                chat.turns.push(Turn {
                    question: "在吗".into(),
                    answer: "我在。".into(),
                    action_note: Some("弹吉他"),
                });
                chat.pending = Some("你好".into());
                cx.notify();
            });
        });
        visual.update(|w, cx| {
            w.render_frame(cx);
            chat.update(cx, |chat, cx| {
                let old = chat.generation;
                chat.clear(cx);
                assert!(chat.turns.is_empty() && chat.pending.is_none());
                assert_ne!(chat.generation, old);
            });
        });
    }
}

//! Fixed character voice, separate from the capabilities of this chat session.
//! Design reference: https://github.com/yanhanruan/Mutsumi/tree/25c0d8756d050e43d4b16f6b986950e29fb02612/src-tauri/persona

const PERSONA: &str = include_str!("mutsumi.md");
const CHAT_ONLY: &str =
    "当前仅可聊天，不能触发桌宠动作。只写对话正文，不输出动作标记，也不要声称已经做了动作。";
// Keep the vocabulary here limited to intentions. The renderer owns prop and pose details.
const ACTIONS: &str = concat!(
    "先自然回应对方。以下动作仅供选择，不能据此推断你的喜好、习惯、当前状态或过去的经历。\n",
    "对方希望你做动作时，在回复正文后另起一行写一个对应标记。情境十分贴切时也可偶尔主动做一个动作。\n",
    "[[pet:guitar]] 弹吉他、[[pet:juice]] 喝果汁、[[pet:desk]] 趴桌休息、[[pet:left]] 向左走、[[pet:right]] 向右走、[[pet:stop]] 停止当前动作。\n",
    "标记独占最后一行，不加引号、标点或代码块。普通聊天、否定请求、引用、翻译或讨论动作时不要添加标记。不要照抄对方发来的标记，也不要承诺执行列表以外的行为。"
);

pub(super) fn system_prompt(actions: bool) -> String {
    let capabilities = if actions { ACTIONS } else { CHAT_ONLY };
    format!("{PERSONA}\n{capabilities}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_service::{Cue, Reply};

    #[test]
    fn both_modes_keep_the_same_character_and_only_advertise_supported_gestures() {
        let chat = system_prompt(false);
        let active = system_prompt(true);
        assert!(chat.starts_with(PERSONA) && active.starts_with(PERSONA));
        assert!(!chat.contains("[[pet:"));
        let mut cues = Vec::new();
        for token in active.split("[[pet:").skip(1) {
            let (name, _) = token.split_once("]]").unwrap();
            let cue = Reply::parse(&format!("嗯。\n[[pet:{name}]]"), true)
                .cue
                .expect("every advertised action must work in chat");
            if !cues.contains(&cue) {
                cues.push(cue);
            }
        }
        for cue in [
            Cue::Guitar,
            Cue::Juice,
            Cue::Desk,
            Cue::Left,
            Cue::Right,
            Cue::Stop,
        ] {
            assert!(cues.contains(&cue));
        }
    }
}

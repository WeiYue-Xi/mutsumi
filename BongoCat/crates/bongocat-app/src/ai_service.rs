//! Chat completions with one optional, strictly enumerated desktop pet gesture.
mod persona;

use serde::{Deserialize, Serialize};
use std::{io::Read, time::Duration};
use url::{Host, Url};

pub const DEEPSEEK: &str = "https://api.deepseek.com/v1";
pub const LOCAL: &str = "http://127.0.0.1:11434/v1";
pub const MAX_TURNS: usize = 8;
pub const MAX_INPUT: usize = 4000;
const MAX_BYTES: usize = 1024 * 1024;
const PRODUCTION: bool = cfg!(feature = "production");

fn actions_enabled() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cue {
    Guitar,
    Juice,
    Desk,
    Left,
    Right,
    Stop,
}

impl Cue {
    pub fn label(self) -> &'static str {
        match self {
            Self::Guitar => "弹吉他",
            Self::Juice => "喝果汁",
            Self::Desk => "趴桌休息",
            Self::Left => "向左走",
            Self::Right => "向右走",
            Self::Stop => "停止当前动作",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct Reply {
    pub text: String,
    pub cue: Option<Cue>,
}

impl Reply {
    // Use an optional final line for models without tool calling. Never infer a
    // command from ordinary words, user input or an earlier turn.
    fn parse(content: &str, enabled: bool) -> Self {
        let (body, last) = content.rsplit_once('\n').unwrap_or(("", content));
        let Some(token) = last
            .trim()
            .strip_prefix("[[pet:")
            .and_then(|v| v.strip_suffix("]]"))
        else {
            return Self {
                text: content.into(),
                cue: None,
            };
        };
        let mut cue = match token {
            "guitar" => Some(Cue::Guitar),
            "juice" => Some(Cue::Juice),
            "desk" => Some(Cue::Desk),
            "left" => Some(Cue::Left),
            "right" => Some(Cue::Right),
            "stop" => Some(Cue::Stop),
            _ => None,
        };
        if !enabled || body.contains("[[pet:") || body.contains("```") {
            cue = None;
        }
        let text = body
            .lines()
            .filter(|line| !line.trim().starts_with("[[pet:"))
            .collect::<Vec<_>>()
            .join("\n");
        let text = text.trim();
        Self {
            text: if text.is_empty() {
                "嗯。".into()
            } else {
                text.into()
            },
            cue,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub base: String,
    pub model: String,
    pub key: String,
    #[serde(default = "actions_enabled")]
    pub actions: bool,
}

#[derive(Clone)]
pub struct Turn {
    pub question: String,
    pub answer: String,
    pub action_note: Option<&'static str>,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Deserialize)]
struct Completion {
    choices: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    message: Answer,
}
#[derive(Deserialize)]
struct Answer {
    content: String,
}

impl Profile {
    fn endpoint(&self) -> Result<Url, &'static str> {
        let invalid = "请填写有效的 API 地址，不含用户名、密码、查询参数或片段。";
        let mut url = Url::parse(self.base.trim()).map_err(|_| invalid)?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.host().is_none()
        {
            return Err(invalid);
        }
        let local = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain("localhost")) => true,
            _ => false,
        };
        if !(url.scheme() == "https" || local && url.scheme() == "http") {
            return Err("远程服务请使用 HTTPS。仅本机模型可以使用 HTTP。");
        }
        if self.model.trim().is_empty() || self.model.len() > 200 {
            return Err("请填写服务端提供的模型名称。");
        }
        if !self.key.bytes().all(|b| b.is_ascii_graphic()) || self.key.len() > 1024 {
            return Err("密钥格式不正确，请检查空格、换行和长度。");
        }
        if self.key.is_empty() && url.host_str() == Some("api.deepseek.com") {
            return Err("使用 DeepSeek 需要填写 API Key。");
        }
        let path = url.path().trim_end_matches('/');
        let path = if path.ends_with("/chat/completions") {
            path.to_owned()
        } else {
            format!("{path}/chat/completions")
        };
        url.set_path(&path);
        Ok(url)
    }

    pub fn load() -> Result<Option<Self>, &'static str> {
        let bytes = bongocat_platform::read_chat_credential(PRODUCTION)
            .map_err(|_| "无法读取 Windows 凭据。可重新填写连接信息。")?;
        bytes
            .map(|v| serde_json::from_slice(&v).map_err(|_| "连接配置无法解析，请重新填写。"))
            .transpose()
    }

    pub fn save(&self) -> Result<(), &'static str> {
        self.endpoint()?;
        let data = serde_json::to_vec(self).map_err(|_| "无法编码连接配置。")?;
        bongocat_platform::write_chat_credential(PRODUCTION, Some(&data))
            .map_err(|_| "Windows 凭据管理器保存失败，请检查配置长度与系统权限。")
    }

    pub fn forget() -> Result<(), &'static str> {
        bongocat_platform::write_chat_credential(PRODUCTION, None)
            .map_err(|_| "无法删除已保存的连接，请检查 Windows 凭据管理器。")
    }

    pub fn send(&self, turns: &[Turn], question: &str) -> Result<Reply, &'static str> {
        let url = self.endpoint()?;
        if question.trim().is_empty() || question.chars().count() > MAX_INPUT {
            return Err("每次请输入 1 至 4000 个字。");
        }
        let system = persona::system_prompt(self.actions);
        let mut messages = vec![Message {
            role: "system",
            content: &system,
        }];
        for turn in turns.iter().skip(turns.len().saturating_sub(MAX_TURNS)) {
            messages.push(Message {
                role: "user",
                content: &turn.question,
            });
            messages.push(Message {
                role: "assistant",
                content: &turn.answer,
            });
        }
        messages.push(Message {
            role: "user",
            content: question,
        });
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(90))
            .no_proxy()
            .build()
            .map_err(|_| "无法初始化安全连接。")?;
        let mut request = client.post(url).json(&serde_json::json!({
            "model": self.model.trim(), "messages": messages, "stream": false
        }));
        if !self.key.is_empty() {
            request = request.bearer_auth(&self.key);
        }
        let response = request.send().map_err(|e| {
            if e.is_timeout() {
                "回复超时，请重试或切换模型。"
            } else {
                "无法连接，请检查地址、网络或本地模型服务是否启动。"
            }
        })?;
        match response.status().as_u16() {
            200..=299 => {}
            401 | 403 => return Err("授权失败，请检查 API Key 和模型权限。"),
            402 => return Err("账户余额不足，请检查服务商账户。"),
            404 => return Err("未找到接口或模型，请核对 API 地址和模型名。"),
            429 => return Err("服务请求过于频繁或额度不足，请稍后重试。"),
            300..=399 => return Err("接口返回重定向，请直接填写最终地址。"),
            _ => return Err("服务返回错误，请检查模型名称和服务状态。"),
        }
        let mut data = Vec::new();
        response
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "读取回复失败，请重试。")?;
        if data.len() > MAX_BYTES {
            return Err("回复过长，请尝试缩短问题。");
        }
        let result = serde_json::from_slice::<Completion>(&data)
            .map_err(|_| "服务返回的不是 Chat Completions 格式。")?;
        let answer = result
            .choices
            .into_iter()
            .next()
            .ok_or("没有收到回复。")?
            .message
            .content;
        let answer = answer.trim();
        if answer.is_empty() {
            return Err("模型返回空内容，请重试。");
        }
        if answer.chars().count() > 16000 {
            return Err("回复超过 16000 字，请要求模型精简回答。");
        }
        Ok(Reply::parse(answer, self.actions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn example(base: &str, key: &str) -> Profile {
        Profile {
            base: base.to_owned(),
            key: key.to_owned(),
            model: "local-test".into(),
            actions: true,
        }
    }

    #[test]
    fn actions_are_explicit_single_and_optional() {
        for (tag, expected) in [
            ("guitar", Cue::Guitar),
            ("juice", Cue::Juice),
            ("desk", Cue::Desk),
            ("right", Cue::Right),
            ("left", Cue::Left),
            ("stop", Cue::Stop),
        ] {
            let text = format!("好呀。\r\n[[pet:{tag}]]");
            let reply = Reply::parse(&text, true);
            assert_eq!(reply.text, "好呀。");
            assert_eq!(reply.cue, Some(expected));
            assert_eq!(Reply::parse(&text, false).cue, None);
            assert_eq!(Reply::parse(&text, false).text, "好呀。");
        }
        for text in [
            "我不会弹吉他。",
            "举例 [[pet:guitar]]",
            "[[pet:left]]\n不走。",
            "好。\n[[pet:quit]]",
            "[[pet:left]]\n[[pet:right]]",
            "好。\n[[pet:desk]];run",
            "\u{0060}\u{0060}\u{0060}\n[[pet:left]]",
        ] {
            assert_eq!(Reply::parse(text, true).cue, None);
        }
        let old: Profile =
            serde_json::from_str(r#"{"base":"http://localhost/v1","model":"m","key":""}"#).unwrap();
        assert!(old.actions);
    }

    #[test]
    fn model_can_request_one_action_with_a_text_reply() {
        assert_eq!(Cue::Juice.label(), "喝果汁");
        let reply = exchange(
            "",
            "200 OK",
            r#"{"choices":[{"message":{"content":"喝一口。\n[[pet:juice]]"}}]}"#,
        )
        .unwrap();
        assert_eq!(
            reply,
            Reply {
                text: "喝一口。".into(),
                cue: Some(Cue::Juice)
            }
        );
    }

    #[test]
    fn validates_local_and_cloud_profiles() {
        for bad in [
            "http://example.com/v1",
            "http://localhost.example.com",
            "https://key@host/v1",
            "https://host/?api_key=test",
            "https://host/#token",
            "file:///x",
        ] {
            assert!(example(bad, "").endpoint().is_err());
        }
        assert!(example(DEEPSEEK, "").endpoint().is_err());
        assert_eq!(
            example(DEEPSEEK, "mock").endpoint().unwrap().as_str(),
            "https://api.deepseek.com/v1/chat/completions"
        );
        assert!(example(LOCAL, "bad\r\nvalue").endpoint().is_err());
        assert_eq!(
            example("http://[::1]:8080/v1/chat/completions/", "")
                .endpoint()
                .unwrap()
                .path(),
            "/v1/chat/completions"
        );
        let mut p = example(LOCAL, "");
        assert!(p.send(&[], "  ").is_err());
        assert!(p.send(&[], "超".repeat(MAX_INPUT + 1).as_str()).is_err());
        p.model.clear();
        assert!(p.endpoint().is_err());
    }

    fn exchange(
        key: &str,
        status: &'static str,
        body: &'static str,
    ) -> Result<Reply, &'static str> {
        exchange_with_actions(key, status, body, true)
    }

    fn exchange_with_actions(
        key: &str,
        status: &'static str,
        body: &'static str,
        actions: bool,
    ) -> Result<Reply, &'static str> {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut profile = example(&format!("http://{}/v1/", server.local_addr().unwrap()), key);
        profile.actions = actions;
        let authorized = !key.is_empty();
        let mock = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            assert_eq!(first, "POST /v1/chat/completions HTTP/1.1\r\n");
            let mut length = 0;
            let mut auth = false;
            for header in reader.by_ref().lines() {
                let header = header.unwrap().to_ascii_lowercase();
                if header.is_empty() {
                    break;
                }
                if let Some(n) = header.strip_prefix("content-length: ") {
                    length = n.parse().unwrap();
                }
                if header.starts_with("authorization:") {
                    assert_eq!(header, "authorization: bearer mock");
                    auth = true;
                }
            }
            assert_eq!(auth, authorized);
            let mut payload = vec![0; length];
            reader.read_exact(&mut payload).unwrap();
            let json: serde_json::Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(json["model"], "local-test");
            assert_eq!(json["stream"], false);
            let messages = json["messages"].as_array().unwrap();
            assert_eq!(messages.len(), 2 * MAX_TURNS + 2);
            assert_eq!(messages[0]["role"], "system");
            let system = messages[0]["content"].as_str().unwrap();
            assert!(system.contains("若叶睦"));
            assert!(system.contains("融合后"));
            assert!(system.contains("吉他手"));
            assert!(system.contains("看不到"));
            // The model receives action intent, never art direction or UI notes.
            for detail in ["果切", "芒果", "吸管", "透明杯"] {
                assert!(!system.contains(detail), "unexpected prop detail: {detail}");
            }
            assert!(!json.to_string().contains("local-only-action-note"));
            assert_eq!(system.contains("[[pet:"), actions);
            assert_eq!(system.contains("不能触发桌宠动作"), !actions);
            assert_eq!(messages.iter().filter(|m| m["role"] == "system").count(), 1);
            assert_eq!(messages[1]["content"], "2");
            assert_eq!(messages[2]["role"], "assistant");
            assert_eq!(messages.last().unwrap()["content"], "在吗？");
            write!(socket,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nLocation: /moved\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        });
        let history = (0..MAX_TURNS + 2)
            .map(|i| Turn {
                question: i.to_string(),
                answer: "好".into(),
                action_note: Some("local-only-action-note"),
            })
            .collect::<Vec<_>>();
        let result = profile.send(&history, "在吗？");
        mock.join().unwrap();
        result
    }

    #[test]
    fn disabling_actions_keeps_the_persona_and_blocks_returned_cues() {
        let reply = exchange_with_actions(
            "",
            "200 OK",
            r#"{"choices":[{"message":{"content":"……我在。\n[[pet:guitar]]"}}]}"#,
            false,
        )
        .unwrap();
        assert_eq!(reply.text, "……我在。");
        assert_eq!(reply.cue, None);
    }

    #[test]
    fn sends_bounded_context_with_optional_bearer() {
        for key in ["", "mock"] {
            assert_eq!(
                exchange(
                    key,
                    "200 OK",
                    r#"{"choices":[{"message":{"content":" 我在。 "}}]}"#
                ),
                Ok(Reply {
                    text: "我在。".to_owned(),
                    cue: None
                })
            );
        }
    }
    #[test]
    fn redacts_server_errors_and_rejects_redirects() {
        for (status, hint) in [
            ("401 Unauthorized", "授权失败"),
            ("307 Temporary Redirect", "重定向"),
            ("200 OK", "格式"),
        ] {
            let err = exchange("mock", status, "private error detail").unwrap_err();
            assert!(err.contains(hint));
            assert!(!err.contains("private"));
        }
    }
}

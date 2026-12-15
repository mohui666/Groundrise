//! The model receives three tools. All navigation is model-driven.
use super::actions::Operation;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const ENDPOINT: &str = "wss://api.openai.com/v1/realtime";
pub const MODEL: &str = "gpt-realtime-2.1";
pub const TRANSCRIBE: &str = "gpt-live-transcribe";
pub const PROMPT: &str = include_str!("instructions.txt");

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    #[default]
    Mac,
    Windows,
    Linux,
}
impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Mac
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Mac => "Mac",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Pace {
    #[default]
    Standard,
    Fast,
}

pub fn config(platform: Platform, instructions: &str, pace: Pace) -> Value {
    let system = PROMPT.replace("Mac ", &format!("{} ", platform.name()));
    let chord = match platform {
        Platform::Mac => "Type literal text, or use a Mac chord like cmd+space, cmd+l, enter.",
        Platform::Windows => {
            "Type literal text, or use a Windows chord like win, ctrl+l, enter, alt+tab."
        }
        Platform::Linux => {
            "Type literal text, or use a Linux desktop chord like super, ctrl+l, enter, alt+tab."
        }
    };
    let axis = json!({"type":"integer","minimum":0,"maximum":1000});
    let optional = json!({"type":["integer","null"]});
    let mouse = json!({
        "name":"mouse","type":"function",
        "description":"One pointer operation on the latest screen. Include center x,y (0–1000 from top left) and visible label. Drag adds endX,endY.",
        "parameters":{"type":"object","required":["action","text"],"additionalProperties":false,"properties":{
            "action":{"type":"string","enum":["click","double","right","move","drag","scroll"]},
            "text":{"type":"string","description":"Exact visible target or short icon description. For scroll use up, down, left or right."},
            "x":axis,"y":axis,"endX":axis,"endY":axis
        }}
    });
    let keyboard = json!({
        "name":"keyboard","type":"function","description":"Type in the focused field or press one keyboard shortcut.",
        "parameters":{"type":"object","required":["action","text"],"additionalProperties":false,"properties":{
            "action":{"type":"string","enum":["type","key"]},"text":{"type":"string","description":chord}
        }}
    });
    let guide = json!({
        "name":"screen_guide","type":"function",
        "description":"Place up to 6 click-through arrows, circles, boxes or notes on visible elements. Use for guidance or teaching, not actions. x,y are the target center on the latest image (0–1000). Empty items + replace clears the overlay.",
        "parameters":{"type":"object","required":["items","replace","completesRequest"],"additionalProperties":false,"properties":{
            "completesRequest":{"type":"boolean","description":"True only if displaying or clearing these annotations fulfills the ENTIRE user request. False during any ongoing task, navigation or delay."},
            "replace":{"type":"boolean","description":"True unless the user asked to add to existing annotations."},
            "items":{"type":"array","items":{"type":"object","required":["shape","target","caption","x","y"],"additionalProperties":false,"properties":{
                "shape":{"type":"string","enum":["arrow","circle","box","note"]},
                "target":{"type":"string","description":"Exact visible text or short icon name."},
                "caption":{"type":"string","description":"A direct answer in the user's language, up to 45 characters. 解释控件的用途和操作结果，直接写答案。仅在用户明确指定原文时照写。"},
                "x":optional,"y":optional
            }}}
        }}
    });
    let input = json!({"format":{"type":"audio/pcm","rate":24000},"turn_detection":{
        "type":"server_vad","prefix_padding_ms":300,"silence_duration_ms":420,"interrupt_response":false,"create_response":false
    },"noise_reduction":{"type":"far_field"}});
    let prefs = instructions.chars().take(800).collect::<String>();
    json!({"type":"session.update","session":{
        "type":"realtime","instructions":format!("{system}\nUser preferences: {prefs}"),
        "output_modalities":["text"],"audio":{"input":input},"tools":[mouse,keyboard,guide],"tool_choice":"auto",
        "reasoning":{"effort":if pace == Pace::Fast{"minimal"}else{"low"}},"max_output_tokens":1300
    }})
}

pub fn speech_config() -> Value {
    json!({"type":"session.update","session":{"type":"transcription","audio":{"input":{
        "format":{"type":"audio/pcm","rate":24000},"transcription":{"model":TRANSCRIBE},"turn_detection":null,
        "noise_reduction":{"type":"far_field"}
    }}}})
}
pub fn audio(pcm: &[u8]) -> Value {
    json!({"type":"input_audio_buffer.append","audio":STANDARD.encode(pcm)})
}
pub fn message(id: &str, text: &str) -> Value {
    json!({"type":"conversation.item.create","item":{"type":"message","role":"user","id":id,
        "content":[{"type":"input_text","text":text}]}})
}
pub fn image(id: &str, bytes: &[u8]) -> Value {
    let mut url = String::from("data:image/jpeg;base64,");
    STANDARD.encode_string(bytes, &mut url);
    json!({"type":"conversation.item.create","item":{"type":"message","id":id,"role":"user","content":[{"type":"input_image","image_url":url}]}})
}
pub fn remove(id: &str) -> Value {
    json!({"type":"conversation.item.delete","item_id":id})
}
pub fn output(id: &str, result: &str) -> Value {
    json!({"type":"conversation.item.create","item":{"type":"function_call_output","call_id":id,
        "output":result.chars().take(800).collect::<String>()}})
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Invoke { call: String, op: Operation },
    Answer(String),
    Done(String),
    Ask(String),
    Wait,
    Ambient,
    Unclassified,
    Handoff,
    Silent,
}

pub fn answer(text: &str) -> Option<&str> {
    tagged(text, "ANSWER")
}
fn tagged<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let s = text.trim_start().strip_prefix(tag)?;
    let rest = s
        .strip_prefix(|c: char| c.is_whitespace() || c == '：' || c == ':')?
        .trim();
    (!rest.is_empty()).then_some(rest)
}

/// Only a completed, single call can inject input. Deltas are for preview.
pub fn parse(response: &Value, partial: &str) -> Result<Reply> {
    ensure!(response["status"] == "completed", "实时回答没有完成。");
    let items = response["output"]
        .as_array()
        .context("没有收到实时输出。")?;
    let mut calls = items.iter().filter(|v| v["type"] == "function_call");
    if let Some(call) = calls.next() {
        ensure!(calls.next().is_none(), "请一次执行一个操作。");
        let id = call["call_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("缺少操作编号。")?;
        let op = Operation::decode(
            call["name"].as_str().unwrap_or_default(),
            call["arguments"].as_str().unwrap_or_default(),
        )?;
        return Ok(Reply::Invoke {
            call: id.to_owned(),
            op,
        });
    }
    let full = items
        .iter()
        .flat_map(|v| v["content"].as_array().into_iter().flatten())
        .filter_map(|v| v["text"].as_str())
        .collect::<String>();
    let text = if full.trim().is_empty() {
        partial.trim()
    } else {
        full.trim()
    };
    if text.is_empty() {
        return Ok(Reply::Silent);
    }
    if let Some(message) = tagged(text, "DONE") {
        return Ok(Reply::Done(message.chars().take(800).collect()));
    }
    if let Some(message) = tagged(text, "ASK") {
        return Ok(Reply::Ask(message.chars().take(800).collect()));
    }
    if tagged(text, "WAIT").is_some() {
        return Ok(Reply::Wait);
    }
    Ok(match text.trim_end_matches(['。', '!', '！', '.']) {
        "DONE" => Reply::Done(String::new()),
        "HANDOFF" => Reply::Handoff,
        "WAIT" => Reply::Wait,
        "" | "…" | "……" => Reply::Silent,
        "IGNORE" => Reply::Ambient,
        _ => match answer(text) {
            Some(s) => Reply::Answer(s.chars().take(800).collect()),
            None => Reply::Unclassified,
        },
    })
}

pub(super) fn transient(error: &Value) -> bool {
    error["type"] == "server_error"
        || matches!(
            error["code"].as_str(),
            Some("server_error" | "session_expired" | "conversation_already_has_active_response")
        )
}

pub fn service_error(e: &Value) -> Option<&'static str> {
    match e["error"]["code"].as_str().unwrap_or_default() {
        "response_cancel_not_active" | "item_not_found" | "input_audio_buffer_commit_empty" => None,
        "invalid_api_key" | "invalid_request_error.invalid_api_key" => {
            Some("API Key 无效，请检查密钥后重试。")
        }
        "model_not_found" | "model_not_available" => Some("当前项目未开通实时模型。"),
        "insufficient_quota" | "rate_limit_exceeded" => Some("API 用量或速率已达上限。"),
        _ => Some("实时服务返回错误，请检查配置和网络。"),
    }
}

use super::geometry::{Point, Rect};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub fn token(text: &str) -> String {
    text.trim()
        .trim_matches(|c: char| "“”「」『』‘’\"。！？?!，,".contains(c))
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|c| !c.is_whitespace())
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Mouse,
    Keyboard,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Click,
    Right,
    Double,
    Drag,
    Move,
    Scroll,
    Key,
    Type,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Step {
    pub action: Verb,
    #[serde(default)]
    pub text: String,
    pub x: Option<u16>,
    pub y: Option<u16>,
    pub end_x: Option<u16>,
    pub end_y: Option<u16>,
}

fn coordinates(x: Option<u16>, y: Option<u16>) -> bool {
    matches!((x, y), (Some(0..=1000), Some(0..=1000)) | (None, None))
}

impl Step {
    pub fn new(action: Verb, text: impl Into<String>) -> Self {
        Self {
            action,
            text: text.into(),
            x: None,
            y: None,
            end_x: None,
            end_y: None,
        }
    }
    pub fn start(&self, area: Rect) -> Option<Point> {
        area.locate(self.x?, self.y?)
    }
    pub fn end(&self, area: Rect) -> Option<Point> {
        area.locate(self.end_x?, self.end_y?)
    }
    pub fn validate(&self, device: Device) -> Result<()> {
        ensure!(
            coordinates(self.x, self.y) && coordinates(self.end_x, self.end_y),
            "坐标无效。"
        );
        ensure!(self.text.chars().count() <= 5000, "操作内容太长。");
        let is_key = matches!(self.action, Verb::Key | Verb::Type);
        ensure!(is_key == (device == Device::Keyboard), "设备和操作不匹配。");
        ensure!(
            !is_key || (self.x.is_none() && self.end_x.is_none()),
            "键盘操作不接受坐标。"
        );
        match self.action {
            Verb::Key => {
                KeyChord::parse(&self.text)?;
            }
            Verb::Type => ensure!(
                !self.text.is_empty() && self.text.chars().count() <= 4000,
                "输入内容为空或太长。"
            ),
            Verb::Drag => ensure!(
                (self.x.is_some() && self.end_x.is_some()) || self.text.contains('到'),
                "拖动需要起点和终点。"
            ),
            Verb::Scroll => ensure!(
                matches!(self.text.as_str(), "up" | "down" | "left" | "right"),
                "滚动方向无效。"
            ),
            _ => ensure!(
                self.x.is_some() || !self.text.trim().is_empty(),
                "没有指定目标。"
            ),
        }
        Ok(())
    }
    pub fn progress(&self) -> &'static str {
        match self.action {
            Verb::Move => "正在指示位置",
            Verb::Key => "正在使用快捷键",
            Verb::Type => "正在输入文字",
            Verb::Scroll => "正在滚动页面",
            Verb::Drag => "正在拖动",
            _ => "正在点击控件",
        }
    }
    pub fn summary(&self) -> String {
        let name = match self.action {
            Verb::Click => "点击",
            Verb::Right => "右击",
            Verb::Double => "双击",
            Verb::Move => "移到",
            Verb::Drag => "拖动",
            Verb::Scroll => "滚动",
            Verb::Key => "按键",
            Verb::Type => "输入",
        };
        format!("{name} {}", self.text.chars().take(140).collect::<String>())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Circle,
    Arrow,
    Box,
    Note,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub shape: Shape,
    pub target: String,
    pub caption: String,
    pub x: Option<u16>,
    pub y: Option<u16>,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Guide {
    /// The model can finish a purely visual request on local render success.
    #[serde(default, rename = "completesRequest")]
    pub completes_request: bool,
    pub items: Vec<Mark>,
    pub replace: bool,
}
impl Guide {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.items.len() <= 6 && (!self.items.is_empty() || self.replace),
            "一次可以显示一到六处标注。"
        );
        for item in &self.items {
            ensure!(
                coordinates(item.x, item.y)
                    && item.caption.chars().count() <= 180
                    && item.target.chars().count() <= 120,
                "标注参数无效。"
            );
            if item.shape == Shape::Note {
                ensure!(!item.caption.trim().is_empty(), "请提供说明内容。")
            } else {
                ensure!(
                    !item.target.trim().is_empty() || item.x.is_some(),
                    "请指定标注位置。"
                )
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    Input(Step),
    Guide(Guide),
}
impl Operation {
    pub fn decode(tool: &str, args: &str) -> Result<Self> {
        let result = match tool {
            "mouse" | "keyboard" => {
                let step: Step = serde_json::from_str(args).context("操作参数无效。")?;
                step.validate(if tool == "mouse" {
                    Device::Mouse
                } else {
                    Device::Keyboard
                })?;
                Self::Input(step)
            }
            "screen_guide" => {
                let g: Guide = serde_json::from_str(args).context("标注参数无效。")?;
                g.validate()?;
                Self::Guide(g)
            }
            _ => bail!("不支持的工具。"),
        };
        Ok(result)
    }
    pub fn progress(&self) -> &'static str {
        match self {
            Self::Input(s) => s.progress(),
            Self::Guide(g) if g.items.is_empty() => "正在清除标注",
            Self::Guide(_) => "正在标出位置",
        }
    }
    pub fn can_preview(&self) -> bool {
        matches!(
            self,
            Self::Guide(_)
                | Self::Input(Step {
                    action: Verb::Scroll | Verb::Move,
                    ..
                })
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyChord {
    pub code: u16,
    pub flags: u64,
}
impl KeyChord {
    pub fn parse(input: &str) -> Result<Self> {
        let mut s: String = input
            .nfkc()
            .flat_map(char::to_lowercase)
            .filter(|c| !c.is_whitespace())
            .collect();
        if s.ends_with("++") || s == "+" {
            s.pop();
            s.push_str("shift+=");
        }
        for (from, to) in [
            ("⌘", "cmd+"),
            ("⇧", "shift+"),
            ("⌥", "opt+"),
            ("⌃", "ctrl+"),
            ("加", "+"),
            ("回车键", "enter"),
            ("return", "enter"),
            ("全选", "cmd+a"),
            ("复制", "cmd+c"),
            ("粘贴", "cmd+v"),
            ("撤销", "cmd+z"),
            ("保存", "cmd+s"),
        ] {
            s = s.replace(from, to);
        }
        let mut parts = s.split('+').filter(|x| !x.is_empty());
        let name = parts.next_back().context("缺少按键。")?;
        let code = match name {
            "a" => 0,
            "s" => 1,
            "d" => 2,
            "f" => 3,
            "h" => 4,
            "g" => 5,
            "z" => 6,
            "x" => 7,
            "c" => 8,
            "v" => 9,
            "b" => 11,
            "q" => 12,
            "w" => 13,
            "e" => 14,
            "r" => 15,
            "y" => 16,
            "t" => 17,
            "1" => 18,
            "2" => 19,
            "3" => 20,
            "4" => 21,
            "6" => 22,
            "5" => 23,
            "=" => 24,
            "9" => 25,
            "7" => 26,
            "-" => 27,
            "8" => 28,
            "0" => 29,
            "]" => 30,
            "o" => 31,
            "u" => 32,
            "[" => 33,
            "i" => 34,
            "p" => 35,
            "enter" | "回车" | "换行" => 36,
            "l" => 37,
            "j" => 38,
            "'" => 39,
            "k" => 40,
            ";" => 41,
            "\\" => 42,
            "," => 43,
            "/" => 44,
            "n" => 45,
            "m" => 46,
            "." => 47,
            "tab" => 48,
            "space" | "空格" => 49,
            "\u{60}" => 50,
            "delete" if !cfg!(target_os = "macos") => 117,
            "delete" | "backspace" | "删除" => 51,
            "esc" | "escape" => 53,
            "win" | "super" | "meta" | "cmd" | "command" => 55,
            "f1" => 122,
            "f2" => 120,
            "f3" => 99,
            "f4" => 118,
            "f5" => 96,
            "f6" => 97,
            "f7" => 98,
            "f8" => 100,
            "f9" => 101,
            "f10" => 109,
            "f11" => 103,
            "f12" => 111,
            "home" => 115,
            "pageup" => 116,
            "forwarddelete" => 117,
            "end" => 119,
            "pagedown" => 121,
            "left" | "方向左" => 123,
            "right" | "方向右" => 124,
            "down" | "方向下" => 125,
            "up" | "方向上" => 126,
            _ => bail!("不支持这个按键。"),
        };
        let mut flags = 0;
        for part in parts {
            flags |= match part {
                "command" | "cmd" if !cfg!(target_os = "macos") => 1 << 18,
                "command" | "cmd" | "win" | "super" | "meta" => 1 << 20,
                "option" | "opt" | "alt" => 1 << 19,
                "control" | "ctrl" => 1 << 18,
                "shift" => 1 << 17,
                _ => bail!("无法识别组合键。"),
            };
        }
        Ok(Self { code, flags })
    }
}

pub const HANDOFF: &str = "请你完成验证。已停止共享。";
/// Only control metadata is accepted here. The current field value stays in the host.
pub fn protected(role: &str, subrole: &str, labels: &[String]) -> bool {
    if subrole == "AXSecureTextField" || role == "AXSecureTextField" {
        return true;
    }
    if !matches!(role, "AXTextField" | "AXTextArea" | "AXComboBox") {
        return false;
    }
    labels.iter().any(|label| {
        let key = token(label);
        matches!(key.as_str(), "pin" | "otp" | "密码" | "密钥" | "apikey")
            || [
                "验证码",
                "动态口令",
                "一次性密码",
                "登录密码",
                "支付密码",
                "解锁密码",
                "安全码",
                "one-timecode",
                "onetimecode",
                "verificationcode",
                "securitycode",
                "passcode",
                "password",
                "2facode",
                "otpcode",
            ]
            .iter()
            .any(|v| key.contains(v))
    })
}

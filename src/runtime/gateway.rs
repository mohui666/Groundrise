//! Pipe client. URLs and tokens are never supplied to the socket helper by the
//! model. Only an explicit settings action sends a replacement secret.
use crate::core::{
    protocol::{self, ENDPOINT, Platform},
    transport::{Kind, MAX_LINE, Packet},
};
use anyhow::{Context, Result, bail, ensure};
use crossbeam_channel::{Receiver, Sender, bounded, select};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigAction {
    Status,
    Test,
    Save,
    Connect,
    Remove,
}
pub struct Gateway {
    pipe: Sender<Packet>,
    pub events: Receiver<Packet>,
}
impl Gateway {
    pub fn open() -> Result<Self> {
        let (tx, rx) = bounded(96);
        let (send, events) = bounded(128);
        thread::Builder::new()
            .name("gr-gateway".into())
            .spawn(move || {
                if let Err(e) = route(rx, &send) {
                    drop(send.send(Packet::new(Kind::Error, "", e.to_string())));
                }
            })?;
        Ok(Self { pipe: tx, events })
    }
    pub fn send(&self, packet: Packet) -> Result<()> {
        self.pipe
            .try_send(packet)
            .map_err(|_| anyhow::anyhow!("实时通道繁忙或已关闭。"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Helper {
    Bundled,
    Paired,
}
fn helper(kind: Helper) -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("程序目录无效。")?;
    if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
        let root = dir.parent().context("应用安装不完整。")?;
        return Ok(root.join("Helpers").join(if kind == Helper::Paired {
            "GroundrisePaired"
        } else {
            "GroundriseLink"
        }));
    }
    ensure!(kind == Helper::Bundled, "未安装升级用的连接组件。");
    Ok(dir.join(format!("groundrise-link{}", std::env::consts::EXE_SUFFIX)))
}
fn command(path: PathBuf, cmd: &str) -> Command {
    let mut app = Command::new(path);
    app.arg(cmd).stdout(Stdio::piped()).stdin(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        app.creation_flags(CREATE_NO_WINDOW);
    }
    app
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            drop(self.0.kill());
        }
        drop(self.0.wait());
    }
}
fn spawn(kind: Helper) -> Result<(Process, Receiver<Packet>)> {
    let mut child = Process(
        command(helper(kind)?, "--serve")
            .stderr(Stdio::null())
            .spawn()
            .context("请安装完整的 Groundrise 连接组件。")?,
    );
    let file = child.0.stdout.take().context("连接管道不可用。")?;
    let (send, recv) = bounded(128);
    thread::Builder::new()
        .name("gr-events".into())
        .spawn(move || {
            let mut reader = BufReader::new(file);
            let mut line = Vec::new();
            loop {
                line.clear();
                if !matches!(
                    (&mut reader).take(MAX_LINE).read_until(b'\n', &mut line),
                    Ok(1..)
                ) || line.last() != Some(&b'\n')
                {
                    break;
                }
                let Ok(msg) = serde_json::from_slice(&line) else {
                    break;
                };
                if send.send(msg).is_err() {
                    break;
                }
            }
        })?;
    Ok((child, recv))
}
fn route(rx: Receiver<Packet>, events: &Sender<Packet>) -> Result<()> {
    let (mut proc, mut packets) = spawn(Helper::Bundled)?;
    let mut profile = packets
        .recv_timeout(Duration::from_secs(9))
        .context("连接组件启动超时。")?;
    let mut paired = false;
    if profile.kind == Kind::Error
        && profile.body.contains("钥匙串未连接")
        && helper(Helper::Paired).is_ok_and(|p| p.is_file())
    {
        paired = true;
        (proc, packets) = spawn(Helper::Paired)?;
        profile = packets
            .recv_timeout(Duration::from_secs(9))
            .context("未能连接已配对的组件。")?;
    }
    ensure!(profile.kind == Kind::Profile, "{}", profile.body);
    let info: Value = serde_json::from_str(&profile.body).context("连接信息不可用。")?;
    ensure!(
        matches!(
            info["url"].as_str(),
            Some(ENDPOINT | "https://api.openai.com/v1/responses")
        ),
        "仅支持 OpenAI Realtime。"
    );
    let out = proc.0.stdin.as_mut().context("无法发送请求。")?;
    if events
        .send(Packet::new(
            Kind::Profile,
            "",
            if paired { "已配对" } else { "已配置" },
        ))
        .is_err()
    {
        return Ok(());
    }
    loop {
        select! {
            recv(rx)-> p=>{
                let Ok(msg)=p else{return Ok(())};
                serde_json::to_writer(&mut *out,&msg).context("无法发送请求。")?;
                out.write_all(b"\n").context("实时连接已断开。")?;
                out.flush()?;
            }
            recv(packets)-> p=>{
                let Ok(msg)=p else{return Ok(())};
                if events.send(msg).is_err(){return Ok(())}
            }
        }
    }
}

fn existing(action: ConfigAction) -> Result<String> {
    let app = Gateway::open()?;
    let deadline = Instant::now() + Duration::from_secs(22);
    let (mut screen, mut speech) = (false, false);
    loop {
        let msg = app
            .events
            .recv_deadline(deadline)
            .context("连接测试超时。")?;
        match msg.kind {
            Kind::Profile if action == ConfigAction::Status => return Ok(msg.body),
            Kind::Profile => {
                for (ch, config) in [
                    (
                        "screen",
                        protocol::config(Platform::current(), "", protocol::Pace::Standard),
                    ),
                    ("speech", protocol::speech_config()),
                ] {
                    app.send(Packet::new(Kind::Open, ch, ch))?;
                    app.send(Packet::new(Kind::Send, ch, config.to_string()))?;
                }
            }
            Kind::Error => bail!("{}", msg.body),
            Kind::Event => {
                let e: Value = serde_json::from_str(&msg.body).context("无法读取测试响应。")?;
                match e["type"].as_str() {
                    Some("session.updated" | "transcription_session.updated") => {
                        if msg.channel == "speech" {
                            speech = true;
                        } else if msg.channel == "screen" {
                            screen = true;
                        }
                        if speech && screen {
                            return Ok(format!(
                                "{} 和 {} 已连接。",
                                protocol::MODEL,
                                protocol::TRANSCRIBE
                            ));
                        }
                    }
                    Some("error") => {
                        bail!("{}", protocol::service_error(&e).unwrap_or("测试未完成。"))
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
pub fn configure(action: ConfigAction, secret: Zeroizing<String>) -> Result<String> {
    let task = match action {
        ConfigAction::Status => return existing(action),
        ConfigAction::Test if secret.trim().is_empty() => return existing(action),
        ConfigAction::Test => "--test-input",
        ConfigAction::Save => "--save-input",
        ConfigAction::Remove => "logout",
        ConfigAction::Connect => "connect",
    };
    if matches!(action, ConfigAction::Test | ConfigAction::Save) {
        let key = secret.trim();
        ensure!(
            (12..=2048).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
            "请填写有效的 API Key。"
        );
    }
    let mut cli = command(helper(Helper::Bundled)?, task);
    cli.stderr(Stdio::piped());
    let mut child = cli.spawn().context("未找到 Groundrise 连接组件。")?;
    let stdin = child.stdin.take().context("配置通道未打开。")?;
    if matches!(action, ConfigAction::Test | ConfigAction::Save) {
        let key = secret.trim();
        (&stdin).write_all(key.as_bytes())?;
    }
    drop(stdin);
    drop(secret);
    let result = child.wait_with_output()?;
    if !result.status.success() {
        let why = String::from_utf8_lossy(&result.stderr);
        let text = why.trim();
        ensure!(!text.is_empty(), "配置未更新，请重试。");
        bail!("{}", text.chars().take(120).collect::<String>())
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

pub fn setup_cli() -> Result<()> {
    let status = Command::new(helper(Helper::Bundled)?)
        .arg("setup")
        .status()
        .context("请先安装完整的 Groundrise。")?;
    ensure!(status.success(), "API 配置未更改。");
    Ok(())
}

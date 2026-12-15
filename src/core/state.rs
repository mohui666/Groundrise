//! Single-owner Realtime state machine. Inject time and packets for deterministic
//! tests. Device I/O, view rendering and credential storage are external to it.
mod voice;
use super::{
    actions::{HANDOFF, Operation, Step, Verb},
    protocol::{self, Pace, Platform, Reply},
    sight::Observation,
    speech::{Audio, Gate, Phrase, Transcript},
    transport::{Demand, Expiry, Flow, Group, Kind, Lane, Packet},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Duration};

const SECOND: Duration = Duration::from_secs(1);
#[derive(Default, Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub busy: bool,
    pub listening: bool,
    pub connected: bool,
    pub summary: String,
    pub message: String,
    pub level: f32,
    pub sent: u64,
    pub received: u64,
    pub partials: u64,
    pub deltas: u64,
    pub reconnects: u32,
    pub actions: u64,
    pub mid_response: u64,
    pub speech_direct: bool,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub preference: String,
    pub pace: Pace,
    pub local_dictation: bool,
}
pub enum Effect {
    Packet(Packet),
    Execute {
        ticket: u64,
        op: Operation,
        frame: Observation,
    },
    Preview(Option<Step>),
    Invalidate,
    Reconnect,
}
struct Response {
    id: Option<String>,
    intent: Intent,
    frame: Observation,
    text: String,
    args: String,
    deadline: Duration,
}
struct Pending {
    ticket: u64,
    id: String,
    op: Operation,
    intent: Intent,
}
struct Cancelled {
    id: Option<String>,
    deadline: Duration,
}
struct Turn {
    goal: Option<String>,
    intent: Intent,
    not_before: Duration,
    after: Option<u64>,
}
#[derive(Default)]
struct Voice {
    transcript: Transcript,
    gate: Gate,
    backlog: VecDeque<Audio>,
    ready: bool,
    started: bool,
    latest: Option<Phrase>,
    sent: String,
    history: VecDeque<String>,
}
#[derive(Default)]
pub struct Engine {
    pub status: Status,
    pub options: Options,
    pub effects: VecDeque<Effect>,
    pub flow: Flow,
    pub now: Duration,
    screen: Lane,
    speech: Lane,
    voice: Voice,
    counter: u64,
    connection_deadline: Option<Duration>,
    speech_deadline: Option<Duration>,
    idle_since: Duration,
    last_activity: Duration,
    last_inference: Option<Duration>,
    latest: Option<Observation>,
    map: Option<String>,
    goal: String,
    completed: VecDeque<String>,
    request: Option<Turn>,
    response: Option<Response>,
    cancelled: Option<Cancelled>,
    pending: Option<Pending>,
    held_until: Duration,
    consecutive_disconnects: u8,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Preview,
    Complete,
}
enum Start {
    Current,
    Next(Duration),
}

impl Engine {
    pub fn active(&self) -> bool {
        self.status.busy || self.status.listening
    }
    pub fn connecting(&self) -> bool {
        self.connection_deadline.is_some()
    }
    pub fn waiting(&self) -> bool {
        self.status.busy && self.now < self.held_until
    }
    pub fn capture_limit(&self) -> usize {
        self.flow.limit(self.options.pace)
    }
    pub fn requires_frame(&self) -> bool {
        self.active()
            && (self.latest.is_none()
                || self
                    .request
                    .as_ref()
                    .is_some_and(|job| job.after.is_some() && self.now >= job.not_before))
    }
    pub fn accepting(&self, ticket: u64) -> bool {
        self.pending.as_ref().is_some_and(|p| p.ticket == ticket) && !self.waiting()
    }
    fn next(&mut self) -> u64 {
        self.counter = self.counter.wrapping_add(1);
        self.counter
    }
    fn id(&mut self) -> String {
        format!("item_gr_{:x}", self.next())
    }
    fn emit(&mut self, packet: Packet) {
        self.effects.push_back(Effect::Packet(packet));
    }
    fn send(&mut self, value: Value) -> Result<()> {
        self.screen.push(Group::Control, value)
    }
    fn close_screen(&mut self) {
        if let Some(p) = self.screen.close() {
            self.emit(p)
        }
        self.status.connected = false;
        self.connection_deadline = None;
        self.map = None;
        self.voice.history.clear();
        self.flow = Flow::default();
        self.cancelled = None;
        self.response = None;
        self.pending = None;
    }
    fn connect(&mut self) -> Result<()> {
        if !self.screen.channel.is_empty() {
            return Ok(());
        }
        let id = self.next();
        let p = self.screen.start("screen", id);
        self.emit(p);
        self.connection_deadline = Some(self.now + SECOND * 15);
        self.status.summary = "正在连接".into();
        self.send(protocol::config(
            Platform::current(),
            &self.options.preference,
            self.options.pace,
        ))
    }
    fn with_history(&self, goal: &str) -> String {
        if self.completed.is_empty() {
            return goal.to_owned();
        }
        let actions = self
            .completed
            .iter()
            .skip(self.completed.len().saturating_sub(8))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("、");
        format!("本轮已尝试的操作：{actions}。先检查画面确认效果。用户要求：{goal}")
    }
    pub fn submit(&mut self, text: &str) -> Result<()> {
        ensure!(!text.trim().is_empty(), "请输入任务。");
        self.interrupt()?;
        self.voice.latest = None;
        self.voice.started = false;
        self.voice.sent.clear();
        self.status.message.clear();
        self.last_activity = self.now;
        self.completed.clear();
        self.goal = text.trim().to_owned();
        self.consecutive_disconnects = 0;
        self.connect()?;
        self.schedule(Some(self.goal.clone()), Intent::Complete, Start::Current);
        Ok(())
    }
    fn schedule(&mut self, goal: Option<String>, intent: Intent, start: Start) {
        let (delay, after) = match start {
            Start::Current => (Duration::ZERO, false),
            Start::Next(delay) => (delay, true),
        };
        self.status.busy = true;
        self.status.summary = if !self.status.connected {
            "正在连接"
        } else if after {
            "正在确认页面变化"
        } else {
            "正在查看画面"
        }
        .into();
        let after = if after {
            self.latest.as_ref().map(|f| f.sequence)
        } else {
            None
        };
        self.request = Some(Turn {
            goal,
            intent,
            not_before: self.now + delay,
            after,
        });
    }
    fn finish_turn(&mut self) {
        self.status.busy = false;
        self.status.summary.clear();
        self.idle_since = self.now;
        self.request = None;
        self.effects.push_back(Effect::Preview(None));
        if !self.status.listening {
            self.latest = None;
            self.flow.release();
        }
    }
    fn interrupt(&mut self) -> Result<()> {
        if let Some(response) = self.response.take() {
            let cancel = match &response.id {
                Some(id) => json!({"type":"response.cancel","response_id":id}),
                None => json!({"type":"response.cancel"}),
            };
            self.send(cancel)?;
            self.cancelled = Some(Cancelled {
                id: response.id,
                deadline: self.now + SECOND * 5,
            });
        }
        if let Some(action) = self.pending.take() {
            self.send(protocol::output(
                &action.id,
                "Interrupted by the user. Check current state.",
            ))?;
        }
        self.effects.push_back(Effect::Invalidate);
        self.finish_turn();
        Ok(())
    }
    pub fn takeover(&mut self) -> Result<()> {
        if !self.status.busy {
            return Ok(());
        }
        self.held_until = self.now + Duration::from_millis(1150);
        if self.pending.is_some() {
            self.interrupt()?;
            self.schedule(
                Some(self.with_history(&self.goal)),
                Intent::Complete,
                Start::Next(Duration::ZERO),
            );
        }
        Ok(())
    }
    pub fn stop(&mut self, message: &str) {
        let (now, options, counter) = (self.now, std::mem::take(&mut self.options), self.counter);
        let (screen, speech) = (self.screen.close(), self.speech.close());
        *self = Self {
            now,
            options,
            counter,
            ..Self::default()
        };
        self.effects.push_back(Effect::Invalidate);
        for p in [screen, speech].into_iter().flatten() {
            self.emit(p);
        }
        self.status.message = message.to_owned();
    }
    pub fn observe(&mut self, frame: Observation) {
        if self.active() {
            self.latest = Some(frame);
        }
    }
    fn send_frame(&mut self, frame: &Observation) -> Result<()> {
        let id = self.id();
        let img = protocol::image(&id, &frame.jpeg);
        self.screen.push(Group::Frame(id.clone()), img)?;
        self.flow.queued(id, self.now, frame);
        self.status.sent += 1;
        if self.response.is_some() {
            self.status.mid_response += 1;
        }
        Ok(())
    }
    fn advance(&mut self) -> Result<()> {
        if !self.status.connected || !self.active() || self.waiting() {
            return Ok(());
        }
        let Some(frame) = self.latest.clone() else {
            return Ok(());
        };
        let ready = self.request.as_ref().is_some_and(|r| {
            self.now >= r.not_before && r.after != Some(frame.sequence) && self.cancelled.is_none()
        });
        if self.request.is_some() && !ready {
            return Ok(());
        }
        let after = self.request.as_ref().is_some_and(|r| r.after.is_some());
        if ready && self.flow.in_flight() {
            return Ok(());
        }
        let demand = if after {
            Demand::AfterInput
        } else if ready {
            Demand::Turn
        } else {
            Demand::Background
        };
        if self.flow.required(self.now, &frame, demand) {
            self.send_frame(&frame)?;
        }
        if !ready {
            return Ok(());
        }
        let Some(job) = self.request.take() else {
            return Ok(());
        };
        if let Some(id) = self.map.take() {
            self.send(protocol::remove(&id))?;
        }
        let metadata = frame.map();
        if !metadata.is_empty() {
            let id = self.id();
            self.send(protocol::message(&id, &format!("[screen] {metadata}")))?;
            self.map = Some(id);
        }
        if let Some(text) = job.goal {
            let id = self.id();
            self.send(protocol::message(&id, &text))?;
        }
        self.status.summary = "正在查看画面".to_owned();
        self.last_inference = Some(self.now);
        self.response = Some(Response {
            id: None,
            intent: job.intent,
            frame,
            text: String::new(),
            args: String::new(),
            deadline: self.now + SECOND * 30,
        });
        self.send(json!({"type":"response.create"}))
    }
    fn reopen(&mut self) -> Result<()> {
        if self.status.speech_direct && self.status.busy && self.goal.is_empty() {
            bail!("语音连接中断，请再说一次。")
        }
        if !self.active() {
            self.close_screen();
            return Ok(());
        }
        ensure!(
            self.consecutive_disconnects < 2,
            "实时连接中断，请检查网络。"
        );
        self.consecutive_disconnects += 1;
        self.status.reconnects += 1;
        let intent = self
            .response
            .as_ref()
            .map(|r| r.intent)
            .or_else(|| self.request.as_ref().map(|r| r.intent))
            .or_else(|| self.pending.as_ref().map(|p| p.intent))
            .unwrap_or(Intent::Complete);
        if let Some(action) = self.pending.take() {
            self.record(&action.op);
        }
        self.effects.push_back(Effect::Invalidate);
        self.close_screen();
        self.connect()?;
        if self.status.busy {
            let detail = format!(
                "恢复会话。先观察当前画面，不要重放可能已生效的输入。{}",
                self.with_history(&self.goal)
            );
            self.schedule(Some(detail), intent, Start::Next(Duration::ZERO));
        }
        self.status.summary = "正在恢复连接".into();
        Ok(())
    }
    pub fn disconnected(&mut self) -> Result<()> {
        if self.screen.channel.is_empty() {
            return Ok(());
        }
        ensure!(self.status.connected, "未能连接 API，请在设置里检查密钥。");
        self.effects.push_back(Effect::Reconnect);
        if self.status.listening && !self.options.local_dictation {
            self.speech = Lane::default();
            self.voice.ready = false;
            self.status.speech_direct = false;
            self.start_speech()?;
        }
        self.reopen()
    }
    pub fn tick(&mut self, now: Duration) -> Result<()> {
        self.now = now;
        if self.connection_deadline.is_some_and(|t| now >= t) {
            bail!("实时连接超时，请检查网络。")
        }
        if self.speech_deadline.is_some_and(|t| now >= t) {
            self.direct_voice()?;
        }
        if self.status.connected {
            if !self.active() && now.saturating_sub(self.idle_since) >= SECOND * 90 {
                self.close_screen();
            } else if self.status.listening
                && !self.status.busy
                && now.saturating_sub(self.last_activity) >= SECOND * 180
            {
                self.stop("长时间没有说话，已停止共享和聆听。");
                return Ok(());
            } else {
                if self.cancelled.as_ref().is_some_and(|c| now >= c.deadline) {
                    self.reopen()?;
                }
                if self.response.as_ref().is_some_and(|r| now >= r.deadline) {
                    bail!("实时模型响应超时，请重试。")
                }
                match self.flow.tick(now) {
                    Expiry::Healthy => {}
                    Expiry::Refresh => {
                        if let Some(frame) = self.latest.clone() {
                            self.send_frame(&frame)?;
                        }
                    }
                    Expiry::Reconnect => self.reopen()?,
                }
                self.kick()?;
                self.advance()?;
            }
        }
        if let Some(p) = self.screen.send() {
            self.emit(p);
        }
        if let Some(p) = self.speech.send() {
            self.emit(p);
        }
        Ok(())
    }
    pub fn receive(&mut self, p: Packet) -> Result<()> {
        if p.channel.is_empty() {
            if p.kind == Kind::Error {
                bail!("{}", p.body)
            }
            return Ok(());
        }
        let speech = p.channel == self.speech.channel;
        if !speech && p.channel != self.screen.channel {
            return Ok(());
        }
        match p.kind {
            Kind::Delivered => {
                let lane = if speech {
                    &mut self.speech
                } else {
                    &mut self.screen
                };
                if let Some(Group::Frame(id)) = lane.delivered() {
                    self.flow.delivered(&id, self.now);
                }
                if let Some(packet) = lane.send() {
                    self.emit(packet);
                }
            }
            Kind::Error => {
                if speech {
                    self.direct_voice()?;
                } else if self.status.connected {
                    self.reopen()?;
                } else {
                    bail!("{}", p.body)
                }
            }
            Kind::Event => {
                let e: Value = serde_json::from_str(&p.body).context("无法解析实时消息。")?;
                if speech {
                    self.speech_event(&e)?;
                } else {
                    self.screen_event(&e)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn speech_event(&mut self, e: &Value) -> Result<()> {
        match e["type"].as_str().unwrap_or_default() {
            "session.updated" | "transcription_session.updated" => {
                self.voice.ready = true;
                self.speech_deadline = None;
                self.flush_audio()?;
            }
            "error" | "conversation.item.input_audio_transcription.failed" => {
                if protocol::service_error(e).is_some() {
                    self.direct_voice()?;
                }
            }
            _ => {
                if let Some(phrase) = self.voice.transcript.accept(e) {
                    self.phrase(phrase)?;
                }
                self.status.partials = self.voice.transcript.increments;
            }
        }
        Ok(())
    }
    fn screen_event(&mut self, e: &Value) -> Result<()> {
        let kind = e["type"].as_str().unwrap_or_default();
        match kind {
            "session.updated" => {
                self.status.connected = true;
                self.connection_deadline = None;
                self.idle_since = self.now;
                self.status.summary.clear();
                if let Some(p) = self.voice.latest.as_ref().filter(|p| !p.complete) {
                    self.hypothesis(&p.text.clone())?;
                }
                self.flush_audio()?;
            }
            "error" => {
                if let Some(reason) = protocol::service_error(e) {
                    bail!(reason)
                }
            }
            "conversation.item.created" | "conversation.item.added" | "conversation.item.done" => {
                if let Some(id) = e["item"]["id"].as_str() {
                    let ack = self.flow.acknowledge(id, self.now);
                    if let Some(old) = ack.remove {
                        self.send(protocol::remove(&old))?;
                    }
                    if ack.accepted {
                        self.status.received += 1;
                        self.consecutive_disconnects = 0;
                    }
                }
            }
            "input_audio_buffer.speech_started" if self.status.speech_direct => {
                self.voice_start()?
            }
            "input_audio_buffer.committed" if self.status.speech_direct => {
                self.voice.started = false;
                self.schedule(None, Intent::Complete, Start::Current);
            }
            "response.created" => {
                let id = e["response"]["id"]
                    .as_str()
                    .context("响应缺少标识。")?
                    .to_owned();
                if let Some(cancelled) = self.cancelled.as_mut().filter(|c| c.id.is_none()) {
                    cancelled.id = Some(id);
                } else if let Some(r) = self.response.as_mut().filter(|r| r.id.is_none()) {
                    r.id = Some(id);
                } else {
                    self.send(json!({"type":"response.cancel","response_id":id}))?;
                }
            }
            "response.function_call_arguments.delta"
            | "response.function_call_arguments.done"
            | "response.output_text.delta" => {
                let Some(r) = self
                    .response
                    .as_mut()
                    .filter(|r| r.id.is_some() && r.id.as_deref() == e["response_id"].as_str())
                else {
                    return Ok(());
                };
                let delta = e["delta"].as_str().unwrap_or_default();
                self.status.deltas += 1;
                if kind == "response.output_text.delta" {
                    if r.text.len() < 32_768 {
                        r.text.push_str(delta);
                    }
                    if r.intent == Intent::Complete
                        && let Some(answer) = protocol::answer(&r.text)
                    {
                        self.status.message = answer.chars().take(800).collect();
                    }
                } else {
                    if kind.ends_with(".done") {
                        r.args = e["arguments"].as_str().unwrap_or_default().to_owned();
                    } else if r.args.len() < 32_768 {
                        r.args.push_str(delta);
                    }
                    if let Ok(step) = serde_json::from_str::<Step>(&r.args)
                        && step.x.is_some()
                        && step.y.is_some()
                    {
                        self.effects.push_back(Effect::Preview(Some(step)));
                    }
                }
            }
            "response.done" => self.response_done(&e["response"])?,
            _ => {}
        }
        Ok(())
    }
    fn response_done(&mut self, body: &Value) -> Result<()> {
        let Some(id) = body["id"].as_str() else {
            return Ok(());
        };
        if self
            .cancelled
            .as_ref()
            .is_some_and(|c| c.id.as_deref() == Some(id))
        {
            self.cancelled = None;
            return Ok(());
        }
        if self.response.as_ref().and_then(|v| v.id.as_deref()) != Some(id) {
            return Ok(());
        }
        let r = self.response.take().context("响应已经结束。")?;
        self.effects.push_back(Effect::Preview(None));
        if body["status"] == "cancelled" {
            self.finish_turn();
            return Ok(());
        }
        let reply = protocol::parse(body, &r.text)?;
        match reply {
            Reply::Invoke { call, op } => {
                self.status.message.clear();
                if r.intent == Intent::Preview && !op.can_preview() {
                    self.send(protocol::output(
                        &call,
                        "Not applied. Await the complete instruction.",
                    ))?;
                    self.finish_turn();
                } else if self.waiting() {
                    self.send(protocol::output(
                        &call,
                        "User input. Recheck the next image.",
                    ))?;
                    self.schedule(None, r.intent, Start::Next(Duration::ZERO));
                } else {
                    let ticket = self.next();
                    self.status.summary = op.progress().to_owned();
                    self.pending = Some(Pending {
                        ticket,
                        id: call,
                        op: op.clone(),
                        intent: r.intent,
                    });
                    self.effects.push_back(Effect::Execute {
                        ticket,
                        op,
                        frame: r.frame,
                    });
                }
            }
            _ if r.intent == Intent::Preview => self.finish_turn(),
            Reply::Handoff => self.stop(HANDOFF),
            Reply::Wait | Reply::Silent => self.schedule(
                None,
                Intent::Complete,
                Start::Next(Duration::from_millis(340)),
            ),
            Reply::Answer(text) => {
                self.status.message = text;
                self.finish_turn();
            }
        }
        Ok(())
    }
    fn record(&mut self, op: &Operation) {
        if self.completed.len() >= 25 {
            self.completed.pop_front();
        }
        self.completed.push_back(match op {
            Operation::Input(s) => s.summary(),
            Operation::Guide(g) => format!("已显示 {} 处标注", g.items.len()),
        });
    }
    pub fn applied(&mut self, ticket: u64, result: Result<()>) -> Result<()> {
        if !self.accepting(ticket) {
            return Ok(());
        }
        let action = self.pending.take().context("操作已结束。")?;
        let terminal = matches!(
            &action.op,
            Operation::Guide(_)
                | Operation::Input(Step {
                    action: Verb::Move,
                    ..
                })
        );
        match result {
            Ok(()) => {
                self.record(&action.op);
                self.status.actions += 1;
                let text = if matches!(&action.op, Operation::Guide(_)) {
                    "Annotations displayed locally. They are excluded from screenshots."
                } else {
                    "Input dispatched. Effect unverified. Check the next image, use WAIT while loading, then continue."
                };
                self.send(protocol::output(&action.id, text))?;
                if terminal || action.intent == Intent::Preview {
                    self.finish_turn();
                } else {
                    self.schedule(
                        None,
                        Intent::Complete,
                        Start::Next(Duration::from_millis(105)),
                    );
                }
            }
            Err(error) => {
                let reason = error.to_string();
                if reason == HANDOFF {
                    self.stop(HANDOFF);
                } else {
                    self.send(protocol::output(
                        &action.id,
                        &format!("Not applied. {reason} Inspect the new screen and adjust."),
                    ))?;
                    if action.intent == Intent::Preview {
                        self.finish_turn();
                    } else {
                        self.schedule(
                            None,
                            Intent::Complete,
                            Start::Next(Duration::from_millis(165)),
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
impl Engine {
    pub fn audio_ready(&self) -> bool {
        self.status.speech_direct || self.voice.ready || self.options.local_dictation
    }
}
impl Engine {
    pub fn voice_complete(&self) -> bool {
        self.voice
            .latest
            .as_ref()
            .is_some_and(|p| p.complete && self.voice.sent.starts_with("[final] "))
            || self.status.speech_direct && !self.voice.started && self.status.actions > 0
    }
}
impl Engine {
    pub fn cancel(&mut self) -> Result<()> {
        self.voice.latest = None;
        self.voice.sent.clear();
        self.interrupt()
    }
}

//! The native and portable front ends are views of this state. All model,
//! device, targeting and stop/cancellation decisions remain here.
mod input;
use super::{
    capture::Capture,
    gateway::{self, ConfigAction, Gateway},
    microphone::{Dictation, Microphone, Sound},
};
use crate::{
    core::{
        actions::HANDOFF,
        frame::Album,
        geometry::{Point, Rect},
        motion::PanelState,
        overlay::{Ink, Stage},
        sight::Observation,
        speech::Audio,
        state::{Effect, Engine, Options},
        transport::Kind,
    },
    platform::{self, Cancel, Input, Window},
};
use anyhow::{Result, bail, ensure};
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use serde::{Deserialize, Serialize};
use std::{
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub fast: bool,
    pub local: bool,
    pub speed: u8,
    pub preference: String,
    pub system: bool,
    pub rates: bool,
    pub consent: bool,
    pub shortcut: u8,
}
impl Settings {
    pub fn standard() -> Self {
        Self {
            speed: 1,
            ..Self::default()
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub display: Rect,
    pub panel: Rect,
    pub album: Rect,
}
impl Default for Surface {
    fn default() -> Self {
        Self {
            display: Rect::new(0., 0., 1440., 900.),
            panel: Rect::new(465., 34., 510., 343.),
            album: Rect::new(479., 147., 482., 168.),
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Pointer {
    pub point: Point,
    pub pressed: bool,
    pub system: bool,
}
struct Motion {
    from: Point,
    to: Point,
    start: Duration,
    span: Duration,
}
impl Motion {
    fn at(&self, now: Duration) -> Point {
        let f =
            (now.saturating_sub(self.start).as_secs_f64() / self.span.as_secs_f64()).clamp(0., 1.);
        self.from.towards(self.to, f * f * (3. - 2. * f))
    }
}
struct Work {
    ticket: u64,
    cancel: Cancel,
    task: Option<Input>,
    start_at: Duration,
    reply: Option<Receiver<Result<()>>>,
}
impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.stop();
    }
}
type ConfigResult = (ConfigAction, Result<String>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Desktop,
    Album,
}

pub struct App {
    pub engine: Engine,
    pub settings: Settings,
    pub practice: bool,
    pub selected: Option<Window>,
    pub album: Album,
    pub surface: Surface,
    pub ink: Ink,
    pub pointer: Option<Pointer>,
    pub visible: bool,
    pub rates: u64,
    pub api: String,
    pub configured: bool,
    pub config_message: String,
    pub config_error: bool,
    pub relocate: Option<u8>,
    pub generation: u64,
    pub morph: crate::core::motion::Morph,
    pub appearance: crate::core::motion::Appearance,
    pub reduced: bool,
    pub long: bool,
    start: Instant,
    link: Option<Gateway>,
    mic: Option<Microphone>,
    resume_local: bool,
    screen: Option<Capture>,
    config: Option<Receiver<ConfigResult>>,
    work: Option<Work>,
    motion: Option<Motion>,
    pointer_until: Option<Duration>,
    last_escape: Option<Duration>,
    last_check: Option<Duration>,
    visibility_check: Option<Duration>,
    last_stats: Duration,
    total_frames: u64,
    album_serial: u64,
    practice_frame: Option<(usize, usize, Observation)>,
    last_area: Rect,
    owner: i32,
}
impl Default for App {
    fn default() -> Self {
        Self {
            engine: Engine::default(),
            settings: Settings::standard(),
            practice: false,
            selected: None,
            album: Album::default(),
            surface: Surface::default(),
            ink: Ink::default(),
            pointer: None,
            visible: true,
            rates: 0,
            api: "检查中".into(),
            configured: false,
            config_message: String::new(),
            config_error: false,
            relocate: None,
            generation: 0,
            morph: Default::default(),
            appearance: Default::default(),
            reduced: false,
            long: false,
            start: Instant::now(),
            link: None,
            mic: None,
            resume_local: false,
            screen: None,
            config: None,
            work: None,
            motion: None,
            pointer_until: None,
            last_escape: None,
            last_check: None,
            visibility_check: None,
            last_stats: Duration::ZERO,
            total_frames: 0,
            album_serial: 0,
            practice_frame: None,
            last_area: Rect::default(),
            owner: 0,
        }
    }
}
impl App {
    pub fn busy_api(&self) -> bool {
        self.config.is_some()
    }
    pub fn configure(&mut self, action: ConfigAction, secret: Zeroizing<String>) -> Result<()> {
        ensure!(!self.busy_api(), "正在处理 API 配置。");
        if action != ConfigAction::Status {
            self.stop("");
        }
        let (send, rx) = bounded(1);
        thread::Builder::new()
            .name("gr-settings".into())
            .spawn(move || {
                let result = gateway::configure(action, secret);
                drop(send.send((action, result)));
            })?;
        self.config = Some(rx);
        self.config_message.clear();
        self.config_error = false;
        Ok(())
    }
    fn config_update(&mut self) {
        let Some(rx) = self.config.as_ref() else {
            return;
        };
        let (action, result) = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (
                ConfigAction::Status,
                Err(anyhow::anyhow!("连接组件已退出。")),
            ),
            Ok(v) => v,
        };
        self.config = None;
        match result {
            Ok(message) => {
                if matches!(
                    action,
                    ConfigAction::Save | ConfigAction::Connect | ConfigAction::Status
                ) {
                    self.configured = true;
                }
                if action == ConfigAction::Remove {
                    self.configured = false;
                }
                self.api = if self.configured {
                    "已配置"
                } else {
                    "未配置"
                }
                .to_owned();
                if action != ConfigAction::Status {
                    self.config_message = message;
                }
            }
            Err(e) => {
                if action == ConfigAction::Status {
                    self.configured = false;
                    if e.to_string().contains("尚未配置 API Key") {
                        self.api = "未配置".into();
                        self.config_message.clear();
                        self.config_error = false;
                        return;
                    }
                    self.api = "未连接".into();
                }
                self.config_message = e.to_string();
                self.config_error = true;
            }
        }
    }
    pub fn set_settings(&mut self, mut settings: Settings) {
        settings.speed = settings.speed.min(2);
        settings.shortcut = settings.shortcut.min(7);
        settings.preference = settings.preference.chars().take(800).collect();
        let options = Options {
            preference: settings.preference.clone(),
            pace: if settings.fast {
                crate::core::protocol::Pace::Fast
            } else {
                crate::core::protocol::Pace::Standard
            },
            local_dictation: settings.local,
        };
        if options != self.engine.options || settings.system != self.settings.system {
            self.stop("");
        }
        self.settings = settings;
        self.engine.options = options;
    }
    pub fn set_target(&mut self, window: Option<Window>) {
        if self.selected != window || self.practice {
            self.stop("");
            self.selected = window;
            self.practice = false;
        }
    }
    pub fn set_scope(&mut self, scope: Scope) {
        let enabled = scope == Scope::Album;
        if enabled != self.practice {
            self.stop("");
            self.practice = enabled;
            self.selected = None;
        }
    }
    pub fn update_surface(&mut self, geometry: Surface) {
        let old = self.surface;
        self.surface = geometry;
        if !self.practice || old == geometry {
            return;
        }
        let new = geometry.album;
        if old.album != new {
            self.practice_frame = None;
        }
        if self.ink.cards.is_empty() {
            return;
        }
        if old.album != new
            || old.display != geometry.display
            || (old.panel != geometry.panel
                && self
                    .ink
                    .cards
                    .iter()
                    .any(|c| c.layout.card.intersect(geometry.panel).is_some()))
        {
            let mut stage = self.stage(new);
            stage.display = geometry.display;
            self.ink
                .reposition(old.album, new, &self.album.hits(new), stage);
            self.generation += 1;
        }
    }
    pub fn error(&mut self, message: &str) {
        self.stop(message);
    }
    pub fn stop(&mut self, message: &str) {
        self.engine.stop(message);
        self.engine.effects.clear();
        self.morph.minimized = false;
        self.morph.editing = true;
        self.work = None;
        self.mic = None;
        self.resume_local = false;
        self.screen = None;
        self.link = None;
        self.last_check = None;
        self.owner = 0;
        self.visible = true;
        self.rates = 0;
        self.total_frames = 0;
        self.last_escape = None;
        self.practice_frame = None;
        self.clear();
    }
    pub fn clear(&mut self) {
        self.visibility_check = None;
        self.ink.clear();
        self.pointer = None;
        self.motion = None;
        self.pointer_until = None;
        self.generation += 1;
    }
    pub fn dismiss(&mut self, id: u64) {
        self.ink.remove(id);
        self.generation += 1;
    }
    pub fn escape(&mut self) {
        let now = self.start.elapsed();
        if self
            .last_escape
            .is_some_and(|t| now.saturating_sub(t) <= Duration::from_secs(1))
        {
            self.stop("");
        } else {
            self.last_escape = Some(now);
        }
    }
    pub fn manual(&mut self) {
        if !self.engine.status.busy
            || self.practice
            || self
                .selected
                .as_ref()
                .is_some_and(|w| !self.settings.system && !platform::in_front(w))
        {
            return;
        }
        if let Err(e) = self.engine.takeover() {
            self.error(&e.to_string());
        }
    }
    pub fn submit(&mut self, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.morph.minimized = false;
        self.morph.editing = false;
        self.work = None;
        self.engine.now = self.start.elapsed();
        self.engine.submit(text)
    }
    pub fn microphone(&mut self) -> Result<()> {
        self.resume_local = false;
        if self.engine.status.listening {
            self.mic = None;
            return self.engine.mute();
        }
        ensure!(
            self.settings.consent || self.settings.local,
            "请先同意实时共享。"
        );
        self.morph.minimized = false;
        self.morph.editing = false;
        self.mic = Some(Microphone::start(if self.settings.local {
            Dictation::Local
        } else {
            Dictation::Realtime
        })?);
        self.engine.now = self.start.elapsed();
        self.engine.listen()
    }
    pub fn simulate_voice(&mut self) -> Result<()> {
        ensure!(self.practice, "测试音频只能用于练习相册。");
        self.engine.listen()
    }
    pub fn audio(&mut self, block: Audio) -> Result<()> {
        self.engine.audio(block)
    }
    pub fn tap(&mut self, local: Point) -> Result<()> {
        ensure!(self.practice, "请先进入练习相册。");
        self.album.tap(local, Rect::new(0., 0., 482., 168.))?;
        self.clear();
        self.practice_frame = None;
        Ok(())
    }
    fn sensor(&mut self) -> Result<()> {
        if !self.engine.wants_screen() {
            self.screen = None;
            self.total_frames = 0;
            self.last_check = None;
            return Ok(());
        }
        if !self.engine.status.connected {
            return Ok(());
        }
        let now = self.engine.now;
        let limit = self.engine.capture_limit();
        if self.practice {
            let area = self.surface.album;
            if area.w < 1. || area.h < 1. {
                return Ok(());
            }
            let index = self.album.index();
            let needed = self
                .practice_frame
                .as_ref()
                .is_none_or(|(i, l, f)| *i != index || *l != limit || f.area != area);
            if needed || self.engine.requires_frame() {
                self.album_serial += 1;
                let mut next = if let Some((_, _, frame)) = &self.practice_frame
                    && !needed
                {
                    frame.clone()
                } else {
                    self.album.observe(area, self.album_serial, limit)?
                };
                next.sequence = self.album_serial;
                self.practice_frame = Some((index, limit, next.clone()));
                self.last_area = area;
                self.engine.observe(next);
            }
            return Ok(());
        }
        if self
            .last_check
            .is_none_or(|t| now.saturating_sub(t) > Duration::from_millis(240))
        {
            self.last_check = Some(now);
            if let Some(w) = &self.selected {
                let latest = w.current()?;
                if latest.bounds != w.bounds {
                    self.last_area = latest.bounds;
                    self.selected = Some(latest);
                    self.clear();
                    self.screen = None;
                }
            }
            ensure!(!platform::is_private(self.selected.as_ref()), HANDOFF);
        }
        if self.screen.is_none() {
            self.screen = Some(Capture::start(self.selected.clone(), limit)?);
            self.last_stats = now;
            self.total_frames = 0;
        }
        if let Some(screen) = &self.screen {
            if let Some(next) = screen.take() {
                let frame = next?;
                self.last_area = frame.area;
                self.owner = self
                    .selected
                    .as_ref()
                    .map_or_else(platform::foreground, |w| w.pid);
                self.engine.observe(frame);
            }
            screen.set_limit(limit);
            if self.engine.requires_frame() {
                screen.refresh();
            }
            if now.saturating_sub(self.last_stats) >= Duration::from_secs(1) {
                let frames = screen.received();
                self.rates = ((frames.saturating_sub(self.total_frames)) as f64
                    / now.saturating_sub(self.last_stats).as_secs_f64())
                .round() as u64;
                self.total_frames = frames;
                self.last_stats = now;
            }
        }
        Ok(())
    }
    fn stage(&self, area: Rect) -> Stage {
        let display = if !self.practice && self.selected.is_none() {
            area
        } else {
            self.surface.display.union(area)
        };
        Stage {
            display,
            panel: self.surface.panel,
            window: self.selected.as_ref().map(|w| w.bounds),
            bound: self.selected.is_some(),
            practice: self.practice,
        }
    }
    fn events(&mut self) -> Result<()> {
        let was_busy = self.engine.executing();
        if let Some(link) = &self.link {
            for _ in 0..140 {
                match link.events.try_recv() {
                    Ok(p) => {
                        if p.kind == Kind::Profile {
                            self.configured = true;
                            self.api = "已配置".into();
                        }
                        self.engine.receive(p)?;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.engine.disconnected()?;
                        self.link = None;
                        break;
                    }
                }
            }
        }
        // End an on-device recognizer while we act. Otherwise an utterance
        // *begun* during a long wait can be delivered after the task finishes.
        if !self.engine.status.listening {
            self.resume_local = false;
            return Ok(());
        }
        if self.settings.local && self.engine.executing() {
            self.resume_local |= self.mic.take().is_some();
            return Ok(());
        }
        if self.resume_local {
            self.resume_local = false;
            self.mic = Some(Microphone::start(Dictation::Local)?);
        }
        if let Some(mic) = &self.mic {
            let mut restart = false;
            for msg in mic.events.try_iter().take(60) {
                match msg {
                    Sound::Pcm(_) | Sound::Text(_) if was_busy => continue,
                    Sound::Pcm(block) => self.engine.audio(block)?,
                    Sound::Text(phrase) => {
                        restart = phrase.complete;
                        self.engine.phrase(phrase)?;
                        if restart {
                            break;
                        }
                    }
                    Sound::Failure(reason) if was_busy || self.engine.executing() => {
                        self.engine.mute()?;
                        self.engine.status.message = reason;
                        break;
                    }
                    Sound::Failure(reason) => bail!(reason),
                }
            }
            if restart && self.engine.status.listening && self.settings.local {
                self.mic = None;
                self.resume_local = true;
            }
        }
        Ok(())
    }
    fn effects(&mut self) -> Result<()> {
        while let Some(effect) = self.engine.effects.pop_front() {
            match effect {
                Effect::Packet(p) => {
                    if self.link.is_none() && p.kind == Kind::Open {
                        self.link = Some(Gateway::open()?);
                    }
                    if let Some(link) = &self.link {
                        link.send(p)?;
                    }
                }
                Effect::Execute { ticket, op, frame } => self.execute(ticket, op, &frame)?,
                Effect::Invalidate => {
                    self.work = None;
                    self.pointer = None;
                    self.motion = None;
                }
                Effect::Reconnect => {
                    self.link = None;
                }
                Effect::Preview(Some(step)) => {
                    if let Some(p) = step.start(self.last_area) {
                        self.place(p);
                    }
                }
                Effect::Preview(None) => {
                    if self.work.is_none() && self.pointer_until.is_none() {
                        self.pointer_until = Some(self.engine.now + Duration::from_millis(550));
                    }
                }
            }
        }
        Ok(())
    }
    fn update(&mut self) -> Result<()> {
        let now = self.start.elapsed();
        self.engine.now = now;
        self.config_update();
        self.events()?;
        self.sensor()?;
        self.dispatch()?;
        self.engine.tick(now)?;
        self.effects()?;
        if let (Some(motion), Some(pointer)) = (&self.motion, &mut self.pointer) {
            pointer.point = motion.at(now);
            if now >= motion.start + motion.span {
                self.motion = None;
            }
        }
        if self.pointer_until.is_some_and(|t| now >= t) {
            self.pointer = None;
            self.motion = None;
            self.pointer_until = None;
        }
        if !self.engine.status.listening {
            self.mic = None;
        }
        if !self.engine.active() {
            self.screen = None;
        }
        if !self.engine.status.connected && !self.engine.connecting() {
            self.link = None;
        }
        if self.engine.status.message == HANDOFF
            && (!self.ink.cards.is_empty() || self.pointer.is_some())
        {
            self.clear();
        }
        // Window enumeration is much more expensive than animating the bar.
        // Only poll with a visible guide or cursor, and always on first draw.
        let visible = if let Some(window) = &self.selected
            && (self.pointer.is_some() || !self.ink.cards.is_empty())
        {
            if self
                .visibility_check
                .is_none_or(|last| now.saturating_sub(last) >= Duration::from_millis(39))
            {
                self.visibility_check = Some(now);
                platform::in_front(window)
            } else {
                self.visible
            }
        } else {
            self.visibility_check = None;
            true
        };
        if self.visible != visible {
            self.visible = visible;
            self.generation += 1;
        }
        Ok(())
    }
    pub fn tick(&mut self) {
        if let Err(e) = self.update() {
            self.error(&e.to_string());
        }
        self.appearance = self.morph.step(
            self.start.elapsed(),
            PanelState {
                active: self.engine.active(),
                wide: self.long || self.engine.active() && self.morph.editing,
                reduced: self.reduced,
            },
        );
    }
    pub fn ready_for_voice(&self) -> bool {
        self.engine.status.connected && self.engine.audio_ready()
    }
}
impl App {
    pub fn cancel(&mut self) -> Result<()> {
        self.work = None;
        self.engine.cancel()
    }
    #[cfg(debug_assertions)]
    pub fn preview(&mut self, scene: &str) -> Result<()> {
        use crate::core::actions::{Guide, Mark, Shape};
        self.stop("");
        self.practice = scene == "guide";
        self.api = "已配置".into();
        self.configured = true;
        self.morph.editing = false;
        if scene == "guide" {
            let area = self.surface.album;
            let frame = self.album.observe(area, 1, 960)?;
            let items = [
                ("下一张", "切换到下一张照片"),
                ("收藏", "把这张照片加入收藏"),
            ]
            .into_iter()
            .map(|(target, caption)| Mark {
                shape: Shape::Arrow,
                target: target.into(),
                caption: caption.into(),
                x: None,
                y: None,
            })
            .collect();
            self.ink.apply(
                &Guide {
                    completes_request: true,
                    replace: true,
                    items,
                },
                &frame,
                self.stage(area),
            )?;
            self.generation += 1;
        } else if scene == "working" {
            self.engine.status.busy = true;
            self.engine.status.listening = true;
            self.engine.status.level = 0.44;
            self.engine.status.summary = "正在查看画面".into();
        }
        Ok(())
    }
}
impl App {
    pub fn fold(&mut self) {
        self.stop("");
        self.morph.minimized = true;
        self.morph.editing = false;
    }
    pub fn expand(&mut self) {
        self.morph.minimized = false;
        self.morph.editing = true;
    }
}

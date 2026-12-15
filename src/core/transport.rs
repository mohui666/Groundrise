//! Connection-local flow control. A busy uplink never builds a FIFO of frames.
use super::sight::Observation;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::VecDeque, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Profile,
    Open,
    Send,
    Delivered,
    Event,
    Close,
    Network,
    Error,
}
#[derive(Serialize, Deserialize)]
pub struct Packet {
    pub kind: Kind,
    pub channel: String,
    pub body: String,
}
impl Packet {
    pub fn new(kind: Kind, channel: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            kind,
            channel: channel.into(),
            body: body.into(),
        }
    }
}
pub const MAX_LINE: u64 = 12 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Group {
    Control,
    Audio,
    Frame(String),
}
#[derive(Default)]
pub struct Lane {
    pub channel: String,
    written: Option<Group>,
    queue: VecDeque<(Group, Value)>,
}
impl Lane {
    pub fn start(&mut self, name: &str, epoch: u64) -> Packet {
        *self = Self {
            channel: format!("{name}-{epoch}"),
            ..Self::default()
        };
        Packet::new(Kind::Open, &self.channel, name)
    }
    pub fn close(&mut self) -> Option<Packet> {
        let channel = std::mem::take(self).channel;
        (!channel.is_empty()).then(|| Packet::new(Kind::Close, channel, ""))
    }
    pub fn push(&mut self, group: Group, value: Value) -> Result<()> {
        ensure!(!self.channel.is_empty(), "连接已关闭。");
        if matches!(group, Group::Frame(_)) {
            self.queue.retain(|(g, _)| !matches!(g, Group::Frame(_)));
        }
        if group == Group::Audio {
            ensure!(
                self.queue
                    .iter()
                    .filter(|(g, _)| *g == Group::Audio)
                    .count()
                    < 75,
                "上行网络太慢，已停止发送语音。"
            );
        }
        ensure!(self.queue.len() < 256, "实时发送队列繁忙。");
        self.queue.push_back((group, value));
        Ok(())
    }
    pub fn send(&mut self) -> Option<Packet> {
        if self.written.is_some() {
            return None;
        }
        let (group, value) = self.queue.pop_front()?;
        self.written = Some(group);
        Some(Packet::new(Kind::Send, &self.channel, value.to_string()))
    }
    pub fn delivered(&mut self) -> Option<Group> {
        self.written.take()
    }
    pub fn discard_audio(&mut self) {
        self.queue.retain(|v| v.0 != Group::Audio);
    }
}

struct Flight {
    id: String,
    queued: Duration,
    written: Option<Duration>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expiry {
    Healthy,
    Refresh,
    Reconnect,
}
#[derive(Default, Debug)]
pub struct Ack {
    pub accepted: bool,
    pub remove: Option<String>,
}
pub struct Flow {
    flight: Option<Flight>,
    last: Option<(Duration, Observation)>,
    expired: VecDeque<String>,
    history: VecDeque<String>,
    misses: usize,
    mean: f64,
    size: f64,
    interval: f64,
    pub sent: u64,
    pub received: u64,
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            flight: None,
            last: None,
            expired: VecDeque::new(),
            history: VecDeque::new(),
            misses: 0,
            mean: 0.85,
            size: 960.,
            interval: 0.48,
            sent: 0,
            received: 0,
        }
    }
}
/// One decision covers background changes, a new turn, or a fresh
/// observation required after input. Only the latter forces an upload.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Demand {
    Background,
    Turn,
    AfterInput,
}

impl Flow {
    pub fn limit(&self, pace: super::protocol::Pace) -> usize {
        self.size.min(if pace == super::protocol::Pace::Fast {
            832.
        } else {
            1152.
        }) as usize
    }
    pub fn budget(&self) -> Duration {
        Duration::from_secs_f64((self.mean * 4.).clamp(3.2, 10.))
    }
    pub fn in_flight(&self) -> bool {
        self.flight.is_some()
    }
    pub fn required(&self, now: Duration, frame: &Observation, demand: Demand) -> bool {
        !self.in_flight()
            && (demand == Demand::AfterInput
                || self.last.as_ref().is_none_or(|(t, f)| {
                    (demand != Demand::Background
                        || now.saturating_sub(*t).as_secs_f64() >= self.interval)
                        && frame.differs(f)
                }))
    }
    pub fn queued(&mut self, id: String, now: Duration, frame: &Observation) {
        self.last = Some((now, frame.clone()));
        self.sent += 1;
        self.flight = Some(Flight {
            id,
            queued: now,
            written: None,
        });
    }
    pub fn delivered(&mut self, id: &str, now: Duration) {
        if let Some(f) = self.flight.as_mut().filter(|f| f.id == id) {
            f.written = Some(now);
        }
    }
    pub fn acknowledge(&mut self, id: &str, now: Duration) -> Ack {
        if let Some(i) = self.expired.iter().position(|e| e == id) {
            return Ack {
                accepted: false,
                remove: self.expired.remove(i),
            };
        }
        let Some(f) = self.flight.as_ref().filter(|v| v.id == id) else {
            return Ack::default();
        };
        let dt = now
            .saturating_sub(f.written.unwrap_or(f.queued))
            .as_secs_f64();
        self.flight = None;
        self.misses = 0;
        self.received += 1;
        self.mean = 0.72 * self.mean + 0.28 * dt;
        if dt > 1.5 {
            self.size = (self.size * 0.78).max(544.)
        } else if dt < 0.65 {
            self.size = (self.size * 1.12).min(1152.)
        }
        self.interval = (dt * 0.8).clamp(0.38, 1.6);
        self.history.push_back(id.to_owned());
        Ack {
            accepted: true,
            remove: if self.history.len() > 5 {
                self.history.pop_front()
            } else {
                None
            },
        }
    }
    pub fn tick(&mut self, now: Duration) -> Expiry {
        let Some(f) = &self.flight else {
            return Expiry::Healthy;
        };
        let late = match f.written {
            Some(written) => now.saturating_sub(written) >= self.budget(),
            None => now.saturating_sub(f.queued) >= self.budget().max(Duration::from_secs(6)),
        };
        if !late {
            return Expiry::Healthy;
        }
        if f.written.is_none() || self.misses > 0 {
            return Expiry::Reconnect;
        }
        self.misses += 1;
        self.expired.push_back(f.id.clone());
        self.last = None;
        self.flight = None;
        if self.expired.len() > 8 {
            self.expired.pop_front();
        }
        self.size = (self.size * 0.72).max(544.);
        self.interval = (self.interval * 1.5).clamp(0.8, 1.6);
        Expiry::Refresh
    }
    pub fn release(&mut self) {
        self.last = None;
    }
}

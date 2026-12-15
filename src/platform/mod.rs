//! Native devices export only low-level input, a selected capture surface,
//! microphone blocks and window metadata to the shared session.
use crate::core::{
    actions::{Step, Verb},
    geometry::{Point, Rect},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(any(windows, target_os = "linux"))]
mod portable;
#[cfg(any(windows, target_os = "linux"))]
pub use portable::{Mic, Shortcut, allowed, microphone};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Window {
    pub id: u64,
    pub pid: i32,
    pub title: String,
    pub bounds: Rect,
}
impl Window {
    pub fn matches(&self, other: &Self) -> bool {
        self.id == other.id && self.pid == other.pid
    }
    pub fn current(&self) -> Result<Self> {
        windows()
            .into_iter()
            .find(|w| self.matches(w))
            .ok_or_else(|| anyhow::anyhow!("所选窗口已关闭或最小化。"))
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Up,
    Down,
}

#[derive(Default, Clone)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.stopped(), "操作已停止。");
        Ok(())
    }
}
#[derive(Clone)]
pub struct Input {
    pub step: Step,
    pub start: Option<Point>,
    pub end: Option<Point>,
    pub window: Option<Window>,
    pub system: bool,
    pub speed: usize,
    pub cancel: Cancel,
    pub owner: i32,
}
impl Input {
    pub fn point(&self) -> Result<Point> {
        self.start.ok_or_else(|| anyhow::anyhow!("缺少鼠标位置。"))
    }
    pub fn check(&self) -> Result<()> {
        self.cancel.check()
    }
    pub fn delay(&self, times: [u64; 3]) {
        std::thread::sleep(Duration::from_millis(times[self.speed.min(2)]));
    }
    pub fn mouse(&self) -> bool {
        !matches!(self.step.action, Verb::Key | Verb::Type)
    }
    pub fn double(&self) -> bool {
        self.step.action == Verb::Double
    }
    pub fn right(&self) -> bool {
        self.step.action == Verb::Right
    }
    pub fn scroll(&self, n: i32) -> (i32, i32) {
        match self.step.text.as_str() {
            "left" => (n, 0),
            "right" => (-n, 0),
            "up" => (0, n),
            _ => (0, -n),
        }
    }
    /// A directed mouse must never fall back to a physical click.
    pub fn verify(&self) -> Result<()> {
        self.check()?;
        if let Some(w) = &self.window {
            let now = w.current()?;
            ensure!(now.bounds == w.bounds, "所选窗口已移动，请重新观察。");
            for point in [self.start, self.end].into_iter().flatten() {
                ensure!(w.bounds.contains(point), "目标在选定窗口之外。");
            }
            if self.system {
                ensure!(in_front(w), "使用系统鼠标时，请让选定窗口保持在前台。");
            }
        }
        Ok(())
    }
}
pub const TAG: i64 = 0x47525345;

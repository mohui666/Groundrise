//! A task survives an intermediate answer, slow UI and service-side cancellation.
//! Observation is passive. Only a fresh model tool call can send another input.
use super::{Engine, Intent, Observation, Start, Turn};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WatchMode {
    Wait,
    Review,
}

pub(super) struct Watch {
    baseline: Observation,
    heartbeat: Duration,
}

impl Turn {
    pub(super) fn ready(&self, now: Duration, frame: &Observation) -> bool {
        self.after != Some(frame.sequence)
            && now >= self.not_before
            && self.watch.as_ref().is_none_or(|watch| {
                now >= watch.heartbeat
                    || frame.differs(&watch.baseline)
                    || frame.hits != watch.baseline.hits
            })
    }
}

impl Engine {
    pub(super) fn current_intent(&self) -> Intent {
        self.response
            .as_ref()
            .map(|r| r.intent)
            .or_else(|| self.request.as_ref().map(|r| r.intent))
            .or_else(|| self.pending.as_ref().map(|p| p.intent))
            .unwrap_or(Intent::Complete)
    }

    /// Partial speech may still evolve. A committed goal belongs to the user
    /// until completion, explicit replacement or an explicit stop.
    pub fn executing(&self) -> bool {
        self.status.busy && self.current_intent() == Intent::Complete
    }

    pub(super) fn resumable(&self) -> bool {
        self.executing() && !self.goal.is_empty()
    }

    pub(super) fn watch(&mut self, baseline: Observation, mode: WatchMode) {
        self.status.message.clear();
        let round = self.wait_round;
        self.wait_round = round.saturating_add(1);
        let poll = Duration::from_millis(500 * (1 << round.min(6)));
        let earliest = Duration::from_millis(180 * (1 << round.min(4)));
        let prompt = if mode == WatchMode::Review {
            Some(format!(
                "[check] Recheck the original goal against the NEW image. An intermediate page, ongoing transition or queue is WAIT. Use the next ordinary control if ready. Use DONE only for visible completion or a requested guide confirmed by the local renderer. ASK only for a required user decision. For a purely informational question, use ANSWER. Original goal: {}",
                self.goal
            ))
        } else {
            None
        };
        self.schedule(prompt, Intent::Complete, Start::Next(earliest));
        if let Some(turn) = self.request.as_mut() {
            turn.watch = Some(Watch {
                baseline,
                heartbeat: self.now + poll,
            });
        }
        self.status.summary = if mode == WatchMode::Review {
            "正在核对结果"
        } else {
            "等待页面就绪"
        }
        .into();
    }
}

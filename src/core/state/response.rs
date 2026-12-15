//! Apply at most one complete model call, then verify its effect against a new frame.
use super::continuity::WatchMode;
use super::{Effect, Engine, Intent, Pending, Start, protocol};
use crate::core::{
    actions::{HANDOFF, Operation, Step, Verb},
    protocol::Reply,
};
use anyhow::{Context, Result};
use serde_json::Value;
use std::{collections::HashSet, time::Duration};

impl Engine {
    fn reject_calls(&mut self, body: &Value, reason: &str) -> Result<()> {
        let mut seen = HashSet::new();
        let calls = body["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["type"] == "function_call")
            .filter_map(|v| v["call_id"].as_str())
            .filter(|id| !id.is_empty() && seen.insert(*id));
        for id in calls {
            self.send(protocol::output(id, &format!(
                "Not applied. {reason} Inspect the new image and make one valid call using the exact tool schema."
            )))?;
        }
        Ok(())
    }
    pub(super) fn response_done(&mut self, body: &Value) -> Result<()> {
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
        if body["status"] == "failed"
            && self.resumable()
            && protocol::transient(&body["status_details"]["error"])
        {
            return self.reopen();
        }
        let r = self.response.take().context("响应已经结束。")?;
        self.effects.push_back(Effect::Preview(None));
        if body["status"] == "cancelled" || body["status"] == "incomplete" {
            if r.intent == Intent::Preview {
                self.finish_turn();
            } else {
                self.watch(r.frame, WatchMode::Review);
            }
            return Ok(());
        }
        let reply = match protocol::parse(body, &r.text) {
            Ok(reply) => reply,
            Err(error) if body["status"] == "completed" => {
                // Reject the entire turn, including any valid siblings. Never guess at
                // coordinates or replay an action when a tool call is malformed.
                self.reject_calls(body, &error.to_string())?;
                if r.intent == Intent::Preview {
                    self.finish_turn();
                } else {
                    self.watch(r.frame, WatchMode::Review);
                }
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        self.consecutive_disconnects = 0;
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
            Reply::Ambient
                if self.completed.is_empty()
                    && self.wait_round == 0
                    && ((self.status.speech_direct && self.goal.is_empty())
                        || (self.voice.latest.as_ref().is_some_and(|p| p.complete)
                            && self.goal == self.voice.sent)) =>
            {
                self.finish_turn()
            }
            Reply::Ambient | Reply::Unclassified => self.watch(r.frame, WatchMode::Review),
            Reply::Wait | Reply::Silent => {
                self.action_started = true;
                self.watch(r.frame, WatchMode::Wait);
            }
            Reply::Answer(_) if !self.completed.is_empty() || self.action_started => {
                self.watch(r.frame, WatchMode::Review)
            }
            Reply::Answer(text) | Reply::Done(text) | Reply::Ask(text) => {
                self.status.message = text;
                self.finish_turn();
            }
        }
        Ok(())
    }
    pub(super) fn record(&mut self, op: &Operation) {
        if self.completed.len() >= 25 {
            self.completed.pop_front();
        }
        self.action_started |= matches!(op, Operation::Input(s) if s.action != Verb::Move);
        self.wait_round = 0;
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
        match result {
            Ok(()) => {
                let guide_only = !self.action_started
                    && self.wait_round == 0
                    && matches!(&action.op, Operation::Guide(g) if g.completes_request);
                self.record(&action.op);
                self.status.actions += 1;
                let text = match &action.op {
                    Operation::Guide(_) => {
                        "Guide placed successfully. The overlay is excluded from screenshots. If only guidance was requested, return DONE. For an action request, keep working. Use WAIT during transitions."
                    }
                    Operation::Input(Step {
                        action: Verb::Move, ..
                    }) => {
                        "Pointer moved successfully. The pointer is excluded from screenshots. If only movement was requested, return DONE. Otherwise continue the original task or use WAIT while loading."
                    }
                    Operation::Input(_) => {
                        "Input dispatched. Effect unverified. Check the next image, use WAIT while loading, then continue."
                    }
                };
                self.send(protocol::output(&action.id, text))?;
                if action.intent == Intent::Preview || guide_only {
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

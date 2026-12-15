//! Audio/VAD and transcript events may race each other and the screen session.
//! All transitions run on the same owner thread as Engine::tick.
use super::{Engine, SECOND, Voice};
use crate::core::{
    actions::token,
    protocol,
    speech::{Audio, Phrase},
    transport::Group,
};
use anyhow::Result;
use serde_json::json;
use std::time::Duration;
impl Engine {
    pub(super) fn start_speech(&mut self) -> Result<()> {
        if self.options.local_dictation || !self.speech.channel.is_empty() {
            return Ok(());
        }
        let id = self.next();
        let p = self.speech.start("speech", id);
        self.emit(p);
        self.speech_deadline = Some(self.now + SECOND * 14);
        self.speech.push(Group::Control, protocol::speech_config())
    }
    pub fn listen(&mut self) -> Result<()> {
        if self.status.listening {
            return Ok(());
        }
        self.status.listening = true;
        self.last_activity = self.now;
        self.status.message.clear();
        self.voice = Voice::default();
        self.connect()?;
        self.start_speech()
    }
    pub fn mute(&mut self) -> Result<()> {
        if let Some(p) = self.speech.close() {
            self.emit(p)
        }
        self.speech_deadline = None;
        if self.status.speech_direct {
            self.screen.discard_audio();
            if self.status.connected {
                self.send(json!({"type":"input_audio_buffer.clear"}))?
            }
        }
        self.status.speech_direct = false;
        self.status.listening = false;
        self.status.level = 0.;
        self.voice = Voice::default();
        if !self.status.busy {
            self.finish_turn();
        }
        Ok(())
    }
    pub(super) fn direct_voice(&mut self) -> Result<()> {
        if let Some(p) = self.speech.close() {
            self.emit(p)
        }
        self.speech_deadline = None;
        self.status.speech_direct = true;
        self.voice.ready = false;
        self.flush_audio()
    }
    pub fn audio(&mut self, block: Audio) -> Result<()> {
        if !self.status.listening || block.bytes.is_empty() {
            return Ok(());
        }
        self.status.level = (block.rms.sqrt() * 2.4)
            .clamp(0., 1.)
            .max(self.status.level * 0.60);
        if self.options.local_dictation {
            return Ok(());
        }
        if !self.status.connected || !(self.voice.ready || self.status.speech_direct) {
            if self.voice.backlog.len() >= 200 {
                self.voice.backlog.pop_front();
            }
            self.voice.backlog.push_back(block);
            return Ok(());
        }
        if self.status.speech_direct {
            return self
                .screen
                .push(Group::Audio, protocol::audio(&block.bytes));
        }
        self.speech
            .push(Group::Audio, protocol::audio(&block.bytes))?;
        let activity = self.voice.gate.accept(&block);
        if activity.start {
            self.voice_start()?;
        }
        if activity.commit {
            self.speech
                .push(Group::Control, json!({"type":"input_audio_buffer.commit"}))?
        }
        if activity.clear {
            self.speech
                .push(Group::Control, json!({"type":"input_audio_buffer.clear"}))?
        }
        Ok(())
    }
    pub(super) fn flush_audio(&mut self) -> Result<()> {
        if self.status.connected && (self.voice.ready || self.status.speech_direct) {
            while let Some(a) = self.voice.backlog.pop_front() {
                self.audio(a)?;
            }
        }
        Ok(())
    }
    pub fn flush_voice(&mut self) -> Result<()> {
        if self.status.speech_direct {
            self.send(json!({"type":"input_audio_buffer.commit"}))?
        } else if self.voice.ready && self.voice.gate.flush() {
            self.speech
                .push(Group::Control, json!({"type":"input_audio_buffer.commit"}))?;
        }
        Ok(())
    }
    pub(super) fn voice_start(&mut self) -> Result<()> {
        self.last_activity = self.now;
        self.interrupt()?;
        self.completed.clear();
        self.goal.clear();
        self.voice.started = true;
        self.voice.latest = None;
        self.voice.sent.clear();
        self.status.message.clear();
        Ok(())
    }
    pub fn phrase(&mut self, mut phrase: Phrase) -> Result<()> {
        if !self.status.listening {
            return Ok(());
        }
        self.last_activity = self.now;
        phrase.text = phrase.text.trim().chars().take(6000).collect();
        if phrase.text.is_empty() {
            if phrase.complete {
                self.voice.started = false;
            }
            return Ok(());
        }
        if self.voice.latest.as_ref() == Some(&phrase) {
            return Ok(());
        }
        if !self.voice.started {
            self.voice_start()?;
        }
        if self
            .voice
            .latest
            .as_ref()
            .is_some_and(|old| !token(&phrase.text).starts_with(&token(&old.text)))
        {
            self.interrupt()?;
            self.voice.sent.clear();
        }
        if phrase.complete {
            self.voice.started = false;
        } else if self.status.connected {
            self.hypothesis(&phrase.text)?;
        }
        self.voice.latest = Some(phrase);
        self.kick()
    }
    pub(super) fn hypothesis(&mut self, text: &str) -> Result<()> {
        let id = self.id();
        let short = text
            .chars()
            .skip(text.chars().count().saturating_sub(1200))
            .collect::<String>();
        self.send(protocol::message(&id, &format!("[live] {short}")))?;
        self.voice.history.push_back(id);
        if self.voice.history.len() > 3
            && let Some(old) = self.voice.history.pop_front()
        {
            self.send(protocol::remove(&old))?;
        }
        Ok(())
    }
    pub(super) fn kick(&mut self) -> Result<()> {
        if !self.status.listening || !self.status.connected || self.status.busy {
            return Ok(());
        }
        let Some(phrase) = self.voice.latest.as_ref() else {
            return Ok(());
        };
        let complete = phrase.complete;
        let request = format!(
            "{} {}",
            if complete { "[final]" } else { "[live]" },
            phrase.text
        );
        if request == self.voice.sent {
            return Ok(());
        }
        if !complete
            && self
                .last_inference
                .is_some_and(|t| self.now < t + Duration::from_millis(580))
        {
            return Ok(());
        }
        self.voice.sent = request.clone();
        self.goal = request.clone();
        if complete {
            while let Some(old) = self.voice.history.pop_front() {
                self.send(protocol::remove(&old))?;
            }
        }
        let goal = complete.then(|| self.with_history(&request));
        self.schedule(
            goal,
            if complete {
                super::Intent::Complete
            } else {
                super::Intent::Preview
            },
            super::Start::Current,
        );
        Ok(())
    }
}

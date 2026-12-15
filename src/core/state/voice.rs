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
    /// When idle the mic stays armed locally. Don't upload the screen for
    /// silence or background noise.
    pub fn wants_screen(&self) -> bool {
        self.status.busy
            || (self.status.listening
                && (self.voice.started
                    || self.voice.gate.active()
                    || self.voice.finishing.is_some()))
    }

    pub(super) fn reset_utterance(&mut self) -> Result<()> {
        let pending = self.voice.gate.active() || self.voice.finishing.is_some();
        self.voice.gate.reset_segment();
        self.voice.latest = None;
        self.voice.sent.clear();
        self.voice.finishing = None;
        self.voice.backlog.clear();
        self.voice.pre_roll.clear();
        self.voice.started = false;
        while let Some(old) = self.voice.history.pop_front() {
            if self.status.connected {
                self.send(protocol::remove(&old))?;
            }
        }
        if pending && self.status.listening {
            if self.status.speech_direct {
                self.screen.discard_audio();
                if self.status.connected {
                    self.send(json!({"type":"input_audio_buffer.clear"}))?;
                }
            } else if let Some(p) = self.speech.close() {
                // A final transcript can arrive after the user typed a new
                // command. A fresh lane makes every old packet unambiguous.
                self.emit(p);
                self.voice.ready = false;
                self.start_speech()?;
            }
        }
        Ok(())
    }

    // A final utterance can be queued behind an advisory preview. Protect it
    // from a second speaker even before the full request has gone out.
    pub(super) fn voice_locked(&self) -> bool {
        self.executing()
            || self
                .voice
                .latest
                .as_ref()
                .is_some_and(|p| p.complete && !self.voice.sent.starts_with("[final] "))
    }

    pub fn audio(&mut self, block: Audio) -> Result<()> {
        if !self.status.listening
            || block.bytes.is_empty()
            || self.voice_locked()
            || self.voice.finishing.is_some()
        {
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
        let was_open = self.voice.gate.active();
        let event = self.voice.gate.accept(&block);
        if !was_open && !event.start {
            // Six 50 ms blocks retain soft word onsets. Nothing is sent until
            // foreground speech is detected. The buffer never goes to disk.
            if self.voice.pre_roll.len() >= 6 {
                self.voice.pre_roll.pop_front();
            }
            self.voice.pre_roll.push_back(block);
            return Ok(());
        }
        let dest = if self.status.speech_direct {
            &mut self.screen
        } else {
            &mut self.speech
        };
        if event.start {
            for earlier in self.voice.pre_roll.drain(..) {
                dest.push(Group::Audio, protocol::audio(&earlier.bytes))?;
            }
        }
        dest.push(Group::Audio, protocol::audio(&block.bytes))?;
        if event.commit {
            self.commit_audio()?;
        }
        Ok(())
    }

    fn commit_audio(&mut self) -> Result<()> {
        let dest = if self.status.speech_direct {
            &mut self.screen
        } else {
            &mut self.speech
        };
        self.voice.finishing = Some(self.now + SECOND * 16);
        dest.push(Group::Control, json!({"type":"input_audio_buffer.commit"}))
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
        if !self.voice_locked() && self.voice.gate.flush() {
            self.commit_audio()?;
        }
        Ok(())
    }
    pub(super) fn voice_start(&mut self) -> Result<()> {
        if self.status.busy {
            self.interrupt()?;
        }
        self.completed.clear();
        self.action_started = false;
        self.goal.clear();
        self.voice.started = true;
        self.voice.latest = None;
        self.voice.sent.clear();
        self.status.message.clear();
        Ok(())
    }
    pub fn phrase(&mut self, mut phrase: Phrase) -> Result<()> {
        if !self.status.listening || self.voice_locked() {
            return Ok(());
        }
        phrase.text = phrase.text.trim().chars().take(6000).collect();
        if phrase.text.is_empty() {
            if phrase.complete {
                self.voice.started = false;
            }
            return Ok(());
        }
        if !phrase.complete && self.voice.latest.as_ref() == Some(&phrase) {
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

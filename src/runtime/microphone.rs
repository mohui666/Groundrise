use crate::{
    core::speech::{Audio, Phrase},
    platform,
};
use anyhow::Result;
use crossbeam_channel::{Receiver, bounded};

pub enum Sound {
    Pcm(Audio),
    Text(Phrase),
    Failure(String),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dictation {
    Realtime,
    Local,
}
pub struct Microphone {
    _device: platform::Mic,
    pub events: Receiver<Sound>,
}
impl Microphone {
    pub fn start(mode: Dictation) -> Result<Self> {
        let (tx, events) = bounded(140);
        let device = platform::microphone(mode, tx)?;
        Ok(Self {
            _device: device,
            events,
        })
    }
}

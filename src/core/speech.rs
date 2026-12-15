//! Continuous microphone conversion, endpointing and transcript ordering.
//! Endpointing only commits audio. The model can work on partial speech.
use anyhow::{Result, ensure};
use serde_json::Value;
use std::collections::VecDeque;
pub const RATE: u32 = 24_000;
pub const BLOCK: usize = 1200;

#[derive(Clone, Debug)]
pub struct Audio {
    pub bytes: Vec<u8>,
    pub rms: f32,
}
impl Audio {
    pub fn from_samples(samples: &[i16]) -> Self {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        let mut power = 0.;
        for v in samples {
            power += (*v as f32 / 32768.).powi(2);
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        Self {
            bytes,
            rms: (power / samples.len().max(1) as f32).sqrt(),
        }
    }
}
/// A streaming box filter with a rational clock. No phase reset at hardware
/// buffer boundaries, including when 44.1 kHz input arrives in odd chunks.
pub struct Resampler {
    rate: u32,
    channels: usize,
    remaining: u32,
    weighted: f64,
    mono: Vec<i16>,
}
impl Resampler {
    pub fn new(rate: u32, channels: usize) -> Result<Self> {
        ensure!(
            (8000..=384000).contains(&rate) && (1..=64).contains(&channels),
            "麦克风格式无效。"
        );
        Ok(Self {
            rate,
            channels,
            remaining: rate,
            weighted: 0.,
            mono: Vec::with_capacity(BLOCK),
        })
    }
    pub fn mono(&mut self, sample: f32, output: &mut impl FnMut(Audio)) {
        let sample = if sample.is_finite() {
            sample.clamp(-1., 1.)
        } else {
            0.
        };
        let mut left = RATE;
        while left > 0 {
            let used = self.remaining.min(left);
            self.weighted += f64::from(sample) * f64::from(used);
            self.remaining -= used;
            left -= used;
            if self.remaining == 0 {
                self.mono
                    .push((self.weighted * 32768. / f64::from(self.rate)).round() as i16);
                if self.mono.len() == BLOCK {
                    output(Audio::from_samples(&self.mono));
                    self.mono.clear();
                }
                self.weighted = 0.;
                self.remaining = self.rate;
            }
        }
    }
    pub fn push<T>(
        &mut self,
        samples: &[T],
        convert: impl Fn(&T) -> f32,
        mut output: impl FnMut(Audio),
    ) {
        for frame in samples.chunks_exact(self.channels) {
            let sample = frame.iter().map(&convert).sum::<f32>() / self.channels as f32;
            self.mono(sample, &mut output)
        }
    }
    pub fn finish(&mut self) -> Option<Audio> {
        if self.mono.is_empty() {
            return None;
        }
        let block = Audio::from_samples(&self.mono);
        self.mono.clear();
        Some(block)
    }
}
mod activity;
pub use activity::{Activity, Gate};

#[derive(Default)]
pub struct Transcript {
    items: VecDeque<Fragment>,
    pub increments: u64,
}
struct Fragment {
    id: String,
    text: String,
    done: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phrase {
    pub text: String,
    pub complete: bool,
}
impl Transcript {
    pub fn accept(&mut self, e: &Value) -> Option<Phrase> {
        let kind = e["type"].as_str()?;
        if !matches!(
            kind,
            "input_audio_buffer.committed"
                | "conversation.item.input_audio_transcription.delta"
                | "conversation.item.input_audio_transcription.completed"
        ) {
            return None;
        }
        let id = e["item_id"].as_str()?;
        if !self.items.iter().any(|v| v.id == id) {
            if self.items.len() == 24 {
                self.items.pop_front();
            }
            self.items.push_back(Fragment {
                id: id.to_owned(),
                text: String::new(),
                done: false,
            });
        }
        let item = self.items.back_mut()?;
        if item.id != id || item.done || kind == "input_audio_buffer.committed" {
            return None;
        }
        if kind.ends_with(".delta") {
            let delta = e["delta"].as_str()?;
            self.increments += 1;
            if item.text.len() + delta.len() < 64 * 1024 {
                item.text.push_str(delta);
            }
            if item.text.trim().is_empty() {
                return None;
            }
        } else {
            item.done = true;
            if let Some(text) = e["transcript"].as_str() {
                item.text = text.to_owned();
            }
        }
        let text = item.text.trim().to_owned();
        if item.done {
            item.text.clear()
        }
        Some(Phrase {
            text,
            complete: item.done,
        })
    }
}

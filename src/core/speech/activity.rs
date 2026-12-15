//! Decide when to open an audio stream, independently of the task lifecycle.
//! The original mono PCM is preserved for transcription. Only the local
//! detector consumes a downsampled copy.
use super::{Audio, RATE};
use earshot::Detector;

const FRAME: usize = RATE as usize * 16 / 1000;
const HISTORY: usize = 96;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Activity {
    pub start: bool,
    pub commit: bool,
}

pub struct Gate {
    detector: Box<Detector>,
    samples: [f32; FRAME],
    used: usize,
    room: Room,
    segment: Segment,
}
impl Default for Gate {
    fn default() -> Self {
        Self {
            detector: Box::default(),
            samples: [0.; FRAME],
            used: 0,
            room: Room::default(),
            segment: Segment::default(),
        }
    }
}

/// Estimate a quiet percentile instead of learning the loudest part of a
/// keystroke. With a voice in progress the estimate is held steady.
struct Room {
    levels: [f32; HISTORY],
    offset: usize,
    len: usize,
    foreground: f32,
}
impl Default for Room {
    fn default() -> Self {
        Self {
            levels: [0.; HISTORY],
            offset: 0,
            len: 0,
            foreground: 0.,
        }
    }
}
impl Room {
    fn observe(&mut self, rms: f32) {
        self.levels[self.offset] = rms;
        self.offset = (self.offset + 1) % HISTORY;
        self.len = (self.len + 1).min(HISTORY);
    }
    fn floor(&self) -> f32 {
        if self.len == 0 {
            return 0.;
        }
        let mut copy = self.levels;
        let (_, low, _) = copy[..self.len].select_nth_unstable_by(self.len / 5, f32::total_cmp);
        *low
    }
}
#[derive(Default)]
struct Segment {
    evidence: u8,
    open: bool,
    quiet: usize,
    elapsed: usize,
    floor: f32,
}
impl Gate {
    pub fn active(&self) -> bool {
        self.segment.open
    }
    pub fn accept(&mut self, block: &Audio) -> Activity {
        let mut result = Activity::default();
        for &pair in block.bytes.as_chunks::<2>().0 {
            self.samples[self.used] = f32::from(i16::from_le_bytes(pair)) / 32768.;
            self.used += 1;
            if self.used == FRAME {
                self.used = 0;
                let mut mono = [0.; 256];
                for (src, dst) in self
                    .samples
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(mono.as_chunks_mut::<2>().0)
                {
                    dst[0] = (2. * src[0] + src[1]) / 3.;
                    dst[1] = (src[1] + 2. * src[2]) / 3.;
                }
                let rms = (self.samples.iter().map(|v| v * v).sum::<f32>() / FRAME as f32).sqrt();
                let probability = self.detector.predict_f32(&mono);
                let activity = self.assess(probability, rms);
                result.start |= activity.start;
                result.commit |= activity.commit;
            }
        }
        result
    }
    fn assess(&mut self, confidence: f32, rms: f32) -> Activity {
        let mut event = Activity::default();
        let state = &mut self.segment;
        let room = &mut self.room;
        room.foreground *= 0.9985;
        if !state.open {
            let noise = room.floor();
            let strong = confidence >= 0.9;
            // A tonal bed can look like speech. Require local contrast even
            // when the detector is confident (about 5 to 7 dB).
            let margin = if strong { 1.8 } else { 2.2 };
            let threshold = (noise * margin).max(room.foreground * 0.22).max(0.0025);
            let voice = confidence >= 0.68 && rms >= threshold;
            if !voice || room.len < 6 {
                room.observe(rms);
            }
            state.evidence = if voice {
                state.evidence.saturating_add(1)
            } else {
                state.evidence.saturating_sub(2)
            };
            if state.evidence >= 5 {
                state.open = true;
                state.floor = noise.min(rms * 0.45);
                event.start = true;
            }
        }
        if state.open {
            state.elapsed += FRAME;
            let threshold = (state.floor * 1.5).max(room.foreground * 0.16).max(0.0012);
            if confidence >= 0.52 && rms > threshold {
                state.quiet = 0;
                room.foreground = room.foreground.max(rms.min(0.4));
            } else {
                state.quiet += FRAME;
            }
            if state.quiet >= RATE as usize * 3 / 5 || state.elapsed >= RATE as usize * 24 {
                event.commit = self.flush();
            }
        }
        event
    }
    pub fn flush(&mut self) -> bool {
        let heard = self.active();
        self.segment = Segment::default();
        heard
    }
    pub fn reset_segment(&mut self) {
        self.flush();
        self.used = 0;
        self.detector.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loud_non_speech_no_commit_and_soft_speech_survives() {
        let mut gate = Gate::default();
        for _ in 0..200 {
            assert_eq!(gate.assess(0.07, 0.002), Activity::default());
        }
        for _ in 0..3 {
            assert!(!gate.assess(0.8, 0.2).start);
        }
        for _ in 0..20 {
            assert!(!gate.assess(0.05, 0.002).start);
        }
        assert!(!gate.flush());
        let starts = (0..20).filter(|_| gate.assess(0.95, 0.011).start).count();
        assert_eq!(starts, 1);
        for _ in 0..25 {
            assert!(!gate.assess(0.04, 0.002).commit);
        }
        assert!(!gate.assess(0.95, 0.012).start);
        let ends = (0..80).filter(|_| gate.assess(0.08, 0.002).commit).count();
        assert_eq!(ends, 1);
        assert!(!gate.flush());
    }

    #[test]
    fn steady_sound_is_not_a_new_foreground_speaker() {
        let mut gate = Gate::default();
        for _ in 0..200 {
            assert!(!gate.assess(0.07, 0.023).start);
        }
        for _ in 0..120 {
            assert!(!gate.assess(0.79, 0.025).start);
        }
        assert!((0..15).any(|_| gate.assess(0.92, 0.088).start));
        gate.reset_segment();
        assert!(!gate.active());
    }
}

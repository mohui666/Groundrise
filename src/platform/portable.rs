//! Device formats and control codes shared by the Windows and X11 adapters.
use crate::{core::speech::Resampler, runtime::microphone::Sound};
use anyhow::{Context, Result, bail, ensure};
use cpal::{
    Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_channel::Sender;

pub struct Mic {
    _stream: Stream,
}
pub fn allowed() -> bool {
    cpal::default_host().default_input_device().is_some()
}
fn record<T: SizedSample>(
    device: &Device,
    config: &StreamConfig,
    tx: Sender<Sound>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let error = tx.clone();
    let mut resampler = Resampler::new(config.sample_rate.0, config.channels as usize)?;
    let stream = device
        .build_input_stream(
            config,
            move |samples: &[T], _| {
                resampler.push(
                    samples,
                    |v| f32::from_sample(*v),
                    |audio| {
                        let _sent = tx.try_send(Sound::Pcm(audio));
                    },
                );
            },
            move |_| {
                let _sent = error.try_send(Sound::Failure("麦克风连接中断。".into()));
            },
            None,
        )
        .context("无法使用麦克风，请检查系统权限。")?;
    Ok(stream)
}
use crate::runtime::microphone::Dictation;
pub fn microphone(mode: Dictation, tx: Sender<Sound>) -> Result<Mic> {
    ensure!(mode == Dictation::Realtime, "此平台仅支持实时语音。");
    let device = cpal::default_host()
        .default_input_device()
        .context("未检测到麦克风。")?;
    let cfg = device
        .default_input_config()
        .context("请检查麦克风权限或更换默认输入设备。")?;
    let c = cfg.config();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => record::<f32>(&device, &c, tx)?,
        SampleFormat::F64 => record::<f64>(&device, &c, tx)?,
        SampleFormat::I8 => record::<i8>(&device, &c, tx)?,
        SampleFormat::U8 => record::<u8>(&device, &c, tx)?,
        SampleFormat::I16 => record::<i16>(&device, &c, tx)?,
        SampleFormat::U16 => record::<u16>(&device, &c, tx)?,
        SampleFormat::I24 => record::<cpal::I24>(&device, &c, tx)?,
        SampleFormat::I32 => record::<i32>(&device, &c, tx)?,
        SampleFormat::U32 => record::<u32>(&device, &c, tx)?,
        SampleFormat::I64 => record::<i64>(&device, &c, tx)?,
        SampleFormat::U64 => record::<u64>(&device, &c, tx)?,
        _ => bail!("当前麦克风格式不受支持。"),
    };
    stream.play().context("无法启动麦克风。")?;
    Ok(Mic { _stream: stream })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Shortcut {
    pub escape: bool,
    pub toggle: bool,
}
pub fn printable(code: u16) -> Option<u8> {
    match code {
        0..=9 => Some(b"asdfhgzxcv"[code as usize]),
        11..=35 => Some(b"bqweryt123465=97-80]ou[ip"[(code - 11) as usize]),
        37..=47 => Some(b"lj'k;\\,/nm."[(code - 37) as usize]),
        49 => Some(b' '),
        50 => Some(96),
        _ => None,
    }
}
pub fn function_key(code: u16) -> Option<u16> {
    [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111]
        .iter()
        .position(|c| *c == code)
        .map(|i| i as u16 + 1)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::actions::KeyChord;
    #[test]
    fn keys_round_trip() -> Result<()> {
        for ch in "abcdefghijklmnopqrstuvwxyz1234567890=-[];',./".chars() {
            let code = KeyChord::parse(&ch.to_string())?.code;
            assert_eq!(printable(code), Some(ch as u8));
        }
        assert_eq!(KeyChord::parse("win")?.code, 55);
        assert_eq!(KeyChord::parse("super+r")?.flags, 1 << 20);
        assert_eq!(KeyChord::parse("全选")?.flags, 1 << 18);
        for i in 1..=12 {
            assert_eq!(
                function_key(KeyChord::parse(&format!("f{i}"))?.code),
                Some(i)
            );
        }
        Ok(())
    }
}

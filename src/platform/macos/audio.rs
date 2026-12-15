//! AVAudioEngine delivers Float32 samples. PCM conversion and endpointing live
//! in the same Rust code used on Windows and Linux.
use crate::{
    core::speech::{Phrase, Resampler},
    runtime::microphone::Sound,
};
use anyhow::{Context, Result, ensure};
use block2::RcBlock;
use crossbeam_channel::Sender;
use objc2::{AnyThread, rc::Retained};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_avf_audio::{AVAudioCommonFormat, AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::{ptr::NonNull, sync::Mutex};

struct Local {
    _recognizer: Retained<SFSpeechRecognizer>,
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
}
impl Local {
    fn start(tx: Sender<Sound>) -> Result<Self> {
        let result = RcBlock::new(
            move |value: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                if !value.is_null() {
                    // SAFETY: Speech provides a borrowed non-null result for the
                    // duration of this callback. Only an owned text copy escapes.
                    let phrase = unsafe {
                        let r = &*value;
                        Phrase {
                            text: r.bestTranscription().formattedString().to_string(),
                            complete: r.isFinal(),
                        }
                    };
                    drop(tx.try_send(Sound::Text(phrase)));
                } else if !error.is_null() {
                    drop(tx.try_send(Sound::Failure("本机听写已停止。".into())));
                }
            },
        );
        // SAFETY: All objects are retained by Local or by the speech framework.
        // No device access occurs before the OS authorization check.
        unsafe {
            ensure!(
                SFSpeechRecognizer::authorizationStatus()
                    == SFSpeechRecognizerAuthorizationStatus::Authorized,
                "请在设置中开启语音识别。"
            );
            let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str("zh-CN"));
            let recognizer =
                SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
                    .context("系统没有中文听写。")?;
            ensure!(
                recognizer.supportsOnDeviceRecognition(),
                "这台设备未安装本机中文听写。"
            );
            let request = SFSpeechAudioBufferRecognitionRequest::new();
            request.setRequiresOnDeviceRecognition(true);
            request.setShouldReportPartialResults(true);
            let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &result);
            Ok(Self {
                _recognizer: recognizer,
                request,
                task,
            })
        }
    }
}
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: The engine tap is removed before this owner drops.
        unsafe {
            self.request.endAudio();
            self.task.cancel();
        }
    }
}
pub struct Mic {
    engine: Retained<AVAudioEngine>,
    _dictation: Option<Local>,
}
impl Drop for Mic {
    fn drop(&mut self) {
        // SAFETY: Mic is constructed only after installing the bus zero tap.
        unsafe {
            self.engine.stop();
            self.engine.inputNode().removeTapOnBus(0);
        }
    }
}
pub fn allowed() -> bool {
    // SAFETY: Queries a framework constant and checks status without prompting.
    unsafe {
        AVMediaTypeAudio.is_some_and(|kind| {
            AVCaptureDevice::authorizationStatusForMediaType(kind)
                == AVAuthorizationStatus::Authorized
        })
    }
}
use crate::runtime::microphone::Dictation;
pub fn microphone(mode: Dictation, tx: Sender<Sound>) -> Result<Mic> {
    ensure!(allowed(), "请在设置中开启麦克风。");
    let dictation = if mode == Dictation::Local {
        Some(Local::start(tx.clone())?)
    } else {
        None
    };
    let request = dictation.as_ref().map(|l| l.request.clone());
    // SAFETY: Bus 0 is the input node's output bus. The engine retains it,
    // and only negotiated, nonempty Float32 formats are accepted.
    let (engine, node, format, rate, channels, interleaved) = unsafe {
        let engine = AVAudioEngine::new();
        let node = engine.inputNode();
        let f = node.outputFormatForBus(0);
        ensure!(
            f.commonFormat() == AVAudioCommonFormat::PCMFormatFloat32,
            "麦克风没有提供 Float32 音频。"
        );
        let rate = f.sampleRate().round() as u32;
        let channels = f.channelCount() as usize;
        let interleaved = f.isInterleaved();
        (engine, node, f, rate, channels, interleaved)
    };
    let converter = Mutex::new(Resampler::new(rate, channels)?);
    let tap = RcBlock::new(
        move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
            let Ok(mut r) = converter.try_lock() else {
                return;
            };
            let mut send = |audio| {
                drop(tx.try_send(Sound::Pcm(audio)));
            };
            // SAFETY: The tap owns a read-only, negotiated Float32 buffer for this
            // invocation. Frame length and channel count bound every slice. No
            // pointers are stored or used after the callback.
            // SAFETY: AVAudioNode keeps the buffer alive throughout this closure.
            unsafe {
                let b = buffer.as_ref();
                let n = b.frameLength() as usize;
                if n == 0
                    || b.format().channelCount() as usize != channels
                    || b.format().isInterleaved() != interleaved
                {
                    return;
                }
                let data = b.floatChannelData();
                if data.is_null() {
                    return;
                }
                if let Some(req) = request.as_ref() {
                    req.appendAudioPCMBuffer(b);
                }
                if interleaved {
                    let slice = std::slice::from_raw_parts((*data).as_ptr(), n * channels);
                    r.push(slice, |s| *s, send);
                } else {
                    let planes = std::slice::from_raw_parts(data, channels);
                    for i in 0..n {
                        let mut sum = 0.;
                        for plane in planes {
                            sum += *plane.as_ptr().add(i);
                        }
                        r.mono(sum / channels as f32, &mut send);
                    }
                }
            }
        },
    );
    // SAFETY: The fresh input node has no prior tap. AVAudioEngine copies the
    // block. Dropping Mic also removes it on a failed start.
    unsafe {
        node.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), RcBlock::as_ptr(&tap));
    }
    let mic = Mic {
        engine,
        _dictation: dictation,
    };
    // SAFETY: The graph and its tap have been completely initialized.
    unsafe {
        mic.engine.prepare();
        mic.engine
            .startAndReturnError()
            .map_err(|_| anyhow::anyhow!("无法打开麦克风，请检查输入设备。"))?;
    }
    Ok(mic)
}

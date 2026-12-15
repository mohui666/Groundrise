use super::{Rect, Window, display};
use crate::{
    core::{frame::Pixels, sight::Hit},
    runtime::capture::{Feed, Raw},
};
use anyhow::{Context, Result, ensure};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_core_foundation::CFData;
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGMainDisplayID,
    CGPreflightScreenCaptureAccess,
};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_screen_capture_kit::*;
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::{sync::mpsc::sync_channel, time::Duration};

struct Callback {
    feed: Feed,
    area: Rect,
}
define_class!(
    // SAFETY: NSObject has no subclass initialization requirements. All
    // callbacks access only synchronized state and an immutable display rect.
    #[unsafe(super(NSObject))]
    #[name = "GroundriseVideoOutput"]
    #[ivars=Callback]
    struct Video;
    // SAFETY: Video inherits the NSObject protocol implementation.
    unsafe impl NSObjectProtocol for Video {}
    // SAFETY: Selector and argument layout match SCStreamOutput exactly.
    unsafe impl SCStreamOutput for Video {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        // SAFETY: ScreenCaptureKit keeps the sample valid until this call returns.
        unsafe fn stream_did_output_sample_buffer_of_type(
            &self,
            _: &SCStream,
            sample: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            if kind == SCStreamOutputType::Screen {
                self.ivars().receive(sample);
            }
        }
    }
    // SAFETY: Selector and argument layout match SCStreamDelegate exactly.
    unsafe impl SCStreamDelegate for Video {
        #[unsafe(method(stream:didStopWithError:))]
        // SAFETY: SCStreamDelegate supplies a borrowed stream and a live NSError.
        unsafe fn stream_did_stop_with_error(&self, _: &SCStream, _error: &NSError) {
            self.ivars().feed.fail("屏幕共享已结束。");
        }
    }
);
struct Lock<'a>(&'a CVPixelBuffer);
impl Drop for Lock<'_> {
    fn drop(&mut self) {
        // SAFETY: A Lock is created only after a matching successful read lock.
        unsafe {
            CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly);
        }
    }
}
impl Callback {
    fn receive(&self, sample: &CMSampleBuffer) {
        if self.feed.stopped() {
            return;
        }
        // SAFETY: ScreenCaptureKit owns a valid CMSampleBuffer for this call.
        let Some(image) = (unsafe { sample.image_buffer() }) else {
            return;
        };
        if CVPixelBufferGetPixelFormatType(&image) != kCVPixelFormatType_32BGRA
            || !self.feed.wants_pixels()
        {
            return;
        }
        // SAFETY: Lock a retained CVPixelBuffer for read-only CPU access.
        if unsafe { CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) } != 0 {
            return;
        }
        let _lock = Lock(&image);
        let (width, height, stride) = (
            CVPixelBufferGetWidth(&image),
            CVPixelBufferGetHeight(&image),
            CVPixelBufferGetBytesPerRow(&image),
        );
        let ptr = CVPixelBufferGetBaseAddress(&image);
        let Some(length) = stride.checked_mul(height) else {
            return;
        };
        if ptr.is_null()
            || width > 16384
            || height > 16384
            || stride < 4 * width
            || length > CVPixelBufferGetDataSize(&image)
            || length > 160 * 1024 * 1024
        {
            return;
        }
        // SAFETY: Non-planar BGRA base address is valid for stride*height
        // bytes until the read lock is released. No borrowed bytes escape.
        let data = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), length) }.to_vec();
        self.feed.submit(Raw {
            data,
            width,
            height,
            stride,
            area: self.area,
        });
    }
}
struct Snapshot(Retained<SCShareableContent>);
// SAFETY: Apple returns an immutable, retained shareable-content snapshot on a
// private callback queue. We transfer its sole Rust owner to the capture thread.
unsafe impl Send for Snapshot {}
fn content() -> Result<Snapshot> {
    let (tx, rx) = sync_channel(1);
    let done = RcBlock::new(move |data: *mut SCShareableContent, _: *mut NSError| {
        // SAFETY: ScreenCaptureKit supplies a borrowed object or nil. Retain it
        // once before returning from the completion block.
        let value = unsafe { Retained::retain(data) }.map(Snapshot);
        drop(tx.try_send(value));
    });
    // SAFETY: The system copies the block, which owns its sender.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false,true,&done);
    }
    rx.recv_timeout(Duration::from_secs(8))
        .context("读取屏幕共享列表超时。")?
        .context("没有可共享的屏幕。")
}
pub fn capture(feed: &Feed, window: Option<Window>) -> Result<()> {
    ensure!(
        CGPreflightScreenCaptureAccess(),
        "请在设置中开启屏幕录制权限。"
    );
    autoreleasepool(|_| {
        let snapshot = content()?.0;
        if feed.stopped() {
            return Ok(());
        }
        let area = window.as_ref().map_or_else(display, |w| w.bounds);
        let video = Video::alloc().set_ivars(Callback {
            feed: feed.clone(),
            area,
        });
        // SAFETY: The NSObject was allocated with all Rust ivars initialized.
        let video: Retained<Video> = unsafe { msg_send![super(video), init] };
        let queue = DispatchQueue::new("io.mohui666.Groundrise.display", None);
        // SAFETY: The shareable items are from this snapshot. We keep filter,
        // delegate, queue and stream alive until stop. BGRA has one pixel plane.
        let stream = unsafe {
            let filter = if let Some(w) = &window {
                let item = snapshot
                    .windows()
                    .iter()
                    .find(|item| {
                        u64::from(item.windowID()) == w.id
                            && item
                                .owningApplication()
                                .is_some_and(|owner| owner.processID() == w.pid)
                    })
                    .context("所选窗口无法共享。")?;
                SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &item)
            } else {
                let screen = snapshot
                    .displays()
                    .iter()
                    .find(|d| d.displayID() == CGMainDisplayID())
                    .context("无法共享主显示器。")?;
                let own = snapshot
                    .applications()
                    .iter()
                    .filter(|p| p.processID() as u32 == std::process::id())
                    .collect::<Vec<_>>();
                let filter =
                    SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                        SCContentFilter::alloc(),
                        &screen,
                        &NSArray::from_retained_slice(&own),
                        &NSArray::new(),
                    );
                filter.setIncludeMenuBar(true);
                filter
            };
            let options = SCStreamConfiguration::new();
            let scale = (2400. / area.w.max(area.h)).min(2.);
            options.setIgnoreShadowsSingleWindow(true);
            options.setWidth((area.w * scale).round() as usize);
            options.setHeight((area.h * scale).round() as usize);
            options.setMinimumFrameInterval(CMTime::new(1, 60));
            options.setPixelFormat(kCVPixelFormatType_32BGRA);
            options.setQueueDepth(4);
            options.setShowsCursor(false);
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &options,
                Some(ProtocolObject::from_ref(&*video)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*video),
                    SCStreamOutputType::Screen,
                    Some(&queue),
                )
                .map_err(|_| anyhow::anyhow!("无法接收屏幕更新。"))?;
            let copy = feed.clone();
            let started = RcBlock::new(move |err: *mut NSError| {
                if !err.is_null() {
                    copy.fail("无法开始共享，请检查屏幕录制权限。")
                }
            });
            stream.startCaptureWithCompletionHandler(Some(&started));
            stream
        };
        while !feed.stopped() {
            std::thread::sleep(Duration::from_millis(30));
        }
        // SAFETY: We own the running stream. Wait briefly for output callbacks
        // to drain before dropping the last local reference to the delegate.
        let (tx, rx) = sync_channel(1);
        let stopped = RcBlock::new(move |_: *mut NSError| {
            let _complete = tx.try_send(());
        });
        // SAFETY: Block owns its sender and has the exact stop completion ABI.
        unsafe {
            stream.stopCaptureWithCompletionHandler(Some(&stopped));
        }
        let _completion = rx.recv_timeout(Duration::from_secs(2));
        Ok(())
    })
}
fn vision(p: &Pixels<'_>, area: Rect) -> Option<Vec<Hit>> {
    p.validate().ok()?;
    let provider = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(p.data)))?;
    let rgb = CGColorSpace::new_device_rgb()?;
    let format = CGBitmapInfo::from_bits_retain(
        objc2_core_graphics::CGImageByteOrderInfo::Order32Little.0
            | objc2_core_graphics::CGImageAlphaInfo::PremultipliedFirst.0,
    );
    // SAFETY: The input is validated packed BGRA with stride*height bytes.
    // The data provider owns its storage and no decode table is required.
    let image = unsafe {
        CGImage::new(
            p.width,
            p.height,
            8,
            32,
            p.stride,
            Some(&rgb),
            format,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }?;
    // SAFETY: The image is retained and the empty options dictionary is valid
    // for an upright screenshot with no auxiliary metadata.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
            &NSDictionary::new(),
        )
    };
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&[
        NSString::from_str("zh-Hans"),
        NSString::from_str("en-US"),
    ]));
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(false);
    request.setMinimumTextHeight(0.006);
    let requests = NSArray::<VNRequest>::from_slice(&[&request]);
    handler.performRequests_error(&requests).ok()?;
    Some(
        request
            .results()?
            .iter()
            .filter_map(|observation| {
                let top = observation.topCandidates(1).firstObject()?;
                if top.confidence() < 0.25 {
                    return None;
                }
                // SAFETY: Observation was returned by a completed text recognition request.
                let b = unsafe { observation.boundingBox() };
                let rect = Rect::new(
                    area.x + b.origin.x * area.w,
                    area.y + (1. - b.origin.y - b.size.height) * area.h,
                    b.size.width * area.w,
                    b.size.height * area.h,
                );
                area.contains(rect.center())
                    .then(|| Hit::new(top.string().to_string(), rect))
            })
            .collect(),
    )
}
pub fn recognize(p: &Pixels<'_>, area: Rect) -> Vec<Hit> {
    autoreleasepool(|_| vision(p, area).unwrap_or_default())
}

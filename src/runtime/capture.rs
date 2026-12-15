//! A capture callback publishes pixels into one replaceable slot. JPEG and
//! recognition run on a worker, never on the display, audio or UI thread.
use crate::{
    core::{
        frame::Pixels,
        geometry::Rect,
        sight::{Observation, delta},
    },
    platform::{self, Cancel, Window},
};
use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub struct Raw {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub area: Rect,
}
impl Raw {
    fn pixels(&self) -> Pixels<'_> {
        Pixels {
            data: &self.data,
            width: self.width,
            height: self.height,
            stride: self.stride,
            bgra: true,
        }
    }
}
struct Shared {
    stop: Cancel,
    count: AtomicU64,
    limit: AtomicUsize,
    force: AtomicBool,
    pending: Mutex<Option<Raw>>,
    last_copy: Mutex<Option<Instant>>,
    result: Mutex<Option<Result<Observation>>>,
    wake: Sender<()>,
}
#[derive(Clone)]
pub struct Feed(Arc<Shared>);
impl Feed {
    pub fn stopped(&self) -> bool {
        self.0.stop.stopped()
    }
    pub fn fail(&self, why: &str) {
        if !self.stopped() {
            self.0.stop.stop();
            if let Ok(mut out) = self.0.result.lock() {
                *out = Some(Err(anyhow::anyhow!(why.to_owned())));
            }
        }
    }
    pub fn wants_pixels(&self) -> bool {
        if self.stopped() {
            return false;
        }
        self.0.count.fetch_add(1, Ordering::Relaxed);
        let Ok(mut when) = self.0.last_copy.try_lock() else {
            return false;
        };
        if !self.0.force.load(Ordering::Acquire)
            && when.is_some_and(|t| t.elapsed() < Duration::from_millis(77))
        {
            return false;
        }
        *when = Some(Instant::now());
        true
    }
    pub fn submit(&self, frame: Raw) {
        if !self.stopped()
            && let Ok(mut data) = self.0.pending.lock()
        {
            *data = Some(frame);
            drop(data);
            let _wake = self.0.wake.try_send(());
        }
    }
    fn publish(&self, observation: Observation) {
        if let Ok(mut out) = self.0.result.lock()
            && !self.stopped()
        {
            *out = Some(Ok(observation));
        }
    }
    fn process(&self, wake: Receiver<()>) -> Result<()> {
        let mut previous: Option<Observation> = None;
        let mut last: Option<Instant> = None;
        let mut id = 0u64;
        let start = Instant::now();
        while !self.stopped() {
            let _wake = wake.recv_timeout(Duration::from_millis(80));
            if self.stopped() {
                break;
            }
            let force = self.0.force.load(Ordering::Acquire);
            if !force && last.is_some_and(|t| t.elapsed() < Duration::from_millis(205)) {
                continue;
            }
            let next = self.0.pending.lock().ok().and_then(|mut slot| slot.take());
            let Some(raw) = next else {
                ensure!(
                    previous.is_some() || start.elapsed() < Duration::from_secs(12),
                    "未收到屏幕画面，请检查屏幕录制权限。"
                );
                // A static display may stop producing frames. Reuse the latest
                // actual pixels after the input settle interval, never an older queue.
                if force
                    && let Some(mut f) = previous.clone()
                    && last.is_some_and(|t| t.elapsed() > Duration::from_millis(140))
                {
                    self.0.force.store(false, Ordering::Release);
                    id += 1;
                    f.sequence = id;
                    self.publish(f);
                    last = Some(Instant::now());
                }
                continue;
            };
            let forced = self.0.force.swap(false, Ordering::AcqRel);
            let pixels = raw.pixels();
            let signature = pixels.signature()?;
            if !forced
                && previous
                    .as_ref()
                    .is_some_and(|v| v.area == raw.area && delta(&signature, &v.signature) <= 0.006)
            {
                continue;
            }
            let limit = self.0.limit.load(Ordering::Relaxed);
            let jpeg = pixels.jpeg(limit)?;
            if self.stopped() {
                break;
            }
            let hits = platform::recognize(&pixels, raw.area);
            id += 1;
            let frame = Observation {
                area: raw.area,
                sequence: id,
                signature: signature.into(),
                jpeg,
                hits: hits.into(),
            };
            previous = Some(frame.clone());
            last = Some(Instant::now());
            self.publish(frame);
        }
        Ok(())
    }
}
pub struct Capture {
    feed: Feed,
}
impl Capture {
    pub fn start(window: Option<Window>, limit: usize) -> Result<Self> {
        let (wake, rx) = bounded(1);
        let feed = Feed(Arc::new(Shared {
            stop: Cancel::default(),
            count: AtomicU64::new(0),
            limit: AtomicUsize::new(limit),
            force: AtomicBool::new(true),
            pending: Mutex::default(),
            last_copy: Mutex::default(),
            result: Mutex::default(),
            wake,
        }));
        let guard = Self { feed: feed.clone() };
        let worker = feed.clone();
        thread::Builder::new()
            .name("gr-vision".into())
            .spawn(move || {
                if let Err(e) = worker.process(rx) {
                    worker.fail(&e.to_string());
                }
            })?;
        thread::Builder::new()
            .name("gr-display".into())
            .spawn(move || {
                if let Err(e) = platform::capture(&feed, window) {
                    feed.fail(&e.to_string());
                }
            })?;
        Ok(guard)
    }
    pub fn request(&self, limit: usize, force: bool) {
        self.feed.0.limit.store(limit, Ordering::Relaxed);
        if force {
            self.feed.0.force.store(true, Ordering::Release);
        }
    }
    pub fn received(&self) -> u64 {
        self.feed.0.count.load(Ordering::Relaxed)
    }
    pub fn take(&self) -> Option<Result<Observation>> {
        self.feed.0.result.lock().ok().and_then(|mut o| o.take())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.feed.0.stop.stop();
        let _wake = self.feed.0.wake.try_send(());
    }
}

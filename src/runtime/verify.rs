//! Opt-in live checks exercise the real model using only the practice surface.
use super::app::App;
use crate::core::speech::{Audio, BLOCK, RATE};
use anyhow::{Context, Result, ensure};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn wait(app: &mut App, seconds: u64, done: impl Fn(&App) -> bool) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        app.tick();
        if done(app) {
            return Ok(());
        }
        ensure!(
            app.engine.active(),
            "实时测试提前结束。{}",
            app.engine.status.message
        );
        ensure!(Instant::now() < deadline, "等待实时测试结果超时。");
        thread::sleep(Duration::from_millis(10));
    }
}
fn summary(app: &App) {
    let s = &app.engine.status;
    println!(
        "frames={}/{} actions={} annotations={} increments={} deltas={} reconnects={} page={} favorite={}",
        s.received,
        s.sent,
        s.actions,
        app.ink.cards.len(),
        s.partials,
        s.deltas,
        s.reconnects,
        app.album.index() / 2 + 1,
        app.album.favorite()
    );
}
pub fn practice() -> Result<()> {
    let mut app = App::default();
    app.set_scope(super::app::Scope::Album);
    app.submit("请用两个箭头分别指出「下一张」和「收藏」，每个旁边解释一句。只标注，不要点击。")?;
    wait(&mut app, 45, |a| !a.engine.status.busy)?;
    summary(&app);
    ensure!(
        app.ink.cards.len() == 2 && app.album.index() == 0,
        "双标注未完成。{}",
        app.engine.status.message
    );
    ensure!(
        app.ink
            .cards
            .iter()
            .all(|c| c.layout.card.intersect(c.hit.rect).is_none()),
        "说明遮住了目标。"
    );
    app.submit("现在单击一次「下一张」。")?;
    wait(&mut app, 50, |a| !a.engine.status.busy)?;
    summary(&app);
    ensure!(
        app.album.index() == 2,
        "照片没有切换到第二张。{}",
        app.engine.status.message
    );
    app.epoch_stop();
    Ok(())
}
pub fn voice(path: &Path) -> Result<()> {
    let mut wav = hound::WavReader::open(path).context("找不到测试音频。")?;
    let spec = wav.spec();
    ensure!(
        spec.sample_rate == RATE
            && spec.channels == 1
            && spec.bits_per_sample == 16
            && spec.sample_format == hound::SampleFormat::Int,
        "请选择 24 kHz 单声道 PCM16 测试音频。"
    );
    ensure!(wav.len() <= RATE * 90, "测试音频最长 90 秒。");
    let samples = wav
        .samples::<i16>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut app = App::default();
    app.set_scope(super::app::Scope::Album);
    app.simulate_voice()?;
    wait(&mut app, 25, App::ready_for_voice)?;
    let start = Instant::now();
    let mut first = None;
    println!("audio={:.3}s", samples.len() as f64 / f64::from(RATE));
    for (i, block) in samples.chunks(BLOCK).enumerate() {
        let due = Duration::from_secs_f64((i * BLOCK) as f64 / f64::from(RATE));
        while start.elapsed() < due {
            app.tick();
            if first.is_none() && !app.ink.cards.is_empty() {
                first = Some(start.elapsed());
                println!("first_annotation={:.3}s", start.elapsed().as_secs_f64());
            }
            thread::sleep(Duration::from_millis(6));
        }
        ensure!(
            app.engine.status.listening,
            "实时语音已停止。{}",
            app.engine.status.message
        );
        app.audio(Audio::from_samples(block))?;
        app.tick();
    }
    app.engine.flush_voice()?;
    wait(&mut app, 40, |a| {
        a.engine.voice_complete() && !a.engine.status.busy
    })?;
    summary(&app);
    ensure!(
        !app.ink.cards.is_empty() && !app.album.favorite(),
        "语音标注测试未完成。{}",
        app.engine.status.message
    );
    app.epoch_stop();
    Ok(())
}
impl App {
    fn epoch_stop(&mut self) {
        self.escape();
        self.escape();
    }
}

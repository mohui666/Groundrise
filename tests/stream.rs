use anyhow::{Context, Result};
use groundrise::core::{
    actions::*, frame::*, geometry::Rect, protocol::*, speech::*, state::*, transport::*,
};
use serde_json::{Value, json};
use std::time::Duration as D;

fn frame(n: u64) -> Result<groundrise::core::sight::Observation> {
    Album::default().observe(Rect::new(11., 23., 482., 168.), n, 832)
}

#[test]
fn album_is_shared_and_clickable() -> Result<()> {
    let mut a = Album::default();
    let area = Rect::new(-43., 17., 482., 168.);
    for i in 0..3 {
        assert_eq!(a.index(), i * 2);
        let before = a.observe(area, i as u64, 960)?;
        assert_eq!(&before.jpeg[0..2], &[255, 216]);
        a.tap(a.hits(area)[3].rect.center(), area)?;
        assert!(a.favorite());
        let after = a.observe(area, i as u64 + 1, 960)?;
        assert_ne!(before.signature, after.signature);
        a.tap(a.hits(area)[2].rect.center(), area)?;
    }
    assert_eq!(a.index(), 1);
    Ok(())
}
#[test]
fn api_has_only_input_and_ink() {
    for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
        let c = config(platform, "测试", Pace::Fast);
        let s = &c["session"];
        assert!(
            s["instructions"]
                .as_str()
                .is_some_and(|v| v.contains(platform.name()))
        );
        assert_eq!(s["tools"].as_array().map(Vec::len), Some(3));
        assert_eq!(s["tools"][0]["name"], "mouse");
        assert_eq!(s["tools"][1]["name"], "keyboard");
        assert_eq!(s["tools"][2]["name"], "screen_guide");
        assert_eq!(s["reasoning"]["effort"], "minimal");
    }
    assert!(answer("正在思考…").is_none());
    assert_eq!(answer("ANSWER 找到了"), Some("找到了"));
    assert!(parse(&json!({"status":"cancelled","output":[]}), "partial").is_err());
    assert!(parse(&json!({"status":"completed","output":[{"type":"function_call"},{"type":"function_call"}]}),"").is_err());
    assert_eq!(
        parse(&json!({"status":"completed","output":[]}), "HANDOFF").ok(),
        Some(Reply::Handoff)
    );
}
#[test]
fn one_frame_in_flight_and_late_receipts() -> Result<()> {
    let mut f = Flow::default();
    let a = frame(1)?;
    let now = D::ZERO;
    assert!(f.required(now, &a, Demand::Background));
    f.queued("a".into(), now, &a);
    assert!(!f.required(now, &a, Demand::AfterInput));
    f.delivered("a", now);
    assert_eq!(f.tick(D::from_millis(3350)), Expiry::Healthy);
    assert_eq!(f.tick(D::from_millis(3500)), Expiry::Refresh);
    assert!(f.limit(Pace::Standard) < 960);
    f.queued("b".into(), D::from_secs(4), &a);
    assert_eq!(
        f.acknowledge("a", D::from_secs(5)).remove.as_deref(),
        Some("a")
    );
    assert_eq!(f.received, 0);
    assert!(f.in_flight());
    f.delivered("b", D::from_secs(4));
    assert_eq!(f.tick(D::from_secs(8)), Expiry::Reconnect);
    assert!(f.acknowledge("b", D::from_secs(8)).accepted);
    assert!(!f.acknowledge("b", D::from_secs(8)).accepted);
    assert!(!f.required(D::from_secs(20), &a, Demand::Background));
    f.queued("c".into(), D::from_secs(20), &a);
    assert_eq!(f.tick(D::from_secs(31)), Expiry::Reconnect);
    Ok(())
}
#[test]
fn speech_resampling_vad_and_order() -> Result<()> {
    for rate in [16000, 24000, 44100, 48000, 96000] {
        let mut r = Resampler::new(rate, 2)?;
        let mut audio = Vec::new();
        for s in vec![0.4f32; rate as usize * 2].chunks(958) {
            r.push(s, |v| *v, |b| audio.push(b));
        }
        assert_eq!(audio.len(), 20);
        assert!(r.finish().is_none());
        let mut gate = Gate::default();
        assert_eq!(audio.iter().filter(|a| gate.accept(a).start).count(), 1);
        let silence = Audio::from_samples(&[0; BLOCK]);
        for _ in 0..10 {
            assert!(!gate.accept(&silence).commit);
        }
        assert!(gate.accept(&silence).commit);
        assert!(!gate.flush());
    }
    let mut t = Transcript::default();
    let delta = |id: &str| json!({"type":"conversation.item.input_audio_transcription.delta","item_id":id,"delta":"去"});
    assert_eq!(t.accept(&delta("a")).map(|p| p.text), Some("去".into()));
    t.accept(&delta("b"));
    let complete = |id: &str| json!({"type":"conversation.item.input_audio_transcription.completed","item_id":id,"transcript":"去看看"});
    assert!(t.accept(&complete("a")).is_none());
    assert_eq!(
        t.accept(&complete("b")).map(|p| p.text),
        Some("去看看".into())
    );
    assert!(t.accept(&delta("b")).is_none());
    Ok(())
}
fn accept(e: &mut Engine, channel: &str, v: Value) -> Result<()> {
    e.receive(Packet::new(Kind::Event, channel, v.to_string()))
}
fn flush(e: &mut Engine, at: u64) -> Result<Vec<Value>> {
    e.tick(D::from_millis(at))?;
    let mut values = vec![];
    let mut rest = vec![];
    while let Some(effect) = e.effects.pop_front() {
        match effect {
            Effect::Packet(p) if p.kind == Kind::Send => {
                let v: Value = serde_json::from_str(&p.body)?;
                values.push(v);
                e.receive(Packet::new(Kind::Delivered, p.channel, ""))?;
            }
            other => rest.push(other),
        }
    }
    e.effects.extend(rest);
    Ok(values)
}
fn receipt(e: &mut Engine, ch: &str, sent: &[Value]) -> Result<()> {
    for v in sent {
        if v["item"]["content"][0]["type"] == "input_image" {
            accept(
                e,
                ch,
                json!({"type":"conversation.item.added","item":{"id":v["item"]["id"]}}),
            )?;
        }
    }
    Ok(())
}
fn done(id: &str) -> Value {
    json!({"type":"response.done","response":{"id":id,"status":"completed","output":[{"type":"function_call","call_id":"c","name":"mouse","arguments":json!({"action":"click","text":"收藏","x":873,"y":827}).to_string()}]}})
}
#[test]
fn stop_before_created_and_no_replay() -> Result<()> {
    let mut e = Engine::default();
    e.submit("试一试")?;
    flush(&mut e, 0)?;
    let ch = "screen-1";
    accept(&mut e, ch, json!({"type":"session.updated"}))?;
    e.observe(frame(1)?);
    let sent = flush(&mut e, 40)?;
    receipt(&mut e, ch, &sent)?;
    assert!(sent.iter().any(|v| v["type"] == "response.create"));
    e.submit("改口了")?;
    e.observe(frame(2)?);
    let sent = flush(&mut e, 80)?;
    assert!(sent.iter().any(|v| v["type"] == "response.cancel"));
    assert!(!sent.iter().any(|v| v["type"] == "response.create"));
    accept(
        &mut e,
        ch,
        json!({"type":"response.created","response":{"id":"old"}}),
    )?;
    accept(&mut e, ch, done("old"))?;
    assert!(
        !e.effects
            .iter()
            .any(|a| matches!(a, Effect::Execute { .. }))
    );
    let sent = flush(&mut e, 140)?;
    receipt(&mut e, ch, &sent)?;
    accept(
        &mut e,
        ch,
        json!({"type":"response.created","response":{"id":"new"}}),
    )?;
    accept(&mut e, ch, done("new"))?;
    let ticket = e
        .effects
        .iter()
        .find_map(|effect| {
            if let Effect::Execute { ticket, .. } = effect {
                Some(*ticket)
            } else {
                None
            }
        })
        .context("no input")?;
    e.applied(ticket, Ok(()))?;
    assert_eq!(e.status.actions, 1);
    assert!(
        !flush(&mut e, 310)?
            .iter()
            .any(|v| v["type"] == "response.create")
    );
    e.observe(frame(3)?);
    let sent = flush(&mut e, 330)?;
    assert!(sent.iter().any(|v| v["type"] == "response.create"));
    flush(&mut e, 4000)?;
    flush(&mut e, 8000)?;
    assert_eq!(e.status.reconnects, 1);
    assert!(!e.accepting(ticket));
    e.stop("");
    accept(&mut e, ch, done("new"))?;
    assert!(!e.active());
    assert!(
        !e.effects
            .iter()
            .any(|a| matches!(a, Effect::Execute { .. }))
    );
    Ok(())
}
#[test]
fn partial_can_draw_but_cannot_click() -> Result<()> {
    let mut e = Engine::default();
    e.options.local_dictation = true;
    e.listen()?;
    flush(&mut e, 0)?;
    let ch = "screen-1";
    accept(&mut e, ch, json!({"type":"session.updated"}))?;
    e.observe(frame(1)?);
    e.phrase(Phrase {
        text: "指一下".into(),
        complete: false,
    })?;
    let sent = flush(&mut e, 10)?;
    receipt(&mut e, ch, &sent)?;
    accept(
        &mut e,
        ch,
        json!({"type":"response.created","response":{"id":"r1"}}),
    )?;
    accept(&mut e, ch, done("r1"))?;
    assert!(
        !e.effects
            .iter()
            .any(|a| matches!(a, Effect::Execute { .. }))
    );
    e.phrase(Phrase {
        text: "指一下收藏".into(),
        complete: false,
    })?;
    let sent = flush(&mut e, 760)?;
    assert!(sent.iter().any(|v| v["type"] == "response.create"));
    accept(
        &mut e,
        ch,
        json!({"type":"response.created","response":{"id":"r2"}}),
    )?;
    let mut reply = done("r2");
    reply["response"]["output"][0]["name"] = json!("screen_guide");
    let annotation = json!({
        "replace": true,
        "items": [{"shape":"arrow","target":"收藏","caption":"将这张照片加入收藏","x":870,"y":830}]
    });
    reply["response"]["output"][0]["arguments"] = json!(annotation.to_string());
    accept(&mut e, ch, reply)?;
    assert!(e.effects.iter().any(|a| matches!(
        a,
        Effect::Execute {
            op: Operation::Guide(guide),
            ..
        } if guide.items.len() == 1
            && guide.items[0].target == "收藏"
            && guide.items[0].caption == "将这张照片加入收藏"
    )));
    Ok(())
}

#[test]
fn moving_a_window_rebases_text_and_pointer_without_touching_capture() -> Result<()> {
    let first = frame(75)?;
    let moved = first
        .translated(first.area.shift(-915., 43.))
        .context("rebase")?;
    assert!(std::sync::Arc::ptr_eq(&first.jpeg, &moved.jpeg));
    assert_eq!(moved.sequence, first.sequence);
    assert_eq!(first.map(), moved.map());
    for (a, b) in first.hits.iter().zip(moved.hits.iter()) {
        assert_eq!(b.rect, a.rect.shift(-915., 43.));
    }
    assert!(first.translated(Rect::new(0., 0., 1100., 540.)).is_none());
    Ok(())
}

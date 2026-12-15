//! Regression cases for active goals, interruptions and passive waiting.
use super::*;

fn reply(id: &str, text: &str) -> Value {
    json!({"type":"response.done","response":{"id":id,"status":"completed",
        "output":[{"type":"message","content":[{"type":"output_text","text":text}]}]}})
}
fn created(id: &str) -> Value {
    json!({"type":"response.created","response":{"id":id}})
}
fn running_task() -> Result<Engine> {
    let mut e = Engine::default();
    e.listen()?;
    flush(&mut e, 0)?;
    accept(&mut e, "screen-1", json!({"type":"session.updated"}))?;
    accept(&mut e, "speech-2", json!({"type":"session.updated"}))?;
    e.submit("打开并等到可以使用")?;
    e.observe(frame(1)?);
    let first = flush(&mut e, 20)?;
    receipt(&mut e, "screen-1", &first)?;
    accept(&mut e, "screen-1", created("active"))?;
    e.effects.clear();
    Ok(e)
}
#[test]
fn noise_cannot_cancel_a_task() -> Result<()> {
    let mut e = running_task()?;
    for _ in 0..4 {
        e.audio(Audio::from_samples(&[8000; BLOCK]))?;
    }
    assert!(e.status.busy, "a loud sound ended the task");
    assert!(!e.effects.iter().any(|v| matches!(v, Effect::Invalidate)));
    assert!(
        !flush(&mut e, 250)?
            .iter()
            .any(|p| p["type"] == "response.cancel")
    );
    Ok(())
}
#[test]
fn other_speaker_cannot_replace_a_pending_click() -> Result<()> {
    let mut e = running_task()?;
    accept(&mut e, "screen-1", done("active"))?;
    let ticket = e
        .effects
        .iter()
        .find_map(|f| match f {
            Effect::Execute { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .context("missing click")?;
    for complete in [false, true] {
        e.phrase(Phrase {
            text: "现在点别的地方".into(),
            complete,
        })?;
    }
    assert!(
        e.accepting(ticket),
        "background transcript invalidated a pending click"
    );
    e.applied(ticket, Ok(()))?;
    assert_eq!(e.status.actions, 1);
    Ok(())
}
#[test]
fn wait_requires_fresh_evidence() -> Result<()> {
    let mut e = running_task()?;
    accept(&mut e, "screen-1", done("active"))?;
    let ticket = e
        .effects
        .iter()
        .find_map(|f| match f {
            Effect::Execute { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .context("missing click")?;
    e.applied(ticket, Ok(()))?;
    e.observe(frame(2)?);
    let sent = flush(&mut e, 1300)?;
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("loading"))?;
    accept(
        &mut e,
        "screen-1",
        reply(
            "loading",
            "ANSWER 页面已打开，但仍在启动或排队中，请等待或再点击一次。",
        ),
    )?;
    assert!(e.status.busy, "an interim answer ended the task");
    assert!(e.status.message.is_empty());
    assert!(
        !flush(&mut e, 2500)?
            .iter()
            .any(|p| p["type"] == "response.create")
    );
    e.observe(frame(3)?);
    let sent = flush(&mut e, 2600)?;
    assert!(sent.iter().any(|p| p["type"] == "response.create"));
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("checking"))?;
    accept(&mut e, "screen-1", reply("checking", "WAIT"))?;
    assert!(e.status.busy);
    e.observe(frame(4)?);
    let sent = flush(&mut e, 6200)?;
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("ready"))?;
    accept(&mut e, "screen-1", reply("ready", "DONE 已进入。"))?;
    assert!(!e.status.busy);
    assert_eq!(e.status.message, "已进入。");
    Ok(())
}
#[test]
fn idle_listening_stays_armed_until_stopped() -> Result<()> {
    let mut e = Engine::default();
    e.listen()?;
    flush(&mut e, 0)?;
    accept(&mut e, "screen-1", json!({"type":"session.updated"}))?;
    accept(&mut e, "speech-2", json!({"type":"session.updated"}))?;
    flush(&mut e, 190_000)?;
    assert!(e.status.listening);
    e.stop("");
    assert!(!e.active());
    Ok(())
}

#[test]
fn malformed_calls_are_rejected_without_abandoning_the_goal() -> Result<()> {
    let mut e = running_task()?;
    let mut call = done("active");
    call["response"]["output"][0]["arguments"] = json!("{");
    accept(&mut e, "screen-1", call)?;
    assert!(e.executing());
    assert!(
        !e.effects
            .iter()
            .any(|x| matches!(x, Effect::Execute { .. }))
    );
    let sent = flush(&mut e, 100)?;
    assert!(
        sent.iter()
            .any(|p| p["item"]["type"] == "function_call_output" && p["item"]["call_id"] == "c")
    );
    e.observe(frame(2)?);
    let sent = flush(&mut e, 1000)?;
    assert!(sent.iter().any(|p| p["type"] == "response.create"));
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("fixed"))?;
    accept(&mut e, "screen-1", done("fixed"))?;
    assert_eq!(
        e.effects
            .iter()
            .filter(|x| matches!(x, Effect::Execute { .. }))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn static_wait_survives_hours_and_wakes_on_screen_change() -> Result<()> {
    let mut e = running_task()?;
    accept(&mut e, "screen-1", reply("active", "WAIT"))?;
    let mut still = frame(2)?;
    let mut now = 20;
    for i in 0..300 {
        still.sequence += 1;
        e.observe(still.clone());
        if i > 10 {
            let early = flush(&mut e, now + 5_000)?;
            assert!(
                early.iter().all(|p| p["type"] != "response.create"),
                "static screens should back off"
            );
        }
        now += 33_000;
        let sent = flush(&mut e, now)?;
        assert_eq!(
            sent.iter()
                .filter(|p| p["type"] == "response.create")
                .count(),
            1
        );
        receipt(&mut e, "screen-1", &sent)?;
        let id = format!("waiting_{i}");
        accept(&mut e, "screen-1", created(&id))?;
        accept(&mut e, "screen-1", reply(&id, "WAIT"))?;
        assert!(e.executing());
        assert!(
            !e.effects
                .iter()
                .any(|effect| matches!(effect, Effect::Execute { .. }))
        );
    }
    assert!(e.now > D::from_secs(2 * 3600));
    assert_eq!(e.status.reconnects, 0);
    let mut changed = still;
    changed.sequence += 1;
    changed.hits = [].into();
    e.observe(changed);
    let sent = flush(&mut e, now + 3100)?;
    assert!(
        sent.iter().any(|p| p["type"] == "response.create"),
        "new control should wake before next heartbeat"
    );
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("available"))?;
    accept(&mut e, "screen-1", done("available"))?;
    assert!(
        e.effects
            .iter()
            .any(|effect| matches!(effect, Effect::Execute { .. }))
    );
    Ok(())
}

#[test]
fn explicit_stop_and_replacement_are_authoritative() -> Result<()> {
    let mut e = running_task()?;
    accept(&mut e, "screen-1", reply("active", "WAIT"))?;
    e.submit("新的明确任务")?;
    e.observe(frame(3)?);
    let sent = flush(&mut e, 55)?;
    assert!(
        sent.iter()
            .any(|p| p["item"]["content"][0]["text"] == "新的明确任务")
    );
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("replacement"))?;
    accept(&mut e, "screen-1", reply("replacement", "WAIT"))?;
    e.stop("");
    e.observe(frame(4)?);
    assert!(flush(&mut e, 100_000)?.is_empty());
    assert!(!e.active());
    Ok(())
}

#[test]
fn server_cancel_or_incomplete_is_not_a_user_stop() -> Result<()> {
    for status in ["cancelled", "incomplete"] {
        let mut e = running_task()?;
        let mut result = done("active");
        result["response"]["status"] = json!(status);
        accept(&mut e, "screen-1", result)?;
        assert!(e.executing());
        assert!(
            !e.effects
                .iter()
                .any(|effect| matches!(effect, Effect::Execute { .. }))
        );
        e.observe(frame(2)?);
        let sent = flush(&mut e, 1020)?;
        assert!(sent.iter().any(|p| p["type"] == "response.create"));
        assert!(sent.iter().any(|p| {
            p["item"]["content"][0]["text"]
                .as_str()
                .is_some_and(|s| s.contains("打开并等到可以使用"))
        }));
    }
    Ok(())
}

fn opened(e: &Engine) -> Option<String> {
    e.effects.iter().rev().find_map(|effect| match effect {
        Effect::Packet(packet)
            if packet.kind == Kind::Open && packet.channel.starts_with("screen-") =>
        {
            Some(packet.channel.clone())
        }
        _ => None,
    })
}

#[test]
fn reconnect_backoff_preserves_goal_until_new_evidence() -> Result<()> {
    let mut e = running_task()?;
    accept(&mut e, "screen-1", reply("active", "WAIT"))?;
    let mut channel = "screen-1".to_owned();
    let mut at = 20;
    for attempt in 0..9 {
        e.effects.clear();
        e.receive(Packet::new(Kind::Network, &channel, "丢失网络"))?;
        assert!(e.executing() && e.connecting());
        if attempt > 0 {
            assert!(opened(&e).is_none());
            at += 33_000;
            flush(&mut e, at)?;
        }
        channel = opened(&e).context("missing retry")?;
    }
    flush(&mut e, at)?;
    accept(&mut e, &channel, json!({"type":"session.updated"}))?;
    assert!(
        !flush(&mut e, at + 10)?
            .iter()
            .any(|p| p["type"] == "response.create")
    );
    e.observe(frame(7)?);
    let sent = flush(&mut e, at + 100)?;
    assert!(sent.iter().any(|p| p["type"] == "response.create"));
    assert!(sent.iter().any(|p| {
        p["item"]["content"][0]["text"]
            .as_str()
            .is_some_and(|s| s.contains("打开并等到可以使用"))
    }));
    receipt(&mut e, &channel, &sent)?;
    accept(&mut e, "screen-1", done("active"))?;
    assert!(
        !e.effects
            .iter()
            .any(|a| matches!(a, Effect::Execute { .. }))
    );
    accept(&mut e, &channel, created("recovered"))?;
    accept(&mut e, &channel, reply("recovered", "DONE 已恢复并打开"))?;
    assert!(!e.status.busy);
    assert_eq!(e.status.reconnects, 9);
    Ok(())
}
#[test]
fn network_retry_stops_with_user_and_does_not_retry_bad_keys() -> Result<()> {
    let mut e = running_task()?;
    e.receive(Packet::new(Kind::Network, "screen-1", "lost"))?;
    let channel = opened(&e).context("missing retry")?;
    e.receive(Packet::new(Kind::Network, &channel, "offline"))?;
    e.stop("");
    flush(&mut e, 50_000)?;
    assert!(!e.active() && opened(&e).is_none());

    let mut e = running_task()?;
    let err = accept(
        &mut e,
        "screen-1",
        json!({"type":"error","error":{"code":"invalid_api_key"}}),
    );
    assert!(err.is_err());
    assert_eq!(e.status.reconnects, 0);
    Ok(())
}
#[test]
fn idle_noise_stays_local_and_the_server_cannot_barge_in() -> Result<()> {
    let mut e = Engine::default();
    e.listen()?;
    let config = flush(&mut e, 0)?;
    assert!(
        config.iter().any(
            |p| p["session"]["audio"]["input"]["turn_detection"]["interrupt_response"] == false
        )
    );
    assert!(
        config
            .iter()
            .any(|p| p["session"]["audio"]["input"]["noise_reduction"]["type"] == "far_field")
    );
    accept(&mut e, "screen-1", json!({"type":"session.updated"}))?;
    accept(&mut e, "speech-2", json!({"type":"session.updated"}))?;
    for i in 1..=60 {
        e.audio(Audio::from_samples(&[0; BLOCK]))?;
        assert!(flush(&mut e, i * 50)?.is_empty());
    }
    assert!(!e.wants_screen());
    let mut e = running_task()?;
    e.receive(Packet::new(Kind::Error, "speech-2", "offline"))?;
    assert!(e.status.speech_direct);
    for kind in [
        "input_audio_buffer.speech_started",
        "input_audio_buffer.committed",
    ] {
        accept(&mut e, "screen-1", json!({"type":kind}))?;
    }
    accept(&mut e, "screen-1", reply("active", "WAIT"))?;
    assert!(e.executing());
    assert_eq!(e.status.summary, "等待页面就绪");
    assert!(
        !flush(&mut e, 501)?
            .iter()
            .any(|v| v["type"] == "response.cancel")
    );
    Ok(())
}

#[test]
fn guides_and_moves_do_not_end_the_active_task() -> Result<()> {
    for (tool, arguments) in [
        ("screen_guide", json!({"items":[],"replace":true})),
        (
            "mouse",
            json!({"action":"move","x":310,"y":450,"text":"目标"}),
        ),
    ] {
        let mut e = running_task()?;
        let mut operation = done("active");
        operation["response"]["output"][0]["name"] = json!(tool);
        operation["response"]["output"][0]["arguments"] = json!(arguments.to_string());
        accept(&mut e, "screen-1", operation)?;
        let ticket = e
            .effects
            .iter()
            .find_map(|x| match x {
                Effect::Execute { ticket, .. } => Some(*ticket),
                _ => None,
            })
            .context("no operation")?;
        e.applied(ticket, Ok(()))?;
        assert!(e.executing());
        e.observe(frame(4)?);
        let sent = flush(&mut e, 700)?;
        assert!(sent.iter().any(|p| p["type"] == "response.create"));
        receipt(&mut e, "screen-1", &sent)?;
        accept(&mut e, "screen-1", created("checked"))?;
        accept(&mut e, "screen-1", reply("checked", "DONE 已完成"))?;
        assert!(!e.status.busy);
    }
    Ok(())
}

#[test]
fn only_explicit_outcomes_or_direct_answers_finish_a_new_request() -> Result<()> {
    for text in ["正在排队，请稍等。", "WAIT 加载中", "……", "IGNORE", ""] {
        let mut e = running_task()?;
        accept(&mut e, "screen-1", reply("active", text))?;
        assert!(e.executing());
        assert!(e.status.message.is_empty());
    }
    for text in ["ANSWER 两个", "DONE 已打开", "ASK 请选择账户", "HANDOFF"] {
        let mut e = running_task()?;
        accept(&mut e, "screen-1", reply("active", text))?;
        assert!(!e.status.busy);
        assert!(!e.status.message.is_empty());
    }
    Ok(())
}

#[test]
fn final_transcript_behind_preview_is_protected_and_can_be_repeated_later() -> Result<()> {
    let mut e = Engine::default();
    e.options.local_dictation = true;
    e.listen()?;
    flush(&mut e, 0)?;
    accept(&mut e, "screen-1", json!({"type":"session.updated"}))?;
    e.phrase(Phrase {
        text: "启动".into(),
        complete: false,
    })?;
    e.observe(frame(1)?);
    let sent = flush(&mut e, 20)?;
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("preview"))?;
    let goal = Phrase {
        text: "启动项目".into(),
        complete: true,
    };
    e.phrase(goal.clone())?;
    e.phrase(Phrase {
        text: "取消任务".into(),
        complete: true,
    })?;
    accept(&mut e, "screen-1", reply("preview", "…"))?;
    e.observe(frame(2)?);
    let sent = flush(&mut e, 900)?;
    assert!(
        sent.iter()
            .any(|p| p["item"]["content"][0]["text"] == "[final] 启动项目")
    );
    receipt(&mut e, "screen-1", &sent)?;
    accept(&mut e, "screen-1", created("actual"))?;
    accept(&mut e, "screen-1", reply("actual", "DONE 已启动"))?;
    assert!(!e.status.busy);
    e.phrase(goal)?;
    assert!(e.executing());
    Ok(())
}

#[test]
fn a_finished_guide_only_completes_a_standalone_visual_request() -> Result<()> {
    for in_queue in [false, true] {
        let mut e = running_task()?;
        let id = if in_queue {
            accept(&mut e, "screen-1", reply("active", "WAIT"))?;
            e.observe(frame(3)?);
            let sent = flush(&mut e, 650)?;
            receipt(&mut e, "screen-1", &sent)?;
            accept(&mut e, "screen-1", created("loading"))?;
            "loading"
        } else {
            "active"
        };
        let mut operation = done(id);
        let call = &mut operation["response"]["output"][0];
        call["name"] = json!("screen_guide");
        call["arguments"] =
            json!(json!({"replace":true,"items":[],"completesRequest":true}).to_string());
        accept(&mut e, "screen-1", operation)?;
        let ticket = e
            .effects
            .iter()
            .find_map(|x| match x {
                Effect::Execute { ticket, .. } => Some(*ticket),
                _ => None,
            })
            .context("no guide")?;
        e.applied(ticket, Ok(()))?;
        assert_eq!(e.executing(), in_queue);
    }
    Ok(())
}

#[test]
fn manual_input_yields_one_step_and_double_escape_cancels_the_whole_job() -> Result<()> {
    let mut app = groundrise::runtime::app::App::default();
    app.engine = running_task()?;
    accept(&mut app.engine, "screen-1", done("active"))?;
    let ticket = app
        .engine
        .effects
        .iter()
        .find_map(|x| match x {
            Effect::Execute { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .context("no click")?;
    app.manual();
    assert!(app.engine.waiting());
    app.engine.applied(ticket, Ok(()))?;
    assert_eq!(app.engine.status.actions, 0);
    app.engine.observe(frame(2)?);
    assert!(
        !flush(&mut app.engine, 900)?
            .iter()
            .any(|p| p["type"] == "response.create")
    );
    let sent = flush(&mut app.engine, 1600)?;
    assert!(sent.iter().any(|p| p["type"] == "response.create"));
    app.escape();
    assert!(app.engine.executing());
    app.escape();
    assert!(!app.engine.active());
    Ok(())
}

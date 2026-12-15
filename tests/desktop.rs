//! Run inside a dedicated Xvfb session with no real user desktop.
//! The Groundrise fixture does not open a network connection or read the clipboard.
#![cfg(target_os = "linux")]
use anyhow::{Context, Result, ensure};
use groundrise::{
    core::{
        actions::{Step, Verb},
        geometry::Point,
    },
    platform::{self, Cancel, Input},
    runtime::capture::Capture,
};
use std::{
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    wrapper::ConnectionExt as _,
};

#[test]
#[ignore = "Real input. Run with GROUNDRISE_TEST_DISPLAY set inside a disposable Xvfb display only."]
fn x11_desktop() -> Result<()> {
    ensure!(
        std::env::var("GROUNDRISE_TEST_DISPLAY").ok() == std::env::var("DISPLAY").ok()
            && std::env::var_os("DISPLAY").is_some(),
        "use a disposable Xvfb display"
    );
    let (c, index) = x11rb::connect(None)?;
    let screen = &c.setup().roots[index];
    let root = screen.root;
    let client = c.generate_id()?;
    c.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        client,
        root,
        30,
        55,
        440,
        220,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(screen.white_pixel)
            .event_mask(
                EventMask::KEY_PRESS
                    | EventMask::KEY_RELEASE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION,
            ),
    )?
    .check()?;
    c.change_property8(
        PropMode::REPLACE,
        client,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"Groundrise Test",
    )?
    .check()?;
    c.map_window(client)?.check()?;
    let pause = |ms| thread::sleep(Duration::from_millis(ms));
    pause(200);
    let gc = c.generate_id()?;
    c.create_gc(gc, client, &CreateGCAux::new().foreground(0x004488cc))?
        .check()?;
    c.poly_fill_rectangle(
        client,
        gc,
        &[Rectangle {
            x: 18,
            y: 28,
            width: 130,
            height: 88,
        }],
    )?
    .check()?;
    let w = platform::windows()
        .into_iter()
        .find(|w| w.id == u64::from(client))
        .context("test client was not discovered")?;
    let start = Instant::now();
    let capture = Capture::start(Some(w.clone()), 960)?;
    let first = loop {
        if let Some(frame) = capture.take() {
            break frame?;
        }
        ensure!(
            start.elapsed() < Duration::from_secs(12),
            "missing XComposite image"
        );
        pause(25)
    };
    assert_eq!(first.area, w.bounds);
    ensure!(
        first.signature.iter().any(|p| *p < 180) && first.jpeg.len() > 900,
        "window pixels were not captured"
    );
    println!(
        "XComposite {} x {} in {}ms",
        first.area.w,
        first.area.h,
        start.elapsed().as_millis()
    );
    let at = |x, y| Point::new(w.bounds.x + x, w.bounds.y + y);
    let mouse = || -> Result<(i16, i16)> {
        let reply = c.query_pointer(root)?.reply()?;
        Ok((reply.root_x, reply.root_y))
    };
    let before = mouse()?;
    c.set_input_focus(InputFocus::PARENT, root, x11rb::CURRENT_TIME)?
        .check()?;
    let run = |system, verb, text: &str| -> Result<()> {
        let input = Input {
            step: Step::new(verb, text),
            window: Some(w.clone()),
            cancel: Cancel::default(),
            owner: w.pid,
            speed: 2,
            system,
            start: Some(at(66., 64.)),
            end: (verb == Verb::Drag).then_some(at(167., 142.)),
        };
        platform::perform(&input)
    };
    for (v, s) in [
        (Verb::Click, ""),
        (Verb::Right, ""),
        (Verb::Double, ""),
        (Verb::Drag, ""),
        (Verb::Scroll, "down"),
        (Verb::Key, "ctrl+l"),
        (Verb::Type, "Next"),
    ] {
        run(false, v, s)?;
    }
    pause(70);
    assert_eq!(before, mouse()?);
    let mut received = [0; 5];
    let mut drag = false;
    let mut ctrl = false;
    while let Some(event) = c.poll_for_event()? {
        match event {
            Event::ButtonPress(e) if e.event == client => match e.detail {
                1 => received[0] += 1,
                3 => received[1] += 1,
                5 => received[2] += 1,
                _ => {}
            },
            Event::ButtonRelease(e) if e.event == client => received[3] += 1,
            Event::MotionNotify(e)
                if e.event == client
                    && e.state.contains(KeyButMask::BUTTON1)
                    && e.event_x == 167
                    && e.event_y == 142 =>
            {
                drag = true
            }
            Event::KeyPress(e) if e.event == client => {
                received[4] += 1;
                ctrl |= e.state.contains(KeyButMask::CONTROL);
            }
            _ => {}
        }
    }
    assert_eq!(received, [4, 1, 4, 9, 5]);
    assert!(drag && ctrl);
    println!(
        "Directed left/right/wheel/releases/keys {received:?}, drag=true, physical pointer unchanged"
    );
    c.set_input_focus(InputFocus::PARENT, client, x11rb::CURRENT_TIME)?
        .check()?;
    run(true, Verb::Click, "")?;
    pause(60);
    assert_eq!(mouse()?, (at(66., 64.).x as i16, at(66., 64.).y as i16));
    let mut physical = false;
    while let Some(e) = c.poll_for_event()? {
        if matches!(e,Event::ButtonPress(b) if b.event==client&&b.response_type&128==0) {
            physical = true
        }
    }
    assert!(physical);
    println!("XTest system pointer moved to test client and clicked");
    Ok(())
}

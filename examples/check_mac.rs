//! Opt-in local smoke test. Uses only a new, non-activating AppKit window.
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Run this example on macOS.");
}
#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    mac::run()
}
#[cfg(target_os = "macos")]
mod mac {
    use anyhow::{Context, Result, ensure};
    use groundrise::{
        core::{
            actions::{Step, Verb},
            geometry::Point,
        },
        platform::*,
        runtime::capture::Capture,
    };
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use objc2_core_graphics::{CGEvent, CGPreflightScreenCaptureAccess};
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    pub fn run() -> Result<()> {
        let mtm = objc2::MainThreadMarker::new().context("main")?;
        NSApplication::sharedApplication(mtm)
            .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let ax = trusted();
        let cap = CGPreflightScreenCaptureAccess();
        println!("access={ax} capture={cap}");
        ensure!(
            ax && cap,
            "This separate test executable needs Accessibility and Screen Recording."
        );
        let dir = std::env::current_exe()?
            .parent()
            .context("parent")?
            .to_owned();
        let path = dir.join("GroundriseTestWindow");
        let built = Command::new("xcrun")
            .args([
                "swiftc",
                "-parse-as-library",
                "-swift-version",
                "5",
                "ui/fixtures/TestWindow.swift",
                "-o",
            ])
            .arg(&path)
            .status()?;
        ensure!(built.success(), "Unable to compile the fixture");
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let pid = child.id() as i32;
        let mut input = child.stdin.take().context("stdin")?;
        let mut out = BufReader::new(child.stdout.take().context("stdout")?);
        let mut ready = String::new();
        out.read_line(&mut ready)?;
        ensure!(ready.starts_with("FIXTURE ready"), "未准备好");
        let wait = |millis| thread::sleep(Duration::from_millis(millis));
        wait(330);
        let w = windows()
            .into_iter()
            .find(|w| w.pid == pid)
            .context("没有窗口")?;
        println!(
            "fixture id={} w={} h={} front={}",
            w.id,
            w.bounds.w,
            w.bounds.h,
            in_front(&w)
        );
        let start = Instant::now();
        let capture = Capture::start(Some(w.clone()), 960)?;
        {
            let c = &capture;
            loop {
                if let Some(frame) = c.take() {
                    let f = frame?;
                    ensure!(
                        f.hits.iter().any(|h| h.label.contains("桌面操作测试")),
                        "missing fixture title"
                    );
                    println!(
                        "frame {} bytes, {} hits, title={} in {}ms",
                        f.jpeg.len(),
                        f.hits.len(),
                        f.hits.iter().any(|h| h.label.contains("桌面操作测试")),
                        start.elapsed().as_millis()
                    );
                    break;
                }
                ensure!(start.elapsed().as_secs() < 14, "frame timeout");
                wait(40);
            }
        }
        {
            let cursor = || CGEvent::new(None).map(|e| CGEvent::location(Some(&e)));
            let before = cursor();
            let point = |x, y| Point::new(w.bounds.x + x, w.bounds.bottom() - y);
            let task = |verb, text: &str, start, end| {
                let v = Input {
                    step: Step::new(verb, text),
                    start,
                    end,
                    window: Some(w.clone()),
                    system: false,
                    speed: 2,
                    cancel: Cancel::default(),
                    owner: pid,
                };
                let snap = cursor();
                let result = perform(&v);
                println!("{verb:?} {result:?} cursor_equal={}", snap == cursor());
                wait(110);
            };
            writeln!(input, "focus")?;
            wait(120);
            task(Verb::Type, "测试内容 42", None, None);
            task(Verb::Key, "cmd+a", None, None);
            task(Verb::Type, "测试完成", None, None);
            task(Verb::Click, "", Some(point(121., 59.)), None);
            task(Verb::Double, "", Some(point(240., 183.)), None);
            task(Verb::Right, "", Some(point(530., 205.)), None);
            task(Verb::Scroll, "down", Some(point(340., 179.)), None);
            wait(500);
            task(
                Verb::Drag,
                "",
                Some(point(150., 170.)),
                Some(point(530., 225.)),
            );
            println!(
                "cursor_stable={} front={}",
                before == cursor(),
                in_front(&w)
            );
            wait(150);
        }
        drop(capture);
        writeln!(input, "end")?;
        drop(input);
        let _status = child.wait()?;
        let events = out.lines().collect::<std::io::Result<Vec<_>>>()?;
        for name in [
            "typed", "replaced", "left", "double", "right", "down", "drag",
        ] {
            ensure!(
                events.iter().any(|s| s == &format!("FIXTURE {name}")),
                "Missing {name}"
            );
        }
        println!("Directed input reached the background window.");
        Ok(())
    }
}

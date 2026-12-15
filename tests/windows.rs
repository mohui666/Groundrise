//! Win32-only smoke check. All directed input goes to the disposable child
//! created by this test. The fixture never activates or moves the cursor.
#![cfg(windows)]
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
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BLACK_BRUSH, BeginPaint, EndPaint, FillRect, GetStockObject, HDC, PAINTSTRUCT,
            WHITE_BRUSH,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};
unsafe extern "system" fn handle(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_PRINT || msg == WM_PRINTCLIENT || msg == WM_PAINT {
        let mut state = PAINTSTRUCT::default();
        // SAFETY: For paint, use the paired device context. For print,
        // wParam holds the HDC borrowed from PrintWindow until we return.
        unsafe {
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut state)
            } else {
                w as HDC
            };
            if !dc.is_null() {
                FillRect(
                    dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: 364,
                        bottom: 177,
                    },
                    GetStockObject(WHITE_BRUSH),
                );
                FillRect(
                    dc,
                    &RECT {
                        left: 182,
                        top: 0,
                        right: 364,
                        bottom: 177,
                    },
                    GetStockObject(BLACK_BRUSH),
                );
            }
            if msg == WM_PAINT {
                EndPaint(hwnd, &state);
            }
        }
        return 0;
    }
    let event = match msg {
        WM_CHAR if w == '测' as usize => "unicode",
        WM_KEYDOWN if w == 0x25 => "left-key",
        WM_LBUTTONDOWN => "down",
        WM_LBUTTONDBLCLK => "double",
        WM_RBUTTONDOWN => "right",
        WM_LBUTTONUP => "up",
        WM_MOUSEWHEEL => "wheel",
        WM_MOUSEMOVE if w == 1 => "drag",
        WM_CLOSE | WM_TIMER => {
            // SAFETY: Exit the fixture's own creating thread.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        // SAFETY: Forward the original arguments unchanged to the default procedure.
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    };
    let _logged = writeln!(std::io::stdout(), "received {event}");
    0
}

#[test]
#[ignore = "Spawned by win32_desktop only"]
fn fixture() -> Result<()> {
    if std::env::var_os("GROUNDRISE_FIXTURE").is_none() {
        return Ok(());
    }
    // SAFETY: The class name is a static wide string. Every window call
    // runs on its owner thread, with a valid MSG buffer and a fixed timeout.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = w!("GroundriseInputTest");
        let attrs = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(handle),
            lpszClassName: class,
            hbrBackground: GetStockObject(WHITE_BRUSH),
            ..Default::default()
        };
        ensure!(RegisterClassW(&attrs) != 0, "registration failed");
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Groundrise fixture"),
            WS_POPUP,
            95,
            117,
            364,
            177,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!hwnd.is_null(), "fixture unavailable");
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, 1, 14000, None);
        println!("fixture ready {}", hwnd as u64);
        std::io::stdout().flush()?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyWindow(hwnd);
    }
    Ok(())
}

#[test]
#[ignore = "Opens a non-activating disposable Win32 test window."]
fn win32_desktop() -> Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "fixture", "--ignored", "--nocapture"])
        .env("GROUNDRISE_FIXTURE", "1")
        .stdout(Stdio::piped())
        .spawn()?;
    let pid = child.id();
    let mut out = BufReader::new(child.stdout.take().context("no child output")?);
    let mut line = String::new();
    let id = loop {
        ensure!(out.read_line(&mut line)? > 0, "child startup");
        if let Some((_, tail)) = line.split_once("fixture ready ") {
            break tail.trim().parse::<u64>()?;
        }
        line.clear();
    };
    let pause = |ms| thread::sleep(Duration::from_millis(ms));
    pause(275);
    let w = platform::windows()
        .into_iter()
        .find(|w| w.id == id && w.pid as u32 == pid)
        .context("fixture unavailable")?;
    let start = Instant::now();
    let capture = Capture::start(Some(w.clone()), 960)?;
    let frame = loop {
        if let Some(frame) = capture.take() {
            break frame?;
        }
        ensure!(
            start.elapsed() < Duration::from_secs(9),
            "PrintWindow timed out"
        );
        pause(40);
    };
    ensure!(
        frame.area == w.bounds && frame.jpeg.len() > 500,
        "capture was not returned"
    );
    println!(
        "Win32 captured {} x {} in {} ms, first sample {}",
        w.bounds.w,
        w.bounds.h,
        start.elapsed().as_millis(),
        frame.signature[0]
    );
    println!(
        "Contrast min={:?} max={:?} left={} right={}",
        frame.signature.iter().min(),
        frame.signature.iter().max(),
        frame.signature[12],
        frame.signature[75]
    );
    ensure!(
        frame.signature[12] > 200 && frame.signature[75] < 50,
        "missing white and black test stripes"
    );
    drop(capture);
    let point = |x, y| Point::new(w.bounds.x + x, w.bounds.y + y);
    let cursor = || {
        let mut q = POINT::default();
        // SAFETY: A validated writable pointer for the duration of the call.
        unsafe {
            GetCursorPos(&mut q);
        }
        (q.x, q.y)
    };
    let before = cursor();
    for (verb, text) in [
        (Verb::Type, "测试 42"),
        (Verb::Key, "left"),
        (Verb::Click, ""),
        (Verb::Right, ""),
        (Verb::Double, ""),
        (Verb::Scroll, "down"),
        (Verb::Drag, ""),
    ] {
        ensure!(!platform::in_front(&w), "fixture unexpectedly activated");
        platform::perform(&Input {
            step: Step::new(verb, text),
            window: Some(w.clone()),
            owner: w.pid,
            system: false,
            cancel: Cancel::default(),
            speed: 2,
            start: Some(point(45., 42.)),
            end: (verb == Verb::Drag).then_some(point(211., 115.)),
        })?;
    }
    println!("Physical cursor unchanged {}", before == cursor());
    // SAFETY: Request closure of the owned fixture window only.
    unsafe {
        PostMessageW(w.id as HWND, WM_CLOSE, 0, 0);
    }
    let events = out.lines().collect::<std::io::Result<Vec<_>>>()?;
    ensure!(child.wait()?.success(), "fixture failed");
    for name in [
        "unicode", "left-key", "down", "double", "right", "wheel", "drag", "up",
    ] {
        let received = events
            .iter()
            .filter(|s| s.ends_with(&format!("received {name}")))
            .count();
        println!("{name} {received}");
        ensure!(received > 0, "missing event {name}");
    }
    Ok(())
}

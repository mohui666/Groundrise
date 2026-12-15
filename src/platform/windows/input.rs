use super::{active, all_windows, class_name, focus, is_private, pid};
use crate::{
    core::{
        actions::{HANDOFF, KeyChord, Verb},
        geometry::Point,
    },
    platform::{Input, TAG, portable},
};
use anyhow::{Context, Result, bail, ensure};
use std::mem::size_of;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ScreenToClient,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn post(hwnd: HWND, msg: u32, w: usize, l: isize) -> Result<()> {
    // SAFETY: Each caller uses a scalar-only window message; no buffers,
    // references or owned objects cross the process boundary.
    let sent = unsafe { PostMessageW(hwnd, msg, w, l) };
    ensure!(sent != 0, "目标窗口没有接收这次输入。");
    Ok(())
}
fn send(events: &[INPUT]) -> Result<()> {
    // SAFETY: INPUTs have the matching union discriminant and are borrowed
    // synchronously. sizeof(INPUT) includes the target's pointer alignment.
    let n = unsafe {
        SendInput(
            events.len() as u32,
            events.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    ensure!(n as usize == events.len(), "目标窗口拒绝了系统输入。");
    Ok(())
}
fn keyboard_event(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: TAG as usize,
            },
        },
    }
}
fn vk(code: u16) -> Result<u16> {
    if let Some(ch) = portable::printable(code) {
        // SAFETY: VkKeyScanW accepts one UTF-16 code unit and returns
        // a negative result when the current layout has no mapping.
        let raw = unsafe { VkKeyScanW(u16::from(ch)) };
        ensure!(raw != -1, "当前键盘布局不支持这个按键。");
        return Ok((raw & 255) as u16);
    }
    if let Some(n) = portable::function_key(code) {
        return Ok(VK_F1 + n - 1);
    }
    Ok(match code {
        36 => VK_RETURN,
        48 => VK_TAB,
        51 => VK_BACK,
        53 => VK_ESCAPE,
        55 => VK_LWIN,
        115 => VK_HOME,
        116 => VK_PRIOR,
        117 => VK_DELETE,
        119 => VK_END,
        121 => VK_NEXT,
        123 => VK_LEFT,
        124 => VK_RIGHT,
        125 => VK_DOWN,
        126 => VK_UP,
        _ => bail!("这个按键不受支持。"),
    })
}
fn chord(target: Option<HWND>, key: KeyChord) -> Result<()> {
    let primary = vk(key.code)?;
    let mut keys = vec![];
    for (bit, code) in [
        (20, VK_LWIN),
        (18, VK_CONTROL),
        (19, VK_MENU),
        (17, VK_SHIFT),
    ] {
        if key.flags & (1 << bit) != 0 {
            keys.push(code)
        }
    }
    if let Some(hwnd) = target {
        let name = class_name(hwnd);
        if key.flags == 1 << 18
            && primary == VK_A
            && (name == "edit" || name.starts_with("richedit"))
        {
            return post(hwnd, 0x00b1, 0, -1); // EM_SETSEL
        }
    }
    keys.push(primary);
    let mut events = Vec::with_capacity(2 * keys.len());
    for (v, up) in keys
        .iter()
        .copied()
        .map(|k| (k, false))
        .chain(keys.iter().copied().rev().map(|k| (k, true)))
    {
        let extended = matches!(
            v,
            VK_HOME
                | VK_PRIOR
                | VK_DELETE
                | VK_END
                | VK_NEXT
                | VK_LEFT
                | VK_RIGHT
                | VK_DOWN
                | VK_UP
                | VK_LWIN
        );
        if let Some(hwnd) = target {
            // SAFETY: Converts one known virtual key into its scan code.
            let scan = unsafe { MapVirtualKeyW(v.into(), MAPVK_VK_TO_VSC) };
            let l = 1 | (scan << 16) | ((extended as u32) << 24) | if up { 0xc0000000 } else { 0 };
            post(
                hwnd,
                if up { WM_KEYUP } else { WM_KEYDOWN },
                v as usize,
                l as isize,
            )?;
        } else {
            let flags =
                (u32::from(extended) * KEYEVENTF_EXTENDEDKEY) | (u32::from(up) * KEYEVENTF_KEYUP);
            events.push(keyboard_event(v, 0, flags));
        }
    }
    if !events.is_empty() {
        send(&events)?
    }
    Ok(())
}
fn keyboard(task: &Input) -> Result<()> {
    let hwnd = task.window.as_ref().map_or_else(active, |w| w.id as HWND);
    let owner = pid(hwnd);
    ensure!(
        owner != 0
            && owner as u32 != std::process::id()
            && (task.owner == 0 || task.owner == owner),
        "请先切换到目标窗口。"
    );
    let direct = (hwnd != active() && !task.system).then(|| focus(hwnd));
    if task.step.action == Verb::Key {
        return chord(direct, KeyChord::parse(&task.step.text)?);
    }
    let mut chunk = Vec::with_capacity(70);
    for (i, ch) in task.step.text.chars().enumerate() {
        task.check()?;
        if i % 32 == 0 {
            ensure!(pid(hwnd) == owner, "原窗口不可用。");
        }
        let ch = if ch == '\n' { '\r' } else { ch };
        for unit in ch.encode_utf16(&mut [0; 2]).iter().copied() {
            if let Some(target) = direct {
                post(target, WM_CHAR, unit as usize, 1)?;
            } else {
                chunk.push(keyboard_event(0, unit, KEYEVENTF_UNICODE));
                chunk.push(keyboard_event(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
        if chunk.len() >= 64 {
            ensure!(hwnd == active(), "输入焦点已切换。");
            send(&chunk)?;
            chunk.clear();
            task.delay([23, 10, 4]);
        }
    }
    if !chunk.is_empty() {
        ensure!(hwnd == active(), "输入焦点已切换。");
        send(&chunk)?;
    }
    Ok(())
}
fn point(p: Point) -> POINT {
    POINT {
        x: p.x.floor() as i32,
        y: p.y.floor() as i32,
    }
}
fn relative(hwnd: HWND, p: Point) -> Result<POINT> {
    let mut pt = point(p);
    // SAFETY: pt is a local initialized POINT and the call is synchronous.
    let converted = unsafe { ScreenToClient(hwnd, &mut pt) };
    ensure!(converted != 0, "无法定位这个窗口。");
    Ok(pt)
}
fn packed(p: POINT) -> isize {
    (((p.y as u32 & 65535) << 16) | (p.x as u32 & 65535)) as isize
}
fn target(task: &Input, p: Point) -> Result<HWND> {
    let mut id = if let Some(w) = &task.window {
        w.id as HWND
    } else {
        all_windows()
            .into_iter()
            .find(|w| w.bounds.contains(p))
            .context("目标位置没有可操作的窗口。")?
            .id as HWND
    };
    for _ in 0..16 {
        let pt = relative(id, p)?;
        // SAFETY: Uses only handles and client-relative coordinates.
        let child = unsafe {
            ChildWindowFromPointEx(
                id,
                pt,
                CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT,
            )
        };
        if child.is_null() || child == id {
            break;
        }
        id = child;
    }
    Ok(id)
}
fn system_mouse(flags: u32, data: i32, p: Point) -> Result<()> {
    let mut event = MOUSEINPUT {
        dwFlags: flags,
        mouseData: data as u32,
        dwExtraInfo: TAG as usize,
        ..Default::default()
    };
    if flags == MOUSEEVENTF_MOVE {
        // SAFETY: Query virtual display bounds to include negative origins.
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        event.dx = ((p.x - x as f64) * 65535. / (w - 1).max(1) as f64)
            .round()
            .clamp(0., 65535.) as i32;
        event.dy = ((p.y - y as f64) * 65535. / (h - 1).max(1) as f64)
            .round()
            .clamp(0., 65535.) as i32;
        event.dwFlags |= MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    }
    send(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: event },
    }])
}
fn pointer(task: &Input) -> Result<()> {
    let start = task.point()?;
    let id = if task.system {
        None
    } else {
        Some(target(task, start)?)
    };
    let motion = |p, held: bool| match id {
        Some(h) => post(h, WM_MOUSEMOVE, usize::from(held), packed(relative(h, p)?)),
        None => system_mouse(MOUSEEVENTF_MOVE, 0, p),
    };
    motion(start, false)?;
    if task.step.action == Verb::Move {
        return Ok(());
    }
    if task.step.action == Verb::Scroll {
        let (x, y) = task.scroll(120);
        for _ in 0..4 {
            task.check()?;
            let delta = if x != 0 { -x } else { y };
            if let Some(h) = id {
                post(
                    h,
                    if x != 0 {
                        WM_MOUSEHWHEEL
                    } else {
                        WM_MOUSEWHEEL
                    },
                    (delta as u16 as usize) << 16,
                    packed(point(start)),
                )?
            } else {
                system_mouse(
                    if x != 0 {
                        MOUSEEVENTF_HWHEEL
                    } else {
                        MOUSEEVENTF_WHEEL
                    },
                    delta,
                    start,
                )?
            }
            task.delay([28, 13, 7]);
        }
        return Ok(());
    }
    let right = task.right();
    for n in 0..if task.double() { 2 } else { 1 } {
        task.check()?;
        if let Some(h) = id {
            let msg = if right {
                WM_RBUTTONDOWN
            } else if n == 1 {
                WM_LBUTTONDBLCLK
            } else {
                WM_LBUTTONDOWN
            };
            post(
                h,
                msg,
                if right { 2 } else { 1 },
                packed(relative(h, start)?),
            )?;
        } else {
            system_mouse(
                if right {
                    MOUSEEVENTF_RIGHTDOWN
                } else {
                    MOUSEEVENTF_LEFTDOWN
                },
                0,
                start,
            )?;
        }
        let mut last = start;
        let moved = (|| -> Result<()> {
            if task.step.action == Verb::Drag
                && let Some(end) = task.end
            {
                for i in 1..=16 {
                    task.check()?;
                    last = start.towards(end, f64::from(i) / 16.);
                    motion(last, true)?;
                    task.delay([18, 9, 5]);
                }
            } else {
                task.delay([25, 12, 6]);
            }
            Ok(())
        })();
        // A cancelled drag must always release the held button.
        let release = if let Some(h) = id {
            post(
                h,
                if right { WM_RBUTTONUP } else { WM_LBUTTONUP },
                0,
                packed(relative(h, last)?),
            )
        } else {
            system_mouse(
                if right {
                    MOUSEEVENTF_RIGHTUP
                } else {
                    MOUSEEVENTF_LEFTUP
                },
                0,
                last,
            )
        };
        moved?;
        release?;
        if n == 0 && task.double() {
            task.delay([77, 46, 28]);
        }
    }
    Ok(())
}
pub fn perform(task: &Input) -> Result<()> {
    task.verify()?;
    ensure!(!is_private(task.window.as_ref()), HANDOFF);
    task.check()?;
    if task.mouse() {
        pointer(task)
    } else {
        keyboard(task)
    }
}

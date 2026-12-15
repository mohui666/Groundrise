//! Win32 adapters. Coordinates use the DPI-aware screen pixel space shared
//! with GDI. The UI converts to logical units at the rendering boundary.
use super::{Rect, Shortcut, Window};
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_SPACE},
        WindowsAndMessaging::*,
    },
};
mod input;
mod screen;
pub use input::perform;
pub use screen::{capture, recognize};

fn pid(hwnd: HWND) -> i32 {
    let mut id = 0;
    // SAFETY: Valid writable process-id out pointer. Invalid HWND yields 0.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut id);
    }
    id as i32
}
fn bounds(hwnd: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: r is a writable RECT; failed queries are not used.
    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return None;
    }
    Some(Rect::new(
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right - r.left),
        f64::from(r.bottom - r.top),
    ))
}
fn describe(hwnd: HWND) -> Option<Window> {
    let id = pid(hwnd);
    if id == 0 || id as u32 == std::process::id() {
        return None;
    }
    let mut text = [0u16; 384];
    // SAFETY: The title buffer and length refer to the same array.
    // These USER32 queries accept HWNDs even if a window has gone away.
    let n = unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32)
    };
    let bounds = bounds(hwnd)?;
    if bounds.w < 2. || bounds.h < 2. {
        return None;
    }
    Some(Window {
        id: hwnd as u64,
        pid: id,
        title: String::from_utf16_lossy(&text[..n.max(0) as usize]),
        bounds,
    })
}
unsafe extern "system" fn collect(hwnd: HWND, ctx: LPARAM) -> i32 {
    if let Some(w) = describe(hwnd) {
        // SAFETY: EnumWindows synchronously uses the unique Vec pointer
        // supplied by all_windows. No aliases are accessed during the call.
        unsafe {
            (*(ctx as *mut Vec<Window>)).push(w);
        }
    }
    1
}
fn all_windows() -> Vec<Window> {
    let mut out = Vec::<Window>::new();
    // SAFETY: out and callback live until synchronous enumeration returns.
    unsafe {
        EnumWindows(Some(collect), std::ptr::from_mut(&mut out) as LPARAM);
    }
    out
}
pub fn windows() -> Vec<Window> {
    all_windows()
        .into_iter()
        .filter(|w| !w.title.trim().is_empty() && w.bounds.w > 115. && w.bounds.h > 64.)
        .collect()
}
fn active() -> HWND {
    // SAFETY: No arguments. Null is handled by downstream queries.
    unsafe { GetForegroundWindow() }
}
pub fn front_window() -> Option<Window> {
    describe(active())
}
pub fn foreground() -> i32 {
    pid(active())
}
pub fn in_front(w: &Window) -> bool {
    active() as u64 == w.id && foreground() == w.pid && bounds(w.id as HWND) == Some(w.bounds)
}
pub fn restore_focus(w: &Window) {
    if foreground() as u32 == std::process::id() && pid(w.id as HWND) == w.pid {
        // SAFETY: The target HWND was just matched against its owning pid.
        unsafe {
            SetForegroundWindow(w.id as HWND);
        }
    }
}
/// Some display drivers report a running compositor but reject the actual
/// blur region required by a transparent OpenGL window. Test the same setup
/// as winit on our window before creating any desktop-sized guide surface.
pub fn overlay_available(id: isize) -> bool {
    use windows_sys::Win32::Graphics::{
        Dwm::{
            DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow,
            DwmIsCompositionEnabled,
        },
        Gdi::{CreateRectRgn, DeleteObject},
    };
    if pid(id as HWND) as u32 != std::process::id() {
        return false;
    }
    let mut enabled = 0;
    // SAFETY: id belongs to this process. The borrowed HRGN stays live until DWM returns.
    unsafe {
        if DwmIsCompositionEnabled(&mut enabled) < 0 || enabled == 0 {
            return false;
        }
        let region = CreateRectRgn(0, 0, -1, -1);
        if region.is_null() {
            return false;
        }
        let probe = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: 1,
            hRgnBlur: region,
            fTransitionOnMaximized: 0,
        };
        let status = DwmEnableBlurBehindWindow(id as HWND, &probe);
        DeleteObject(region);
        status >= 0
    }
}
pub fn exclude_capture(id: isize) {
    if pid(id as HWND) as u32 == std::process::id() {
        // SAFETY: Only our own top-level UI windows are marked.
        unsafe {
            SetWindowDisplayAffinity(id as HWND, WDA_EXCLUDEFROMCAPTURE);
        }
    }
}
pub fn display() -> Rect {
    // SAFETY: Read-only system metrics.
    unsafe {
        Rect::new(
            0.,
            0.,
            GetSystemMetrics(SM_CXSCREEN).into(),
            GetSystemMetrics(SM_CYSCREEN).into(),
        )
    }
}
pub fn trusted() -> bool {
    !active().is_null()
}
pub fn shortcuts() -> Shortcut {
    // SAFETY: Query only the explicit user-facing hotkeys.
    let down = |vk| unsafe { GetAsyncKeyState(i32::from(vk)) < 0 };
    Shortcut {
        escape: down(VK_ESCAPE),
        toggle: down(VK_CONTROL) && down(VK_SPACE),
    }
}
fn focus(parent: HWND) -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: USER32 fills a correctly sized GUITHREADINFO. The returned
    // focus must belong to this top-level window, even on a shared thread.
    unsafe {
        let id = GetWindowThreadProcessId(parent, null_mut());
        if id != 0
            && GetGUIThreadInfo(id, &mut info) != 0
            && !info.hwndFocus.is_null()
            && (info.hwndFocus == parent || IsChild(parent, info.hwndFocus) != 0)
        {
            return info.hwndFocus;
        }
    }
    parent
}
fn class_name(hwnd: HWND) -> String {
    let mut buf = [0; 96];
    // SAFETY: Allocation matches the name buffer length in UTF-16 units.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize]).to_ascii_lowercase()
}
pub fn is_private(window: Option<&Window>) -> bool {
    let hwnd = window.map_or_else(active, |w| w.id as HWND);
    if hwnd.is_null() {
        return false;
    }
    let field = focus(hwnd);
    let class = class_name(field);
    // SAFETY: Read only the style bits of a focused native edit.
    let style = unsafe { GetWindowLongW(field, GWL_STYLE) };
    if (class == "edit" || class.starts_with("richedit")) && style & ES_PASSWORD != 0 {
        return true;
    }
    hwnd == active() && protected_focus(pid(hwnd))
}
fn protected_focus(expected: i32) -> bool {
    use ::windows::Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::Accessibility::{CUIAutomation, IUIAutomation},
    };
    use crossbeam_channel::{Sender, bounded};
    use std::{sync::OnceLock, thread, time::Duration};
    type Request = (i32, Sender<bool>);
    static LOOKUP: OnceLock<Sender<Request>> = OnceLock::new();
    let tx = LOOKUP.get_or_init(|| {
        let (send, rx) = bounded::<Request>(2);
        let _worker = thread::Builder::new().name("gr-uia".into()).spawn(move || {
            // SAFETY: All COM creation, inspection and destruction occurs
            // within this worker's initialized apartment. No value is read.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                let automation: ::windows::core::Result<IUIAutomation> =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
                if let Ok(api) = automation {
                    for (pid, reply) in rx {
                        let private = api.GetFocusedElement().is_ok_and(|e| {
                            e.CurrentProcessId().ok() == Some(pid)
                                && e.CurrentIsPassword().is_ok_and(|v| v.as_bool())
                        });
                        let _sent = reply.send(private);
                    }
                }
                CoUninitialize()
            }
        });
        send
    });
    let (reply, rx) = bounded(1);
    if tx.try_send((expected, reply)).is_err() {
        return false;
    }
    rx.recv_timeout(Duration::from_millis(80)).unwrap_or(false)
}

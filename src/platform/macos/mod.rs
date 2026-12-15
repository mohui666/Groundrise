use super::{Input, Rect, Window};
use anyhow::{Result, ensure};
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGDisplayBounds, CGMainDisplayID, CGWindowListCopyWindowInfo, CGWindowListOption,
};
mod ax;
mod input;
pub use input::perform;

pub fn display() -> Rect {
    let r = CGDisplayBounds(CGMainDisplayID());
    Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}
type Dictionary = CFDictionary<CFString, CFType>;
fn number(d: &Dictionary, key: &str) -> Option<f64> {
    d.get(&CFString::from_str(key))?
        .downcast::<CFNumber>()
        .ok()?
        .as_f64()
}
fn string(d: &Dictionary, key: &str) -> String {
    d.get(&CFString::from_str(key))
        .and_then(|v| v.downcast::<CFString>().ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn parse(w: CFRetained<Dictionary>) -> Option<Window> {
    if number(&w, "kCGWindowLayer")? != 0. {
        return None;
    }
    let id = number(&w, "kCGWindowNumber")? as u64;
    let pid = number(&w, "kCGWindowOwnerPID")? as i32;
    if pid < 1 || pid as u32 == std::process::id() {
        return None;
    }
    let b = w
        .get(&CFString::from_str("kCGWindowBounds"))?
        .downcast::<CFDictionary>()
        .ok()?;
    // SAFETY: CGWindowBounds is a CGRect dictionary with CFString keys and CFNumber values.
    let b: CFRetained<Dictionary> = unsafe { CFRetained::cast_unchecked(b) };
    let bounds = Rect::new(
        number(&b, "X")?,
        number(&b, "Y")?,
        number(&b, "Width")?,
        number(&b, "Height")?,
    );
    if bounds.w < 12. || bounds.h < 12. {
        return None;
    }
    let mut title = string(&w, "kCGWindowOwnerName");
    let name = string(&w, "kCGWindowName");
    if !name.is_empty() {
        title.push_str(" · ");
        title.push_str(&name);
    }
    Some(Window {
        id,
        pid,
        title,
        bounds,
    })
}
fn visible() -> Vec<Window> {
    let flags = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(flags, 0) else {
        return vec![];
    };
    // SAFETY: CGWindowListCopyWindowInfo returns a retained array of CFString-keyed
    // dictionaries. Values in each dictionary are dynamically checked above.
    let items: CFRetained<CFArray<Dictionary>> = unsafe { CFRetained::cast_unchecked(list) };
    items.iter().filter_map(parse).collect()
}
pub fn windows() -> Vec<Window> {
    visible()
        .into_iter()
        .filter(|w| w.bounds.w > 160. && w.bounds.h > 100.)
        .collect()
}
pub fn foreground() -> i32 {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map_or(0, |app| app.processIdentifier())
}
pub fn in_front(w: &Window) -> bool {
    foreground() == w.pid
        && windows()
            .iter()
            .find(|item| item.pid == w.pid)
            .is_some_and(|item| item.id == w.id && item.bounds == w.bounds)
}
pub fn trusted() -> bool {
    // SAFETY: Query-only AX API, no prompts, pointers or side effects.
    unsafe { objc2_application_services::AXIsProcessTrusted() }
}
pub fn is_private(window: Option<&Window>) -> bool {
    let pid = window.map_or_else(foreground, |w| w.pid);
    pid > 0 && trusted() && ax::focused_private(pid)
}
fn destination(task: &Input) -> Result<i32> {
    task.verify()?;
    ensure!(trusted(), "请在设置中开启辅助功能。");
    let pid = task.window.as_ref().map_or_else(foreground, |w| w.pid);
    ensure!(
        pid > 0 && pid as u32 != std::process::id(),
        "没有可操作的目标窗口。"
    );
    ensure!(
        task.owner == 0 || pid == task.owner,
        "目标应用已切换，请刷新画面。"
    );
    Ok(pid)
}
mod screen;
pub use screen::{capture, recognize};
mod audio;
pub use audio::{Mic, allowed, microphone};

//! Accessibility access is deliberately limited to control metadata, focus,
//! actions and scrollbars. In particular, never read a field's contents.
use super::Window;
use crate::core::{
    actions::{self, Verb},
    geometry::Point,
};
use anyhow::{Result, bail, ensure};
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFBoolean, CFNumber, CFRetained, CFString, CFType, CGPoint, CGSize};
use std::ptr::{self, NonNull};
type Element = CFRetained<AXUIElement>;
fn root(pid: i32) -> Element {
    // SAFETY: Caller has resolved a positive process identifier. The retained
    // application reference lives through use and has a bounded IPC timeout.
    unsafe {
        let app = AXUIElement::new_application(pid);
        app.set_messaging_timeout(0.15);
        app
    }
}
fn attr(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut out = ptr::null();
    // SAFETY: The out slot is valid for the call. A successful Copy transfers
    // a single owning CF reference and downcasts check its dynamic type.
    unsafe {
        if element.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut out))
            != AXError::Success
        {
            return None;
        }
        Some(CFRetained::from_raw(NonNull::new(out.cast_mut())?))
    }
}
fn related(e: &AXUIElement, key: &str) -> Option<Element> {
    attr(e, key)?.downcast().ok()
}
fn label(e: &AXUIElement, key: &str) -> String {
    attr(e, key)
        .and_then(|v| v.downcast::<CFString>().ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn role(e: &AXUIElement) -> String {
    label(e, "AXRole")
}
fn secure(e: &AXUIElement) -> bool {
    let role = role(e);
    if !matches!(
        role.as_str(),
        "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSecureTextField"
    ) {
        return false;
    }
    let labels = [
        "AXTitle",
        "AXDescription",
        "AXPlaceholderValue",
        "AXHelp",
        "AXIdentifier",
    ]
    .map(|k| label(e, k));
    actions::protected(&role, &label(e, "AXSubrole"), &labels)
}
pub fn focused_private(pid: i32) -> bool {
    related(&root(pid), "AXFocusedUIElement").is_some_and(|v| secure(&v))
}
pub fn key_window(w: &Window) -> bool {
    let app = root(w.pid);
    let geometry = || {
        let window = related(&app, "AXFocusedWindow").or_else(|| related(&app, "AXMainWindow"))?;
        let pos = attr(&window, "AXPosition")?.downcast::<AXValue>().ok()?;
        let size = attr(&window, "AXSize")?.downcast::<AXValue>().ok()?;
        let mut point = CGPoint::default();
        let mut extent = CGSize::default();
        // SAFETY: The output storage matches the exact requested AXValueType.
        unsafe {
            if !pos.value(AXValueType::CGPoint, NonNull::from(&mut point).cast())
                || !size.value(AXValueType::CGSize, NonNull::from(&mut extent).cast())
            {
                return None;
            }
        }
        let b = w.bounds;
        if (point.x - b.x).abs() > 3.
            || (point.y - b.y).abs() > 3.
            || (extent.width - b.w).abs() > 3.
            || (extent.height - b.h).abs() > 3.
        {
            return Some(false);
        }
        let candidates = super::windows()
            .into_iter()
            .filter(|v| v.pid == w.pid && v.bounds == w.bounds)
            .collect::<Vec<_>>();
        if candidates.len() < 2 {
            return Some(true);
        }
        let title = label(&window, "AXTitle");
        Some(
            !title.is_empty()
                && candidates
                    .iter()
                    .filter(|v| v.title.ends_with(&title))
                    .map(|v| v.id)
                    .eq([w.id]),
        )
    };
    geometry().unwrap_or_else(|| {
        super::windows()
            .into_iter()
            .filter(|v| v.pid == w.pid)
            .map(|v| v.id)
            .eq([w.id])
    })
}
pub fn at(pid: i32, p: Point) -> Option<Element> {
    let mut element = ptr::null();
    // SAFETY: The out pointer is writable and the result is owned on AX success.
    unsafe {
        let app = root(pid);
        if app.copy_element_at_position(p.x as f32, p.y as f32, NonNull::from(&mut element))
            != AXError::Success
        {
            return None;
        }
        let el = CFRetained::from_raw(NonNull::new(element.cast_mut())?);
        let mut owner = 0;
        if el.pid(NonNull::from(&mut owner)) == AXError::Success && owner == pid {
            Some(el)
        } else {
            None
        }
    }
}
fn action(e: &AXUIElement, name: &str) -> Result<bool> {
    // SAFETY: e is a retained AX reference and the temporary CFString is
    // borrowed synchronously. A timeout is ambiguous, never double-dispatch.
    let result = unsafe {
        e.set_messaging_timeout(0.35);
        e.perform_action(&CFString::from_str(name))
    };
    match result {
        AXError::Success => Ok(true),
        AXError::CannotComplete => bail!("辅助功能尚未返回结果，请观察新画面。"),
        _ => Ok(false),
    }
}
fn set(e: &AXUIElement, name: &str, value: &CFType) -> Result<bool> {
    // SAFETY: Retained values match AXFocused (boolean) and AXValue on a
    // scrollbar (number). The native operation does not outlive the inputs.
    let result = unsafe { e.set_attribute_value(&CFString::from_str(name), value) };
    ensure!(
        result != AXError::CannotComplete,
        "控件结果未确认，请刷新画面。"
    );
    Ok(result == AXError::Success)
}
pub fn press(e: &AXUIElement, verb: Verb, direction: &str) -> Result<bool> {
    ensure!(!secure(e), actions::HANDOFF);
    let kind = role(e);
    match verb {
        Verb::Click => {
            if matches!(kind.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox")
                && set(e, "AXFocused", CFBoolean::new(true))?
            {
                return Ok(true);
            }
            if action(e, "AXPress")? {
                return Ok(true);
            }
            if matches!(kind.as_str(), "AXStaticText" | "AXImage")
                && let Some(parent) = related(e, "AXParent")
                && matches!(
                    role(&parent).as_str(),
                    "AXButton" | "AXCheckBox" | "AXRadioButton" | "AXLink"
                )
            {
                return action(&parent, "AXPress");
            }
        }
        Verb::Right
            if !matches!(
                kind.as_str(),
                "AXGroup" | "AXWindow" | "AXApplication" | "AXScrollArea"
            ) =>
        {
            return action(e, "AXShowMenu");
        }
        Verb::Double if matches!(kind.as_str(), "AXRow" | "AXCell" | "AXIcon" | "AXLink") => {
            return action(e, "AXOpen");
        }
        Verb::Scroll => {
            let mut next = Some(e.retain());
            for _ in 0..9 {
                let Some(current) = next else { break };
                let role = role(&current);
                if role == "AXWindow" {
                    break;
                }
                if role == "AXScrollArea" {
                    let name = if matches!(direction, "up" | "down") {
                        "AXVerticalScrollBar"
                    } else {
                        "AXHorizontalScrollBar"
                    };
                    if let Some(bar) = related(&current, name)
                        && let Some(value) = attr(&bar, "AXValue")
                            .and_then(|a| a.downcast::<CFNumber>().ok())
                            .and_then(|a| a.as_f64())
                    {
                        let d = if matches!(direction, "down" | "right") {
                            0.15
                        } else {
                            -0.15
                        };
                        if set(
                            &bar,
                            "AXValue",
                            &CFNumber::new_f64((value + d).clamp(0., 1.)),
                        )? {
                            return Ok(true);
                        }
                    }
                }
                next = related(&current, "AXParent");
            }
        }
        _ => {}
    }
    Ok(false)
}
use objc2_core_foundation::Type;
pub fn check(e: &AXUIElement) -> Result<()> {
    ensure!(!secure(e), actions::HANDOFF);
    Ok(())
}

/// AppKit can deliver a command chord to an inactive window without running
/// its menu action. Select via the focused text control's range when available.
pub fn select_all(pid: i32) -> Result<bool> {
    use objc2_core_foundation::CFRange;
    let Some(e) = related(&root(pid), "AXFocusedUIElement") else {
        return Ok(false);
    };
    if !matches!(
        role(&e).as_str(),
        "AXTextField" | "AXTextArea" | "AXComboBox"
    ) {
        return Ok(false);
    }
    check(&e)?;
    let Some(n) = attr(&e, "AXNumberOfCharacters")
        .and_then(|v| v.downcast::<CFNumber>().ok())
        .and_then(|n| n.as_isize())
    else {
        return Ok(false);
    };
    if n < 0 {
        return Ok(false);
    }
    let mut range = CFRange::new(0, n);
    // SAFETY: The stack value matches AXValueType::CFRange and is copied by AX.
    let Some(v) = (unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&mut range).cast()) })
    else {
        return Ok(false);
    };
    set(&e, "AXSelectedTextRange", &v)
}

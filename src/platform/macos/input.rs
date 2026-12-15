use super::{Input, Window, ax, destination, display, visible};
use crate::{
    core::{
        actions::{HANDOFF, KeyChord, Verb},
        geometry::Point,
    },
    platform::TAG,
};
use anyhow::{Context, Result, ensure};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent as Event, CGEventField as Field, CGEventFlags, CGEventSource, CGEventSourceStateID,
    CGEventTapLocation, CGEventType as Kind, CGMouseButton, CGScrollEventUnit,
};
use objc2_foundation::NSProcessInfo;

fn post(event: &Event, pid: Option<i32>) {
    Event::set_integer_value_field(Some(event), Field::EventSourceUserData, TAG);
    match pid {
        Some(pid) => Event::post_to_pid(pid, Some(event)),
        None => Event::post(CGEventTapLocation::HIDEventTap, Some(event)),
    }
}
fn key(
    source: &CGEventSource,
    pid: i32,
    code: u16,
    flags: u64,
    text: Option<&[u16]>,
) -> Result<()> {
    for down in [true, false] {
        let e =
            Event::new_keyboard_event(Some(source), code, down).context("无法创建按键事件。")?;
        // CGEvent inherits prior chord modifiers. Never apply them to literal Unicode.
        Event::set_flags(Some(&e), CGEventFlags(flags));
        if let Some(chars) = text {
            // SAFETY: chars is contiguous UTF-16, borrowed only during this call.
            unsafe {
                Event::keyboard_set_unicode_string(Some(&e), chars.len() as _, chars.as_ptr());
            }
        }
        post(&e, Some(pid));
    }
    Ok(())
}
fn keyboard(task: &Input, pid: i32, source: &CGEventSource) -> Result<()> {
    if let Some(w) = &task.window {
        ensure!(ax::key_window(w), "所选窗口没有键盘焦点。");
    }
    if task.step.action == Verb::Key {
        let k = KeyChord::parse(&task.step.text)?;
        if k.code == 0
            && k.flags == 1 << 20
            && task.window.is_some()
            && super::foreground() != pid
            && ax::select_all(pid)?
        {
            return Ok(());
        }
        return key(source, pid, k.code, k.flags, None);
    }
    let mut chars = task.step.text.chars().peekable();
    let size = [1, 4, 10][task.speed.min(2)];
    while chars.peek().is_some() {
        task.check()?;
        ensure!(
            task.window
                .as_ref()
                .map_or_else(|| super::foreground() == pid, ax::key_window),
            "输入窗口已变化。"
        );
        ensure!(!ax::focused_private(pid), HANDOFF);
        let part = chars.by_ref().take(size).collect::<String>();
        let data = part.encode_utf16().collect::<Vec<_>>();
        key(source, pid, 0, 0, Some(&data))?;
        task.delay([52, 14, 5]);
    }
    Ok(())
}
fn directed(w: &Window, kind: Kind, p: Point, count: usize) -> Result<CFRetained<Event>> {
    ensure!(w.id > 0 && w.bounds.contains(p), "超出所选窗口范围。");
    // NSWindow routing needs its actual window number and a point expressed
    // in window-local coordinates, flipped against the primary display.
    let local = CGPoint::new(p.x - w.bounds.x, display().h - (p.y - w.bounds.y));
    let released = matches!(
        kind,
        Kind::LeftMouseUp | Kind::RightMouseUp | Kind::MouseMoved
    );
    let native=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType(kind.0 as usize),local,NSEventModifierFlags::empty(),NSProcessInfo::processInfo().systemUptime(),
        w.id as isize,None,1,count as isize,if released{0.}else{1.}).context("无法创建窗口事件。")?;
    let e = native.CGEvent().context("所选窗口不支持定向操作。")?;
    Event::new_copy(Some(&e)).context("无法复制窗口事件。")
}
struct Mouse<'a> {
    task: &'a Input,
    source: &'a CGEventSource,
    window: Option<Window>,
}
impl Mouse<'_> {
    fn send(&self, kind: Kind, p: Point, count: usize) -> Result<()> {
        if let Some(w) = &self.window {
            let e = directed(w, kind, p, count)?;
            // An inactive AppKit view may swallow an unmodified first mouse down.
            // Use the background-drag modifier only for that initial event.
            if self.task.step.action == Verb::Drag
                && kind == Kind::LeftMouseDown
                && !super::in_front(w)
            {
                Event::set_flags(Some(&e), CGEventFlags(1 << 20));
            }
            post(&e, Some(w.pid));
        } else {
            let button = if self.task.right() {
                CGMouseButton::Right
            } else {
                CGMouseButton::Left
            };
            let event =
                Event::new_mouse_event(Some(self.source), kind, CGPoint::new(p.x, p.y), button)
                    .context("无法创建鼠标事件。")?;
            Event::set_integer_value_field(Some(&event), Field::MouseEventClickState, count as i64);
            post(&event, None);
        }
        Ok(())
    }
    fn wheel(&self, p: Point) -> Result<()> {
        for amount in [100, 150, 130, 80] {
            self.task.check()?;
            let (dx, dy) = self.task.scroll(amount);
            if let Some(w) = &self.window {
                let event = directed(w, Kind::MouseMoved, p, 0)?;
                Event::set_type(Some(&event), Kind::ScrollWheel);
                for (field, n) in [
                    (Field::ScrollWheelEventIsContinuous, 1),
                    (Field::ScrollWheelEventPointDeltaAxis1, dy),
                    (Field::ScrollWheelEventPointDeltaAxis2, dx),
                    (Field::ScrollWheelEventDeltaAxis1, dy / 10),
                    (Field::ScrollWheelEventDeltaAxis2, dx / 10),
                ] {
                    Event::set_integer_value_field(Some(&event), field, i64::from(n));
                }
                Event::set_double_value_field(
                    Some(&event),
                    Field::ScrollWheelEventFixedPtDeltaAxis1,
                    f64::from(dy) / 10.,
                );
                Event::set_double_value_field(
                    Some(&event),
                    Field::ScrollWheelEventFixedPtDeltaAxis2,
                    f64::from(dx) / 10.,
                );
                post(&event, Some(w.pid));
            } else {
                let event = Event::new_scroll_wheel_event2(
                    Some(self.source),
                    CGScrollEventUnit::Pixel,
                    2,
                    dy,
                    dx,
                    0,
                )
                .context("无法创建滚动事件。")?;
                Event::set_location(Some(&event), CGPoint::new(p.x, p.y));
                post(&event, None);
            }
            self.task.delay([36, 17, 9]);
        }
        Ok(())
    }
    fn glide(&self, p: &mut Point, to: Point, button: crate::platform::Button) -> Result<()> {
        let drag = button == crate::platform::Button::Down;
        let steps = if drag {
            32
        } else {
            (p.distance(to) / 24.).ceil().clamp(4., 22.) as usize
        };
        let start = *p;
        for i in 1..=steps {
            self.task.check()?;
            let t = i as f64 / steps as f64;
            *p = start.towards(to, t * t * (3. - 2. * t));
            self.send(
                if drag {
                    Kind::LeftMouseDragged
                } else {
                    Kind::MouseMoved
                },
                *p,
                usize::from(drag),
            )?;
            self.task.delay(if drag { [26, 14, 9] } else { [16, 8, 4] });
        }
        Ok(())
    }
    fn perform(&self, p: Point) -> Result<()> {
        if self.task.step.action == Verb::Scroll {
            return self.wheel(p);
        }
        if self.window.is_none() {
            let current = Event::new(None).context("没有系统指针。")?;
            let from = Event::location(Some(&current));
            self.glide(
                &mut Point::new(from.x, from.y),
                p,
                crate::platform::Button::Up,
            )?;
        }
        if self.task.step.action == Verb::Move {
            return Ok(());
        }
        let (down, up) = if self.task.right() {
            (Kind::RightMouseDown, Kind::RightMouseUp)
        } else {
            (Kind::LeftMouseDown, Kind::LeftMouseUp)
        };
        for n in 1..=if self.task.double() { 2 } else { 1 } {
            self.task.check()?;
            self.send(down, p, n)?;
            let mut cursor = p;
            let result = if let Some(end) = self.task.end {
                self.task.delay([125, 70, 40]);
                self.glide(&mut cursor, end, crate::platform::Button::Down)
            } else {
                self.task.delay([45, 23, 12]);
                Ok(())
            };
            // Always pair an injected down with an up, including interruption.
            self.send(up, cursor, n)?;
            result?;
            if self.task.double() && n == 1 {
                self.task.delay([90, 50, 37]);
            }
        }
        Ok(())
    }
}

pub fn perform(task: &Input) -> Result<()> {
    objc2::rc::autoreleasepool(|_| {
        let pid = destination(task)?;
        ensure!(!ax::focused_private(pid), HANDOFF);
        let source =
            CGEventSource::new(CGEventSourceStateID::Private).context("无法创建输入设备。")?;
        if !task.mouse() {
            return keyboard(task, pid, &source);
        }
        let p = task.point()?;
        let window = if task.system {
            if let Some(w) = &task.window {
                ensure!(
                    visible()
                        .iter()
                        .find(|v| v.bounds.contains(p))
                        .is_some_and(|v| v.matches(w)),
                    "请将所选窗口移到前台。"
                );
            }
            if let Some(e) = ax::at(pid, p) {
                ax::check(&e)?;
            }
            None
        } else {
            let w = task.window.clone().or_else(|| {
                visible()
                    .into_iter()
                    .find(|w| w.pid == pid && w.bounds.contains(p))
            });
            let valid = task.window.as_ref().is_none_or(ax::key_window);
            if valid && let Some(e) = ax::at(pid, p) {
                task.check()?;
                if ax::press(&e, task.step.action, &task.step.text)? {
                    return Ok(());
                }
            }
            let w = w.context("没有可用的定向窗口。")?;
            ensure!(
                task.end.is_none_or(|end| w.bounds.contains(end)),
                "独立指针只能在同一个窗口内拖动。"
            );
            Some(w)
        };
        Mouse {
            task,
            source: &source,
            window,
        }
        .perform(p)
    })
}

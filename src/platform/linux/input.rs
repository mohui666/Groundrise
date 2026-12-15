use super::{Session, is_private, query, x};
use crate::platform::Button;
use crate::{
    core::{
        actions::{HANDOFF, KeyChord, Verb},
        geometry::Point,
    },
    platform::{Input, Shortcut, portable},
};
use anyhow::{Context, Result, bail, ensure};
use std::time::{SystemTime, UNIX_EPOCH};
use x::{ConnectionExt, EventMask as Mask, KeyButMask as State};
use x11rb::{connection::Connection, protocol::xtest};
fn time() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u32
}

struct Keymap {
    base: u8,
    step: usize,
    symbols: Vec<u32>,
}
impl Keymap {
    fn get(s: &Session) -> Result<Self> {
        let setup = s.conn.setup();
        let base = setup.min_keycode;
        let map = s
            .conn
            .get_keyboard_mapping(base, setup.max_keycode - base + 1)?
            .reply()?;
        Ok(Self {
            base,
            step: usize::from(map.keysyms_per_keycode).max(1),
            symbols: map.keysyms,
        })
    }
    fn key(&self, symbol: u32) -> Result<(u8, bool)> {
        for index in 0..self.step.min(2) {
            if let Some(k) = self
                .symbols
                .chunks_exact(self.step)
                .position(|v| v[index] == symbol)
            {
                return Ok((self.base + k as u8, index == 1));
            }
        }
        bail!("当前键盘布局没有这个按键。")
    }
}
thread_local! {static HOTKEYS:std::cell::RefCell<Option<Keymap>>=const{std::cell::RefCell::new(None)};}
pub fn shortcuts() -> Shortcut {
    query(|s| {
        let keys = s.conn.query_keymap()?.reply()?.keys;
        HOTKEYS.with(|m| {
            let mut cache = m.try_borrow_mut()?;
            if cache.is_none() {
                *cache = Some(Keymap::get(s)?)
            }
            let map = cache.as_ref().context("未检测到键盘。")?;
            let has = |sym| {
                map.key(sym)
                    .is_ok_and(|(k, _)| keys[usize::from(k / 8)] & (1 << (k % 8)) != 0)
            };
            Ok(Shortcut {
                escape: has(0xff1b),
                toggle: has(32) && (has(0xffe3) || has(0xffe4)),
            })
        })
    })
    .unwrap_or_default()
}
fn symbol(code: u16) -> Result<u32> {
    if let Some(ch) = portable::printable(code) {
        return Ok(ch.into());
    }
    if let Some(f) = portable::function_key(code) {
        return Ok(0xffbd + u32::from(f));
    }
    Ok(match code {
        36 => 0xff0d,
        48 => 0xff09,
        51 => 0xff08,
        53 => 0xff1b,
        55 => 0xffeb,
        115 => 0xff50,
        116 => 0xff55,
        117 => 0xffff,
        119 => 0xff57,
        121 => 0xff56,
        123 => 0xff51,
        124 => 0xff53,
        125 => 0xff54,
        126 => 0xff52,
        _ => bail!("按键不受支持。"),
    })
}
impl Session {
    fn fake(&self, kind: u8, key: u8, x: i16, y: i16) -> Result<()> {
        xtest::fake_input(&self.conn, kind, key, 0, self.root, x, y, 0)?.check()?;
        Ok(())
    }
    fn chord(&self, map: &Keymap, window: Option<u32>, sym: u32, flags: u64) -> Result<()> {
        let (key, shift) = map.key(sym)?;
        let flags = flags | if shift { 1 << 17 } else { 0 };
        let mut state = State::default();
        let mut mods = Vec::new();
        for (bit, sym, mask) in [
            (17, 0xffe1, State::SHIFT),
            (18, 0xffe3, State::CONTROL),
            (19, 0xffe9, State::MOD1),
            (20, 0xffeb, State::MOD4),
        ] {
            if flags & (1 << bit) != 0 {
                state |= mask;
                mods.push(map.key(sym)?.0);
            }
        }
        if let Some(event) = window {
            for (response_type, mask) in [
                (x::KEY_PRESS_EVENT, Mask::KEY_PRESS),
                (x::KEY_RELEASE_EVENT, Mask::KEY_RELEASE),
            ] {
                let e = x::KeyPressEvent {
                    response_type,
                    detail: key,
                    sequence: 0,
                    time: time(),
                    root: self.root,
                    event,
                    child: 0,
                    root_x: 0,
                    root_y: 0,
                    event_x: 0,
                    event_y: 0,
                    state,
                    same_screen: true,
                };
                self.conn.send_event(true, event, mask, e)?.check()?;
            }
            return Ok(());
        }
        let mut held = Vec::new();
        let result = (|| -> Result<()> {
            for m in mods {
                self.fake(x::KEY_PRESS_EVENT, m, 0, 0)?;
                held.push(m)
            }
            self.fake(x::KEY_PRESS_EVENT, key, 0, 0)?;
            self.fake(x::KEY_RELEASE_EVENT, key, 0, 0)
        })();
        for m in held.into_iter().rev() {
            let _release = self.fake(x::KEY_RELEASE_EVENT, m, 0, 0);
        }
        result
    }
    fn keyboard(&self, task: &Input) -> Result<()> {
        let map = Keymap::get(self)?;
        let active = self.active()?;
        let direct = task
            .window
            .as_ref()
            .filter(|w| !task.system && w.id != u64::from(active))
            .map(|w| w.id as u32);
        if direct.is_none() {
            let window = self.window(active)?;
            ensure!(
                task.owner == 0 || task.owner == window.pid,
                "目标应用已切换。"
            );
        }
        if task.step.action == Verb::Key {
            let k = KeyChord::parse(&task.step.text)?;
            return self.chord(&map, direct, symbol(k.code)?, k.flags);
        }
        let mut last_check = std::time::Instant::now();
        for (i, ch) in task.step.text.chars().enumerate() {
            task.check()?;
            if direct.is_none() && (i % 16 == 0 || last_check.elapsed().as_millis() > 100) {
                ensure!(active == self.active()?, "输入焦点已切换。");
                last_check = std::time::Instant::now();
            }
            let sym = match ch {
                '\n' | '\r' => 0xff0d,
                '\t' => 0xff09,
                _ => u32::from(ch),
            };
            if map.key(sym).is_ok() {
                self.chord(&map, direct, sym, 0)?;
            } else {
                // Unicode input on GTK/IBus. Never overwrite the clipboard or keymap.
                self.chord(&map, direct, u32::from(b'u'), (1 << 17) | (1 << 18))?;
                for digit in format!("{sym:x}").bytes() {
                    self.chord(&map, direct, digit.into(), 0)?;
                }
                self.chord(&map, direct, 0xff0d, 0)?;
            }
            if i % 8 == 7 {
                task.delay([20, 9, 3]);
            }
        }
        Ok(())
    }
    fn target(&self, task: &Input, p: Point) -> Result<u32> {
        let mut target = if let Some(w) = &task.window {
            w.id as u32
        } else {
            self.clients()?
                .into_iter()
                .find(|w| w.bounds.contains(p))
                .context("没有找到目标窗口。")?
                .id as u32
        };
        for _ in 0..16 {
            let child = self.local(target, p)?.child;
            if child == 0 || child == target {
                break;
            }
            target = child;
        }
        Ok(target)
    }
    fn local(&self, id: u32, p: Point) -> Result<x::TranslateCoordinatesReply> {
        Ok(self
            .conn
            .translate_coordinates(self.root, id, p.x as i16, p.y as i16)?
            .reply()?)
    }
    fn button(&self, target: Option<u32>, p: Point, detail: u8, button: Button) -> Result<()> {
        let down = button == Button::Down;
        let response_type = if down {
            x::BUTTON_PRESS_EVENT
        } else {
            x::BUTTON_RELEASE_EVENT
        };
        if let Some(event) = target {
            let pos = self.local(event, p)?;
            let state = if down {
                State::default()
            } else {
                State::from((1u16 << (detail - 1)) << 8)
            };
            let mask = if down {
                Mask::BUTTON_PRESS
            } else {
                Mask::BUTTON_RELEASE
            };
            let e = x::ButtonPressEvent {
                response_type,
                detail,
                sequence: 0,
                time: time(),
                root: self.root,
                event,
                child: 0,
                root_x: p.x as i16,
                root_y: p.y as i16,
                event_x: pos.dst_x,
                event_y: pos.dst_y,
                state,
                same_screen: true,
            };
            self.conn.send_event(true, event, mask, e)?.check()?;
            Ok(())
        } else {
            self.fake(response_type, detail, 0, 0)
        }
    }
    fn motion(&self, target: Option<u32>, p: Point, button: Button) -> Result<()> {
        let held = button == Button::Down;
        let Some(event) = target else {
            return self.fake(x::MOTION_NOTIFY_EVENT, 0, p.x as i16, p.y as i16);
        };
        let pos = self.local(event, p)?;
        let state = if held {
            State::BUTTON1
        } else {
            State::default()
        };
        let e = x::MotionNotifyEvent {
            response_type: x::MOTION_NOTIFY_EVENT,
            detail: x::Motion::NORMAL,
            sequence: 0,
            time: time(),
            root: self.root,
            event,
            child: 0,
            root_x: p.x as i16,
            root_y: p.y as i16,
            event_x: pos.dst_x,
            event_y: pos.dst_y,
            state,
            same_screen: true,
        };
        self.conn
            .send_event(
                true,
                event,
                Mask::POINTER_MOTION | Mask::BUTTON_MOTION | Mask::BUTTON1_MOTION,
                e,
            )?
            .check()?;
        Ok(())
    }
    fn pointer(&self, task: &Input) -> Result<()> {
        let start = task.point()?;
        let target = if task.system {
            None
        } else {
            Some(self.target(task, start)?)
        };
        self.motion(target, start, Button::Up)?;
        if task.step.action == Verb::Move {
            return Ok(());
        }
        let (button, times) = if task.step.action == Verb::Scroll {
            (
                match task.step.text.as_str() {
                    "up" => 4,
                    "down" => 5,
                    "left" => 6,
                    _ => 7,
                },
                4,
            )
        } else {
            (
                if task.right() { 3 } else { 1 },
                if task.double() { 2 } else { 1 },
            )
        };
        for round in 0..times {
            if round != 0 {
                task.delay([67, 42, 22])
            }
            task.check()?;
            self.button(target, start, button, Button::Down)?;
            let mut last = start;
            let moving = (|| -> Result<()> {
                if let Some(end) = task.end
                    && task.step.action == Verb::Drag
                {
                    for i in 1..=16 {
                        task.check()?;
                        last = start.towards(end, f64::from(i) / 16.);
                        self.motion(target, last, Button::Down)?;
                        task.delay([18, 9, 5]);
                    }
                } else {
                    task.delay([24, 12, 6]);
                }
                Ok(())
            })();
            let release = self.button(target, last, button, Button::Up);
            moving?;
            release?;
        }
        Ok(())
    }
}
pub fn perform(task: &Input) -> Result<()> {
    task.verify()?;
    ensure!(!is_private(task.window.as_ref()), HANDOFF);
    let session = Session::new()?;
    if task.mouse() {
        session.pointer(task)
    } else {
        session.keyboard(task)
    }
}

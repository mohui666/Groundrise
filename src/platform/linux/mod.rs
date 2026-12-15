//! Native X11 client. No shell or window-manager commands are sent on the
//! model's behalf. An XWayland root is not a picture of the Wayland desktop.
use super::{Rect, Window};
use anyhow::{Context, Result, bail, ensure};
use std::cell::RefCell;
use x::ConnectionExt;
use x11rb::{connection::Connection, protocol::xproto as x, rust_connection::RustConnection};

mod access;
mod input;
mod screen;
pub use access::is_private;
pub use input::{perform, shortcuts};
pub use screen::{capture, recognize};

x11rb::atom_manager! {
    Atoms:Cookies{
        _NET_CLIENT_LIST_STACKING,_NET_CLIENT_LIST,_NET_ACTIVE_WINDOW,_NET_WM_NAME,_NET_WM_PID,UTF8_STRING,
        _NET_WM_STATE,_NET_WM_STATE_HIDDEN,
    }
}
struct Session {
    conn: RustConnection,
    root: u32,
    manager: x::Atom,
    atoms: Atoms,
}
thread_local! {static SESSION: RefCell<Option<Session>>=const{RefCell::new(None)};}
fn query<T>(f: impl FnOnce(&Session) -> Result<T>) -> Result<T> {
    SESSION.with(|cell| {
        let mut lock = cell.try_borrow_mut()?;
        if lock.is_none() {
            *lock = Some(Session::new()?)
        }
        let session = lock.as_ref().context("无法连接 X11。")?;
        f(session)
    })
}
pub fn wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
        || (std::env::var_os("XDG_SESSION_TYPE").is_none()
            && std::env::var_os("WAYLAND_DISPLAY").is_some())
}
impl Session {
    fn new() -> Result<Self> {
        if wayland() {
            bail!("请在 X11 桌面会话使用桌面控制。Wayland 可使用练习相册。")
        }
        let (conn, index) = x11rb::connect(None).context("请检查 X11 桌面连接。")?;
        let root = conn
            .setup()
            .roots
            .get(index)
            .context("没有主显示器。")?
            .root;
        let atoms = Atoms::new(&conn)?.reply()?;
        let name = format!("_NET_WM_CM_S{index}");
        let manager = conn.intern_atom(false, name.as_bytes())?.reply()?.atom;
        Ok(Self {
            conn,
            root,
            manager,
            atoms,
        })
    }
    fn list(&self, window: u32, atom: u32) -> Result<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, window, atom, x::AtomEnum::ANY, 0, 8192)?
            .reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }
    fn title(&self, id: u32) -> String {
        for property in [
            self.atoms._NET_WM_NAME,
            x::AtomEnum::WM_NAME.into(),
            x::AtomEnum::WM_CLASS.into(),
        ] {
            if let Ok(req) = self
                .conn
                .get_property(false, id, property, x::AtomEnum::ANY, 0, 160)
                && let Ok(reply) = req.reply()
                && !reply.value.is_empty()
            {
                let s = String::from_utf8_lossy(&reply.value);
                return s
                    .split('\0')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(150)
                    .collect();
            }
        }
        String::new()
    }
    fn bounds(&self, id: u32) -> Result<Rect> {
        let geo = self.conn.get_geometry(id)?;
        let pos = self
            .conn
            .translate_coordinates(id, self.root, 0, 0)?
            .reply()?;
        let g = geo.reply()?;
        Ok(Rect::new(
            pos.dst_x.into(),
            pos.dst_y.into(),
            g.width.into(),
            g.height.into(),
        ))
    }
    fn pid(&self, id: u32) -> i32 {
        self.list(id, self.atoms._NET_WM_PID)
            .ok()
            .and_then(|v| v.first().copied())
            .unwrap_or(0) as i32
    }
    fn window(&self, id: u32) -> Result<Window> {
        ensure!(id > 1 && id != self.root, "没有可操作的目标窗口。");
        let attr = self.conn.get_window_attributes(id)?.reply()?;
        ensure!(
            attr.map_state == x::MapState::VIEWABLE,
            "目标窗口已最小化。"
        );
        let pid = self.pid(id);
        ensure!(pid as u32 != std::process::id(), "请切换到目标应用。");
        let bounds = self.bounds(id)?;
        let title = self.title(id);
        Ok(Window {
            id: id.into(),
            pid,
            title,
            bounds,
        })
    }
    fn clients(&self) -> Result<Vec<Window>> {
        let mut ids = self.list(self.root, self.atoms._NET_CLIENT_LIST_STACKING)?;
        if ids.is_empty() {
            ids = self.list(self.root, self.atoms._NET_CLIENT_LIST)?
        }
        if ids.is_empty() {
            ids = self.conn.query_tree(self.root)?.reply()?.children;
        }
        Ok(ids
            .into_iter()
            .rev()
            .filter_map(|id| self.window(id).ok())
            .filter(|w| w.bounds.w > 12. && w.bounds.h > 12.)
            .collect())
    }
    fn active(&self) -> Result<u32> {
        if let Some(&id) = self.list(self.root, self.atoms._NET_ACTIVE_WINDOW)?.first()
            && id > 1
        {
            return Ok(id);
        }
        Ok(self.conn.get_input_focus()?.reply()?.focus)
    }
}
pub fn display() -> Rect {
    query(|s| s.bounds(s.root)).unwrap_or(Rect::new(0., 0., 1280., 720.))
}
/// A transparent full-screen X window is an opaque black rectangle when
/// there is no compositor. The practice album can draw guides in its own
/// window instead, which also works without global coordinates on Wayland.
pub fn overlay_available() -> bool {
    query(|s| Ok(s.conn.get_selection_owner(s.manager)?.reply()?.owner != 0)).unwrap_or(false)
}
pub fn trusted() -> bool {
    query(|_| Ok(())).is_ok()
}
pub fn windows() -> Vec<Window> {
    query(Session::clients)
        .unwrap_or_default()
        .into_iter()
        .filter(|w| w.bounds.w > 115. && w.bounds.h > 64.)
        .collect()
}
pub fn front_window() -> Option<Window> {
    query(|s| s.window(s.active()?)).ok()
}
pub fn foreground() -> i32 {
    query(|s| Ok(s.pid(s.active()?))).unwrap_or(0)
}
pub fn in_front(w: &Window) -> bool {
    query(|s| Ok(s.active()? as u64 == w.id && s.bounds(w.id as u32)? == w.bounds)).unwrap_or(false)
}
/// Return focus to the app that was active immediately before the command bar.
pub fn restore_focus(target: &Window) {
    let _result = query(|s| {
        let id = u32::try_from(target.id)?;
        if s.pid(s.active()?) as u32 != std::process::id() || !s.window(id)?.matches(target) {
            return Ok(());
        }
        let event = x::ClientMessageEvent::new(32, id, s.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
        s.conn
            .send_event(
                false,
                s.root,
                x::EventMask::SUBSTRUCTURE_NOTIFY | x::EventMask::SUBSTRUCTURE_REDIRECT,
                event,
            )?
            .check()?;
        Ok(())
    });
}

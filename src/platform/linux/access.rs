//! Optional AT-SPI privacy hint. Inspect the focused role, never its value.
//! Keep every GLib reference on one dedicated query thread. Other desktop
//! environments can run without the AT-SPI shared library.
use super::{Window, foreground};
use crossbeam_channel::{Sender, bounded};
use libloading::Library;
use std::{
    ffi::{c_int, c_void},
    ptr::{NonNull, null_mut},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

type Ptr = *mut c_void;
type Error = *mut Ptr;
type Get = unsafe extern "C" fn(Ptr, Error) -> c_int;
type Unref = unsafe extern "C" fn(Ptr);
struct Handle(NonNull<c_void>, Unref);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Each handle owns exactly one GObject reference from an
        // AT-SPI transfer-full call. The library outlives every handle.
        unsafe { (self.1)(self.0.as_ptr()) }
    }
}
struct Bridge {
    desktop: unsafe extern "C" fn(c_int) -> Ptr,
    count: Get,
    child: unsafe extern "C" fn(Ptr, c_int, Error) -> Ptr,
    pid: unsafe extern "C" fn(Ptr, Error) -> u32,
    role: Get,
    states: unsafe extern "C" fn(Ptr) -> Ptr,
    contains: unsafe extern "C" fn(Ptr, c_int) -> c_int,
    unref: Unref,
    _library: Library,
}
impl Bridge {
    fn open() -> Option<Self> {
        // SAFETY: Only symbols from the system AT-SPI 2 ABI are loaded.
        // Signatures match atspi-misc, registry, accessible and stateset.
        // SAFETY: The loaded module outlives all resolved function pointers.
        unsafe {
            let lib = Library::new("libatspi.so.0").ok()?;
            let init = *lib
                .get::<unsafe extern "C" fn() -> c_int>(b"atspi_init")
                .ok()?;
            if init() > 1 {
                return None;
            }
            let timeout = *lib
                .get::<unsafe extern "C" fn(c_int, c_int)>(b"atspi_set_timeout")
                .ok()?;
            timeout(75, 100);
            Some(Self {
                desktop: *lib.get(b"atspi_get_desktop").ok()?,
                count: *lib.get(b"atspi_accessible_get_child_count").ok()?,
                child: *lib.get(b"atspi_accessible_get_child_at_index").ok()?,
                pid: *lib.get(b"atspi_accessible_get_process_id").ok()?,
                role: *lib.get(b"atspi_accessible_get_role").ok()?,
                states: *lib.get(b"atspi_accessible_get_state_set").ok()?,
                contains: *lib.get(b"atspi_state_set_contains").ok()?,
                unref: *lib.get(b"g_object_unref").ok()?,
                _library: lib,
            })
        }
    }
    fn handle(&self, ptr: Ptr) -> Option<Handle> {
        NonNull::new(ptr).map(|p| Handle(p, self.unref))
    }
    fn check(&self, pid: i32) -> bool {
        // SAFETY: Desktop zero is the default AT-SPI root. A null
        // result simply means no bus is available in this session.
        let Some(root) = self.handle(unsafe { (self.desktop)(0) }) else {
            return false;
        };
        self.inspect(root, pid, 0, &mut 400, Instant::now())
    }
    fn inspect(
        &self,
        node: Handle,
        pid: i32,
        depth: u8,
        budget: &mut usize,
        start: Instant,
    ) -> bool {
        const PASSWORD_TEXT: i32 = 40;
        const FOCUSED: i32 = 12;
        let p = node.0.as_ptr();
        // SAFETY: p is a live AtspiAccessible. All GError out parameters
        // are nullable. Child and state-set references are locally scoped.
        unsafe {
            if depth == 1 && (self.pid)(p, null_mut()) != pid as u32 {
                return false;
            }
            if depth > 1
                && (self.role)(p, null_mut()) == PASSWORD_TEXT
                && let Some(s) = self.handle((self.states)(p))
            {
                return (self.contains)(s.0.as_ptr(), FOCUSED) != 0;
            }
            if depth > 24 {
                return false;
            }
            for i in 0..(self.count)(p, null_mut()).clamp(0, 150) {
                if *budget == 0 || start.elapsed() > Duration::from_millis(60) {
                    break;
                }
                *budget -= 1;
                if let Some(child) = self.handle((self.child)(p, i, null_mut()))
                    && self.inspect(child, pid, depth + 1, budget, start)
                {
                    return true;
                }
            }
        }
        false
    }
}
type Request = (i32, Sender<bool>);
pub fn is_private(window: Option<&Window>) -> bool {
    let pid = window.map_or_else(foreground, |w| w.pid);
    if pid <= 0
        || pid as u32 == std::process::id()
        || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none()
    {
        return false;
    }
    static PROBE: OnceLock<Sender<Request>> = OnceLock::new();
    let tx = PROBE.get_or_init(|| {
        let (tx, rx) = bounded::<Request>(2);
        let _thread = thread::Builder::new()
            .name("gr-atspi".into())
            .spawn(move || {
                let Some(api) = Bridge::open() else { return };
                for (pid, reply) in rx {
                    let _sent = reply.send(api.check(pid));
                }
            });
        tx
    });
    let (reply, rx) = bounded(1);
    if tx.try_send((pid, reply)).is_err() {
        return false;
    }
    rx.recv_timeout(Duration::from_millis(80)).unwrap_or(false)
}

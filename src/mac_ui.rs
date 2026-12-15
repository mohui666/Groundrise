//! Small, main-thread-only AppKit bridge. No network state, credentials or
//! image data are serialized into view snapshots.
use anyhow::{Result, ensure};
use groundrise::{
    core::geometry::Point,
    platform::{self, Window},
    runtime::{
        app::{App, Settings, Surface},
        gateway::ConfigAction,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char},
    ptr,
};
use zeroize::Zeroizing;

thread_local! {static SESSION:RefCell<App>=RefCell::new(App::default());}

unsafe extern "C" {
    fn groundrise_ui_run() -> i32;
}
pub fn run() -> Result<()> {
    // SAFETY: Called exactly once on the process main thread. SwiftUI owns
    // the event loop and calls back synchronously on this same thread.
    let code = unsafe { groundrise_ui_run() };
    ensure!(code == 0, "原生界面未能启动。");
    Ok(())
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    Tick {
        surface: Option<Surface>,
        long: bool,
        reduced: bool,
    },
    Fold,
    Expand,
    Compact,
    Settings {
        value: Settings,
    },
    Windows,
    Target {
        window: Option<Window>,
    },
    Practice {
        enabled: bool,
    },
    Submit {
        text: String,
    },
    Mic,
    Stop,
    Clear,
    Manual,
    Escape,
    CloseReply,
    Remove {
        id: u64,
    },
    Tap {
        x: f64,
        y: f64,
    },
    Cancel,
    #[cfg(debug_assertions)]
    Preview {
        scene: String,
    },
    #[cfg(debug_assertions)]
    PreviewMove {
        ms: u64,
        folded: bool,
    },
}
fn dispatch(app: &mut App, req: Request) -> Result<Value> {
    match req {
        Request::Fold => app.fold(),
        Request::Expand => app.expand(),
        Request::Compact => app.morph.editing = false,
        Request::Tick {
            surface,
            long,
            reduced,
        } => {
            app.long = long;
            app.reduced = reduced;
            if let Some(v) = surface {
                app.update_surface(v);
            }
            app.tick();
        }
        Request::Windows => return Ok(serde_json::to_value(platform::windows())?),
        Request::Target { window } => app.set_target(window),
        Request::Settings { value } => app.set_settings(value),
        Request::Practice { enabled } => app.set_scope(if enabled {
            groundrise::runtime::app::Scope::Album
        } else {
            groundrise::runtime::app::Scope::Desktop
        }),
        Request::Submit { text } => app.submit(&text)?,
        Request::Mic => app.microphone()?,
        Request::Stop => app.stop(""),
        Request::Cancel => app.cancel()?,
        Request::Clear => app.clear(),
        Request::Remove { id } => app.dismiss(id),
        Request::Manual => app.manual(),
        Request::Escape => app.escape(),
        Request::CloseReply => app.engine.status.message.clear(),
        Request::Tap { x, y } => app.tap(Point::new(x, y))?,
        #[cfg(debug_assertions)]
        Request::Preview { scene } => app.preview(&scene)?,
        #[cfg(debug_assertions)]
        Request::PreviewMove { ms, folded } => {
            app.morph.minimized = folded;
            app.appearance = app
                .morph
                .step(std::time::Duration::from_millis(ms), Default::default());
        }
    }
    Ok(
        json!({"appearance":app.appearance,"status":app.engine.status,"held":app.engine.waiting(),"practice":app.practice,
        "album":app.album.index(),"visible":app.visible,"pointer":app.pointer,"cards":app.ink.cards,
        "generation":app.generation,"relocate":app.relocate.take(),"fps":app.rates,
        "api":app.api,"configured":app.configured,"configBusy":app.busy_api(),
        "configError":app.config_error,"configMessage":app.config_message}),
    )
}

#[unsafe(no_mangle)]
extern "C" fn gr_call(request: *const c_char) -> *mut c_char {
    if request.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: Bridge.h callers use Swift withCString for the whole call.
    let bytes = unsafe { CStr::from_ptr(request) }.to_bytes();
    let Ok(req) = serde_json::from_slice(bytes) else {
        return ptr::null_mut();
    };
    SESSION.with(|state| {
        let Ok(mut app) = state.try_borrow_mut() else {
            return ptr::null_mut();
        };
        let value = match dispatch(&mut app, req) {
            Ok(value) => value,
            Err(error) => {
                app.error(&error.to_string());
                return ptr::null_mut();
            }
        };
        CString::new(value.to_string()).map_or(ptr::null_mut(), CString::into_raw)
    })
}
#[unsafe(no_mangle)]
extern "C" fn gr_release(value: *mut c_char) {
    if !value.is_null() {
        // SAFETY: Called once by the Swift defer paired with a successful
        // gr_call. The UI neither mutates nor retains the returned storage.
        unsafe {
            drop(CString::from_raw(value));
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn gr_key(action: i32, replacement: *const c_char) {
    if replacement.is_null() {
        return;
    }
    let action = match action {
        0 => ConfigAction::Status,
        1 => ConfigAction::Test,
        2 => ConfigAction::Save,
        3 => ConfigAction::Connect,
        4 => ConfigAction::Remove,
        _ => return,
    };
    // SAFETY: The UI borrows a Swift UTF-8 buffer until this call returns.
    // A replacement only travels to the helper on its anonymous input pipe.
    let Ok(text) = unsafe { CStr::from_ptr(replacement) }.to_str() else {
        return;
    };
    SESSION.with(|state| {
        if let Ok(mut app) = state.try_borrow_mut()
            && let Err(e) = app.configure(action, Zeroizing::new(text.to_owned()))
        {
            app.config_message = e.to_string();
            app.config_error = true;
        }
    });
}

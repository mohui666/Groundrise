//! A native Rust control surface for Windows and Linux. All session and
//! credential work goes through the same App as the Mac presentation.
mod ink;
mod mask;
mod paint;
mod settings;
mod strip;
use anyhow::Result;
use eframe::egui::*;
use groundrise::{
    core::geometry::Rect as Region,
    platform::{self, Shortcut, Window},
    runtime::{
        app::{App, Surface},
        gateway::ConfigAction,
    },
};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub fn run(command: &str) -> Result<()> {
    let return_to = platform::front_window();
    let practice = matches!(command, "practice" | "--practice" | "--preview-guide");
    let preferences = matches!(command, "settings" | "--settings");
    let size = if preferences {
        vec2(520., 550.)
    } else if practice {
        vec2(516., 329.)
    } else {
        vec2(368., 67.)
    };
    let bounds = platform::display();
    let initial = pos2(
        bounds.center().x as f32 - size.x / 2.,
        if preferences {
            (bounds.h as f32 - size.y) * 0.5
        } else {
            8.
        },
    );
    let viewport = ViewportBuilder::default()
        .with_title("Groundrise")
        .with_app_id("io.mohui666.Groundrise")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_active(true)
        .with_always_on_top()
        .with_inner_size(size)
        .with_position(initial)
        .with_icon(paint::icon()?);
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Groundrise",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "linux")]
            let inline = !platform::overlay_available();
            #[cfg(windows)]
            let inline = {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(handle) = cc.window_handle()
                    && let RawWindowHandle::Win32(win) = handle.as_raw()
                {
                    platform::exclude_capture(win.hwnd.get());
                    !platform::overlay_available(win.hwnd.get())
                } else {
                    true
                }
            };
            paint::fonts(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(Visuals::dark());
            let mut app = App::default();
            app.set_settings(settings::load());
            app.set_scope(if practice {
                groundrise::runtime::app::Scope::Album
            } else {
                groundrise::runtime::app::Scope::Desktop
            });
            app.expand();
            app.configure(ConfigAction::Status, Default::default())?;
            Ok(Box::new(Desktop {
                app,
                art: paint::Art::new(&cc.egui_ctx)?,
                tab: 0,
                key: Default::default(),
                confirm: false,
                draft: String::new(),
                focus: !preferences,
                allow_share: false,
                windows: vec![],
                initial: !practice && !preferences,
                show_preferences: preferences,
                return_to,
                devices: (false, false),
                geometry: None,
                corner: 1,
                dragging: false,
                screen: bounds,
                last_display: Instant::now(),
                inline,
                mask: mask::Mask::for_window(cc),
                last_front: None,
                shortcut: Shortcut::default(),
                last_keys: None,
                was_active: false,
                #[cfg(debug_assertions)]
                preview: command == "--preview-guide",
            }))
        }),
    )
    .map_err(|_| anyhow::anyhow!("无法打开 Groundrise，请检查图形驱动和桌面会话。"))?;
    Ok(())
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Preferences,
    Bar,
}
struct Desktop {
    app: App,
    art: paint::Art,
    tab: usize,
    key: Zeroizing<String>,
    confirm: bool,
    draft: String,
    focus: bool,
    allow_share: bool,
    windows: Vec<Window>,
    initial: bool,
    show_preferences: bool,
    return_to: Option<Window>,
    devices: (bool, bool),
    geometry: Option<(Pos2, Vec2)>,
    corner: u8,
    dragging: bool,
    screen: Region,
    last_display: Instant,
    inline: bool,
    mask: Option<mask::Mask>,
    last_front: Option<Instant>,
    shortcut: Shortcut,
    last_keys: Option<Instant>,
    was_active: bool,
    #[cfg(debug_assertions)]
    preview: bool,
}
impl Desktop {
    fn keys(&mut self, ctx: &Context) {
        if self
            .last_keys
            .is_some_and(|t| t.elapsed() < Duration::from_millis(14))
        {
            return;
        }
        self.last_keys = Some(Instant::now());
        let mut now = platform::shortcuts();
        ctx.input(|i| {
            now.escape |= i.key_down(Key::Escape);
            now.toggle |= i.modifiers.ctrl && i.key_down(Key::Space);
        });
        if now.escape && !self.shortcut.escape {
            self.app.escape();
            if self.allow_share {
                self.allow_share = false;
            }
        }
        if now.toggle && !self.shortcut.toggle {
            if self.compact() {
                self.app.fold();
                self.allow_share = false;
            } else {
                self.toggle(ctx);
            }
        }
        self.shortcut = now;
    }
    fn fit(&mut self, ctx: &Context) {
        if self.last_display.elapsed() >= Duration::from_secs(1) {
            #[cfg(target_os = "linux")]
            {
                self.inline = !platform::overlay_available();
            }
            self.screen = platform::display();
            self.last_display = Instant::now();
        }
        let scale = ctx.pixels_per_point();
        let display = vec2(self.screen.w as f32, self.screen.h as f32) / scale;
        let size = self.bar_size();
        let actual = ctx.input(|i| i.viewport().inner_rect);
        if self.dragging && !ctx.input(|i| i.pointer.primary_down()) {
            self.dragging = false;
            if let Some(r) = actual {
                let f = r.center().x / display.x;
                self.corner = if f < 0.32 {
                    0
                } else if f > 0.68 {
                    2
                } else {
                    1
                };
                self.geometry = None;
            }
        }
        if let Some(corner) = self.app.relocate.take() {
            self.corner = corner;
        }
        let x = match self.corner {
            0 => 6.,
            2 => display.x - size.x - 6.,
            _ => (display.x - size.x) * 0.5,
        };
        let mut origin = if self.show_preferences {
            ((display - size) / 2.).to_pos2()
        } else {
            pos2(x, 8.)
        };
        origin = pos2(origin.x.max(0.).round(), origin.y.max(0.).round());
        if !self.dragging && self.geometry != Some((origin, size)) {
            if self.geometry.is_none_or(|(_, old)| old != size) {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            }
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin));
            self.geometry = Some((origin, size));
            ctx.request_repaint();
        }
        let pos = actual.map_or(origin, |r| r.min);
        let unit = if self.app.practice {
            1.
        } else {
            f64::from(scale)
        };
        let bounds = if self.app.practice {
            Region::new(0., 0., display.x as f64, display.y as f64)
        } else {
            self.screen
        };
        let mut surface = Surface {
            display: bounds,
            panel: Region::new(
                f64::from(pos.x) * unit,
                f64::from(pos.y) * unit,
                f64::from(size.x) * unit,
                f64::from(size.y) * unit,
            ),
            album: Region::new(
                f64::from(pos.x + size.x / 2. - 241.),
                f64::from(pos.y + 105.),
                482.,
                168.,
            ),
        };
        if self.inline && self.app.practice {
            surface.display = surface.panel;
            surface.panel.h -= f64::from(self.inline_height());
        }
        self.app.update_surface(surface);
    }
}
impl eframe::App for Desktop {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.keys(ctx);
        self.app.reduced = ctx.style().animation_time <= 0.;
        if !ctx.input(|i| i.focused)
            && self
                .last_front
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(100))
        {
            self.last_front = Some(Instant::now());
            if let Some(front) = platform::front_window() {
                self.return_to = Some(front);
            }
        }
        self.app.long = self.draft.chars().count() > 18;
        self.app.tick();
        if self.initial && !self.app.busy_api() {
            self.initial = false;
            if !self.app.configured {
                self.show(ctx, Page::Preferences);
            }
        }
        self.fit(ctx);
        self.clip_background(ctx);
        #[cfg(debug_assertions)]
        if self.preview && self.app.surface.panel.w > 500. {
            self.preview = false;
            if let Err(e) = self.app.preview("guide") {
                self.app.error(&e.to_string());
            }
        }
        let active = self.app.engine.active();
        if !active && self.was_active {
            self.app.morph.editing = true;
        }
        self.was_active = active;
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            if self.show_preferences {
                self.preferences(ui)
            } else {
                self.strip(ui)
            }
        });
        if !self.show_preferences {
            ink::present(ctx, self);
        }
        if self.app.appearance.moving {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(if active { 12 } else { 32 }));
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app.stop("");
    }
}

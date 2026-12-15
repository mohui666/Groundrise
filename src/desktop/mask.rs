//! Match the visible surface on desktops without alpha compositing.
//! Only the Groundrise window gets a shape. Wayland uses the inline UI.
use super::Desktop;
use eframe::egui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(target_os = "linux")]
use x11rb::{
    connection::Connection,
    protocol::{
        shape::{self, SK, SO},
        xproto::{ClipOrdering, Rectangle},
    },
    rust_connection::RustConnection,
};

#[cfg(target_os = "linux")]
pub struct Mask {
    conn: RustConnection,
    id: u32,
    applied: Vec<Rectangle>,
}

#[cfg(target_os = "linux")]
impl Mask {
    pub fn for_window(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let id = match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok()?,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return None,
        };
        let (conn, _) = x11rb::connect(None).ok()?;
        shape::query_version(&conn).ok()?.reply().ok()?;
        Some(Self {
            conn,
            id,
            applied: Vec::new(),
        })
    }

    fn apply(&mut self, rows: Vec<Rectangle>) -> anyhow::Result<()> {
        let rect = |r: &Rectangle| (r.x, r.y, r.width, r.height);
        if self.applied.iter().map(rect).eq(rows.iter().map(rect)) {
            return Ok(());
        }
        if rows.is_empty() {
            shape::mask(
                &self.conn,
                SO::SET,
                SK::BOUNDING,
                self.id,
                0,
                0,
                x11rb::NONE,
            )?
            .ignore_error();
        } else {
            shape::rectangles(
                &self.conn,
                SO::SET,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                self.id,
                0,
                0,
                &rows,
            )?
            .ignore_error();
        }
        self.conn.flush()?;
        self.applied = rows;
        Ok(())
    }
}

fn rounded(rows: &mut Vec<Rectangle>, rect: Rect, radius: f32, scale: f32) {
    let [l, t, r, b] =
        [rect.left(), rect.top(), rect.right(), rect.bottom()].map(|v| (v * scale).round() as i16);
    let d = (radius * scale)
        .min((r - l) as f32 * 0.5)
        .min((b - t) as f32 * 0.5);
    for y in t..b {
        let dy = (d - f32::from((y - t).min(b - 1 - y)) - 0.5).max(0.);
        let inset = (d - (d * d - dy * dy).max(0.).sqrt()).round() as i16;
        let x = l + inset;
        let width = (r - l - 2 * inset).max(1) as u16;
        if let Some(prev) = rows.last_mut()
            && prev.x == x
            && prev.width == width
            && prev.y + prev.height as i16 == y
        {
            prev.height += 1;
        } else {
            rows.push(Rectangle {
                x,
                y,
                width,
                height: 1,
            });
        }
    }
}

impl Desktop {
    pub fn clip_background(&mut self, ctx: &Context) {
        let Some(mask) = &mut self.mask else { return };
        let mut rows = Vec::new();
        if self.inline {
            let scale = ctx.pixels_per_point();
            let area = ctx.content_rect();
            if self.show_preferences {
                rounded(&mut rows, area.shrink(6.), 22., scale);
            } else if area.height() > 70. {
                rounded(&mut rows, area.shrink(3.), 23., scale);
            } else {
                let a = self.app.appearance;
                let c = pos2(area.center().x, 32.);
                let r = Rect::from_center_size(c, vec2(a.width as f32, a.height as f32));
                rounded(&mut rows, r, 21. - 10.5 * a.sky as f32, scale);
                if !a.moving {
                    for x in [r.left() - 21., r.right() + 21.] {
                        if !a.minimized
                            || (x > c.x
                                && (!self.app.configured
                                    || ctx.input(|i| {
                                        i.pointer
                                            .hover_pos()
                                            .is_some_and(|q| r.expand2(vec2(43., 13.)).contains(q))
                                    })))
                        {
                            rounded(
                                &mut rows,
                                Rect::from_center_size(pos2(x, c.y), Vec2::splat(28.)),
                                14.,
                                scale,
                            );
                        }
                    }
                }
            }
        }
        if mask.apply(rows).is_err() {
            self.mask = None;
        }
    }
}

#[cfg(windows)]
#[derive(PartialEq, Eq)]
struct Rectangle {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

#[cfg(windows)]
pub struct Mask {
    id: isize,
    applied: Vec<Rectangle>,
}

#[cfg(windows)]
impl Mask {
    pub fn for_window(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        if let RawWindowHandle::Win32(h) = cc.window_handle().ok()?.as_raw() {
            Some(Self {
                id: h.hwnd.get(),
                applied: Vec::new(),
            })
        } else {
            None
        }
    }
    fn apply(&mut self, rows: Vec<Rectangle>) -> anyhow::Result<()> {
        use std::ptr::null_mut;
        use windows_sys::Win32::Graphics::Gdi::{
            CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
        };
        if self.applied == rows {
            return Ok(());
        }
        // SAFETY: The window belongs to this App and is live during update.
        // GDI regions are created and released locally except for the final
        // region, whose ownership transfers to USER32 on success.
        unsafe {
            let union = if rows.is_empty() {
                null_mut()
            } else {
                let region = CreateRectRgn(0, 0, 0, 0);
                anyhow::ensure!(!region.is_null(), "无法创建浮窗区域。");
                for row in &rows {
                    let (x, y) = (i32::from(row.x), i32::from(row.y));
                    let part =
                        CreateRectRgn(x, y, x + i32::from(row.width), y + i32::from(row.height));
                    if part.is_null() {
                        DeleteObject(region);
                        anyhow::bail!("无法绘制浮窗。")
                    }
                    let result = CombineRgn(region, region, part, RGN_OR);
                    DeleteObject(part);
                    if result == 0 {
                        DeleteObject(region);
                        anyhow::bail!("无法合并浮窗区域。")
                    }
                }
                region
            };
            if SetWindowRgn(self.id as _, union, 1) == 0 {
                if !union.is_null() {
                    DeleteObject(union);
                }
                anyhow::bail!("无法应用浮窗形状。")
            }
        }
        self.applied = rows;
        Ok(())
    }
}

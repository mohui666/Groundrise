use super::{Window, bounds, display, pid};
use crate::{
    core::{frame::Pixels, geometry::Rect, sight::Hit},
    runtime::capture::{Feed, Raw},
};
use ::windows::{
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};
use anyhow::{Context, Result, ensure};
use std::{mem::size_of, ptr::null_mut, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    Storage::Xps::PrintWindow,
    UI::WindowsAndMessaging::{
        GW_HWNDPREV, GetWindow, GetWindowDisplayAffinity, IsIconic, IsWindowVisible,
        PW_RENDERFULLCONTENT, WDA_NONE,
    },
};

struct Desktop(HDC);
impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: Exactly one ReleaseDC for our successful GetDC(NULL).
        unsafe {
            ReleaseDC(null_mut(), self.0);
        }
    }
}
struct Memory(HDC);
impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: Exclusively owns this compatible memory device context.
        unsafe {
            DeleteDC(self.0);
        }
    }
}
struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: The old GDI object is reselected before the bitmap drops.
        unsafe {
            DeleteObject(self.0);
        }
    }
}
fn unobscured(id: HWND, area: Rect) -> bool {
    // SAFETY: The calls inspect only the window's display flags and the
    // bounds of higher Z-order windows. Do not capture their contents.
    unsafe {
        let mut mode = WDA_NONE;
        if GetWindowDisplayAffinity(id, &mut mode) != 0 && mode != WDA_NONE {
            return false;
        }
        let mut other = GetWindow(id, GW_HWNDPREV);
        for _ in 0..2048 {
            if other.is_null() {
                return true;
            }
            if IsWindowVisible(other) != 0
                && IsIconic(other) == 0
                && bounds(other).is_some_and(|r| r.intersect(area).is_some())
            {
                break;
            }
            other = GetWindow(other, GW_HWNDPREV);
        }
        false
    }
}
fn blank(data: &[u8]) -> bool {
    data.as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] | p[1] | p[2] == 0)
}
fn read(window: Option<&Window>) -> Result<Raw> {
    let area = if let Some(w) = window {
        let id = w.id as HWND;
        ensure!(pid(id) == w.pid, "原窗口不可用。");
        bounds(id).context("原窗口不可用。")?
    } else {
        display()
    };
    let (width, height) = (area.w as usize, area.h as usize);
    ensure!(
        (1..=32768).contains(&width)
            && (1..=32768).contains(&height)
            && width * height <= 64 * 1024 * 1024,
        "窗口尺寸异常。"
    );
    let (w, h) = (width as i32, height as i32);
    let stride = width * 4;
    let mut data = vec![0u8; stride * height];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: All HDCs and the bitmap are checked before use, held on this
    // thread and released via guards. Negative height gives top-down BGRA.
    // SAFETY: GetDIBits has height rows of width * 4 writable bytes.
    unsafe {
        let dc = GetDC(null_mut());
        ensure!(!dc.is_null(), "无法读取显示器。");
        let src = Desktop(dc);
        let mem = CreateCompatibleDC(src.0);
        ensure!(!mem.is_null(), "无法创建画面。");
        let dst = Memory(mem);
        let bits = CreateCompatibleBitmap(src.0, w, h);
        ensure!(!bits.is_null(), "无法创建位图。");
        let bitmap = Bitmap(bits);
        let old = SelectObject(dst.0, bitmap.0);
        ensure!(!old.is_null() && old as isize != -1, "无法选择位图。");
        // A partial window render may leave areas untouched.
        PatBlt(dst.0, 0, 0, w, h, BLACKNESS);
        let success = match window {
            Some(win) => PrintWindow(win.id as HWND, dst.0, PW_RENDERFULLCONTENT),
            None => BitBlt(
                dst.0,
                0,
                0,
                w,
                h,
                src.0,
                area.x as i32,
                area.y as i32,
                SRCCOPY | CAPTUREBLT,
            ),
        };
        SelectObject(dst.0, old);
        let mut rows = if success != 0 {
            GetDIBits(
                src.0,
                bitmap.0,
                0,
                height as u32,
                data.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        if let Some(win) = window
            && (rows != h || blank(&data))
        {
            // A non-composited window can return success without pixels.
            // Read that same HWND's visible DC only if fully unobscured,
            // with sibling clipping enabled. Never crop from the desktop.
            let id = win.id as HWND;
            ensure!(
                pid(id) == win.pid && unobscured(id, area),
                "这个窗口未提供后台画面，请让它完整可见。"
            );
            let current = SelectObject(dst.0, bitmap.0);
            ensure!(
                !current.is_null() && current as isize != -1,
                "无法选择位图。"
            );
            let source = GetDCEx(id, null_mut(), DCX_WINDOW | DCX_CLIPSIBLINGS | DCX_CACHE);
            let mut copied = false;
            if !source.is_null() {
                let mut clip = RECT::default();
                let kind = GetClipBox(source, &mut clip);
                if kind == SIMPLEREGION
                    && clip.left == 0
                    && clip.top == 0
                    && clip.right == w
                    && clip.bottom == h
                {
                    copied = BitBlt(dst.0, 0, 0, w, h, source, 0, 0, SRCCOPY) != 0;
                }
                ReleaseDC(id, source);
            }
            SelectObject(dst.0, current);
            ensure!(
                copied && unobscured(id, area) && bounds(id) == Some(area) && pid(id) == win.pid,
                "窗口未能提供完整画面。"
            );
            rows = GetDIBits(
                src.0,
                bitmap.0,
                0,
                height as u32,
                data.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            ensure!(
                !blank(&data),
                "此窗口没有提供可见画面。请检查窗口是否支持共享。"
            );
        }
        ensure!(rows == h, "窗口画面不完整。");
    }
    Ok(Raw {
        data,
        width,
        height,
        stride,
        area,
    })
}
pub fn capture(feed: &Feed, window: Option<Window>) -> Result<()> {
    while !feed.stopped() {
        if feed.wants_pixels() {
            feed.submit(read(window.as_ref())?);
        }
        thread::sleep(Duration::from_millis(16))
    }
    Ok(())
}
pub fn recognize(pixels: &Pixels, area: Rect) -> Vec<Hit> {
    // SAFETY: The vision worker never runs the UI loop. Every successful
    // MTA initialization is balanced after the OCR objects are released.
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return vec![];
    }
    let hits = recognize_inner(pixels, area).unwrap_or_default();
    // SAFETY: Paired with RoInitialize on this same worker.
    unsafe { RoUninitialize() }
    hits
}
fn recognize_inner(p: &Pixels, area: Rect) -> Result<Vec<Hit>> {
    p.validate()?;
    ensure!(p.bgra && p.stride == p.width * 4, "画面需要 BGRA 格式。");
    let ocr = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let limit = OcrEngine::MaxImageDimension()? as usize;
    ensure!(p.width.max(p.height) <= limit, "画面过大。");
    let data = DataWriter::new()?;
    data.WriteBytes(p.data)?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &data.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        p.width as i32,
        p.height as i32,
        BitmapAlphaMode::Ignore,
    )?;
    let lines = ocr.RecognizeAsync(&bitmap)?.get()?.Lines()?;
    let mut hits = vec![];
    for i in 0..lines.Size()?.min(240) {
        let line = lines.GetAt(i)?;
        let words = line.Words()?;
        let mut extent: Option<Rect> = None;
        for j in 0..words.Size()?.min(100) {
            let word = words.GetAt(j)?;
            let b = word.BoundingRect()?;
            let rect = Rect::new(
                f64::from(b.X) + area.x,
                f64::from(b.Y) + area.y,
                b.Width.into(),
                b.Height.into(),
            );
            extent = Some(extent.map_or(rect, |r| r.union(rect)));
            hits.push(Hit::new(word.Text()?.to_string(), rect));
        }
        if let Some(rect) = extent
            && words.Size()? > 1
        {
            hits.push(Hit::new(line.Text()?.to_string(), rect));
        }
    }
    Ok(hits)
}

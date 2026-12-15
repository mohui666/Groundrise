use super::{Session, Window, x};
use crate::{
    core::{frame::Pixels, geometry::Rect, sight::Hit},
    runtime::capture::{Feed, Raw},
};
use anyhow::{Context, Result, ensure};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use x::ConnectionExt;
use x11rb::{connection::Connection, protocol::composite};

pub fn capture(feed: &Feed, window: Option<Window>) -> Result<()> {
    let client = Session::new()?;
    let conn = &client.conn;
    let id = window.as_ref().map_or(client.root, |w| w.id as u32);
    let pixmap = if let Some(w) = window.as_ref() {
        ensure!(client.window(id)?.matches(w), "原窗口不可用。");
        // Never silently replace a window with the screen behind it. Keep
        // the redirect and pixmap on this one worker-owned X connection.
        composite::query_version(conn, 0, 4)?
            .reply()
            .context("当前桌面不支持 XComposite 窗口共享。")?;
        composite::redirect_window(conn, id, composite::Redirect::AUTOMATIC)?
            .check()
            .context("无法共享这个窗口。")?;
        let pix = conn.generate_id()?;
        composite::name_window_pixmap(conn, id, pix)?
            .check()
            .context("无法获取这个窗口的画面。")?;
        pix
    } else {
        id
    };
    let format = &conn.setup().pixmap_formats;
    let little = conn.setup().image_byte_order == x::ImageOrder::LSB_FIRST;
    while !feed.stopped() {
        if feed.wants_pixels() {
            let area = client.bounds(id).context("共享目标已关闭。")?;
            if let Some(w) = &window {
                ensure!(client.pid(id) == w.pid, "共享目标已关闭。");
                if w.bounds != area {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                }
            }
            let width = area.w as usize;
            let height = area.h as usize;
            ensure!(
                (1..=32768).contains(&width)
                    && (1..=32768).contains(&height)
                    && width * height <= 64 * 1024 * 1024,
                "桌面尺寸异常。"
            );
            let frame = conn
                .get_image(
                    x::ImageFormat::Z_PIXMAP,
                    pixmap,
                    0,
                    0,
                    width as u16,
                    height as u16,
                    u32::MAX,
                )?
                .reply()
                .context("读取 X11 画面失败。")?;
            ensure!(
                matches!(frame.depth, 24 | 32)
                    && format
                        .iter()
                        .any(|f| f.depth == frame.depth && f.bits_per_pixel == 32),
                "请使用 24 或 32 位真彩色桌面。"
            );
            let stride = width * 4;
            let mut data = frame.data;
            ensure!(data.len() == height * stride, "X11 画面长度异常。");
            if !little {
                for p in data.as_chunks_mut::<4>().0 {
                    p.reverse()
                }
            }
            feed.submit(Raw {
                width,
                height,
                stride,
                area,
                data,
            });
        }
        thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}

/// Optional distro-provided OCR. A bounded JPEG goes to stdin only. The
/// model still sees the pixels when no local language packs are available.
pub fn recognize(pixels: &Pixels, area: Rect) -> Vec<Hit> {
    if !Path::new("/usr/bin/tesseract").is_file() {
        return vec![];
    }
    ocr(pixels, area).unwrap_or_default()
}
fn ocr(pixels: &Pixels, area: Rect) -> Result<Vec<Hit>> {
    let input = pixels.jpeg(1152)?;
    let chinese = [
        "/usr/share/tesseract-ocr/5/tessdata",
        "/usr/share/tessdata",
        "/usr/share/tesseract/tessdata",
    ]
    .iter()
    .any(|d| Path::new(d).join("chi_sim.traineddata").is_file());
    let mut child = Command::new("/usr/bin/tesseract")
        .args([
            "stdin",
            "stdout",
            "-l",
            if chinese { "eng+chi_sim" } else { "eng" },
            "--psm",
            "11",
            "tsv",
        ])
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child
        .stdin
        .take()
        .context("文字识别失败。")?
        .write_all(&input);
    let output = child.wait_with_output()?;
    pipe?;
    ensure!(output.status.success(), "本机文字识别不可用。");
    Ok(parse(&String::from_utf8_lossy(&output.stdout), area))
}
fn parse(tsv: &str, area: Rect) -> Vec<Hit> {
    let mut hits = vec![];
    let mut line: Option<Hit> = None;
    let mut scale = None;
    for row in tsv.lines() {
        let mut fields = row.splitn(12, '\t');
        let Some(level) = fields.next() else { continue };
        let number = |s: &str| s.parse::<u32>().ok().map(f64::from);
        let mut numbers = fields.by_ref().skip(5).take(4);
        let (Some(x), Some(y), Some(width), Some(height)) = (
            numbers.next().and_then(number),
            numbers.next().and_then(number),
            numbers.next().and_then(number),
            numbers.next().and_then(number),
        ) else {
            continue;
        };
        if level == "1" && width > 0. && height > 0. {
            scale = Some((area.w / width, area.h / height))
        }
        if level != "5" {
            if let Some(h) = line.take()
                && hits.last() != Some(&h)
            {
                hits.push(h)
            }
            continue;
        }
        let Some((sx, sy)) = scale else { continue };
        let conf = fields
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.);
        let label = fields.next().unwrap_or_default().trim();
        if label.is_empty() || conf < 30. {
            continue;
        }
        let rect = Rect::new(area.x + x * sx, area.y + y * sy, width * sx, height * sy);
        if let Some(current) = &mut line {
            if label.is_ascii() {
                current.label.push(' ')
            }
            current.label.push_str(label);
            current.rect = current.rect.union(rect);
        } else {
            line = Some(Hit::new(label, rect))
        }
        hits.push(Hit::new(label, rect));
        if hits.len() >= 350 {
            break;
        }
    }
    if let Some(h) = line
        && hits.last() != Some(&h)
    {
        hits.push(h)
    }
    hits
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinates_include_window_origin() {
        let rows = "1\t1\t0\t0\t0\t0\t0\t0\t1000\t500\t-1\t\n5\t1\t1\t1\t1\t1\t100\t80\t150\t30\t89.5\tNext";
        let hits = parse(rows, Rect::new(-400., 10., 500., 250.));
        assert_eq!(
            hits,
            vec![Hit::new("Next", Rect::new(-350., 50., 75., 15.))]
        );
    }
}

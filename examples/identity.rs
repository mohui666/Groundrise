//! Draw the Groundrise sunrise. Run with "cargo run --example identity --locked".
//! The dock icon and floating UI use exactly the same contours.
use anyhow::{Context, Result};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::BufWriter,
    path::Path,
};

type Rgb = [f64; 3];
#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Sky,
    Sun,
    Reflection,
    App,
    Mac,
}
fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0., 1.))
}
fn at(x: f64, y: f64, layer: Layer) -> Option<Rgb> {
    // 100-unit local grid. All three reflections share a rising horizon.
    let v = y + (x - 50.) * 0.133;
    let sun = (x - 48.).powi(2) + (y - 50.).powi(2) < 26.8_f64.powi(2) && v < 50.;
    let band = |mid: f64, width: f64, h: f64, dy: f64| {
        let dx = ((x - mid).abs() - (width - h) * 0.5).max(0.);
        dx * dx + (v - dy).powi(2) <= (h * 0.5).powi(2)
    };
    let water = band(50., 71., 6.8, 57.2) || band(47., 46., 6.2, 67.9) || band(44., 22., 5.4, 77.9);
    if sun && layer != Layer::Sky && layer != Layer::Reflection {
        let day = mix([255., 241., 165.], [255., 123., 52.], (y - 22.) / 33.);
        return Some(mix(
            day,
            [255., 251., 214.],
            0.44 - ((x - 38.).powi(2) + (y - 25.).powi(2)) / 700.,
        ));
    }
    if water && layer != Layer::Sky && layer != Layer::Sun {
        return Some(mix(
            [255., 164., 75.],
            [255., 63., 98.],
            (v - 49. + (x - 52.) * 0.26) / 34.,
        ));
    }
    if matches!(layer, Layer::Sun | Layer::Reflection) {
        return None;
    }
    let dx = ((x - 50.).abs() - 24.).max(0.);
    let dy = ((y - 50.).abs() - 24.).max(0.);
    let r = (dx.powi(3) + dy.powi(3)).cbrt();
    if layer != Layer::Sky && r > 26. {
        return None;
    }
    let space = mix([45., 42., 64.], [12., 14., 26.], (y + x * 0.18) / 83.);
    let light = 0.44 * (-((x - 51.).powi(2) / 1150. + (y - 48.).powi(2) / 530.)).exp();
    let sky = mix(space, [247., 102., 57.], light);
    if layer != Layer::Sky {
        let rim = ((r - 24.1) / 1.8).clamp(0., 1.);
        return Some(mix(
            sky,
            [255., 233., 214.],
            rim * (0.2 + (100. - y) * 0.0022),
        ));
    }
    Some(sky)
}
fn render(size: u32, layer: Layer, dest: &Path) -> Result<()> {
    let samples = if size < 200 { 6 } else { 3 };
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut rgb = [0.; 3];
            let mut n = 0u32;
            for row in 0..samples {
                for col in 0..samples {
                    let unit = |p: u32, k: u32| {
                        let f = (f64::from(p) + (f64::from(k) + 0.5) / f64::from(samples))
                            / f64::from(size);
                        if layer == Layer::Mac {
                            (f - 0.10) * 125.
                        } else {
                            f * 100.
                        }
                    };
                    if let Some(color) = at(unit(x, col), unit(y, row), layer) {
                        for i in 0..3 {
                            rgb[i] += color[i]
                        }
                        n += 1;
                    }
                }
            }
            pixels.extend(rgb.map(|v| (v / f64::from(n.max(1))).round() as u8));
            pixels.push((255 * n / (samples * samples)) as u8)
        }
    }
    let mut enc = png::Encoder::new(BufWriter::new(File::create(dest)?), size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
fn main() -> Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| OsString::from("target/identity"));
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;
    for (name, layer) in [
        ("sky", Layer::Sky),
        ("sun", Layer::Sun),
        ("reflection", Layer::Reflection),
        ("groundrise", Layer::App),
    ] {
        render(
            if layer == Layer::App { 512 } else { 192 },
            layer,
            &dir.join(format!("{name}.png")),
        )?;
    }
    let mac = dir.join("AppIcon.iconset");
    fs::create_dir_all(&mac)?;
    for side in [16u32, 32, 128, 256, 512] {
        for (scale, tag) in [(1, ""), (2, "@2x")] {
            render(
                side * scale,
                Layer::Mac,
                &mac.join(format!("icon_{side}x{side}{tag}.png")),
            )
            .context("macOS icon generation")?;
        }
    }
    // Embed native raster sizes so a small taskbar or Explorer list doesn't
    // depend on how the shell resamples a single 256px image.
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut ico = vec![0, 0, 1, 0];
    ico.extend(u16::try_from(sizes.len())?.to_le_bytes());
    let table = 6 + sizes.len() * 16;
    let mut pixels = Vec::new();
    for size in sizes {
        let file = dir.join(format!("windows-{size}.png"));
        render(size, Layer::App, &file)?;
        let image = fs::read(file)?;
        let side = (size % 256) as u8; // zero encodes 256 in ICONDIRENTRY
        ico.extend([side, side, 0, 0, 1, 0, 32, 0]);
        ico.extend(u32::try_from(image.len())?.to_le_bytes());
        ico.extend(u32::try_from(table + pixels.len())?.to_le_bytes());
        pixels.extend(image);
    }
    ico.extend(pixels);
    fs::write(dir.join("groundrise.ico"), ico)?;
    Ok(())
}

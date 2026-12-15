//! Shared frame preparation. Pixel buffers are kept on the capture worker.
use super::{
    geometry::{Point, Rect},
    sight::{Hit, Observation},
};
use anyhow::{Context, Result, ensure};
use jpeg_encoder::{ColorType, Encoder};
use std::{io::Cursor, sync::Arc};

pub struct Pixels<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub bgra: bool,
}

impl Pixels<'_> {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=32768).contains(&self.width)
                && (1..=32768).contains(&self.height)
                && self.stride >= self.width * 4
                && self.stride <= 1024 * 1024
                && self
                    .stride
                    .checked_mul(self.height)
                    .is_some_and(|s| s <= self.data.len()),
            "显示器画面格式异常。"
        );
        Ok(())
    }
    fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let p = y * self.stride + x * 4;
        let [a, b, c] = [self.data[p], self.data[p + 1], self.data[p + 2]];
        if self.bgra { [c, b, a] } else { [a, b, c] }
    }
    pub fn signature(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut signature = Vec::with_capacity(96 * 54);
        for y in 0..54 {
            for x in 0..96 {
                let [r, g, b] = self.rgb(
                    (2 * x + 1) * self.width / 192,
                    (2 * y + 1) * self.height / 108,
                );
                signature.push(((u16::from(r) * 3 + u16::from(g) * 6 + u16::from(b)) / 10) as u8);
            }
        }
        Ok(signature)
    }
    fn scaled(&self, limit: usize) -> (Vec<u8>, u16, u16) {
        let scale = (limit as f64 / self.width.max(self.height) as f64).min(1.);
        let w = (self.width as f64 * scale).round().max(1.) as usize;
        let h = (self.height as f64 * scale).round().max(1.) as usize;
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let y0 = (4 * y + 1) * self.height / (4 * h);
            let y1 = (4 * y + 3) * self.height / (4 * h);
            for x in 0..w {
                let x0 = (4 * x + 1) * self.width / (4 * w);
                let x1 = (4 * x + 3) * self.width / (4 * w);
                let a = self.rgb(x0, y0);
                let b = self.rgb(x1, y0);
                let c = self.rgb(x0, y1);
                let d = self.rgb(x1, y1);
                for i in 0..3 {
                    rgb.push(
                        ((a[i] as u16 + b[i] as u16 + c[i] as u16 + d[i] as u16 + 2) / 4) as u8,
                    );
                }
            }
        }
        (rgb, w as u16, h as u16)
    }
    pub fn jpeg(&self, limit: usize) -> Result<Arc<[u8]>> {
        self.validate()?;
        let mut side = limit.clamp(512, 1152);
        loop {
            let (pixels, w, h) = self.scaled(side);
            let mut data = Vec::with_capacity(74 * 1024);
            Encoder::new(&mut data, if side <= 640 { 49 } else { 58 }).encode(
                &pixels,
                w,
                h,
                ColorType::Rgb,
            )?;
            if data.len() <= 72 * 1024 || side <= 544 {
                return Ok(data.into());
            }
            let ratio = (72. * 1024. / data.len() as f64).sqrt().min(0.9);
            side = ((side as f64 * ratio) as usize).max(544);
        }
    }
    pub fn observe(
        &self,
        area: Rect,
        sequence: u64,
        limit: usize,
        hits: Vec<Hit>,
    ) -> Result<Observation> {
        Ok(Observation {
            area,
            sequence,
            signature: self.signature()?.into(),
            jpeg: self.jpeg(limit)?,
            hits: hits.into(),
        })
    }
}
pub const ALBUM: [&[u8]; 6] = [
    include_bytes!("../../assets/album/0.png"),
    include_bytes!("../../assets/album/1.png"),
    include_bytes!("../../assets/album/2.png"),
    include_bytes!("../../assets/album/3.png"),
    include_bytes!("../../assets/album/4.png"),
    include_bytes!("../../assets/album/5.png"),
];
pub const BUTTONS: [Rect; 3] = [
    Rect::new(221., 123., 72., 32.),
    Rect::new(302., 123., 72., 32.),
    Rect::new(383., 123., 86., 32.),
];
#[derive(Default, Debug, Clone)]
pub struct Album {
    page: usize,
    stars: [bool; 3],
}
impl Album {
    pub fn index(&self) -> usize {
        self.page * 2 + usize::from(self.stars[self.page])
    }
    pub fn name(&self) -> &'static str {
        ["暮色山湖", "海上初阳", "极夜雪峰"][self.page]
    }
    pub fn favorite(&self) -> bool {
        self.stars[self.page]
    }
    pub fn hits(&self, area: Rect) -> Vec<Hit> {
        let mut hits = vec![Hit::new(
            self.name(),
            Rect::new(area.x + 16., area.y + 118., 98., 40.),
        )];
        let labels = [
            "上一张",
            "下一张",
            if self.favorite() {
                "取消收藏"
            } else {
                "收藏"
            },
        ];
        hits.extend(
            BUTTONS
                .iter()
                .zip(labels)
                .map(|(r, text)| Hit::new(text, r.shift(area.x, area.y))),
        );
        hits
    }
    pub fn tap(&mut self, point: Point, area: Rect) -> Result<()> {
        let p = point.shift(-area.x, -area.y);
        match BUTTONS
            .iter()
            .position(|r| r.contains(p))
            .context("这里没有按钮。")?
        {
            0 => self.page = (self.page + 2) % 3,
            1 => self.page = (self.page + 1) % 3,
            _ => self.stars[self.page] = !self.stars[self.page],
        }
        Ok(())
    }
    pub fn rgba(&self) -> Result<(Vec<u8>, usize, usize)> {
        let mut reader = png::Decoder::new(Cursor::new(ALBUM[self.index()])).read_info()?;
        let mut buf = vec![0; reader.output_buffer_size().context("相册图片尺寸无效。")?];
        let info = reader.next_frame(&mut buf)?;
        ensure!(
            info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight,
            "练习相册格式无效。"
        );
        Ok((buf, info.width as usize, info.height as usize))
    }
    pub fn observe(&self, area: Rect, sequence: u64, limit: usize) -> Result<Observation> {
        let (data, width, height) = self.rgba()?;
        Pixels {
            data: &data,
            width,
            height,
            stride: width * 4,
            bgra: false,
        }
        .observe(area, sequence, limit, self.hits(area))
    }
}

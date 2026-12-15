use anyhow::{Context as _, Result, ensure};
use eframe::egui::*;
use groundrise::core::{frame::ALBUM, motion::Appearance};
use std::io::Cursor;

const ICON: &[u8] = include_bytes!("../../assets/brand/groundrise.png");
const SKY: &[u8] = include_bytes!("../../assets/brand/sky.png");
const SUN: &[u8] = include_bytes!("../../assets/brand/sun.png");
const WATER: &[u8] = include_bytes!("../../assets/brand/reflection.png");
pub const W: Color32 = Color32::WHITE;
pub const MUTED: Color32 = Color32::from_rgb(181, 181, 198);
pub const ORANGE: Color32 = Color32::from_rgb(255, 163, 98);
pub const INK: Color32 = Color32::from_rgb(26, 25, 34);
pub const RIM: Color32 = Color32::from_rgba_premultiplied(38, 38, 38, 38);
pub const UV: Rect = Rect {
    min: Pos2::ZERO,
    max: pos2(1., 1.),
};
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn center(p: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(p, vec2(w, h))
}
pub fn read(bytes: &[u8]) -> Result<IconData> {
    let mut src = png::Decoder::new(Cursor::new(bytes)).read_info()?;
    let mut rgba = vec![0; src.output_buffer_size().context("图像尺寸无效。")?];
    let out = src.next_frame(&mut rgba)?;
    ensure!(
        out.color_type == png::ColorType::Rgba && out.bit_depth == png::BitDepth::Eight,
        "图标格式无效。"
    );
    Ok(IconData {
        rgba,
        width: out.width,
        height: out.height,
    })
}
pub fn icon() -> Result<IconData> {
    read(ICON)
}
// Keep Chinese controls legible on a fresh OS without a CJK language pack.
// This subset and its full notice ship in assets/fonts.
const FALLBACK: &[u8] = include_bytes!("../../assets/fonts/CJK-Regular.otf");

fn with_fallback(primary: Option<FontData>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    if let Some(data) = primary {
        defs.font_data.insert("cjk".to_owned(), data.into());
        for list in defs.families.values_mut() {
            list.push("cjk".to_owned());
        }
    }
    defs.font_data
        .insert("fallback-sc".into(), FontData::from_static(FALLBACK).into());
    for list in defs.families.values_mut() {
        list.push("fallback-sc".into());
    }
    defs
}

pub fn fonts(ctx: &Context) {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let families = [
        "Microsoft YaHei UI",
        "Microsoft YaHei",
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "WenQuanYi Micro Hei",
        "SimHei",
        "SimSun",
        "Noto Sans CJK TC",
        "Noto Sans CJK JP",
    ];
    let id = families.iter().find_map(|name| {
        db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            ..Default::default()
        })
    });
    let primary = id.and_then(|id| {
        db.with_face_data(id, |bytes, index| {
            let mut data = FontData::from_owned(bytes.to_vec());
            data.index = index;
            data
        })
    });
    ctx.set_fonts(with_fallback(primary));
}
pub struct Art {
    pub logo: TextureHandle,
    sky: TextureHandle,
    sun: TextureHandle,
    water: TextureHandle,
    photos: Vec<Option<TextureHandle>>,
}
fn texture(ctx: &Context, name: &str, bytes: &[u8]) -> Result<TextureHandle> {
    let image = read(bytes)?;
    Ok(ctx.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied(
            [image.width as usize, image.height as usize],
            &image.rgba,
        ),
        TextureOptions::LINEAR,
    ))
}
impl Art {
    pub fn new(ctx: &Context) -> Result<Self> {
        Ok(Self {
            logo: texture(ctx, "icon", ICON)?,
            sky: texture(ctx, "dawn", SKY)?,
            sun: texture(ctx, "sun", SUN)?,
            water: texture(ctx, "water", WATER)?,
            photos: vec![None; ALBUM.len()],
        })
    }
    pub fn album(&mut self, ctx: &Context, index: usize) -> Option<TextureId> {
        let slot = self.photos.get_mut(index)?;
        if slot.is_none() {
            *slot = texture(ctx, &format!("album-{index}"), ALBUM.get(index)?).ok()
        }
        slot.as_ref().map(TextureHandle::id)
    }
    pub fn brand(&self, ui: &Ui, c: Pos2, a: Appearance, level: f32) -> Rect {
        let p = ui.painter();
        let pos = c + vec2(a.offset as f32, 0.);
        let d = a.size as f32;
        let sun = a.sun as f32;
        let shift = (1. - sun) * d * 0.28 - level * 1.1;
        let r = center(pos, d, d);
        if a.sky > 0. {
            let size = d.min(38.);
            let box_ = center(c, size, size);
            Image::new((self.sky.id(), box_.size()))
                .corner_radius(10.)
                .tint(W.gamma_multiply(a.sky as f32))
                .paint_at(ui, box_);
        }
        let cut = r.max.y - d * (0.44 + 0.11 * (1. - sun));
        p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right(), cut)))
            .image(self.sun.id(), r.translate(vec2(0., shift)), UV, W);
        let water = center(pos, d * a.reflection as f32, d * (0.38 + 0.62 * sun));
        p.image(self.water.id(), water, UV, W);
        center(pos, 36., 40.)
    }
}
pub fn box_fill(p: &Painter, r: Rect, radius: f32, color: Color32, rim: Color32) {
    p.rect_filled(r, radius, color);
    p.rect_stroke(r, radius, (1., rim), StrokeKind::Inside);
}
pub fn glass(p: &Painter, r: Rect, sky: f32) {
    let radius = 21. - sky * 10.5;
    for i in (1..=6).rev() {
        let v = i as f32;
        p.rect_filled(
            r.expand(v).translate(vec2(0., 1.6)),
            radius + v,
            Color32::from_black_alpha(14 - i),
        );
    }
    box_fill(p, r, radius, INK, Color32::from_white_alpha(108));
    let top = Rect::from_min_max(
        r.min,
        r.center_top() + vec2(r.width() / 2., r.height() / 2.),
    );
    p.with_clip_rect(top)
        .rect_filled(r.shrink(1.), radius, Color32::from_white_alpha(5));
}
pub fn label(
    p: &Painter,
    at: Pos2,
    anchor: Align2,
    text: impl ToString,
    size: f32,
    color: Color32,
) {
    p.text(at, anchor, text, FontId::proportional(size), color);
}
pub fn paragraph(p: &Painter, r: Rect, text: &str, size: f32, color: Color32) {
    let galley = p.layout(
        text.to_string(),
        FontId::proportional(size),
        color,
        r.width(),
    );
    p.with_clip_rect(r).galley(r.min, galley, color);
}
pub fn icon_button(ui: &mut Ui, id: &str, r: Rect, hint: &str) -> Response {
    let res = ui
        .interact(r, ui.make_persistent_id(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint);
    if res.hovered() {
        ui.painter().rect_filled(r, 12., RIM);
    }
    res
}
pub struct Chip {
    pub selected: bool,
    pub enabled: bool,
}

impl Chip {
    pub const NORMAL: Self = Self {
        selected: false,
        enabled: true,
    };
    pub const ACCENT: Self = Self {
        selected: true,
        enabled: true,
    };
}
pub fn chip(ui: &mut Ui, r: Rect, text: &str, state: Chip) -> bool {
    let Chip { selected, enabled } = state;
    let resp = ui.interact(
        r,
        ui.auto_id_with(text),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let bg = if selected {
        ORANGE
    } else if resp.hovered() && enabled {
        Color32::from_rgb(80, 78, 89)
    } else {
        Color32::from_white_alpha(22)
    };
    let fg = if selected { INK } else { W };
    let alpha = if enabled { 1. } else { 0.37 };
    ui.painter()
        .rect_filled(r, (r.height() / 2.).min(14.), bg.gamma_multiply(alpha));
    label(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        text,
        13.,
        fg.gamma_multiply(alpha),
    );
    enabled
        && resp
            .on_hover_cursor(if enabled {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Default
            })
            .clicked()
}
pub fn microphone(p: &Painter, pos: Pos2, color: Color32) {
    let stroke = Stroke::new(1.65_f32, color);
    p.rect_stroke(
        center(pos - vec2(0., 3.), 7., 12.),
        4.,
        stroke,
        StrokeKind::Middle,
    );
    let mut points = vec![pos + vec2(-7., -2.)];
    for i in 0..=18 {
        let t = std::f32::consts::PI * i as f32 / 18.;
        points.push(pos + vec2(-7. * t.cos(), 7. * t.sin() - 0.4));
    }
    points.push(pos + vec2(7., -2.));
    p.add(Shape::line(points, stroke));
    p.line_segment([pos + vec2(0., 7.), pos + vec2(0., 10.)], stroke);
    p.line_segment([pos + vec2(-3., 10.), pos + vec2(3., 10.)], stroke);
}
pub fn gear(p: &Painter, c: Pos2) {
    p.circle_stroke(c, 6., (1.6, W));
    p.circle_stroke(c, 2., (1.5, W));
    for i in 0..8 {
        let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
        p.line_segment([c + v * 6., c + v * 8.], (2., W));
    }
}
pub fn sound(p: &Painter, c: Pos2, level: f32) {
    for (i, h) in [6., 12., 19., 11., 6.].into_iter().enumerate() {
        p.rect_filled(
            center(c + vec2((i as f32 - 2.) * 4., 0.), 2., 3. + level * h),
            1.,
            W,
        );
    }
}
pub fn stop(p: &Painter, c: Pos2) {
    p.circle_filled(c, 12., W);
    p.rect_filled(center(c, 9., 9.), 2., INK);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_controls_do_not_require_system_fonts() {
        let ctx = Context::default();
        ctx.set_fonts(with_fallback(None));
        let _shapes = ctx.run(RawInput::default(), |ctx| {
            ctx.fonts_mut(|fonts| {
                let ui = FontId::proportional(15.);
                assert!(fonts.has_glyphs(
                    &ui,
                    "控制电脑练习相册连接权限验证并保存下一张收藏设置独立指针"
                ));
            })
        });
    }
}

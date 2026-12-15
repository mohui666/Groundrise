use super::paint::*;
use eframe::egui::*;
use groundrise::{
    core::{
        actions::Shape as Mark,
        geometry::{Point, Rect as Region},
    },
    runtime::app::App,
};

struct View {
    area: Region,
    scale: f32,
}
impl View {
    fn point(&self, p: Point) -> Pos2 {
        pos2(
            (p.x - self.area.x) as f32 / self.scale,
            (p.y - self.area.y) as f32 / self.scale,
        )
    }
    fn rect(&self, r: Region) -> Rect {
        Rect::from_center_size(
            self.point(r.center()),
            vec2(r.w as f32, r.h as f32) / self.scale,
        )
    }
}
const BLUE: Color32 = Color32::from_rgb(28, 117, 255);
fn stroke(p: &Painter, points: Vec<Pos2>) {
    p.add(Shape::line(points.clone(), (5.7, W)));
    p.add(Shape::line(points, (2.7, BLUE)));
}
fn render(ctx: &Context, app: &App, view: &View) {
    let p = ctx.layer_painter(LayerId::new(Order::Foreground, "indicators".into()));
    for c in &app.ink.cards {
        let layout = &c.layout;
        let r = view.rect(layout.target);
        match c.shape {
            Mark::Circle => {
                let points = (0..=80)
                    .map(|i| {
                        let v = Vec2::angled(i as f32 * std::f32::consts::TAU / 80.);
                        r.center() + v * vec2(r.width() * 0.63, r.height() * 0.65)
                    })
                    .collect();
                stroke(&p, points)
            }
            Mark::Box => {
                for (width, color) in [(5.7, W), (2.7, BLUE)] {
                    p.rect_stroke(r, 9., (width, color), StrokeKind::Middle);
                }
            }
            _ => {}
        }
        if c.shape != Mark::Note {
            let points = (0..=36)
                .map(|i| view.point(layout.path_point(f64::from(i) / 36.)))
                .collect();
            stroke(&p, points);
            let tip = view.point(layout.tip);
            let angle = (tip - view.point(layout.bend)).angle();
            for a in [-0.55, 0.55] {
                stroke(&p, vec![tip, tip - Vec2::angled(angle + a) * 10.]);
            }
        }
        let card = view.rect(layout.card);
        let scale = view.scale;
        box_fill(&p, card, 13. / scale, Color32::from_rgb(29, 38, 60), RIM);
        let mut x = card.left() + 14. / scale;
        if let Some(number) = c.number {
            let center = card.min + vec2(19., 18.) / scale;
            p.circle_filled(center, 10. / scale, BLUE);
            label(&p, center, Align2::CENTER_CENTER, number, 12. / scale, W);
            x += 25. / scale;
        }
        let mut y = card.top() + 9. / scale;
        if !c.title.is_empty() {
            label(
                &p.with_clip_rect(card.shrink(3.)),
                pos2(x, y),
                Align2::LEFT_TOP,
                &c.title,
                14. / scale,
                W,
            );
            y += 22. / scale;
        }
        if !c.caption.is_empty() {
            let size = if c.title.is_empty() { 15. } else { 13. };
            paragraph(
                &p,
                Rect::from_min_max(pos2(x, y), card.max - vec2(7., 4.) / scale),
                &c.caption,
                size / scale,
                W,
            );
        }
    }
    if let Some(cursor) = app.pointer {
        let at = view.point(cursor.point);
        let radius = if cursor.pressed { 8. } else { 13. };
        p.circle_filled(at, radius, BLUE.gamma_multiply(0.25));
        p.circle_stroke(at, radius, (4., W));
        p.circle_stroke(at, radius, (2., BLUE));
        if !cursor.system {
            let body = vec![
                at,
                at + vec2(8., 24.),
                at + vec2(12., 15.),
                at + vec2(22., 12.),
            ];
            p.add(Shape::convex_polygon(body, BLUE, (2., W)));
        }
    }
}
/// A separate transparent, click-through viewport. It only exists while
/// there is something to draw and is hidden with its target window.
pub fn present(ctx: &Context, desktop: &super::Desktop) {
    let app = &desktop.app;
    if !app.visible || (app.ink.cards.is_empty() && app.pointer.is_none()) {
        return;
    }
    let area = app.surface.display;
    let scale = if app.practice {
        1.
    } else {
        ctx.pixels_per_point()
    };
    let view = View { area, scale };
    if desktop.inline {
        if app.practice {
            render(ctx, app, &view);
        } else if !app.ink.cards.is_empty() {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, "noCompositor".into()));
            let center = ctx.content_rect().center_bottom() - vec2(0., 11.);
            let area = Rect::from_center_size(center, vec2(222., 22.));
            box_fill(&p, area, 9., INK, RIM);
            label(
                &p,
                center,
                Align2::CENTER_CENTER,
                if cfg!(windows) {
                    "桌面标注需要系统窗口合成"
                } else {
                    "桌面标注需要开启 X11 合成器"
                },
                12.,
                W,
            );
        }
        return;
    }
    let viewport = ViewportBuilder::default()
        .with_title("Groundrise • Guide")
        .with_decorations(false)
        .with_always_on_top()
        .with_active(false)
        .with_mouse_passthrough(true)
        .with_taskbar(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_position(pos2(area.x as f32 / scale, area.y as f32 / scale))
        .with_inner_size(vec2(area.w as f32 / scale, area.h as f32 / scale));
    ctx.show_viewport_immediate(ViewportId::from_hash_of("guide"), viewport, |ctx, _| {
        render(ctx, app, &view)
    });
}

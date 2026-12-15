use super::{Desktop, paint::*};
use anyhow::Result;
use eframe::egui::*;
use groundrise::{core::geometry::Point, platform};

impl Desktop {
    fn report(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.app.error(&e.to_string());
        }
    }
    fn yield_focus(&self) {
        if let Some(target) = &self.return_to {
            platform::restore_focus(target);
        }
    }
    fn submit(&mut self, ctx: &Context) {
        if self.draft.trim().is_empty() {
            return;
        }
        if !self.app.configured {
            self.show(ctx, super::Page::Preferences);
            return;
        }
        let text = std::mem::take(&mut self.draft);
        self.yield_focus();
        let r = self.app.submit(&text);
        self.report(r);
    }
    fn listen(&mut self, ctx: &Context) {
        if !self.app.configured {
            self.show(ctx, super::Page::Preferences);
            return;
        }
        if !self.app.settings.consent {
            self.allow_share = true;
            return;
        }
        self.allow_share = false;
        self.yield_focus();
        if self.app.engine.status.listening {
            self.app.expand();
            self.focus = true;
        }
        let r = self.app.microphone();
        self.report(r);
    }
    pub fn compact(&self) -> bool {
        !self.app.morph.editing && self.app.engine.active() && !self.app.morph.minimized
    }
    pub fn toggle(&mut self, ctx: &Context) {
        if self.show_preferences {
            self.show(ctx, super::Page::Bar);
            return;
        }
        if self.app.morph.minimized || self.compact() {
            self.app.expand();
            self.focus = true;
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        } else {
            self.yield_focus();
            self.app.fold();
            self.allow_share = false;
        }
        ctx.request_repaint();
    }
    pub fn inline_height(&self) -> f32 {
        if !self.inline || !self.app.practice || self.app.ink.cards.is_empty() {
            0.
        } else {
            (self.app.ink.cards.len().div_ceil(2) as f32 * 108.).min(225.)
        }
    }
    pub fn bar_size(&self) -> Vec2 {
        if self.show_preferences {
            return vec2(520., 550.);
        }
        let practice = self.app.practice && !self.app.morph.minimized;
        let compact = self.compact();
        let width = if self.app.appearance.moving {
            if self.app.long || self.app.morph.editing && self.app.engine.active() {
                493.
            } else {
                385.
            }
        } else {
            (self.app.appearance.width as f32 + 86.).max(128.)
        };
        let mut size = vec2(width, 67.);
        if self.app.morph.minimized {
            return size;
        }
        if compact {
            size.x = size.x.max(340.);
        }
        if compact || practice {
            size.y = 108.;
        }
        if practice {
            size.y += 221. + self.inline_height();
            size.x = 516.;
        }
        if self.app.settings.rates && self.app.engine.active() {
            size.y += 32.;
            size.x = size.x.max(317.);
        }
        if self.allow_share || !self.app.engine.status.message.is_empty() {
            size.y += 147.;
            size.x = size.x.max(452.);
        }
        size
    }
    fn field(&mut self, ui: &mut Ui, r: Rect) {
        let a = self.app.appearance;
        if a.text <= 0. {
            return;
        }
        let alpha = a.text as f32;
        let mut p = ui.painter().clone();
        p.set_opacity(alpha);
        let y = r.center().y;
        let active = self.app.engine.active();
        let mut right = r.right() - 24.;
        if active {
            if icon_button(ui, "stop", center(pos2(right, y), 29., 29.), "停止").clicked() {
                self.app.stop("");
            }
            stop(&p, pos2(right, y));
            right -= 30.;
        }
        let mic = pos2(right, y);
        if icon_button(ui, "mic", center(mic, 28., 30.), self.voice_hint()).clicked() {
            self.listen(ui.ctx());
        }
        if self.app.engine.status.listening {
            sound(&p, mic, self.app.engine.status.level);
        } else {
            microphone(&p, mic, W)
        }
        right -= 29.;
        if !self.draft.trim().is_empty() {
            let c = pos2(right, y);
            if icon_button(ui, "submit", center(c, 26., 29.), "执行").clicked() {
                self.submit(ui.ctx());
            }
            p.circle_filled(c, 10., ORANGE);
            label(&p, c, Align2::CENTER_CENTER, "↑", 17., INK);
            right -= 30.;
        }
        if !self.app.ink.cards.is_empty() {
            let c = pos2(right, y);
            if icon_button(ui, "clear", center(c, 26., 29.), "清除标注").clicked() {
                self.app.clear();
            }
            label(&p, c, Align2::CENTER_CENTER, "×", 20., W);
            right -= 30.;
        }
        let left = r.left() + 41. + (1. - alpha) * 10.;
        let field = rect(left, y - 15., (right - left + 12.).max(10.), 30.);
        ui.scope_builder(UiBuilder::new().max_rect(field), |ui| {
            ui.set_opacity(alpha);
            let text = TextEdit::singleline(&mut self.draft)
                .vertical_align(Align::Center)
                .frame(false)
                .font(FontId::proportional(15.))
                .hint_text(RichText::new("控制电脑").color(Color32::from_gray(215)))
                .text_color(W)
                .id(Id::new("request"));
            let entry = ui.put(field, text);
            if self.focus && alpha > 0.94 {
                entry.request_focus();
                self.focus = false;
            }
            if entry.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.submit(ui.ctx());
            }
        });
    }
    fn voice_hint(&self) -> &'static str {
        if self.app.engine.executing() && self.app.engine.status.listening {
            "执行中忽略新语音，连按两次 Esc 停止任务"
        } else if self.app.engine.status.listening {
            "停止聆听"
        } else {
            "语音输入"
        }
    }
    fn summary(&mut self, ui: &mut Ui, cx: f32) {
        let y = 81.;
        let p = ui.painter().clone();
        let text = if self.app.engine.waiting() {
            "等你操作完继续"
        } else if !self.app.engine.status.summary.is_empty() {
            &self.app.engine.status.summary
        } else if self.app.engine.status.busy {
            "正在查看画面"
        } else {
            "正在聆听"
        };
        let text = text.chars().take(16).collect::<String>();
        let width = (text.chars().count() as f32 * 14. + 80.).clamp(155., 311.);
        let r = center(pos2(cx, y), width, 34.);
        let mic = pos2(r.left() + 21., y);
        let end = pos2(r.right() - 18., y);
        glass(&p, r, 0.);
        if self.app.engine.status.listening {
            sound(&p, mic, self.app.engine.status.level);
        } else {
            microphone(&p, mic, W);
        }
        if icon_button(
            ui,
            "summary_voice",
            center(mic, 28., 28.),
            self.voice_hint(),
        )
        .clicked()
        {
            self.listen(ui.ctx());
        }
        if icon_button(ui, "summary_stop", center(end, 28., 28.), "停止  Esc Esc").clicked() {
            self.app.stop("");
        }
        stop(&p, end);
        let text_rect = center(pos2(cx, y), r.width() - 75., 30.);
        if icon_button(ui, "summary_open", text_rect, "展开").clicked() {
            self.toggle(ui.ctx());
        }
        label(
            &p.with_clip_rect(text_rect),
            pos2(cx, y),
            Align2::CENTER_CENTER,
            text,
            13.,
            W,
        );
    }
    fn extras(&mut self, ui: &mut Ui, cx: f32) {
        let p = ui.painter().clone();
        let mut y = if self.app.practice || self.compact() {
            105.
        } else {
            66.
        };
        if self.app.practice {
            let r = rect(cx - 241., y, 482., 168.);
            if let Some(id) = self.art.album(ui.ctx(), self.app.album.index()) {
                p.image(id, r, UV, W);
            }
            let photo = ui.interact(r, Id::new("practice"), Sense::click());
            if photo.clicked()
                && let Some(pos) = photo.interact_pointer_pos()
            {
                let q = pos - r.min;
                let out = self.app.tap(Point::new(q.x.into(), q.y.into()));
                self.report(out);
            }
            box_fill(&p, rect(cx - 241., y + 174., 482., 39.), 17., INK, RIM);
            label(
                &p,
                pos2(r.left() + 15., y + 193.),
                Align2::LEFT_CENTER,
                "练习相册    试试「圈出收藏」，再说「点它」",
                13.,
                W,
            );
            if chip(
                ui,
                rect(r.right() - 100., y + 179., 90., 29.),
                "返回桌面",
                Chip::NORMAL,
            ) {
                self.app.set_scope(groundrise::runtime::app::Scope::Desktop);
            }
            y += 221.;
        }
        if self.app.settings.rates && self.app.engine.active() {
            box_fill(&p, rect(cx - 142., y, 284., 25.), 12., INK, RIM);
            label(
                &p,
                pos2(cx, y + 12.),
                Align2::CENTER_CENTER,
                format!(
                    "本机更新 {} 帧/秒   ·   已接收 {} 帧",
                    self.app.rates, self.app.engine.status.received
                ),
                12.,
                W,
            );
            y += 32.;
        }
        if self.allow_share {
            box_fill(&p, rect(cx - 216., y, 432., 133.), 17., INK, RIM);
            label(
                &p,
                pos2(cx - 195., y + 24.),
                Align2::LEFT_CENTER,
                "开启实时共享",
                16.,
                W,
            );
            paragraph(
                &p,
                rect(cx - 195., y + 43., 390., 45.),
                "实时语音会将声音和共享范围内的画面发送至 OpenAI，按 API 用量计费。连按两次 Esc 可停止。",
                13.,
                MUTED,
            );
            if chip(ui, rect(cx - 195., y + 88., 78., 31.), "取消", Chip::NORMAL) {
                self.allow_share = false;
            }
            if chip(
                ui,
                rect(cx + 83., y + 88., 110., 31.),
                "开始共享",
                Chip::ACCENT,
            ) {
                let mut next = self.app.settings.clone();
                next.consent = true;
                self.save(next);
                self.listen(ui.ctx());
            }
        } else if !self.app.engine.status.message.is_empty() {
            box_fill(&p, rect(cx - 216., y, 432., 133.), 17., INK, RIM);
            let r = rect(cx - 194., y + 17., 360., 101.);
            ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                ScrollArea::vertical().max_height(100.).show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(&self.app.engine.status.message)
                                .size(14.)
                                .color(W),
                        )
                        .wrap()
                        .selectable(true),
                    );
                });
            });
            if chip(ui, rect(cx + 171., y + 10., 32., 30.), "×", Chip::NORMAL) {
                self.app.engine.status.message.clear();
            }
        }
    }
    pub fn strip(&mut self, ui: &mut Ui) {
        let a = self.app.appearance;
        let p = ui.painter().clone();
        let area = ui.ctx().content_rect();
        if self.inline && area.height() > 70. {
            box_fill(&p, area.shrink(3.), 23., Color32::from_rgb(43, 42, 59), RIM);
        }
        let c = pos2(area.center().x, 32.);
        let r = center(c, a.width as f32, a.height as f32);
        glass(&p, r, a.sky as f32);
        self.field(ui, r);
        let logo = self.art.brand(ui, c, a, self.app.engine.status.level);
        let hit = if a.moving && a.phase > 0.01 { r } else { logo };
        let resp = ui
            .interact(hit, Id::new("sunrise"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            self.toggle(ui.ctx());
        }
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            self.dragging = true;
        }
        let hovered = ui.ctx().input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|q| r.expand2(vec2(43., 13.)).contains(q))
        });
        if (hovered || (!self.app.configured || self.inline) && !self.app.morph.minimized)
            && !a.moving
        {
            let cfg = pos2(r.right() + 21., c.y);
            p.circle_filled(cfg, 14., INK);
            gear(&p, cfg);
            if icon_button(ui, "settings", center(cfg, 28., 28.), "设置").clicked() {
                self.show(ui.ctx(), super::Page::Preferences);
            }
            if !self.app.morph.minimized {
                let fold = pos2(r.left() - 21., c.y);
                p.circle_filled(fold, 14., INK);
                label(&p, fold, Align2::CENTER_CENTER, "×", 17., W);
                if icon_button(ui, "fold", center(fold, 28., 28.), "停止并收起").clicked() {
                    self.app.fold();
                    self.allow_share = false;
                    self.yield_focus();
                }
            }
        }
        if self.compact() && a.sky > 0.15 {
            self.summary(ui, c.x);
        }
        if !self.app.morph.minimized {
            self.extras(ui, c.x);
        }
    }
}

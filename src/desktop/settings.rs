use super::{Desktop, paint::*};
use anyhow::{Context as _, Result};
use eframe::egui::*;
use groundrise::{
    platform,
    runtime::{app::Settings, gateway::ConfigAction},
};
use std::path::PathBuf;
use zeroize::Zeroize;

fn path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
    Some(base?.join("groundrise/preferences.json"))
}
pub fn load() -> Settings {
    let mut settings = path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(Settings::standard);
    settings.system = false;
    settings.local = false;
    settings
}
fn store(settings: &Settings) -> Result<()> {
    let path = path().context("未找到系统配置文件夹。")?;
    let dir = path.parent().context("配置文件夹无效。")?;
    std::fs::create_dir_all(dir)?;
    let mut saved = settings.clone();
    saved.system = false;
    let pending = dir.join(format!("preferences-{}.tmp", std::process::id()));
    std::fs::write(&pending, serde_json::to_vec_pretty(&saved)?)?;
    std::fs::rename(pending, path)?;
    Ok(())
}
fn card(p: &Painter, r: Rect) {
    box_fill(p, r, 17., Color32::from_rgb(42, 41, 49), RIM);
}
fn option(ui: &mut Ui, top: f32, title: &str, labels: &[&str], value: &mut usize) {
    label(
        ui.painter(),
        pos2(51., top + 16.),
        Align2::LEFT_CENTER,
        title,
        14.,
        W,
    );
    let w = 250. / labels.len() as f32;
    for (i, &text) in labels.iter().enumerate() {
        if chip(
            ui,
            rect(217. + w * i as f32, top, w - 4., 31.),
            text,
            Chip {
                selected: i == *value,
                enabled: true,
            },
        ) {
            *value = i;
        }
    }
}
enum Device {
    Desktop,
    Microphone,
}
impl Desktop {
    fn status(&self, ui: &mut Ui, top: f32, device: Device) {
        let (title, on) = match device {
            Device::Desktop => (
                if cfg!(windows) {
                    "Windows 桌面"
                } else {
                    "X11 桌面"
                },
                self.devices.0,
            ),
            Device::Microphone => ("默认麦克风", self.devices.1),
        };
        label(
            ui.painter(),
            pos2(52., top),
            Align2::LEFT_CENTER,
            title,
            14.,
            W,
        );
        label(
            ui.painter(),
            pos2(466., top),
            Align2::RIGHT_CENTER,
            if on { "可用" } else { "待检查" },
            13.,
            if on {
                Color32::from_rgb(109, 220, 174)
            } else {
                ORANGE
            },
        );
    }
    pub fn save(&mut self, next: Settings) {
        if self.app.settings == next {
            return;
        }
        self.app.set_settings(next);
        if store(&self.app.settings).is_err() {
            self.app.config_error = true;
            self.app.config_message = "设置已在本次会话生效，但无法写入偏好文件。".into();
        }
    }
    fn clear_key(&mut self, ctx: &Context) {
        self.key.zeroize();
        ctx.data_mut(|data| data.remove::<text_edit::TextEditState>(Id::new("credential")));
        self.confirm = false;
    }
    pub fn show(&mut self, ctx: &Context, page: super::Page) {
        let open = page == super::Page::Preferences;
        self.app.stop("");
        self.allow_share = false;
        self.show_preferences = open;
        self.initial = false;
        self.clear_key(ctx);
        if open {
            self.tab = 0;
            if !self.app.busy_api() {
                self.configure(ConfigAction::Status);
            }
        } else {
            self.focus = true;
            self.app.expand();
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }
    fn configure(&mut self, action: ConfigAction) {
        let key = match action {
            ConfigAction::Save => std::mem::take(&mut self.key),
            ConfigAction::Test => self.key.clone(),
            _ => Default::default(),
        };
        if let Err(e) = self.app.configure(action, key) {
            self.app.config_message = e.to_string();
            self.app.config_error = true;
        }
    }
    fn connection(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        let active = self.app.configured;
        let ready = !self.app.busy_api();
        card(&p, rect(26., 145., 468., 211.));
        label(
            &p,
            pos2(49., 177.),
            Align2::LEFT_CENTER,
            "OpenAI API Key",
            17.,
            W,
        );
        if chip(ui, rect(363., 162., 107., 30.), "获取密钥 ↗", Chip::NORMAL) {
            ui.ctx()
                .open_url(OpenUrl::new_tab("https://platform.openai.com/api-keys"));
        }
        let field = rect(47., 202., 426., 44.);
        box_fill(&p, field, 11., INK, RIM);
        let edit = ui.put(
            field.shrink2(vec2(13., 7.)),
            TextEdit::singleline(&mut *self.key)
                .id(Id::new("credential"))
                .frame(false)
                .password(true)
                .font(FontId::proportional(14.))
                .vertical_align(Align::Center)
                .hint_text(
                    RichText::new(if active {
                        "已保存，输入新密钥可替换"
                    } else {
                        "粘贴你的 API Key"
                    })
                    .color(MUTED),
                )
                .char_limit(2048),
        );
        let has_key = !self.key.trim().is_empty();
        let submit =
            edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && ready && has_key;
        if self.confirm {
            label(
                &p,
                pos2(47., 276.),
                Align2::LEFT_CENTER,
                "从系统凭据中移除这把密钥？",
                13.,
                W,
            );
            if chip(ui, rect(302., 259., 73., 33.), "取消", Chip::NORMAL) {
                self.confirm = false;
            }
            if chip(
                ui,
                rect(383., 259., 90., 33.),
                "确认移除",
                Chip {
                    selected: true,
                    enabled: ready,
                },
            ) {
                self.clear_key(ui.ctx());
                self.configure(ConfigAction::Remove);
            }
        } else {
            if chip(
                ui,
                rect(47., 259., 97., 33.),
                "测试连接",
                Chip {
                    selected: false,
                    enabled: ready && (has_key || active),
                },
            ) {
                self.configure(ConfigAction::Test);
            }
            if active
                && chip(
                    ui,
                    rect(152., 259., 63., 33.),
                    "移除",
                    Chip {
                        selected: false,
                        enabled: ready,
                    },
                )
            {
                self.confirm = true;
            }
            if chip(
                ui,
                rect(355., 259., 118., 33.),
                "验证并保存",
                Chip {
                    selected: true,
                    enabled: ready && has_key,
                },
            ) || submit
            {
                self.configure(ConfigAction::Save);
                self.clear_key(ui.ctx());
            }
        }
        let message = if !ready {
            "正在连接…"
        } else {
            &self.app.config_message
        };
        paragraph(
            &p,
            rect(49., 302., 419., 48.),
            message,
            13.,
            if self.app.config_error { ORANGE } else { MUTED },
        );
        card(&p, rect(26., 369., 468., 111.));
        label(
            &p,
            pos2(48., 397.),
            Align2::LEFT_CENTER,
            "OpenAI Realtime",
            15.,
            W,
        );
        sound(&p, pos2(456., 396.), 0.64);
        let vault = if cfg!(windows) {
            "Windows 凭据管理器"
        } else {
            "系统密钥环"
        };
        paragraph(
            &p,
            rect(48., 417., 420., 55.),
            &format!(
                "密钥存入{vault}。测试连接不会发送屏幕或声音。使用模型时按你的 API 用量计费。"
            ),
            13.,
            MUTED,
        );
    }
    fn controls(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        card(&p, rect(26., 145., 468., 335.));
        let mut next = self.app.settings.clone();
        let mut speed = next.speed as usize;
        let mut fast = usize::from(next.fast);
        let mut system = usize::from(next.system);
        option(ui, 163., "操作速度", &["慢速", "平衡", "快速"], &mut speed);
        option(ui, 204., "模型速度", &["默认", "最快"], &mut fast);
        option(ui, 245., "鼠标", &["独立指针", "系统鼠标"], &mut system);
        next.speed = speed as u8;
        next.fast = fast > 0;
        next.system = system > 0;
        label(&p, pos2(50., 307.), Align2::LEFT_CENTER, "共享范围", 14., W);
        let selected = self.app.selected.as_ref();
        let mut target = selected;
        let title = selected.map_or_else(
            || "整个显示器".to_owned(),
            |w| w.title.chars().take(13).collect(),
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(rect(215., 289., 197., 41.)),
            |ui| {
                ui.spacing_mut().interact_size.y = 29.;
                ComboBox::from_id_salt("target")
                    .width(196.)
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut target, None, "整个显示器");
                        for w in &self.windows {
                            let title = w.title.chars().take(22).collect::<String>();
                            ui.selectable_value(&mut target, Some(w), title);
                        }
                    });
            },
        );
        if selected != target {
            self.app.set_target(target.cloned());
        }
        if chip(ui, rect(418., 289., 51., 31.), "刷新", Chip::NORMAL) {
            self.windows = platform::windows();
        }
        label(
            &p,
            pos2(50., 348.),
            Align2::LEFT_CENTER,
            "显示本机更新和模型接收帧数",
            14.,
            W,
        );
        if chip(
            ui,
            rect(390., 332., 79., 31.),
            if next.rates { "已开启" } else { "已关闭" },
            Chip {
                selected: next.rates,
                enabled: true,
            },
        ) {
            next.rates = !next.rates;
        }
        let field = rect(48., 380., 420., 42.);
        box_fill(&p, field, 11., INK, RIM);
        ui.put(
            field.shrink2(vec2(11., 8.)),
            TextEdit::singleline(&mut next.preference)
                .frame(false)
                .vertical_align(Align::Center)
                .hint_text(RichText::new("自定义指令，例如“请用简短中文回答”").color(MUTED))
                .char_limit(800),
        );
        paragraph(
            &p,
            rect(48., 433., 420., 42.),
            if next.system {
                "系统鼠标会移动真实指针，请保持目标窗口在前台。"
            } else {
                "独立指针向窗口投递点击，部分应用只接受前台操作。"
            },
            13.,
            MUTED,
        );
        self.save(next);
    }
    fn devices(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        card(&p, rect(26., 145., 468., 213.));
        self.status(ui, 180., Device::Desktop);
        self.status(ui, 225., Device::Microphone);
        if chip(ui, rect(47., 263., 107., 31.), "重新检测", Chip::NORMAL) {
            self.devices = (platform::trusted(), platform::allowed());
        }
        paragraph(
            &p,
            rect(48., 308., 418., 44.),
            if cfg!(windows) {
                "需要允许桌面应用访问麦克风。管理员窗口和受保护的视频可能无法操作。"
            } else {
                "桌面标注需要 X11 和合成器。Wayland 下可在练习相册中试用语音和标注。"
            },
            13.,
            MUTED,
        );
        card(&p, rect(26., 371., 468., 109.));
        paragraph(
            &p,
            rect(48., 392., 418., 75.),
            "Ctrl + 空格 可唤起或收起浮窗。实时语音会共享麦克风和所选画面。需要输入密码时，请先停止共享，自己完成验证。",
            14.,
            W,
        );
    }
    pub fn preferences(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        box_fill(&p, rect(6., 6., 508., 538.), 22., INK, RIM);
        let drag = ui.interact(
            rect(21., 15., 479., 68.),
            Id::new("move_settings"),
            Sense::drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        p.image(self.art.logo.id(), rect(31., 26., 48., 48.), UV, W);
        label(
            &p,
            pos2(92., 41.),
            Align2::LEFT_CENTER,
            "Groundrise",
            23.,
            W,
        );
        label(
            &p,
            pos2(93., 64.),
            Align2::LEFT_CENTER,
            "实时桌面助手",
            13.,
            MUTED,
        );
        label(
            &p,
            pos2(480., 49.),
            Align2::RIGHT_CENTER,
            &self.app.api,
            13.,
            if self.app.configured {
                Color32::LIGHT_GREEN
            } else {
                ORANGE
            },
        );
        for (i, name) in ["连接", "操作", "权限"].iter().enumerate() {
            if chip(
                ui,
                rect(26. + 158. * i as f32, 93., 152., 36.),
                name,
                Chip {
                    selected: self.tab == i,
                    enabled: true,
                },
            ) {
                if i != self.tab {
                    self.clear_key(ui.ctx());
                }
                self.tab = i;
                if i == 1 {
                    self.windows = platform::windows()
                }
                if i == 2 {
                    self.devices = (platform::trusted(), platform::allowed())
                }
            }
        }
        match self.tab {
            0 => self.connection(ui),
            1 => self.controls(ui),
            _ => self.devices(ui),
        }
        if chip(
            ui,
            rect(26., 495., 137., 33.),
            if self.app.practice {
                "返回桌面"
            } else {
                "打开练习相册"
            },
            Chip::NORMAL,
        ) {
            self.app.set_scope(if self.app.practice {
                groundrise::runtime::app::Scope::Desktop
            } else {
                groundrise::runtime::app::Scope::Album
            });
            self.show(ui.ctx(), super::Page::Bar);
        }
        if chip(ui, rect(176., 495., 66., 33.), "退出", Chip::NORMAL) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        label(
            &p,
            pos2(396., 511.),
            Align2::RIGHT_CENTER,
            "连按两次 Esc 停止",
            12.,
            MUTED,
        );
        if chip(ui, rect(406., 495., 88., 33.), "完成", Chip::NORMAL) {
            self.show(ui.ctx(), super::Page::Bar);
        }
    }
}

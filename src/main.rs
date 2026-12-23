//! trans-helper 桌面端：一个基于 egui 的翻译界面。

mod theme;
mod widgets;

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, FontId, Layout, Rect, Sense, pos2, vec2};
use trans_helper::{GoogleClients5, Lang, Translator};

use crate::theme::Palette;
use crate::widgets::{CardAction, ChipIcon, ChipVariant, Placeholder, Tone};

const TITLE: &str = "trans-helper";
const ENGINE_LABEL: &str = "Google 翻译";
const INPUT_ID: &str = "trans_helper_input";
const OUTPUT_ID: &str = "trans_helper_output";
/// 复制成功后「已复制」提示的保留时长。
const COPIED_FEEDBACK: Duration = Duration::from_millis(1700);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(app_icon())
            .with_inner_size([920.0, 680.0])
            .with_min_inner_size([560.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// 界面当前所处的状态。
enum Status {
    Idle,
    Translating,
    Failed(String),
}

struct App {
    translator: Arc<dyn Translator>,
    runtime: tokio::runtime::Runtime,
    input: String,
    output: String,
    source: Option<Lang>,
    target: Lang,
    status: Status,
    /// 正在等待的后台翻译结果。
    pending: Option<mpsc::Receiver<Result<String, String>>>,
    /// 是否使用深色主题。
    dark: bool,
    /// 「已复制」提示的截止时间。
    copied_until: Option<Instant>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let dark = cc
            .egui_ctx
            .system_theme()
            .map(|theme| theme == egui::Theme::Dark)
            .unwrap_or(false);
        theme::install_fonts(&cc.egui_ctx);
        theme::install_style(&cc.egui_ctx);
        theme::apply_theme(&cc.egui_ctx, dark);

        Self {
            translator: Arc::new(GoogleClients5::default()),
            runtime: tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败"),
            input: String::new(),
            output: String::new(),
            source: None,
            target: Lang::ZhHans,
            status: Status::Idle,
            pending: None,
            dark,
            copied_until: None,
        }
    }

    fn palette(&self) -> Palette {
        Palette::for_mode(self.dark)
    }

    fn is_translating(&self) -> bool {
        matches!(self.status, Status::Translating)
    }

    /// 在后台发起一次翻译，结果通过通道送回界面线程。
    fn request_translate(&mut self, ctx: &egui::Context) {
        if self.is_translating() || self.input.trim().is_empty() {
            return;
        }
        let text = self.input.clone();
        let (source, target) = (self.source, self.target);
        let translator = Arc::clone(&self.translator);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();

        self.runtime.spawn(async move {
            let result = translator
                .translate(&text, source, target)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
            // 唤醒界面线程去读取结果
            ctx.request_repaint();
        });

        self.pending = Some(rx);
        self.status = Status::Translating;
        self.copied_until = None;
    }

    /// 收取后台翻译结果（非阻塞）。
    fn poll_translation(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(translated)) => {
                self.pending = None;
                self.output = translated;
                self.status = Status::Idle;
                self.copied_until = None;
            }
            Ok(Err(err)) => {
                self.pending = None;
                self.status = Status::Failed(err);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.status = Status::Failed("翻译任务意外中断".to_owned());
            }
        }
    }

    /// 语言组合变化后，旧的译文与错误提示不再对应当前设置，清掉它们。
    fn invalidate_result(&mut self) {
        if !self.output.is_empty() {
            self.output.clear();
        }
        self.copied_until = None;
        if matches!(self.status, Status::Failed(_)) {
            self.status = Status::Idle;
        }
    }

    /// 交换源/目标语言，并把当前译文挪到输入框。
    fn swap_languages(&mut self) {
        let old_source = self.source;
        self.source = Some(self.target);
        self.target = match old_source {
            Some(lang) if lang != self.target => lang,
            _ => {
                if self.target == Lang::ZhHans {
                    Lang::En
                } else {
                    Lang::ZhHans
                }
            }
        };
        if !self.output.is_empty() {
            self.input = std::mem::take(&mut self.output);
        }
        self.output.clear();
        self.status = Status::Idle;
        self.copied_until = None;
    }

    // -----------------------------------------------------------------------
    // 语言桥
    // -----------------------------------------------------------------------

    fn bridge(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, ctx: &egui::Context) {
        widgets::paint_bridge(ui.painter(), rect, p);

        let inner = rect.shrink2(vec2(12.0, 12.0));
        let cy = inner.center().y;
        let gap = 8.0;
        let swap_size = 42.0;
        let button_w = 122.0;
        let button_h = 52.0;
        let selector_h = 56.0;

        let selectors_w = ((inner.width() - button_w - swap_size - gap * 2.0 - 12.0) / 2.0)
            .floor()
            .clamp(130.0, 300.0);

        let source_rect = Rect::from_min_size(
            pos2(inner.left(), cy - selector_h * 0.5),
            vec2(selectors_w, selector_h),
        );
        let swap_rect = Rect::from_center_size(
            pos2(source_rect.right() + gap + swap_size * 0.5, cy),
            vec2(swap_size, swap_size),
        );
        let target_rect = Rect::from_min_size(
            pos2(swap_rect.right() + gap, cy - selector_h * 0.5),
            vec2(selectors_w, selector_h),
        );
        let button_rect = Rect::from_min_size(
            pos2(inner.right() - button_w, cy - button_h * 0.5),
            vec2(button_w, button_h),
        );

        // 翻译进行中时锁定语言选择，避免结果与界面显示的语言不一致
        let busy = self.is_translating();

        // 源语言
        let mut source_options: Vec<(Option<Lang>, &'static str, &'static str)> =
            Vec::with_capacity(Lang::ALL.len() + 1);
        source_options.push((None, "自动检测", "auto"));
        source_options.extend(
            Lang::ALL
                .iter()
                .map(|&lang| (Some(lang), lang_label(lang), lang.code())),
        );
        let source_name = self.source.map_or("自动检测", lang_label);
        let source_code = self.source.map_or("auto", Lang::code);
        if let Some(new_source) = widgets::language_picker(
            ui,
            "source_lang",
            source_rect,
            !busy,
            "源语言",
            source_name,
            source_code,
            &source_options,
            self.source,
            p,
        ) && new_source != self.source
        {
            self.source = new_source;
            self.invalidate_result();
        }

        // 交换
        if widgets::swap_button(ui, swap_rect, !busy, p).clicked() {
            self.swap_languages();
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(INPUT_ID)));
            ctx.request_repaint();
        }

        // 目标语言
        let target_options: Vec<(Lang, &'static str, &'static str)> = Lang::ALL
            .iter()
            .map(|&lang| (lang, lang_label(lang), lang.code()))
            .collect();
        if let Some(new_target) = widgets::language_picker(
            ui,
            "target_lang",
            target_rect,
            !busy,
            "目标语言",
            lang_label(self.target),
            self.target.code(),
            &target_options,
            self.target,
            p,
        ) && new_target != self.target
        {
            self.target = new_target;
            self.invalidate_result();
        }

        // 翻译
        let can_translate = !busy && !self.input.trim().is_empty();
        if widgets::primary_button(ui, button_rect, can_translate, busy, p).clicked() {
            self.request_translate(ctx);
        }
    }

    // -----------------------------------------------------------------------
    // 原文 / 译文卡片
    // -----------------------------------------------------------------------

    fn source_card(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, ctx: &egui::Context) {
        let busy = self.is_translating();
        let focused = ctx.memory(|m| m.has_focus(egui::Id::new(INPUT_ID)));
        let count = format!("{} 字符", self.input.chars().count());
        let detail = self.source.map_or("自动检测", lang_label);
        let action = if self.input.is_empty() {
            None
        } else {
            Some((
                "clear_input",
                CardAction {
                    label: "清空",
                    icon: ChipIcon::Clear,
                    variant: ChipVariant::Subtle,
                    enabled: !busy,
                },
            ))
        };

        let mut changed = false;
        let mut clear_clicked = false;

        widgets::card_in_rect(ui, "source_card", rect, p, focused, |ui| {
            let row = ui
                .allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover())
                .0;
            if let Some(resp) = widgets::card_header(ui, row, "原文", detail, &count, action, p) {
                clear_clicked = resp.clicked();
            }
            ui.add_space(8.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, p.border);
            ui.add_space(12.0);

            let body = ui.available_rect_before_wrap();
            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("source_body")
                    .max_rect(body)
                    .layout(Layout::top_down(Align::Min)),
            );

            let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                let mut job = egui::text::LayoutJob::simple(
                    buf.as_str().to_owned(),
                    FontId::proportional(17.0),
                    p.ink,
                    wrap_width,
                );
                for section in &mut job.sections {
                    section.format.line_height = Some(28.0);
                }
                ui.fonts_mut(|f| f.layout_job(job))
            };

            let hint = egui::RichText::new("在这里输入或粘贴要翻译的文字…")
                .size(17.0)
                .line_height(Some(28.0))
                .color(p.muted);

            let scroll = egui::ScrollArea::vertical()
                .id_salt("source_scroll")
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(&mut body_ui, |ui| {
                    let edit = egui::TextEdit::multiline(&mut self.input)
                        .id(egui::Id::new(INPUT_ID))
                        .frame(egui::Frame::new())
                        .margin(egui::Margin::ZERO)
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(body.width(), body.height()))
                        .hint_text(hint)
                        .font(FontId::proportional(17.0))
                        .text_color(p.ink)
                        .layouter(&mut layouter);
                    ui.add(edit)
                });
            changed = scroll.inner.changed();
        });

        if clear_clicked {
            self.input.clear();
            self.output.clear();
            self.status = Status::Idle;
            self.copied_until = None;
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(INPUT_ID)));
            ctx.request_repaint();
        } else if changed && matches!(self.status, Status::Failed(_)) {
            // 用户开始修改原文后收起上一次的错误提示
            self.status = Status::Idle;
            ctx.request_repaint();
        }
    }

    fn target_card(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, ctx: &egui::Context) {
        let busy = self.is_translating();
        let focused = ctx.memory(|m| m.has_focus(egui::Id::new(OUTPUT_ID)));
        let copied = self
            .copied_until
            .is_some_and(|until| Instant::now() < until);
        let count = format!("{} 字符", self.output.chars().count());
        let detail = lang_label(self.target);
        let action = if self.output.is_empty() {
            None
        } else if copied {
            Some((
                "copy_output",
                CardAction {
                    label: "已复制",
                    icon: ChipIcon::Check,
                    variant: ChipVariant::Done,
                    enabled: true,
                },
            ))
        } else {
            Some((
                "copy_output",
                CardAction {
                    label: "复制",
                    icon: ChipIcon::Copy,
                    variant: ChipVariant::Accent,
                    enabled: true,
                },
            ))
        };

        let mut copy_clicked = false;

        widgets::card_in_rect(ui, "target_card", rect, p, focused, |ui| {
            let row = ui
                .allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover())
                .0;
            if let Some(resp) = widgets::card_header(ui, row, "译文", detail, &count, action, p) {
                copy_clicked = resp.clicked();
            }
            ui.add_space(8.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, p.border);
            ui.add_space(12.0);

            let body = ui.available_rect_before_wrap();
            if self.output.is_empty() {
                let kind = if busy {
                    Placeholder::Busy
                } else if matches!(self.status, Status::Failed(_)) {
                    Placeholder::Failed
                } else {
                    Placeholder::Idle
                };
                let time = ui.input(|i| i.time);
                widgets::paint_placeholder(ui.painter(), body, kind, p, time);
                if busy {
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
                return;
            }

            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("target_body")
                    .max_rect(body)
                    .layout(Layout::top_down(Align::Min)),
            );
            let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                let mut job = egui::text::LayoutJob::simple(
                    buf.as_str().to_owned(),
                    FontId::proportional(17.0),
                    p.ink,
                    wrap_width,
                );
                for section in &mut job.sections {
                    section.format.line_height = Some(28.0);
                }
                ui.fonts_mut(|f| f.layout_job(job))
            };

            // 以只读方式传入译文：可选中、可复制，但不能编辑
            let mut output_text = self.output.as_str();
            egui::ScrollArea::vertical()
                .id_salt("output_scroll")
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(&mut body_ui, |ui| {
                    let edit = egui::TextEdit::multiline(&mut output_text)
                        .id(egui::Id::new(OUTPUT_ID))
                        .frame(egui::Frame::new())
                        .margin(egui::Margin::ZERO)
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(body.width(), body.height()))
                        .font(FontId::proportional(17.0))
                        .text_color(p.ink)
                        .layouter(&mut layouter);
                    ui.add(edit)
                });
        });

        if copy_clicked {
            ctx.copy_text(self.output.clone());
            self.copied_until = Some(Instant::now() + COPIED_FEEDBACK);
            ctx.request_repaint_after(COPIED_FEEDBACK);
            ctx.request_repaint();
        }
    }

    fn footer(&self, ui: &mut egui::Ui, rect: Rect, p: &Palette) {
        let (tone, text) = match &self.status {
            Status::Translating => (Tone::Active, "正在翻译，请稍候…".to_owned()),
            Status::Failed(err) => (Tone::Danger, format!("翻译失败：{err}")),
            Status::Idle if !self.output.is_empty() => (Tone::Success, "译文已生成".to_owned()),
            Status::Idle => (Tone::Neutral, "就绪，输入文字即可开始翻译".to_owned()),
        };
        widgets::footer(ui, rect, p, tone, &text, self.is_translating());
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_translation();
        let ctx = ui.ctx().clone();
        let p = self.palette();

        // 整窗底色
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, p.canvas);

        // Ctrl + Enter 触发翻译（先于输入框处理，避免同时插入换行）
        let shortcut = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        if shortcut {
            self.request_translate(&ctx);
        }

        // 居中内容区
        let narrow = full.width() < 760.0;
        let pad_x = if narrow { 20.0 } else { 28.0 };
        let pad_top = if full.height() < 600.0 { 16.0 } else { 22.0 };
        let content_w = (full.width() - pad_x * 2.0).clamp(100.0, 1040.0);
        let left = full.center().x - content_w * 0.5;
        let top = full.top() + pad_top;
        let content_h = (full.height() - pad_top - 16.0).max(220.0);

        // 顶部品牌栏
        let header_rect = Rect::from_min_size(pos2(left, top), vec2(content_w, 44.0));
        if widgets::header(ui, header_rect, &p, ENGINE_LABEL) {
            self.dark = !self.dark;
            theme::apply_theme(&ctx, self.dark);
            ctx.request_repaint();
            return;
        }

        // 语言桥
        let gap = 14.0;
        let bridge_rect = Rect::from_min_size(
            pos2(left, header_rect.bottom() + gap),
            vec2(content_w, widgets::BRIDGE_HEIGHT),
        );
        self.bridge(ui, bridge_rect, &p, &ctx);

        // 原文 / 译文卡片与底部状态栏
        let footer_h = 26.0;
        let panes_top = bridge_rect.bottom() + gap;
        let footer_rect = Rect::from_min_size(
            pos2(left, top + content_h - footer_h),
            vec2(content_w, footer_h),
        );
        let panes_h = (footer_rect.top() - 12.0 - panes_top).max(120.0);

        if narrow {
            let card_gap = 12.0;
            let card_h = ((panes_h - card_gap) * 0.5).floor();
            let top_rect = Rect::from_min_size(pos2(left, panes_top), vec2(content_w, card_h));
            let bottom_rect = Rect::from_min_size(
                pos2(left, panes_top + card_h + card_gap),
                vec2(content_w, panes_h - card_h - card_gap),
            );
            self.source_card(ui, top_rect, &p, &ctx);
            self.target_card(ui, bottom_rect, &p, &ctx);
        } else {
            let card_gap = 14.0;
            let card_w = ((content_w - card_gap) * 0.5).floor();
            let left_rect = Rect::from_min_size(pos2(left, panes_top), vec2(card_w, panes_h));
            let right_rect = Rect::from_min_size(
                pos2(left + card_w + card_gap, panes_top),
                vec2(content_w - card_w - card_gap, panes_h),
            );
            self.source_card(ui, left_rect, &p, &ctx);
            self.target_card(ui, right_rect, &p, &ctx);
        }

        self.footer(ui, footer_rect, &p);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette().canvas.to_normalized_gamma_f32()
    }
}

/// 语言的界面显示名。
fn lang_label(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhHans => "简体中文",
        Lang::ZhHant => "繁体中文",
        Lang::En => "英语",
        Lang::Ja => "日语",
        Lang::Ko => "韩语",
        Lang::Fr => "法语",
        Lang::De => "德语",
        Lang::Es => "西班牙语",
        Lang::Ru => "俄语",
        Lang::Pt => "葡萄牙语",
        Lang::It => "意大利语",
        Lang::Ar => "阿拉伯语",
        Lang::Th => "泰语",
        Lang::Vi => "越南语",
        Lang::Id => "印尼语",
        Lang::Nl => "荷兰语",
        Lang::Pl => "波兰语",
        Lang::Tr => "土耳其语",
    }
}

// ---------------------------------------------------------------------------
// 应用图标
// ---------------------------------------------------------------------------

fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// 程序化生成 64×64 应用图标：强调色圆角方块 + 一对反向箭头。
fn app_icon() -> egui::IconData {
    const SIZE: u32 = 64;
    const ACCENT: [u8; 3] = [0x36, 0x58, 0xE8];
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // 圆角方块的符号距离
            let qx = (px - 32.0).abs() - (32.0 - 14.0);
            let qy = (py - 32.0).abs() - (32.0 - 14.0);
            let box_d =
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 14.0;
            let box_cover = (0.5 - box_d).clamp(0.0, 1.0);
            if box_cover <= 0.0 {
                continue;
            }

            // 白色双向箭头
            let seg =
                |ax: f32, ay: f32, bx: f32, by: f32| segment_distance(px, py, ax, ay, bx, by) - 2.4;
            let arrow_d = seg(17.0, 24.0, 45.0, 24.0)
                .min(seg(36.0, 15.0, 45.0, 24.0))
                .min(seg(36.0, 33.0, 45.0, 24.0))
                .min(seg(47.0, 40.0, 19.0, 40.0))
                .min(seg(28.0, 31.0, 19.0, 40.0))
                .min(seg(28.0, 49.0, 19.0, 40.0));
            let arrow_cover = (0.5 - arrow_d).clamp(0.0, 1.0);

            let i = ((y * SIZE + x) * 4) as usize;
            for c in 0..3 {
                let base = ACCENT[c] as f32;
                let mixed = base + (255.0 - base) * arrow_cover;
                rgba[i + c] = mixed.round() as u8;
            }
            rgba[i + 3] = (box_cover * 255.0).round() as u8;
        }
    }

    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

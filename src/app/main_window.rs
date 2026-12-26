//! 主窗口：翻译工作区的状态与绘制。
//!
//! 一次翻译会话的输入、输出、语言选择、引擎切换与后台翻译的生命周期都在这里管理，
//! 品牌栏、语言桥、原文 / 译文卡片与底部状态栏的绘制也归这里。
//! 托盘、划词浮窗与窗口显隐由 [`App`](super::App) 负责协调。

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, FontId, Layout, Rect, pos2, vec2};
use trans_helper::{Engine, Lang, Translator};

use super::lang_label;
use super::theme::Palette;
use super::widgets::{self, CardAction, ChipIcon, ChipVariant, Placeholder, Tone};

const INPUT_ID: &str = "trans_helper_input";
const OUTPUT_ID: &str = "trans_helper_output";
/// 复制成功后「已复制」提示的保留时长。
const COPIED_FEEDBACK: Duration = Duration::from_millis(1700);

/// 主窗口绘制后需要 `App` 处理的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MainAction {
    /// 本帧没有需要 `App` 处理的事情。
    None,
    /// 用户点击了主题切换：`dark` 由 `App` 持有（窗口底色与划词浮窗共用），
    /// 交给 `App` 翻转并同步到浮窗。
    ToggleTheme,
}

/// 界面当前所处的状态。
enum Status {
    Idle,
    Translating,
    Failed(String),
}

/// 主窗口（翻译工作区）：翻译会话的状态与全部界面绘制。
pub(super) struct MainWindow {
    /// 当前翻译引擎（顶部品牌栏可切换）。
    engine: Engine,
    /// 当前引擎对应的翻译器；划词浮窗共用同一个。
    translator: Arc<dyn Translator>,
    /// 发起后台翻译用的运行时句柄（运行时本体由 `App` 持有）。
    runtime: tokio::runtime::Handle,
    input: String,
    output: String,
    source: Option<Lang>,
    target: Lang,
    status: Status,
    /// 正在等待的后台翻译结果。
    pending: Option<mpsc::Receiver<Result<String, String>>>,
    /// 「已复制」提示的截止时间。
    copied_until: Option<Instant>,
}

impl MainWindow {
    pub(super) fn new(engine: Engine, runtime: tokio::runtime::Handle) -> Self {
        Self {
            engine,
            translator: engine.create(),
            runtime,
            input: String::new(),
            output: String::new(),
            source: None,
            target: Lang::ZhHans,
            status: Status::Idle,
            pending: None,
            copied_until: None,
        }
    }

    /// 当前翻译器，供划词浮窗共用同一个引擎。
    pub(super) fn translator(&self) -> &Arc<dyn Translator> {
        &self.translator
    }

    /// 当前目标语言，划词浮窗据此选择默认的目标语言。
    pub(super) fn target(&self) -> Lang {
        self.target
    }

    /// 从划词浮窗「在主窗口打开」进入：填入原文与目标语言并立即发起翻译。
    pub(super) fn open_and_translate(&mut self, ctx: &egui::Context, text: String, target: Lang) {
        self.input = text;
        self.source = None;
        self.target = target;
        self.output.clear();
        self.pending = None;
        self.status = Status::Idle;
        self.copied_until = None;
        self.request_translate(ctx);
    }

    /// 收取后台翻译结果（非阻塞）。窗口隐藏到托盘时 `App::logic` 仍会调用。
    pub(super) fn poll_translation(&mut self) {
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

    fn is_translating(&self) -> bool {
        matches!(self.status, Status::Translating)
    }

    /// 切换翻译引擎，并收拢新引擎不支持的语言选择。
    fn set_engine(&mut self, engine: Engine) {
        if engine == self.engine {
            return;
        }
        self.engine = engine;
        self.translator = engine.create();
        let supported = self.translator.supported_languages();
        if !supported.contains(&self.target) {
            self.target = if supported.contains(&Lang::ZhHans) {
                Lang::ZhHans
            } else {
                supported[0]
            };
        }
        if let Some(source) = self.source
            && !supported.contains(&source)
        {
            self.source = None;
        }
        self.invalidate_result();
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
            // 唤醒主视口的界面线程去读取结果（多视口下 request_repaint 只作用于最后一个视口）
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });

        self.pending = Some(rx);
        self.status = Status::Translating;
        self.copied_until = None;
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
    // 界面
    // -----------------------------------------------------------------------

    /// 绘制主窗口；返回需要 `App` 处理的动作（目前只有主题切换）。
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, dark: bool) -> MainAction {
        let ctx = ui.ctx().clone();
        let p = Palette::for_mode(dark);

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
        let engine_options: [(&str, &str, &str); 4] =
            Engine::ALL.map(|engine| (engine.label(), engine.tag(), engine.description()));
        let header_action = widgets::header(
            ui,
            header_rect,
            &p,
            !self.is_translating(),
            &engine_options,
            self.engine.index(),
        );
        if header_action.toggle_theme {
            return MainAction::ToggleTheme;
        }
        if let Some(index) = header_action.selected_engine
            && let Some(&engine) = Engine::ALL.get(index)
        {
            self.set_engine(engine);
            ctx.request_repaint();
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
        MainAction::None
    }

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
        let supported = self.translator.supported_languages();
        let mut source_options: Vec<(Option<Lang>, &'static str, &'static str)> =
            Vec::with_capacity(supported.len() + 1);
        source_options.push((None, "自动检测", "auto"));
        source_options.extend(
            supported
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
        let target_options: Vec<(Lang, &'static str, &'static str)> = supported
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
            if let Some(resp) = widgets::card_header_row(ui, "原文", detail, &count, action, p) {
                clear_clicked = resp.clicked();
            }

            let body = ui.available_rect_before_wrap();
            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("source_body")
                    .max_rect(body)
                    .layout(Layout::top_down(Align::Min)),
            );

            let mut layouter = body_layouter(p);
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
            if let Some(resp) = widgets::card_header_row(ui, "译文", detail, &count, action, p) {
                copy_clicked = resp.clicked();
            }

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
            let mut layouter = body_layouter(p);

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

/// 正文编辑框的排版闭包：17px 正文、28px 行高。
fn body_layouter(
    p: &Palette,
) -> impl FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> Arc<egui::Galley> + 'static {
    let ink = p.ink;
    move |ui, buf, wrap_width| {
        let mut job = egui::text::LayoutJob::simple(
            buf.as_str().to_owned(),
            FontId::proportional(17.0),
            ink,
            wrap_width,
        );
        for section in &mut job.sections {
            section.format.line_height = Some(28.0);
        }
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

//! 划词浮窗：独立的无边框置顶 egui 视口（`show_viewport_deferred`），分两个阶段：
//!
//! 1. **工具条**（[`Stage::Bar`]）：划选后先在光标旁弹出一条小横条，提供
//!    「翻译 / 在主窗口打开 / 复制」，此时还不会发起翻译请求；
//! 2. **翻译卡片**（[`Stage::Card`]）：点击「翻译」后同一个窗口展开为翻译弹窗。
//!
//! 状态放在 [`Popup`] 中，由 `Arc<Mutex<Popup>>` 在主窗口逻辑与视口回调之间共享。
//! 视口回调只绘制界面、更新共享状态并发出 [`Action`]；后台翻译与窗口开关仍由 `App` 处理。

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Button, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Stroke, Ui, Vec2,
    pos2, vec2,
};
use trans_helper::Lang;

use super::lang_label;
use crate::app::theme::{Palette, bold_font};

/// 翻译卡片尺寸（逻辑点）。
pub const CARD_SIZE: Vec2 = vec2(400.0, 260.0);
/// 工具条尺寸（逻辑点）：左右留白 + 三个按钮宽度 + 两个间距。
pub const BAR_SIZE: Vec2 = vec2(246.0, 38.0);
/// 工具条按钮高度与宽度。
const BAR_BTN_H: f32 = 28.0;
const BAR_PAD_X: f32 = 6.0;
const BAR_GAP: f32 = 4.0;
const BAR_TRANSLATE_W: f32 = 54.0;
const BAR_OPEN_W: f32 = 108.0;
const BAR_COPY_W: f32 = 64.0;
/// 「已复制」提示的保留时长。
const COPIED_FEEDBACK: Duration = Duration::from_millis(1600);
/// 浮窗相对鼠标松开点的偏移（逻辑点）。
const OFFSET: Vec2 = vec2(14.0, 18.0);
const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 12.0;
const HEADER_H: f32 = 22.0;
const SOURCE_H: f32 = 54.0;
const FOOTER_H: f32 = 30.0;
const GAP_S: f32 = 8.0;
const GAP_L: f32 = 12.0;

/// 浮窗对应的 egui 视口 ID。
pub fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("trans-helper-selection-popup")
}

/// 浮窗当前所处的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 划选后的小工具条：翻译 / 在主窗口打开 / 复制。
    Bar,
    /// 点击「翻译」后的翻译卡片。
    Card,
}

/// 翻译卡片的内容状态。
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Pending,
    Done(String),
    Failed(String),
}

/// 视口回传给界面线程的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
    /// 工具条上点了「翻译」：开始翻译并展开卡片。
    Translate,
    OpenInMain,
    Retry,
}

/// 浮窗共享状态。
pub struct Popup {
    pub dark: bool,
    pub stage: Stage,
    pub source: String,
    pub target: Lang,
    pub state: State,
    /// 「已复制」提示的截止时间（工具条复制原文 / 卡片复制译文共用）。
    pub copied_until: Option<Instant>,
    /// 是否已经获得过焦点：避免窗口刚创建、焦点状态尚未到来时被「失焦关闭」误杀。
    pub seen_focus: bool,
    /// 视口回调产生、等待 `App::logic` 处理的动作。
    pub action: Option<Action>,
}

/// 一个打开的浮窗：共享状态、两个阶段的左上角位置与划词代数。
pub struct PopupHandle {
    pub view: Arc<Mutex<Popup>>,
    /// 工具条阶段左上角位置（逻辑点）。
    pub bar_anchor: Pos2,
    /// 翻译卡片阶段左上角位置（逻辑点）。
    pub card_anchor: Pos2,
    /// 打开这个浮窗时的划词代数，用于匹配后台翻译结果。
    pub generation: u64,
}

impl PopupHandle {
    pub fn new(
        dark: bool,
        source: String,
        target: Lang,
        bar_anchor: Pos2,
        card_anchor: Pos2,
        generation: u64,
    ) -> Self {
        let popup = Popup {
            dark,
            stage: Stage::Bar,
            source,
            target,
            state: State::Pending,
            copied_until: None,
            seen_focus: false,
            action: None,
        };
        Self {
            view: Arc::new(Mutex::new(popup)),
            bar_anchor,
            card_anchor,
            generation,
        }
    }

    /// 锁定共享状态；即使互斥锁中毒也继续使用，不影响功能。
    pub fn lock(&self) -> MutexGuard<'_, Popup> {
        self.view
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 当前阶段对应的视口配置（工具条与翻译卡片尺寸、位置不同）。
    pub fn viewport_builder(&self) -> egui::ViewportBuilder {
        let (anchor, size) = match self.lock().stage {
            Stage::Bar => (self.bar_anchor, BAR_SIZE),
            Stage::Card => (self.card_anchor, CARD_SIZE),
        };
        builder_at(anchor, size)
    }

    /// 当前阶段在屏幕上的逻辑矩形（非 Windows 平台过滤自身窗口用）。
    pub fn rect(&self) -> Rect {
        match self.lock().stage {
            Stage::Bar => Rect::from_min_size(self.bar_anchor, BAR_SIZE),
            Stage::Card => Rect::from_min_size(self.card_anchor, CARD_SIZE),
        }
    }
}

/// 浮窗视口配置：无边框、不可缩放、不进任务栏、置顶，位置在 `anchor`。
fn builder_at(anchor: Pos2, size: Vec2) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title("trans-helper 划词翻译")
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_has_shadow(true)
        .with_always_on_top()
        .with_inner_size(size)
        .with_position(anchor)
}

fn is_han(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF
    )
}

fn is_kana(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF)
}

/// 划词方向：
/// - 中文（有汉字且没有假名）→ 译成英语
/// - 其他文字 → 译成主窗口当前的目标语言；目标本身就是英语时改译简体中文
///
/// 结果再按引擎支持的语言收拢。
pub fn target_for_selection(text: &str, preferred: Lang, supported: &[Lang]) -> Lang {
    let has_han = text.chars().any(is_han);
    let has_kana = text.chars().any(is_kana);
    let desired = if has_han && !has_kana {
        Lang::En
    } else if preferred == Lang::En {
        Lang::ZhHans
    } else {
        preferred
    };
    if supported.contains(&desired) {
        desired
    } else if supported.contains(&preferred) {
        preferred
    } else {
        supported.first().copied().unwrap_or(Lang::ZhHans)
    }
}

/// 把光标与工作区（均为逻辑点）换算为浮窗左上角：
/// 默认放在光标右下方；右边或下边放不下时向左 / 向上翻转，并夹回工作区之内。
fn place_in_work_area(cursor: Pos2, work: Rect, size: Vec2) -> Pos2 {
    let mut pos = cursor + OFFSET;
    if pos.x + size.x > work.max.x {
        pos.x = work.max.x - size.x;
    }
    if pos.y + size.y > work.max.y {
        pos.y = cursor.y - size.y - OFFSET.y;
    }
    pos.x = pos.x.max(work.min.x);
    pos.y = pos.y.max(work.min.y);
    pos
}

/// 光标附近工具条与翻译卡片的左上角位置（逻辑点），各自按自身尺寸避让屏幕边缘。
pub fn anchors_near_cursor(ctx: &egui::Context, x: f64, y: f64) -> (Pos2, Pos2) {
    let (cursor, work) = cursor_and_work_area(ctx, x, y);
    (
        place_in_work_area(cursor, work, BAR_SIZE),
        place_in_work_area(cursor, work, CARD_SIZE),
    )
}

/// 屏幕坐标 → egui 逻辑点（非 Windows 平台判断自身窗口矩形时使用）。
pub fn screen_to_logical(ctx: &egui::Context, x: f64, y: f64) -> Pos2 {
    cursor_and_work_area(ctx, x, y).0
}

/// 把划词松开点的屏幕坐标换算成 egui 逻辑点，并返回所在显示器的工作区（逻辑点）。
#[cfg(windows)]
fn cursor_and_work_area(ctx: &egui::Context, x: f64, y: f64) -> (Pos2, Rect) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    let fallback_work = || {
        let size = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or_else(|| vec2(1280.0, 800.0));
        Rect::from_min_size(Pos2::ZERO, size)
    };

    // `monio` 在 Windows 上报告的是物理像素；egui 的视口位置是逻辑点，
    // 需要按光标所在显示器的 DPI 缩放换算。
    let point = POINT {
        x: x.round() as i32,
        y: y.round() as i32,
    };
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    if monitor.0.is_null() {
        return (pos2(x as f32, y as f32), fallback_work());
    }

    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    let scale =
        match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } {
            Ok(()) if dpi_x > 0 => dpi_x as f32 / 96.0,
            _ => 1.0,
        };

    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (work, scale) = if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        let r = info.rcWork;
        (
            Rect::from_min_max(
                pos2(r.left as f32 / scale, r.top as f32 / scale),
                pos2(r.right as f32 / scale, r.bottom as f32 / scale),
            ),
            scale,
        )
    } else {
        (fallback_work(), 1.0)
    };

    (pos2(x as f32 / scale, y as f32 / scale), work)
}

/// 非 Windows 平台：`monio` 报告的坐标（macOS 为点数）按逻辑点处理，
/// 工作区取当前显示器大小（取不到时给一个保守的默认值）。
#[cfg(not(windows))]
fn cursor_and_work_area(ctx: &egui::Context, x: f64, y: f64) -> (Pos2, Rect) {
    let size = ctx
        .input(|i| i.viewport().monitor_size)
        .unwrap_or_else(|| vec2(1280.0, 800.0));
    (
        pos2(x as f32, y as f32),
        Rect::from_min_size(Pos2::ZERO, size),
    )
}

/// 让 `App::logic` 处理动作：记录动作并唤醒主视口，同时让当前（浮窗）视口立即重绘。
fn request(popup: &mut Popup, ctx: &egui::Context, action: Action) {
    if popup.action.is_none() {
        popup.action = Some(action);
        // 多视口下 `request_repaint` 只作用于当前（浮窗）视口，
        // 而 `App::logic` 在根视口运行，需要显式唤醒它。
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        ctx.request_repaint();
    }
}

/// 延迟视口的回调：绘制背景与公共行为，再按阶段绘制工具条或翻译卡片。
pub fn draw(ui: &mut Ui, shared: &Arc<Mutex<Popup>>) {
    let ctx = ui.ctx().clone();
    let mut popup = shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let p = Palette::for_mode(popup.dark);

    let full = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(full, 0.0, p.surface);
    painter.rect_stroke(
        full,
        0.0,
        Stroke::new(1.0, p.border_strong),
        egui::StrokeKind::Inside,
    );

    // 首次显示时主动获取焦点；获得过焦点后再失焦就关闭
    if !popup.seen_focus {
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    if let Some(focused) = ui.input(|i| i.viewport().focused) {
        if focused {
            popup.seen_focus = true;
        } else if popup.seen_focus {
            request(&mut popup, &ctx, Action::Close);
        }
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape))
        || ui.input(|i| i.viewport().close_requested())
    {
        request(&mut popup, &ctx, Action::Close);
    }

    match popup.stage {
        Stage::Bar => draw_bar(ui, &ctx, &mut popup, &p),
        Stage::Card => draw_card(ui, &ctx, &mut popup, &p),
    }
}

/// 阶段一：划选后弹出的工具条。
fn draw_bar(ui: &mut Ui, ctx: &egui::Context, popup: &mut Popup, p: &Palette) {
    let full = ui.max_rect();
    let top = full.top() + (full.height() - BAR_BTN_H) * 0.5;

    let translate_rect = Rect::from_min_size(
        pos2(full.left() + BAR_PAD_X, top),
        vec2(BAR_TRANSLATE_W, BAR_BTN_H),
    );
    let open_rect = Rect::from_min_size(
        pos2(translate_rect.right() + BAR_GAP, top),
        vec2(BAR_OPEN_W, BAR_BTN_H),
    );
    let copy_rect = Rect::from_min_size(
        pos2(open_rect.right() + BAR_GAP, top),
        vec2(BAR_COPY_W, BAR_BTN_H),
    );

    let copied = popup
        .copied_until
        .is_some_and(|until| Instant::now() < until);

    // 翻译（强调色主按钮）
    let translate_btn = Button::new(
        RichText::new("翻译")
            .font(bold_font(12.5))
            .color(p.on_accent),
    )
    .fill(p.accent)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8));
    if ui
        .put(translate_rect, translate_btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("翻译选中的文字")
        .clicked()
    {
        // 展开为翻译卡片并通知 App 发起翻译（失败重试后状态由 App 置为 Pending）
        popup.stage = Stage::Card;
        request(popup, ctx, Action::Translate);
    }

    // 在主窗口打开
    let open_btn = Button::new(
        RichText::new("在主窗口打开")
            .font(bold_font(12.5))
            .color(p.ink),
    )
    .fill(p.surface_alt)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8));
    if ui
        .put(open_rect, open_btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("在主窗口打开并翻译")
        .clicked()
    {
        request(popup, ctx, Action::OpenInMain);
    }

    // 复制选中文字
    let (copy_label, copy_fill, copy_fg) = if copied {
        ("已复制", p.success, p.on_accent)
    } else {
        ("复制", p.surface_alt, p.ink)
    };
    let copy_btn = Button::new(
        RichText::new(copy_label)
            .font(bold_font(12.5))
            .color(copy_fg),
    )
    .fill(copy_fill)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8));
    if ui
        .put(copy_rect, copy_btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("复制选中的文字")
        .clicked()
    {
        ctx.copy_text(popup.source.clone());
        popup.copied_until = Some(Instant::now() + COPIED_FEEDBACK);
        ctx.request_repaint_after(COPIED_FEEDBACK);
    }
}

/// 阶段二：点击「翻译」后展开的翻译卡片。
fn draw_card(ui: &mut Ui, ctx: &egui::Context, popup: &mut Popup, p: &Palette) {
    // 快照显示数据，绘制期间不再借用 popup
    let source = popup.source.clone();
    let state = popup.state.clone();
    let target = popup.target;
    let copied = popup
        .copied_until
        .is_some_and(|until| Instant::now() < until);

    let full = ui.max_rect();
    let painter = ui.painter().clone();
    let inner = full.shrink2(vec2(PAD_X, PAD_Y));

    // ---- 顶部：标题、目标语言与关闭按钮 ----
    let header = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER_H));
    let mut header_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_header")
            .max_rect(header)
            .layout(Layout::left_to_right(Align::Center)),
    );
    header_ui.label(
        RichText::new("划词翻译")
            .font(bold_font(12.5))
            .color(p.accent_text),
    );
    header_ui.label(
        RichText::new(format!("→ {}", lang_label(target)))
            .font(FontId::proportional(12.0))
            .color(p.muted),
    );

    let close_rect = Rect::from_min_size(
        pos2(inner.right() - HEADER_H, header.top()),
        vec2(HEADER_H, HEADER_H),
    );
    let close = ui.put(
        close_rect,
        Button::new(
            RichText::new("×")
                .font(FontId::proportional(16.0))
                .color(p.muted),
        )
        .frame(false),
    );
    if close.on_hover_text("关闭（Esc）").clicked() {
        request(popup, ctx, Action::Close);
    }

    // ---- 原文 ----
    let source_rect = Rect::from_min_size(
        pos2(inner.left(), header.bottom() + GAP_S),
        vec2(inner.width(), SOURCE_H),
    );
    painter.rect_filled(source_rect, CornerRadius::same(8), p.surface_alt);
    let source_text_rect = source_rect.shrink2(vec2(10.0, 8.0));
    let mut source_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_source")
            .max_rect(source_text_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("popup_source_scroll")
        .max_height(source_text_rect.height())
        .auto_shrink([false, false])
        .show(&mut source_ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(source.as_str())
                        .font(FontId::proportional(13.0))
                        .line_height(Some(19.0))
                        .color(p.ink_soft),
                )
                .wrap(),
            );
        });

    // ---- 译文区 ----
    let footer_top = inner.bottom() - FOOTER_H;
    let trans_rect = Rect::from_min_max(
        pos2(inner.left(), source_rect.bottom() + GAP_L),
        pos2(inner.right(), footer_top - GAP_S),
    );
    let mut trans_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_translation")
            .max_rect(trans_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    match &state {
        State::Pending => {
            trans_ui.label(
                RichText::new("正在翻译…")
                    .font(FontId::proportional(13.5))
                    .color(p.muted),
            );
        }
        State::Failed(err) => {
            trans_ui.label(
                RichText::new("翻译失败")
                    .font(bold_font(13.5))
                    .color(p.danger),
            );
            egui::ScrollArea::vertical()
                .id_salt("popup_error_scroll")
                .max_height(trans_ui.available_height())
                .auto_shrink([false, false])
                .show(&mut trans_ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(err.as_str())
                                .font(FontId::proportional(12.5))
                                .color(p.muted),
                        )
                        .wrap(),
                    );
                });
        }
        State::Done(text) => {
            egui::ScrollArea::vertical()
                .id_salt("popup_translation_scroll")
                .max_height(trans_rect.height())
                .auto_shrink([false, false])
                .show(&mut trans_ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text.as_str())
                                .font(FontId::proportional(15.0))
                                .line_height(Some(23.0))
                                .color(p.ink),
                        )
                        .wrap(),
                    );
                });
        }
    }

    // ---- 底部按钮 ----
    let footer = Rect::from_min_size(
        pos2(inner.left(), footer_top),
        vec2(inner.width(), FOOTER_H),
    );
    let mut footer_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_footer")
            .max_rect(footer)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let done = matches!(state, State::Done(_));

    let open_btn = Button::new(
        RichText::new("在主窗口打开")
            .font(bold_font(12.5))
            .color(p.ink),
    )
    .fill(p.surface_alt)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8));
    if footer_ui
        .add(open_btn)
        .on_hover_text("关闭浮窗并在主窗口继续处理")
        .clicked()
    {
        request(popup, ctx, Action::OpenInMain);
    }

    let (copy_label, copy_fill, copy_fg) = if copied {
        ("已复制", p.success, p.on_accent)
    } else if done {
        ("复制译文", p.accent, p.on_accent)
    } else {
        ("复制译文", p.surface_alt, p.muted)
    };
    let copy_btn = Button::new(
        RichText::new(copy_label)
            .font(bold_font(12.5))
            .color(copy_fg),
    )
    .fill(copy_fill)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8));
    if footer_ui.add_enabled(done, copy_btn).clicked()
        && let State::Done(text) = &state
    {
        ctx.copy_text(text.clone());
        popup.copied_until = Some(Instant::now() + COPIED_FEEDBACK);
        ctx.request_repaint_after(COPIED_FEEDBACK);
    }

    // 失败时在左下角给一个重试按钮（右到左布局里不好放置，单独定位）
    if matches!(state, State::Failed(_)) {
        let retry_rect = Rect::from_min_size(
            pos2(inner.left(), footer_top + (FOOTER_H - 28.0) * 0.5),
            vec2(64.0, 28.0),
        );
        let retry_btn = Button::new(
            RichText::new("重试")
                .font(bold_font(12.5))
                .color(p.accent_text),
        )
        .fill(p.accent_soft)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8));
        if ui.put(retry_rect, retry_btn).clicked() {
            request(popup, ctx, Action::Retry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supported() -> &'static [Lang] {
        Lang::ALL
    }

    #[test]
    fn chinese_selection_translates_to_english() {
        assert_eq!(
            target_for_selection("你好，世界", Lang::ZhHans, supported()),
            Lang::En
        );
    }

    #[test]
    fn non_chinese_selection_uses_preferred_target() {
        assert_eq!(
            target_for_selection("Hello, world", Lang::ZhHans, supported()),
            Lang::ZhHans
        );
        assert_eq!(
            target_for_selection("こんにちは世界", Lang::ZhHans, supported()),
            Lang::ZhHans,
            "带假名的日文不应被当成中文"
        );
    }

    #[test]
    fn english_target_falls_back_to_chinese_for_non_chinese_text() {
        assert_eq!(
            target_for_selection("Hello", Lang::En, supported()),
            Lang::ZhHans
        );
        assert_eq!(
            target_for_selection("你好", Lang::En, supported()),
            Lang::En
        );
    }

    #[test]
    fn unsupported_target_falls_back_to_preferred_or_first() {
        let only_zh = &[Lang::ZhHans, Lang::ZhHant];
        assert_eq!(
            target_for_selection("你好", Lang::ZhHans, only_zh),
            Lang::ZhHans
        );
        let only_ja = &[Lang::Ja];
        assert_eq!(
            target_for_selection("Hello", Lang::ZhHans, only_ja),
            Lang::Ja
        );
    }

    #[test]
    fn bar_layout_fits_exactly_inside_bar_size() {
        let used = BAR_PAD_X * 2.0 + BAR_TRANSLATE_W + BAR_OPEN_W + BAR_COPY_W + BAR_GAP * 2.0;
        assert!(
            (used - BAR_SIZE.x).abs() < 0.001,
            "工具条按钮总宽与 BAR_SIZE 不一致，需要同步调整常量"
        );
        let height_fits = BAR_BTN_H <= BAR_SIZE.y;
        assert!(height_fits, "工具条按钮高度不能超过 BAR_SIZE.y");
    }

    #[test]
    fn popup_placed_below_right_of_cursor() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let pos = place_in_work_area(pos2(200.0, 200.0), work, CARD_SIZE);
        assert_eq!(pos, pos2(200.0 + OFFSET.x, 200.0 + OFFSET.y));
    }

    #[test]
    fn popup_flips_left_and_up_near_screen_edges() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        // 右下角：向右、向下都放不下 → 翻到光标左侧和上方
        let cursor = pos2(1900.0, 1020.0);
        let pos = place_in_work_area(cursor, work, CARD_SIZE);
        assert_eq!(pos.x, 1920.0 - CARD_SIZE.x);
        assert_eq!(pos.y, 1020.0 - CARD_SIZE.y - OFFSET.y);
        assert!(pos.x + CARD_SIZE.x <= work.max.x);
        assert!(pos.y + CARD_SIZE.y <= work.max.y);

        // 左上角：光标贴近甚至略超出工作区左/上边界时，夹回工作区内
        let pos = place_in_work_area(pos2(2.0, 2.0), work, CARD_SIZE);
        assert_eq!(pos, pos2(2.0 + OFFSET.x, 2.0 + OFFSET.y));
        let pos = place_in_work_area(pos2(-50.0, -50.0), work, CARD_SIZE);
        assert_eq!(pos, work.min);
    }

    #[test]
    fn popup_clamped_into_secondary_monitor_work_area() {
        let work = Rect::from_min_max(pos2(1920.0, 0.0), pos2(3840.0, 1000.0));
        let pos = place_in_work_area(pos2(3830.0, 10.0), work, CARD_SIZE);
        assert!(pos.x >= work.min.x && pos.x + CARD_SIZE.x <= work.max.x);
        assert!(pos.y >= work.min.y);
    }

    #[test]
    fn bar_and_card_are_placed_with_their_own_size() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let cursor = pos2(1900.0, 1020.0);
        let bar = place_in_work_area(cursor, work, BAR_SIZE);
        let card = place_in_work_area(cursor, work, CARD_SIZE);
        // 工具条矮，翻到光标上方时紧贴光标；不会像卡片那样被顶到很高的位置
        assert_eq!(bar.x, 1920.0 - BAR_SIZE.x);
        assert_eq!(bar.y, 1020.0 - BAR_SIZE.y - OFFSET.y);
        assert!(bar.y > card.y);
    }

    #[test]
    fn popup_handle_switches_geometry_with_stage() {
        let handle = PopupHandle::new(
            false,
            "hello".to_owned(),
            Lang::ZhHans,
            pos2(10.0, 20.0),
            pos2(30.0, 40.0),
            1,
        );
        assert_eq!(handle.lock().stage, Stage::Bar);
        assert_eq!(
            handle.rect(),
            Rect::from_min_size(pos2(10.0, 20.0), BAR_SIZE)
        );
        handle.lock().stage = Stage::Card;
        assert_eq!(
            handle.rect(),
            Rect::from_min_size(pos2(30.0, 40.0), CARD_SIZE)
        );
    }
}

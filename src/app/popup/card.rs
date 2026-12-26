//! 阶段二：点击「翻译」后展开的翻译卡片。

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, FontId, Layout, Rect, RichText, Stroke, Ui, pos2,
    vec2,
};
use trans_helper::Lang;

use super::{
    Action, CARD_WIDTH, COPIED_FEEDBACK, FOOTER_H, GAP_L, GAP_S, HEADER_H, PAD_X, PAD_Y, Popup,
    State, drag_grip, request,
};
use crate::app::lang_label;
use crate::app::theme::{Palette, bold_font};

/// 原文区排版：13px 字号、19px 行高，文本区左右 / 上下内边距（逻辑点）。
const SOURCE_LINE_H: f32 = 19.0;
const SOURCE_PAD_X: f32 = 10.0;
const SOURCE_PAD_Y: f32 = 8.0;
/// 原文区最多展示的行数；超出后圆角框高度封顶，原文在框内滚动。
const SOURCE_MAX_LINES: f32 = 6.0;
/// 原文出现滚动条时，为右侧悬浮滚动条预留的宽度，避免压住行尾。
const SOURCE_SCROLL_RESERVE: f32 = 10.0;
/// 译文区固定高度（逻辑点）；译文超出后只在译文区内滚动，不改变卡片高度。
const TRANS_H: f32 = 102.0;
/// 标题栏左侧拖动柄与标题文字之间的间距（逻辑点）。
const HEADER_GRIP_GAP: f32 = 6.0;

/// 给定原文时的翻译卡片尺寸（逻辑点）。
///
/// 宽度固定为 [`CARD_WIDTH`]；原文区圆角框按原文换行后的高度收缩或伸展
/// （最多 [`SOURCE_MAX_LINES`] 行，再多就在框内滚动），卡片高度随之变化。
pub fn card_size(ctx: &egui::Context, source: &str) -> egui::Vec2 {
    let inner_width = CARD_WIDTH - 2.0 * PAD_X;
    // 颜色不影响排版尺寸，这里只需一个占位颜色
    let (_, source_h) = source_layout(ctx, source, inner_width, Color32::BLACK);
    vec2(CARD_WIDTH, card_height(source_h))
}

/// 由原文区高度推出卡片总高度。
fn card_height(source_h: f32) -> f32 {
    2.0 * PAD_Y + HEADER_H + GAP_S + source_h + GAP_L + TRANS_H + GAP_S + FOOTER_H
}

/// 排版原文并返回（排版结果，原文区圆角框高度）。
///
/// 不超过 [`SOURCE_MAX_LINES`] 行时圆角框紧贴内容，完全包住原文；超过则
/// 框高封顶，并收窄换行宽度为滚动条让位，原文在框内滚动。
fn source_layout(
    ctx: &egui::Context,
    source: &str,
    inner_width: f32,
    color: Color32,
) -> (Arc<egui::Galley>, f32) {
    let wrap_width = (inner_width - 2.0 * SOURCE_PAD_X).max(1.0);
    let galley = layout_source(ctx, source, wrap_width, color);
    if galley.rows.len() as f32 <= SOURCE_MAX_LINES {
        let text_h = galley.size().y.max(SOURCE_LINE_H);
        return (galley, text_h + 2.0 * SOURCE_PAD_Y);
    }
    let wrap_width = (wrap_width - SOURCE_SCROLL_RESERVE).max(1.0);
    let galley = layout_source(ctx, source, wrap_width, color);
    (
        galley,
        SOURCE_MAX_LINES * SOURCE_LINE_H + 2.0 * SOURCE_PAD_Y,
    )
}

/// 原文文本排版：13px、19px 行高，按 `wrap_width` 自动换行。
fn layout_source(
    ctx: &egui::Context,
    source: &str,
    wrap_width: f32,
    color: Color32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        source.to_owned(),
        FontId::proportional(13.0),
        color,
        wrap_width,
    );
    for section in &mut job.sections {
        section.format.line_height = Some(SOURCE_LINE_H);
    }
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// 阶段二：点击「翻译」后展开的翻译卡片，返回标题栏拖动柄本帧是否正被按住拖动。
pub(super) fn draw_card(ui: &mut Ui, ctx: &egui::Context, popup: &mut Popup, p: &Palette) -> bool {
    // 快照显示数据，绘制期间不再借用 popup
    let source = popup.source.clone();
    let state = popup.state.clone();
    let target = popup.target;

    let inner = ui.max_rect().shrink2(vec2(PAD_X, PAD_Y));
    let (header_bottom, dragging) = draw_header(ui, ctx, popup, inner, target, p);

    // ---- 原文 ----
    let (source_galley, source_h) = source_layout(ctx, &source, inner.width(), p.ink_soft);
    let source_rect = Rect::from_min_size(
        pos2(inner.left(), header_bottom + GAP_S),
        vec2(inner.width(), source_h),
    );
    paint_source(ui, source_rect, source_galley, p);

    // ---- 译文区 ----
    let footer_top = inner.bottom() - FOOTER_H;
    let trans_rect = Rect::from_min_max(
        pos2(inner.left(), source_rect.bottom() + GAP_L),
        pos2(inner.right(), footer_top - GAP_S),
    );
    paint_translation(ui, trans_rect, &state, p);

    // ---- 底部按钮 ----
    let footer = Rect::from_min_size(
        pos2(inner.left(), footer_top),
        vec2(inner.width(), FOOTER_H),
    );
    draw_footer(ui, ctx, popup, footer, &state, p);
    dragging
}

/// 顶部：拖动柄、标题、目标语言与关闭按钮。
/// 返回头部区域的下边缘 y，以及拖动柄本帧是否正被按住拖动。
fn draw_header(
    ui: &mut Ui,
    ctx: &egui::Context,
    popup: &mut Popup,
    inner: Rect,
    target: Lang,
    p: &Palette,
) -> (f32, bool) {
    let header = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER_H));
    // 标题栏左侧的拖动柄：按住它可移动卡片
    let grip_rect = Rect::from_min_size(header.min, vec2(HEADER_H, HEADER_H));
    let dragging = drag_grip(ui, grip_rect, "card", p);

    let text_rect = Rect::from_min_max(
        pos2(grip_rect.right() + HEADER_GRIP_GAP, header.top()),
        pos2(inner.right() - HEADER_H, header.bottom()),
    );
    let mut header_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_header")
            .max_rect(text_rect)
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
    (header.bottom(), dragging)
}

/// 原文：圆角文本框，高度与内容匹配；原文过长时在框内滚动。
fn paint_source(ui: &mut Ui, rect: Rect, galley: Arc<egui::Galley>, p: &Palette) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), p.surface_alt);
    let text_rect = rect.shrink2(vec2(SOURCE_PAD_X, SOURCE_PAD_Y));
    let mut source_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_source")
            .max_rect(text_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    // 关闭 ScrollArea 默认的 64 点最小滚动高度：否则内容区会被撑得比圆角框高，
    // 原文会溢出圆角框并盖住下方译文。
    egui::ScrollArea::vertical()
        .id_salt("popup_source_scroll")
        .max_height(text_rect.height())
        .min_scrolled_height(0.0)
        .min_scrolled_width(0.0)
        .auto_shrink([false, false])
        .show(&mut source_ui, |ui| {
            ui.add(egui::Label::new(galley));
        });
}

/// 译文区：翻译中 / 失败（错误详情）/ 译文（可滚动）。
fn paint_translation(ui: &mut Ui, rect: Rect, state: &State, p: &Palette) {
    let mut trans_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_translation")
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    match state {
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
                .min_scrolled_height(0.0)
                .min_scrolled_width(0.0)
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
                .max_height(rect.height())
                .min_scrolled_height(0.0)
                .min_scrolled_width(0.0)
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
}

/// 底部按钮：在主窗口打开、复制译文；失败时左下角另有重试按钮。
fn draw_footer(
    ui: &mut Ui,
    ctx: &egui::Context,
    popup: &mut Popup,
    footer: Rect,
    state: &State,
    p: &Palette,
) {
    let copied = popup
        .copied_until
        .is_some_and(|until| Instant::now() < until);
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
        && let State::Done(text) = state
    {
        ctx.copy_text(text.clone());
        popup.copied_until = Some(Instant::now() + COPIED_FEEDBACK);
        ctx.request_repaint_after(COPIED_FEEDBACK);
    }

    // 失败时在左下角给一个重试按钮（右到左布局里不好放置，单独定位）
    if matches!(state, State::Failed(_)) {
        let retry_rect = Rect::from_min_size(
            pos2(footer.left(), footer.top() + (FOOTER_H - 28.0) * 0.5),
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
    use std::sync::Mutex;

    use crate::app::popup::{Popup, Stage};
    use crate::app::theme::Palette;

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::app::theme::install_fonts(&ctx);
        // 字体要等第一帧才会真正构建，之后的 card_size 才能排版
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        ctx
    }

    fn render_card(
        ctx: &egui::Context,
        source: &str,
        translated: &str,
        size: egui::Vec2,
    ) -> Vec<egui::epaint::ClippedShape> {
        let popup = Arc::new(Mutex::new(Popup {
            dark: false,
            stage: Stage::Card,
            source: source.to_owned(),
            target: Lang::En,
            state: State::Done(translated.to_owned()),
            copied_until: None,
            seen_focus: false,
            action: None,
            bar_anchor: pos2(0.0, 0.0),
            card_anchor: pos2(0.0, 0.0),
            card_size: size,
            drag: None,
            drag_press: None,
        }));
        let cursor = crate::app::selection::CursorTracker::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            ..Default::default()
        };
        let mut shapes = Vec::new();
        // 跑两帧：第一帧让滚动区完成测量
        for _ in 0..2 {
            let out = ctx.run_ui(input.clone(), |ui| {
                crate::app::popup::draw(ui, &popup, &cursor);
            });
            shapes = out.shapes;
        }
        shapes
    }

    #[test]
    fn single_line_source_box_fits_content() {
        let ctx = test_ctx();
        let size = card_size(&ctx, "hello");
        assert_eq!(size.x, CARD_WIDTH);
        let expected = card_height(SOURCE_LINE_H + 2.0 * SOURCE_PAD_Y);
        assert!(
            (size.y - expected).abs() < 0.5,
            "单行原文的卡片高度应为 {expected}，实际 {}",
            size.y
        );
    }

    #[test]
    fn card_height_grows_with_source_and_source_box_caps() {
        let ctx = test_ctx();
        let one = card_size(&ctx, "hello");
        let three = card_size(&ctx, "line one\nline two\nline three");
        assert!(
            three.y > one.y,
            "多行原文应让卡片变高：单行 {}，三行 {}",
            one.y,
            three.y
        );

        let long = "word ".repeat(400);
        let capped = card_size(&ctx, &long);
        let max = card_height(SOURCE_MAX_LINES * SOURCE_LINE_H + 2.0 * SOURCE_PAD_Y);
        assert!(
            (capped.y - max).abs() < 0.5,
            "超长原文的卡片高度应封顶在 {max}，实际 {}",
            capped.y
        );
    }

    #[test]
    fn source_box_encloses_text_and_clips_when_overflowing() {
        let ctx = test_ctx();
        let p = Palette::for_mode(false);
        let source = "first line\nsecond line\nthird line\nfourth line";
        let size = card_size(&ctx, source);
        let shapes = render_card(&ctx, source, "translation", size);

        let source_box = shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r)
                    if r.fill == p.surface_alt && r.rect.width() > 300.0 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("应绘制原文区圆角框");
        let source_text = shapes
            .iter()
            .find(|cs| matches!(&cs.shape, egui::epaint::Shape::Text(t) if t.galley.text().starts_with("first line")))
            .expect("应绘制原文文本");
        // 原文文本的可见范围必须完全落在圆角框内，不能溢出到框外
        assert!(
            source_text.clip_rect.min.y >= source_box.min.y
                && source_text.clip_rect.max.y <= source_box.max.y + 0.5,
            "原文可见区域 {:?} 溢出了圆角框 {:?}",
            source_text.clip_rect,
            source_box
        );
        // 四行原文应被完整包住：框的内容高度足以放下全部文字
        let expected_min_h = 4.0 * SOURCE_LINE_H + 2.0 * SOURCE_PAD_Y;
        assert!(
            source_box.height() + 0.5 >= expected_min_h,
            "圆角框高度 {} 包不住 {} 行原文（至少需要 {expected_min_h}）",
            source_box.height(),
            source_box.height()
        );

        // 超出上限的原文：框高封顶，文本被裁剪在框内而不是溢出
        let long = "word ".repeat(400);
        let long_size = card_size(&ctx, &long);
        let shapes = render_card(&ctx, &long, "translation", long_size);
        let long_box = shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r)
                    if r.fill == p.surface_alt && r.rect.width() > 300.0 =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("应绘制原文区圆角框");
        let long_text = shapes
            .iter()
            .find(|cs| matches!(&cs.shape, egui::epaint::Shape::Text(t) if t.galley.text().starts_with("word")))
            .expect("应绘制原文文本");
        assert!(
            long_text.clip_rect.max.y <= long_box.max.y + 0.5,
            "超长原文的可见区域 {:?} 溢出了圆角框 {:?}",
            long_text.clip_rect,
            long_box
        );
        assert!(
            long_text.shape.visual_bounding_rect().height() > long_box.height(),
            "超长原文应通过滚动区裁剪，而不是把圆角框撑高"
        );
    }
}

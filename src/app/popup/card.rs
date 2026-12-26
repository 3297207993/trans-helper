//! 阶段二：点击「翻译」后展开的翻译卡片。

use std::time::Instant;

use eframe::egui::{
    self, Align, Button, CornerRadius, FontId, Layout, Rect, RichText, Stroke, Ui, pos2, vec2,
};
use trans_helper::Lang;

use super::{
    Action, COPIED_FEEDBACK, FOOTER_H, GAP_L, GAP_S, HEADER_H, PAD_X, PAD_Y, Popup, SOURCE_H,
    State, request,
};
use crate::app::lang_label;
use crate::app::theme::{Palette, bold_font};

/// 阶段二：点击「翻译」后展开的翻译卡片。
pub(super) fn draw_card(ui: &mut Ui, ctx: &egui::Context, popup: &mut Popup, p: &Palette) {
    // 快照显示数据，绘制期间不再借用 popup
    let source = popup.source.clone();
    let state = popup.state.clone();
    let target = popup.target;

    let inner = ui.max_rect().shrink2(vec2(PAD_X, PAD_Y));
    let header_bottom = draw_header(ui, ctx, popup, inner, target, p);

    // ---- 原文 ----
    let source_rect = Rect::from_min_size(
        pos2(inner.left(), header_bottom + GAP_S),
        vec2(inner.width(), SOURCE_H),
    );
    paint_source(ui, source_rect, &source, p);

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
}

/// 顶部：标题、目标语言与关闭按钮。返回头部区域的下边缘 y。
fn draw_header(
    ui: &mut Ui,
    ctx: &egui::Context,
    popup: &mut Popup,
    inner: Rect,
    target: Lang,
    p: &Palette,
) -> f32 {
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
    header.bottom()
}

/// 原文：固定高度的可滚动文本块。
fn paint_source(ui: &mut Ui, rect: Rect, source: &str, p: &Palette) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), p.surface_alt);
    let text_rect = rect.shrink2(vec2(10.0, 8.0));
    let mut source_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("popup_source")
            .max_rect(text_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("popup_source_scroll")
        .max_height(text_rect.height())
        .auto_shrink([false, false])
        .show(&mut source_ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(source)
                        .font(FontId::proportional(13.0))
                        .line_height(Some(19.0))
                        .color(p.ink_soft),
                )
                .wrap(),
            );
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

//! 顶部品牌栏：品牌标记、主题切换与翻译引擎选择。

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Frame, Margin, Painter, Pos2, Rect, Sense, Shadow,
    Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::picker::lang_row;
use crate::app::theme::{Palette, bold_font};

fn paint_logo_mark(painter: &Painter, rect: Rect, p: &Palette) {
    let shadow = Shadow {
        offset: [0, 4],
        blur: 10,
        spread: 0,
        color: p.accent_shadow,
    };
    painter.add(shadow.as_shape(rect, 10));
    painter.rect_filled(rect, 10.0, p.accent);
    super::paint::paint_swap_glyph(painter, rect.center(), 15.0, Stroke::new(2.0, p.on_accent));
}

fn paint_contrast_icon(painter: &Painter, center: Pos2, color: Color32) {
    let radius = 6.5;
    painter.circle_stroke(center, radius, Stroke::new(1.5, color));
    let inner = radius - 1.9;
    let mut points = Vec::with_capacity(18);
    for i in 0..=16 {
        let angle = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 16.0);
        points.push(center + vec2(angle.cos() * inner, angle.sin() * inner));
    }
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

/// 顶部品牌栏的交互结果。
pub struct HeaderAction {
    /// 是否点击了主题切换按钮。
    pub toggle_theme: bool,
    /// 用户选择的引擎下标（对应传入的 `engines`）。
    pub selected_engine: Option<usize>,
}

/// 绘制顶部品牌栏。
///
/// `engines` 的每一项为 `(显示名, 标签, 说明)`，`current_engine` 为当前引擎下标；
/// `enabled` 为 false 时（翻译进行中）禁用引擎切换。
pub fn header(
    ui: &mut Ui,
    rect: Rect,
    p: &Palette,
    enabled: bool,
    engines: &[(&str, &str, &str)],
    current_engine: usize,
) -> HeaderAction {
    let painter = ui.painter().clone();
    let cy = rect.center().y;

    // 品牌标记 + 名称
    let logo_rect = Rect::from_min_size(pos2(rect.left(), cy - 17.0), vec2(34.0, 34.0));
    paint_logo_mark(&painter, logo_rect, p);

    let title_x = logo_rect.right() + 12.0;
    painter.text(
        pos2(title_x, cy - 8.0),
        Align2::LEFT_CENTER,
        "trans-helper",
        bold_font(20.5),
        p.ink,
    );
    painter.text(
        pos2(title_x + 1.0, cy + 11.5),
        Align2::LEFT_CENTER,
        "桌面翻译台",
        FontId::proportional(11.0),
        p.muted,
    );

    // 主题切换按钮
    let toggle_rect = Rect::from_center_size(pos2(rect.right() - 17.0, cy), vec2(34.0, 34.0));
    let toggle = ui
        .interact(
            toggle_rect,
            ui.make_persistent_id("theme_toggle"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if p.dark {
            "切换到浅色模式"
        } else {
            "切换到深色模式"
        });
    let (toggle_bg, toggle_fg) = if toggle.is_pointer_button_down_on() {
        (p.accent_soft, p.accent_text)
    } else if toggle.hovered() {
        (p.surface_hover, p.ink)
    } else {
        (Color32::TRANSPARENT, p.ink_soft)
    };
    if toggle_bg != Color32::TRANSPARENT {
        painter.rect_filled(toggle_rect, 10.0, toggle_bg);
    }
    paint_contrast_icon(&painter, toggle_rect.center(), toggle_fg);

    // 当前引擎胶囊（点击展开引擎列表）
    let (current_label, _, current_desc) =
        engines.get(current_engine).copied().unwrap_or(("", "", ""));
    let pill_font = FontId::proportional(12.0);
    let engine_w = painter
        .layout_no_wrap(current_label.to_owned(), pill_font.clone(), p.ink_soft)
        .size()
        .x;
    let pill_w = 24.0 + engine_w + 22.0;
    let pill_rect = Rect::from_min_size(
        pos2(toggle_rect.left() - 8.0 - pill_w, cy - 14.0),
        vec2(pill_w, 28.0),
    );

    let popup_id = ui.make_persistent_id("engine_picker_popup");
    let is_open = enabled && egui::Popup::is_id_open(ui.ctx(), popup_id);
    let pill_sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let pill = ui.interact(pill_rect, ui.make_persistent_id("engine_pill"), pill_sense);
    let pill = if enabled {
        pill.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        pill
    };
    let pill = pill.on_hover_text(if current_desc.is_empty() {
        format!("当前翻译引擎：{current_label}")
    } else {
        format!("当前翻译引擎：{current_label}（{current_desc}）")
    });

    let (pill_bg, pill_stroke, pill_fg) = if is_open {
        (
            p.accent_soft,
            Stroke::new(1.0, p.accent.gamma_multiply(0.55)),
            p.accent_text,
        )
    } else if enabled && pill.is_pointer_button_down_on() {
        (p.surface_hover, Stroke::new(1.0, p.border), p.ink)
    } else if enabled && pill.hovered() {
        (p.surface_alt, Stroke::new(1.0, p.border_strong), p.ink)
    } else {
        (p.surface_alt, Stroke::new(1.0, p.border), p.ink_soft)
    };
    painter.rect(pill_rect, 14.0, pill_bg, pill_stroke, StrokeKind::Inside);
    painter.circle_filled(
        pos2(pill_rect.left() + 14.0, cy),
        3.2,
        if is_open { p.accent } else { p.success },
    );
    painter.text(
        pos2(pill_rect.left() + 24.0, cy),
        Align2::LEFT_CENTER,
        current_label,
        pill_font,
        pill_fg,
    );
    let arrow_x = pill_rect.right() - 12.0;
    let chevron = if is_open {
        vec![
            pos2(arrow_x - 3.5, cy + 2.0),
            pos2(arrow_x, cy - 1.8),
            pos2(arrow_x + 3.5, cy + 2.0),
        ]
    } else {
        vec![
            pos2(arrow_x - 3.5, cy - 1.8),
            pos2(arrow_x, cy + 2.0),
            pos2(arrow_x + 3.5, cy - 1.8),
        ]
    };
    painter.add(Shape::line(chevron, Stroke::new(1.4, pill_fg)));

    let mut selected_engine = None;
    if enabled {
        let popup_frame = Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border_strong))
            .corner_radius(14.0)
            .shadow(p.popup_shadow())
            .inner_margin(Margin::same(6));
        egui::Popup::menu(&pill)
            .id(popup_id)
            .width(236.0)
            .gap(6.0)
            .frame(popup_frame)
            .show(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                for (index, &(label, tag, desc)) in engines.iter().enumerate() {
                    if lang_row(ui, index == current_engine, label, tag, p)
                        .on_hover_text(desc)
                        .clicked()
                    {
                        selected_engine = Some(index);
                    }
                }
            });
        if selected_engine.is_some() {
            egui::Popup::close_id(ui.ctx(), popup_id);
            ui.ctx().request_repaint();
        }
    }

    HeaderAction {
        toggle_theme: toggle.clicked(),
        selected_engine,
    }
}

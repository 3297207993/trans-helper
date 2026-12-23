//! 自绘制界面组件：品牌栏、语言桥、纸面卡片、操作按钮与状态栏。
//!
//! 全部使用显式矩形定位，保证缩放窗口时各区块对齐稳定。

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Frame, Galley, Layout, Margin, Painter, Pos2,
    Rect, Response, ScrollArea, Sense, Shadow, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::theme::{Palette, bold_family, bold_font};

/// 语言桥（工具栏卡片）的高度。
pub const BRIDGE_HEIGHT: f32 = 80.0;
/// 纸面卡片圆角。
pub const CARD_RADIUS: u8 = 18;

// ---------------------------------------------------------------------------
// 通用绘制
// ---------------------------------------------------------------------------

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

fn paint_swap_glyph(painter: &Painter, center: Pos2, size: f32, stroke: Stroke) {
    let half = size * 0.5;
    let head_x = size * 0.27;
    let head_y = size * 0.23;
    let top_y = center.y - size * 0.21;
    let bottom_y = center.y + size * 0.21;

    // 上方箭头：向右
    painter.line_segment(
        [pos2(center.x - half, top_y), pos2(center.x + half, top_y)],
        stroke,
    );
    painter.add(Shape::line(
        vec![
            pos2(center.x + half - head_x, top_y - head_y),
            pos2(center.x + half, top_y),
            pos2(center.x + half - head_x, top_y + head_y),
        ],
        stroke,
    ));

    // 下方箭头：向左
    painter.line_segment(
        [
            pos2(center.x + half, bottom_y),
            pos2(center.x - half, bottom_y),
        ],
        stroke,
    );
    painter.add(Shape::line(
        vec![
            pos2(center.x - half + head_x, bottom_y - head_y),
            pos2(center.x - half, bottom_y),
            pos2(center.x - half + head_x, bottom_y + head_y),
        ],
        stroke,
    ));
}

/// 画一段旋转的圆弧作为加载指示器。
pub fn paint_spinner(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    width: f32,
    color: Color32,
    time: f64,
) {
    let phase = (time as f32 * 3.4) % std::f32::consts::TAU;
    let sweep = 4.35_f32;
    let steps = 24usize;
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = phase + t * sweep;
        points.push(center + vec2(angle.cos() * radius, angle.sin() * radius));
    }
    if let Some(&head) = points.last() {
        painter.circle_filled(head, width * 0.5, color);
    }
    painter.add(Shape::line(points, Stroke::new(width, color)));
}

fn paint_logo_mark(painter: &Painter, rect: Rect, p: &Palette) {
    let shadow = Shadow {
        offset: [0, 4],
        blur: 10,
        spread: 0,
        color: p.accent_shadow,
    };
    painter.add(shadow.as_shape(rect, 10));
    painter.rect_filled(rect, 10.0, p.accent);
    paint_swap_glyph(painter, rect.center(), 15.0, Stroke::new(2.0, p.on_accent));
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

// ---------------------------------------------------------------------------
// 顶部品牌栏
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// 卡片与语言桥底板
// ---------------------------------------------------------------------------

fn paint_card(painter: &Painter, rect: Rect, p: &Palette, focused: bool) {
    painter.add(p.card_shadow().as_shape(rect, CARD_RADIUS));
    let stroke = if focused {
        Stroke::new(
            1.25,
            p.accent.gamma_multiply(if p.dark { 0.9 } else { 0.72 }),
        )
    } else {
        Stroke::new(1.0, p.border)
    };
    painter.rect(rect, CARD_RADIUS, p.surface, stroke, StrokeKind::Inside);
}

/// 在指定矩形里画一张纸面卡片，并在其内边距中提供子 `Ui`。
pub fn card_in_rect<R>(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    p: &Palette,
    focused: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    paint_card(ui.painter(), rect, p, focused);
    let inner = rect.shrink2(vec2(22.0, 16.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id_salt)
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    add_contents(&mut child)
}

pub fn paint_bridge(painter: &Painter, rect: Rect, p: &Palette) {
    let shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: p.card_shadow,
    };
    painter.add(shadow.as_shape(rect, 20));
    painter.rect(
        rect,
        20.0,
        p.surface,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
}

// ---------------------------------------------------------------------------
// 语言选择器
// ---------------------------------------------------------------------------

/// 语言下拉选择器。点击展开列表，返回本次新选中的值（未改变则返回 `None`）。
#[allow(clippy::too_many_arguments)]
pub fn language_picker<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    enabled: bool,
    caption: &str,
    current_name: &str,
    current_code: &str,
    options: &[(T, &'static str, &'static str)],
    current: T,
    p: &Palette,
) -> Option<T> {
    let ctx = ui.ctx().clone();
    let popup_id = ui.make_persistent_id((id_salt, "popup"));
    let is_open = enabled && egui::Popup::is_id_open(&ctx, popup_id);

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id((id_salt, "button")), sense);
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };

    let painter = ui.painter().clone();
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();

    let bg = if !enabled {
        Color32::TRANSPARENT
    } else if is_open {
        p.accent_soft
    } else if pressed {
        p.surface_hover
    } else if hovered {
        p.surface_alt
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, 12.0, bg);
    }
    if is_open {
        painter.rect_stroke(
            rect,
            12.0,
            Stroke::new(1.0, p.accent.gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
    }

    let (primary, secondary) = if !enabled {
        (p.muted, p.muted.gamma_multiply(0.72))
    } else if is_open {
        (p.accent_text, p.accent_text)
    } else {
        (p.ink, p.muted)
    };

    painter.text(
        pos2(rect.left() + 14.0, rect.center().y - 8.5),
        Align2::LEFT_CENTER,
        current_name,
        bold_font(16.5),
        primary,
    );
    painter.text(
        pos2(rect.left() + 14.0, rect.center().y + 11.5),
        Align2::LEFT_CENTER,
        format!("{caption} · {current_code}"),
        FontId::proportional(11.0),
        secondary,
    );

    // 右侧的小箭头，展开时朝上
    let cx = rect.right() - 18.0;
    let cy = rect.center().y - 1.0;
    let chevron = if is_open {
        vec![
            pos2(cx - 4.0, cy + 2.0),
            pos2(cx, cy - 2.0),
            pos2(cx + 4.0, cy + 2.0),
        ]
    } else {
        vec![
            pos2(cx - 4.0, cy - 2.0),
            pos2(cx, cy + 2.0),
            pos2(cx + 4.0, cy - 2.0),
        ]
    };
    painter.add(Shape::line(chevron, Stroke::new(1.6, secondary)));

    if !enabled {
        return None;
    }

    // 下拉列表
    let mut picked = None;
    let popup_frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(14.0)
        .shadow(p.popup_shadow())
        .inner_margin(Margin::same(6));
    let scroll_id = format!("{id_salt}_scroll");
    egui::Popup::menu(&response)
        .id(popup_id)
        .width(rect.width())
        .gap(6.0)
        .frame(popup_frame)
        .show(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            ScrollArea::vertical()
                .id_salt(scroll_id)
                .max_height((ctx.content_rect().height() - 300.0).clamp(180.0, 420.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for &(value, name, code) in options {
                        if lang_row(ui, value == current, name, code, p).clicked() {
                            picked = Some(value);
                        }
                    }
                });
        });

    if picked.is_some() {
        egui::Popup::close_id(&ctx, popup_id);
        ctx.request_repaint();
    }
    picked
}

fn lang_row(ui: &mut Ui, selected: bool, name: &str, code: &str, p: &Palette) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter().clone();
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();

    let bg = if selected {
        if pressed {
            p.accent_soft.gamma_multiply(0.92)
        } else {
            p.accent_soft
        }
    } else if pressed {
        p.surface_hover
    } else if hovered {
        p.surface_alt
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, 9.0, bg);
    }
    if selected {
        painter.circle_filled(pos2(rect.left() + 13.0, rect.center().y), 3.0, p.accent);
    }

    let name_color = if selected { p.accent_text } else { p.ink };
    let name_font = if selected {
        bold_font(14.0)
    } else {
        FontId::proportional(14.0)
    };
    painter.text(
        pos2(rect.left() + 25.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        name_font,
        name_color,
    );
    painter.text(
        pos2(rect.right() - 11.0, rect.center().y),
        Align2::RIGHT_CENTER,
        code,
        FontId::proportional(10.5),
        if selected { p.accent_text } else { p.muted },
    );
    response
}

// ---------------------------------------------------------------------------
// 按钮
// ---------------------------------------------------------------------------

/// 语言桥中央的圆形交换按钮。
pub fn swap_button(ui: &mut Ui, rect: Rect, enabled: bool, p: &Palette) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id("swap_button"), sense);
    let response = if enabled {
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("交换语言")
    } else {
        response
    };

    let painter = ui.painter().clone();
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();

    let (bg, fg) = if !enabled {
        (p.surface_alt, p.muted.gamma_multiply(0.65))
    } else if pressed {
        (p.accent_press, p.on_accent)
    } else if hovered {
        (p.accent, p.on_accent)
    } else {
        (p.accent_soft, p.accent_text)
    };

    if hovered || pressed {
        let shadow = Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: p.accent_shadow,
        };
        painter.add(shadow.as_shape(rect, 21));
    }
    painter.rect_filled(rect, 21.0, bg);
    paint_swap_glyph(&painter, rect.center(), 17.0, Stroke::new(1.8, fg));
    response
}

/// 主翻译按钮：可用时强调色填充，翻译中显示旋转指示器，输入为空时弱化。
pub fn primary_button(ui: &mut Ui, rect: Rect, enabled: bool, busy: bool, p: &Palette) -> Response {
    let interactive = enabled && !busy;
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id("translate_button"), sense);
    let response = if interactive {
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("翻译（Ctrl + Enter）")
    } else {
        response
    };

    let painter = ui.painter().clone();
    let hovered = interactive && response.hovered();
    let pressed = interactive && response.is_pointer_button_down_on();

    if busy {
        painter.rect_filled(rect, 14.0, p.accent);
        let label = "翻译中";
        let galley = painter.layout_no_wrap(label.to_owned(), bold_font(15.0), p.on_accent);
        let total = 15.0 + 8.0 + galley.size().x;
        let start_x = rect.center().x - total * 0.5;
        let time = ui.input(|i| i.time);
        paint_spinner(
            &painter,
            pos2(start_x + 7.5, rect.center().y),
            7.0,
            2.2,
            p.on_accent,
            time,
        );
        painter.galley(
            pos2(start_x + 23.0, rect.center().y - galley.size().y * 0.5),
            galley,
            p.on_accent,
        );
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    } else if enabled {
        let bg = if pressed {
            p.accent_press
        } else if hovered {
            p.accent_hover
        } else {
            p.accent
        };
        let shadow = Shadow {
            offset: [0, 5],
            blur: if hovered { 18 } else { 14 },
            spread: 0,
            color: p.accent_shadow,
        };
        painter.add(shadow.as_shape(rect, 14));
        painter.rect_filled(rect, 14.0, bg);
        painter.text(
            pos2(rect.center().x, rect.center().y - 8.5),
            Align2::CENTER_CENTER,
            "翻译",
            bold_font(15.5),
            p.on_accent,
        );
        painter.text(
            pos2(rect.center().x, rect.center().y + 10.5),
            Align2::CENTER_CENTER,
            "Ctrl + Enter",
            FontId::proportional(10.0),
            p.on_accent.gamma_multiply(0.76),
        );
    } else {
        painter.rect(
            rect,
            14.0,
            p.surface_alt,
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "翻译",
            bold_font(15.5),
            p.muted,
        );
    }
    response
}

#[derive(Clone, Copy)]
pub enum ChipIcon {
    Copy,
    Check,
    Clear,
}

#[derive(Clone, Copy)]
pub enum ChipVariant {
    /// 低调的文字按钮（如清空）
    Subtle,
    /// 强调色浅底按钮（如复制）
    Accent,
    /// 操作完成后的状态（如已复制）
    Done,
}

#[derive(Clone, Copy)]
pub struct CardAction<'a> {
    pub label: &'a str,
    pub icon: ChipIcon,
    pub variant: ChipVariant,
    pub enabled: bool,
}

pub fn chip_width(ui: &Ui, label: &str) -> f32 {
    text_width(ui, label, FontId::proportional(12.0)) + 14.0 + 5.0 + 16.0
}

fn paint_chip_icon(painter: &Painter, center: Pos2, icon: ChipIcon, color: Color32, bg: Color32) {
    match icon {
        ChipIcon::Copy => {
            let back = Rect::from_min_size(pos2(center.x - 5.5, center.y - 5.5), vec2(8.0, 9.5));
            let front = Rect::from_min_size(pos2(center.x - 2.5, center.y - 2.0), vec2(8.0, 9.5));
            painter.rect_stroke(back, 2.0, Stroke::new(1.3, color), StrokeKind::Inside);
            if bg != Color32::TRANSPARENT {
                painter.rect_filled(front, 2.0, bg);
            }
            painter.rect_stroke(front, 2.0, Stroke::new(1.3, color), StrokeKind::Inside);
        }
        ChipIcon::Check => {
            painter.add(Shape::line(
                vec![
                    pos2(center.x - 5.0, center.y + 0.5),
                    pos2(center.x - 1.5, center.y + 4.0),
                    pos2(center.x + 5.5, center.y - 4.5),
                ],
                Stroke::new(1.7, color),
            ));
        }
        ChipIcon::Clear => {
            let stroke = Stroke::new(1.6, color);
            painter.line_segment(
                [
                    pos2(center.x - 4.2, center.y - 4.2),
                    pos2(center.x + 4.2, center.y + 4.2),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x + 4.2, center.y - 4.2),
                    pos2(center.x - 4.2, center.y + 4.2),
                ],
                stroke,
            );
        }
    }
}

/// 卡片右上角的小操作按钮（复制、清空等）。`id_salt` 需在同一界面中保持唯一且稳定。
pub fn action_chip(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    action: CardAction<'_>,
    p: &Palette,
) -> Response {
    let sense = if action.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id(("chip", id_salt)), sense);
    let response = if action.enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };

    let painter = ui.painter().clone();
    let hovered = action.enabled && response.hovered();
    let pressed = action.enabled && response.is_pointer_button_down_on();

    let (bg, fg) = match action.variant {
        ChipVariant::Subtle => {
            if !action.enabled {
                (Color32::TRANSPARENT, p.muted.gamma_multiply(0.7))
            } else if pressed {
                (p.surface_hover, p.ink)
            } else if hovered {
                (p.surface_alt, p.ink)
            } else {
                (Color32::TRANSPARENT, p.muted)
            }
        }
        ChipVariant::Accent => {
            if pressed {
                (p.accent_press, p.on_accent)
            } else if hovered {
                (p.accent, p.on_accent)
            } else {
                (p.accent_soft, p.accent_text)
            }
        }
        ChipVariant::Done => (p.accent_soft, p.accent_text),
    };

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, 8.0, bg);
    }
    let icon_center = pos2(rect.left() + 15.0, rect.center().y);
    paint_chip_icon(&painter, icon_center, action.icon, fg, bg);
    painter.text(
        pos2(icon_center.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        action.label,
        FontId::proportional(12.0),
        fg,
    );
    response
}

// ---------------------------------------------------------------------------
// 卡片标题栏
// ---------------------------------------------------------------------------

/// 画卡片标题栏左侧的色条、标题和语言说明，右侧的字数与操作按钮。
/// 返回操作按钮的响应（如果有）。
pub fn card_header(
    ui: &mut Ui,
    row: Rect,
    title: &str,
    detail: &str,
    count_label: &str,
    action: Option<(&str, CardAction<'_>)>,
    p: &Palette,
) -> Option<Response> {
    let painter = ui.painter().clone();

    let bar = Rect::from_center_size(pos2(row.left() + 1.5, row.center().y), vec2(3.0, 14.0));
    painter.rect_filled(bar, 1.5, p.accent);
    let title_rect = painter.text(
        pos2(bar.right() + 9.0, row.center().y),
        Align2::LEFT_CENTER,
        title,
        bold_font(12.5),
        p.ink,
    );
    painter.text(
        pos2(title_rect.right() + 8.0, row.center().y),
        Align2::LEFT_CENTER,
        detail,
        FontId::proportional(11.5),
        p.muted,
    );

    let mut right_edge = row.right();
    let chip_response = action.map(|(id_salt, action)| {
        let width = chip_width(ui, action.label);
        let chip_rect = Rect::from_min_size(
            pos2(right_edge - width, row.center().y - 12.5),
            vec2(width, 25.0),
        );
        right_edge = chip_rect.left() - 10.0;
        action_chip(ui, id_salt, chip_rect, action, p)
    });

    let count_galley =
        painter.layout_no_wrap(count_label.to_owned(), FontId::proportional(11.5), p.muted);
    painter.galley(
        pos2(
            right_edge - count_galley.size().x,
            row.center().y - count_galley.size().y * 0.5,
        ),
        count_galley,
        p.muted,
    );
    chip_response
}

// ---------------------------------------------------------------------------
// 译文空状态
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum Placeholder {
    Idle,
    Busy,
    Failed,
}

/// 在译文卡片正文区域绘制空状态（引导、加载中或失败提示）。
pub fn paint_placeholder(painter: &Painter, body: Rect, kind: Placeholder, p: &Palette, time: f64) {
    let center = body.center();
    let (title, subtitle, icon_bg) = match kind {
        Placeholder::Idle => (
            "译文会出现在这里",
            "输入原文后，点击「翻译」或按 Ctrl + Enter",
            p.accent_soft,
        ),
        Placeholder::Busy => ("正在翻译…", "正在等待 Google 翻译返回结果", p.accent_soft),
        Placeholder::Failed => (
            "这次没有翻译成功",
            "请检查网络或稍后再试，错误详情见下方",
            p.danger_soft,
        ),
    };

    if body.height() >= 132.0 {
        let icon_rect = Rect::from_center_size(pos2(center.x, center.y - 28.0), vec2(46.0, 46.0));
        painter.rect_filled(icon_rect, 14.0, icon_bg);
        paint_placeholder_icon(painter, icon_rect.center(), kind, p, time);
        painter.text(
            pos2(center.x, center.y + 13.0),
            Align2::CENTER_CENTER,
            title,
            bold_font(14.0),
            p.ink_soft,
        );
        painter.text(
            pos2(center.x, center.y + 35.0),
            Align2::CENTER_CENTER,
            subtitle,
            FontId::proportional(12.0),
            p.muted,
        );
    } else if body.height() >= 78.0 {
        let icon_rect = Rect::from_center_size(pos2(center.x, center.y - 16.0), vec2(34.0, 34.0));
        painter.rect_filled(icon_rect, 10.0, icon_bg);
        paint_placeholder_icon(painter, icon_rect.center(), kind, p, time);
        painter.text(
            pos2(center.x, center.y + 16.0),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(13.0),
            p.ink_soft,
        );
    } else {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(12.5),
            p.muted,
        );
    }
}

fn paint_placeholder_icon(
    painter: &Painter,
    center: Pos2,
    kind: Placeholder,
    p: &Palette,
    time: f64,
) {
    match kind {
        Placeholder::Idle => {
            paint_swap_glyph(painter, center, 21.0, Stroke::new(2.1, p.accent_text));
        }
        Placeholder::Busy => {
            paint_spinner(painter, center, 9.0, 2.2, p.accent_text, time);
        }
        Placeholder::Failed => {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                "!",
                bold_font(20.0),
                p.danger,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 底部状态栏
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Active,
    Success,
    Danger,
}

struct ShortcutHint {
    ctrl: Arc<Galley>,
    plus: Arc<Galley>,
    enter: Arc<Galley>,
    label: Arc<Galley>,
    total: f32,
}

fn measure_shortcut_hint(ui: &Ui, p: &Palette) -> ShortcutHint {
    let painter = ui.painter();
    let key_font = FontId::new(10.5, bold_family());
    let label_font = FontId::proportional(11.5);
    let ctrl = painter.layout_no_wrap("Ctrl".to_owned(), key_font.clone(), p.ink_soft);
    let plus = painter.layout_no_wrap("+".to_owned(), label_font.clone(), p.muted);
    let enter = painter.layout_no_wrap("Enter".to_owned(), key_font, p.ink_soft);
    let label = painter.layout_no_wrap("翻译".to_owned(), label_font, p.muted);
    let key_pad = 12.0;
    let gap = 5.0;
    let total = ctrl.size().x
        + key_pad
        + gap
        + plus.size().x
        + gap
        + enter.size().x
        + key_pad
        + 8.0
        + label.size().x;
    ShortcutHint {
        ctrl,
        plus,
        enter,
        label,
        total,
    }
}

fn paint_keycap(painter: &Painter, x: f32, cy: f32, galley: Arc<Galley>, p: &Palette) -> f32 {
    let pad = 12.0;
    let rect = Rect::from_min_size(pos2(x, cy - 9.5), vec2(galley.size().x + pad, 19.0));
    painter.rect(
        rect,
        5.0,
        p.surface_alt,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            cy - galley.size().y * 0.5,
        ),
        galley,
        p.ink_soft,
    );
    rect.right()
}

fn paint_shortcut_hint(painter: &Painter, right_center: Pos2, hint: &ShortcutHint, p: &Palette) {
    let gap = 5.0;
    let mut x = right_center.x - hint.total;
    let y = right_center.y;
    x = paint_keycap(painter, x, y, hint.ctrl.clone(), p) + gap;
    painter.galley(
        pos2(x, y - hint.plus.size().y * 0.5),
        hint.plus.clone(),
        p.muted,
    );
    x += hint.plus.size().x + gap;
    x = paint_keycap(painter, x, y, hint.enter.clone(), p) + 8.0;
    painter.galley(
        pos2(x, y - hint.label.size().y * 0.5),
        hint.label.clone(),
        p.muted,
    );
}

/// 底部状态栏：左侧状态点/加载器与提示文字，右侧键盘快捷键提示。
pub fn footer(ui: &mut Ui, rect: Rect, p: &Palette, tone: Tone, text: &str, busy: bool) {
    let hint = measure_shortcut_hint(ui, p);
    let painter = ui.painter().clone();
    paint_shortcut_hint(&painter, pos2(rect.right(), rect.center().y), &hint, p);

    let left_width = (rect.width() - hint.total - 18.0).max(80.0);
    let left_rect = Rect::from_min_size(rect.min, vec2(left_width, rect.height()));
    let mut left_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("footer_left")
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left_ui.set_clip_rect(left_rect);
    left_ui.spacing_mut().item_spacing.x = 8.0;

    if busy {
        left_ui.add(egui::Spinner::new().size(13.0).color(p.accent_text));
    } else {
        let (dot_rect, _) = left_ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
        let color = match tone {
            Tone::Neutral => p.muted,
            Tone::Active => p.accent,
            Tone::Success => p.success,
            Tone::Danger => p.danger,
        };
        left_ui
            .painter()
            .circle_filled(dot_rect.center(), 3.2, color);
    }

    let color = match tone {
        Tone::Neutral => p.muted,
        Tone::Active => p.ink_soft,
        Tone::Success => p.ink_soft,
        Tone::Danger => p.danger,
    };
    let label = egui::Label::new(egui::RichText::new(text).size(12.5).color(color))
        .truncate()
        .show_tooltip_when_elided(true);
    left_ui.add(label);
}

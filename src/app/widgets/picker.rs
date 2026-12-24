//! 语言选择器与下拉列表行（引擎列表也复用同一套行样式）。

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Frame, Margin, Rect, Response, ScrollArea, Sense,
    Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::app::theme::{Palette, bold_font};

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

/// 下拉列表中的一行：左侧名称、右侧代码，选中项带强调色圆点。
pub(super) fn lang_row(
    ui: &mut Ui,
    selected: bool,
    name: &str,
    code: &str,
    p: &Palette,
) -> Response {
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

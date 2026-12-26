//! 交互按钮：语言交换、主翻译按钮与卡片右上角的小操作按钮。

use std::time::Duration;

use eframe::egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Response, Shadow, Stroke, StrokeKind, Ui, pos2,
};

use super::interact::{button_response, hover_press};
use super::paint::{
    paint_check_icon, paint_clear_icon, paint_copy_icon, paint_spinner, paint_swap_glyph,
};
use crate::app::theme::{Palette, bold_font};

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// 语言桥中央的圆形交换按钮。
pub fn swap_button(ui: &mut Ui, rect: Rect, enabled: bool, p: &Palette) -> Response {
    let response = button_response(ui, rect, "swap_button", enabled);
    let response = if enabled {
        response.on_hover_text("交换语言")
    } else {
        response
    };

    let painter = ui.painter().clone();
    let (hovered, pressed) = hover_press(&response, enabled);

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
    let response = button_response(ui, rect, "translate_button", interactive);
    let response = if interactive {
        response.on_hover_text("翻译（Ctrl + Enter）")
    } else {
        response
    };

    let painter = ui.painter().clone();
    let (hovered, pressed) = hover_press(&response, interactive);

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

pub(super) fn chip_width(ui: &Ui, label: &str) -> f32 {
    text_width(ui, label, FontId::proportional(12.0)) + 14.0 + 5.0 + 16.0
}

fn paint_chip_icon(painter: &Painter, center: Pos2, icon: ChipIcon, color: Color32, bg: Color32) {
    match icon {
        ChipIcon::Copy => paint_copy_icon(painter, center, color, bg),
        ChipIcon::Check => paint_check_icon(painter, center, color),
        ChipIcon::Clear => paint_clear_icon(painter, center, color),
    }
}

/// 卡片右上角的小操作按钮（复制、清空等）。`id_salt` 需在同一界面中保持唯一且稳定。
pub(super) fn action_chip(
    ui: &mut Ui,
    id_salt: &str,
    rect: Rect,
    action: CardAction<'_>,
    p: &Palette,
) -> Response {
    let response = button_response(ui, rect, ("chip", id_salt), action.enabled);

    let painter = ui.painter().clone();
    let (hovered, pressed) = hover_press(&response, action.enabled);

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

//! 译文卡片的空状态：引导、加载中与失败提示。

use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

use super::paint::{paint_spinner, paint_swap_glyph};
use crate::app::theme::{Palette, bold_font};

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
        Placeholder::Busy => ("正在翻译…", "正在等待返回结果", p.accent_soft),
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

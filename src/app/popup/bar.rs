//! 阶段一：划选后弹出的工具条。
//!
//! 左侧是强调色主按钮「翻译」，中间用细竖线分隔，右侧是悬停才显底的次级操作
//! 「在主窗口打开 / 复制」。按钮宽度按实际字宽计算并整体居中。

use std::time::Instant;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Response, Shadow, Stroke, Ui, pos2, vec2};

use super::{Action, COPIED_FEEDBACK, GripDots, Popup, Stage, drag_grip, mix, request};
use crate::app::theme::{Palette, bold_font};
use crate::app::widgets::{
    button_response, hover_press, paint_check_icon, paint_copy_icon, paint_open_icon,
    paint_swap_glyph,
};

/// 工具条按钮高度、圆角与内部间距。
const BAR_BTN_H: f32 = 32.0;
const BAR_BTN_RADIUS: f32 = 10.0;
const BAR_ICON: f32 = 14.0;
const BAR_ICON_GAP: f32 = 6.0;
const BAR_BTN_PAD_PRIMARY: f32 = 12.0;
const BAR_BTN_PAD_GHOST: f32 = 11.0;
const BAR_GROUP_GAP: f32 = 6.0;
const BAR_DIVIDER_W: f32 = 1.0;
const BAR_SECONDARY_GAP: f32 = 2.0;
/// 左侧拖动柄的宽度与左边距（高度与按钮一致）。
const BAR_GRIP_W: f32 = 24.0;
const BAR_GRIP_PAD: f32 = 5.0;

/// 工具条按钮上的小图标。
#[derive(Clone, Copy)]
enum BarIcon {
    /// 翻译：一对反向水平箭头（与主界面品牌标记、交换按钮一致）
    Translate,
    /// 在主窗口打开：开口盒子 + 向上箭头
    Open,
    Copy,
    Check,
}

/// 绘制小图标。`bg` 用于遮盖重叠图形（复制图标的前后两张纸）。
fn paint_bar_icon(painter: &Painter, center: Pos2, icon: BarIcon, color: Color32, bg: Color32) {
    match icon {
        BarIcon::Translate => paint_swap_glyph(painter, center, 12.0, Stroke::new(1.6, color)),
        BarIcon::Open => paint_open_icon(painter, center, color),
        BarIcon::Copy => paint_copy_icon(painter, center, color, bg),
        BarIcon::Check => paint_check_icon(painter, center, color),
    }
}

/// 在按钮矩形内居中绘制「图标 + 文字」。
fn paint_bar_button_content(
    painter: &Painter,
    rect: Rect,
    label: &str,
    icon: BarIcon,
    fg: Color32,
    bg: Color32,
) {
    let galley = painter.layout_no_wrap(label.to_owned(), bold_font(13.0), fg);
    let total = BAR_ICON + BAR_ICON_GAP + galley.size().x;
    let start = rect.center().x - total * 0.5;
    paint_bar_icon(
        painter,
        pos2(start + BAR_ICON * 0.5, rect.center().y),
        icon,
        fg,
        bg,
    );
    painter.galley(
        pos2(
            start + BAR_ICON + BAR_ICON_GAP,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
}

/// 工具条按钮样式。
#[derive(Clone, Copy)]
enum BarButtonStyle {
    /// 强调色主按钮（翻译），带轻微投影
    Primary,
    /// 透明的次级按钮，悬停才渐显底色
    Ghost,
    /// 操作完成后的状态色（已复制）
    Done,
}

/// 绘制工具条按钮并返回响应。
fn bar_button(
    ui: &mut Ui,
    rect: Rect,
    id_salt: &str,
    label: &str,
    icon: BarIcon,
    style: BarButtonStyle,
    p: &Palette,
) -> Response {
    let response = button_response(ui, rect, ("bar_button", id_salt), true);
    let (hovered, pressed) = hover_press(&response, true);
    let t = ui.ctx().animate_bool_with_time(response.id, hovered, 0.12);
    let painter = ui.painter();
    let radius = BAR_BTN_RADIUS;

    match style {
        BarButtonStyle::Primary => {
            let bg = if pressed {
                p.accent_press
            } else {
                mix(p.accent, p.accent_hover, t)
            };
            let shadow = Shadow {
                offset: [0, 3],
                blur: if hovered { 10 } else { 7 },
                spread: 0,
                color: p.accent_shadow,
            };
            painter.add(shadow.as_shape(rect, radius));
            painter.rect_filled(rect, radius, bg);
            paint_bar_button_content(painter, rect, label, icon, p.on_accent, bg);
        }
        BarButtonStyle::Ghost | BarButtonStyle::Done => {
            let bg = if pressed {
                p.surface_hover
            } else {
                mix(p.surface, p.surface_hover, t)
            };
            painter.rect_filled(rect, radius, bg);
            let fg = match style {
                BarButtonStyle::Done => p.success,
                _ => mix(p.ink_soft, p.ink, t),
            };
            paint_bar_button_content(painter, rect, label, icon, fg, bg);
        }
    }
    response
}

/// 阶段一：划选后弹出的工具条，返回左侧拖动柄本帧是否正被按住拖动。
///
/// 左侧是拖动柄（按住可移动工具条），按钮组在右侧剩余区域内按实际字宽居中；
/// 复制按钮按「已复制」预留宽度，切换状态时宽度不变。
pub(super) fn draw_bar(ui: &mut Ui, ctx: &egui::Context, popup: &mut Popup, p: &Palette) -> bool {
    let full = ui.max_rect();
    let painter = ui.painter().clone();
    let cy = full.center().y;
    let top = cy - BAR_BTN_H * 0.5;
    let font = bold_font(13.0);
    let text_w = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };

    let grip_rect = Rect::from_min_size(
        pos2(full.left() + BAR_GRIP_PAD, top),
        vec2(BAR_GRIP_W, BAR_BTN_H),
    );
    let dragging = drag_grip(ui, grip_rect, "bar", p, GripDots::Vertical);

    // 按实际字宽计算按钮宽度；复制按钮按「已复制」预留，切换状态时宽度不变
    let translate_w = BAR_BTN_PAD_PRIMARY * 2.0 + BAR_ICON + BAR_ICON_GAP + text_w("翻译");
    let open_w = BAR_BTN_PAD_GHOST * 2.0 + BAR_ICON + BAR_ICON_GAP + text_w("在主窗口打开");
    let copy_label_w = text_w("已复制").max(text_w("复制"));
    let copy_w = BAR_BTN_PAD_GHOST * 2.0 + BAR_ICON + BAR_ICON_GAP + copy_label_w;

    let group = BAR_GROUP_GAP + BAR_DIVIDER_W + BAR_GROUP_GAP;
    let content_w = translate_w + group + open_w + BAR_SECONDARY_GAP + copy_w;
    // 按钮组在拖动柄右侧的剩余区域内居中
    let area_left = grip_rect.right();
    let left = (area_left + (full.right() - area_left - content_w) * 0.5).max(area_left + 4.0);

    let translate_rect = Rect::from_min_size(pos2(left, top), vec2(translate_w, BAR_BTN_H));
    let divider_x = translate_rect.right() + BAR_GROUP_GAP + BAR_DIVIDER_W * 0.5;
    let open_left = translate_rect.right() + group;
    let open_rect = Rect::from_min_size(pos2(open_left, top), vec2(open_w, BAR_BTN_H));
    let copy_rect = Rect::from_min_size(
        pos2(open_rect.right() + BAR_SECONDARY_GAP, top),
        vec2(copy_w, BAR_BTN_H),
    );

    // 主按钮与次级组之间的细分割线
    painter.line_segment(
        [pos2(divider_x, cy - 8.0), pos2(divider_x, cy + 8.0)],
        Stroke::new(1.0, p.border),
    );

    if bar_button(
        ui,
        translate_rect,
        "translate",
        "翻译",
        BarIcon::Translate,
        BarButtonStyle::Primary,
        p,
    )
    .on_hover_text("翻译选中的文字")
    .clicked()
    {
        // 展开为翻译卡片并通知 App 发起翻译
        popup.stage = Stage::Card;
        request(popup, ctx, Action::Translate);
    }

    if bar_button(
        ui,
        open_rect,
        "open",
        "在主窗口打开",
        BarIcon::Open,
        BarButtonStyle::Ghost,
        p,
    )
    .on_hover_text("在主窗口打开并翻译")
    .clicked()
    {
        request(popup, ctx, Action::OpenInMain);
    }

    let copied = popup
        .copied_until
        .is_some_and(|until| Instant::now() < until);
    let (copy_label, copy_icon, copy_style) = if copied {
        ("已复制", BarIcon::Check, BarButtonStyle::Done)
    } else {
        ("复制", BarIcon::Copy, BarButtonStyle::Ghost)
    };
    if bar_button(ui, copy_rect, "copy", copy_label, copy_icon, copy_style, p)
        .on_hover_text("复制选中的文字")
        .clicked()
    {
        ctx.copy_text(popup.source.clone());
        popup.copied_until = Some(Instant::now() + COPIED_FEEDBACK);
        ctx.request_repaint_after(COPIED_FEEDBACK);
    }
    dragging
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::popup::BAR_SIZE;

    #[test]
    fn bar_has_vertical_breathing_room() {
        let margin = (BAR_SIZE.y - BAR_BTN_H) * 0.5;
        assert!(
            (4.0..=10.0).contains(&margin),
            "工具条按钮上下应留出适中的边距，当前为 {margin}"
        );
    }

    #[test]
    fn mix_interpolates_colors() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(100, 200, 50);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        let mid = mix(a, b, 0.5);
        assert_eq!((mid.r(), mid.g(), mid.b()), (50, 100, 25));
        // 越界值被夹紧
        assert_eq!(mix(a, b, -1.0), a);
        assert_eq!(mix(a, b, 2.0), b);
    }
}

//! 自绘控件的公共交互：按钮响应与下拉弹层外框。

use eframe::egui::{AsIdSalt, CursorIcon, Frame, Margin, Rect, Response, Sense, Stroke, Ui};

use crate::app::theme::Palette;

/// 在 `rect` 上注册交互：启用时可点击并显示手型光标，禁用时只响应悬停。
pub fn button_response(ui: &mut Ui, rect: Rect, id: impl AsIdSalt, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id(id), sense);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// 仅在启用时生效的「悬停 / 按下」状态。
pub fn hover_press(response: &Response, enabled: bool) -> (bool, bool) {
    (
        enabled && response.hovered(),
        enabled && response.is_pointer_button_down_on(),
    )
}

/// 下拉列表弹层的统一外框（背景、描边、圆角、投影与内边距）。
pub fn popup_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(14.0)
        .shadow(p.popup_shadow())
        .inner_margin(Margin::same(6))
}

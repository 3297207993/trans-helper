//! 纸面卡片、语言桥底板与卡片标题栏。

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Painter, Rect, Response, Sense, Shadow, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

use super::controls::{CardAction, action_chip, chip_width};
use crate::app::theme::{Palette, bold_font};

/// 语言桥（工具栏卡片）的高度。
pub const BRIDGE_HEIGHT: f32 = 80.0;
/// 纸面卡片圆角。
const CARD_RADIUS: u8 = 18;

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

/// 在卡片内绘制标题栏（左侧色条、标题、语言说明，右侧字数与操作按钮）及其下方的分割线。
/// 返回操作按钮的响应（如果有）。
pub fn card_header_row(
    ui: &mut Ui,
    title: &str,
    detail: &str,
    count_label: &str,
    action: Option<(&str, CardAction<'_>)>,
    p: &Palette,
) -> Option<Response> {
    let row = ui
        .allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover())
        .0;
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

    // 标题栏与正文之间的分割线
    ui.add_space(8.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, p.border);
    ui.add_space(12.0);

    chip_response
}

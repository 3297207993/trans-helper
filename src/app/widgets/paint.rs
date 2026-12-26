//! 跨组件共用的绘制辅助：图标（交换箭头、复制、勾选、清空、打开、下拉箭头）与加载指示器。

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// 画一对反向的水平箭头（品牌标记、交换按钮、译文空状态与浮窗工具条共用）。
pub fn paint_swap_glyph(painter: &Painter, center: Pos2, size: f32, stroke: Stroke) {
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

/// 画两张叠放的纸（复制图标）。`bg` 用于遮盖后面那张纸被前面遮住的部分。
pub fn paint_copy_icon(painter: &Painter, center: Pos2, color: Color32, bg: Color32) {
    let back = Rect::from_min_size(pos2(center.x - 5.5, center.y - 5.5), vec2(8.0, 9.5));
    let front = Rect::from_min_size(pos2(center.x - 2.5, center.y - 2.0), vec2(8.0, 9.5));
    painter.rect_stroke(back, 2.0, Stroke::new(1.3, color), StrokeKind::Inside);
    painter.rect_filled(front, 2.0, bg);
    painter.rect_stroke(front, 2.0, Stroke::new(1.3, color), StrokeKind::Inside);
}

/// 画一个勾（已复制 / 操作完成）。
pub fn paint_check_icon(painter: &Painter, center: Pos2, color: Color32) {
    painter.add(Shape::line(
        vec![
            pos2(center.x - 5.0, center.y + 0.5),
            pos2(center.x - 1.5, center.y + 4.0),
            pos2(center.x + 5.5, center.y - 4.5),
        ],
        Stroke::new(1.7, color),
    ));
}

/// 画一个叉（清空按钮）。
pub fn paint_clear_icon(painter: &Painter, center: Pos2, color: Color32) {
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

/// 画「在主窗口打开」图标：上方开口的盒子 + 指向上方的箭头。
pub fn paint_open_icon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    painter.add(Shape::line(
        vec![
            pos2(center.x - 5.0, center.y - 0.8),
            pos2(center.x - 5.0, center.y + 3.0),
            pos2(center.x - 3.2, center.y + 4.8),
            pos2(center.x + 3.2, center.y + 4.8),
            pos2(center.x + 5.0, center.y + 3.0),
            pos2(center.x + 5.0, center.y - 0.8),
        ],
        stroke,
    ));
    painter.line_segment(
        [
            pos2(center.x, center.y + 1.4),
            pos2(center.x, center.y - 5.6),
        ],
        stroke,
    );
    painter.add(Shape::line(
        vec![
            pos2(center.x - 2.9, center.y - 2.7),
            pos2(center.x, center.y - 5.6),
            pos2(center.x + 2.9, center.y - 2.7),
        ],
        stroke,
    ));
}

/// 画下拉折线箭头：`open` 为 true 时朝上，否则朝下；`half_w` / `half_h` 为半宽 / 半高。
pub fn paint_chevron(
    painter: &Painter,
    center: Pos2,
    half_w: f32,
    half_h: f32,
    open: bool,
    stroke: Stroke,
) {
    let dy = if open { half_h } else { -half_h };
    painter.add(Shape::line(
        vec![
            center + vec2(-half_w, dy),
            center + vec2(0.0, -dy),
            center + vec2(half_w, dy),
        ],
        stroke,
    ));
}

/// 画一段旋转的圆弧作为加载指示器。
pub(super) fn paint_spinner(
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

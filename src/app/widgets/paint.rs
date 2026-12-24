//! 跨组件共用的绘制辅助：交换箭头与加载指示器。

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, pos2, vec2};

/// 画一对反向的水平箭头（品牌标记、交换按钮与译文空状态共用）。
pub(super) fn paint_swap_glyph(painter: &Painter, center: Pos2, size: f32, stroke: Stroke) {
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

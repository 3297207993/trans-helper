//! 应用图标：强调色圆角方块 + 一对反向箭头。
//!
//! 几何坐标都写在 64×64 的设计网格上，[`render`] 按目标边长等比缩放并做抗锯齿。
//! 仓库里的 `assets/icon.png` / `assets/icon.ico` 由 `examples/generate_icon.rs`
//! 调用本模块生成。

/// 图标设计稿的基准边长。
const DESIGN_SIZE: f32 = 64.0;
/// 圆角方块底色（与界面强调色一致）。
const ACCENT: [u8; 3] = [0x36, 0x58, 0xE8];
/// 圆角半径（设计稿单位）。
const CORNER_RADIUS: f32 = 14.0;
/// 箭头线条的半宽（设计稿单位）。
const STROKE_RADIUS: f32 = 2.4;

/// 以 `size × size` 渲染图标，返回行优先排列的 RGBA 像素（alpha 不预乘）。
pub fn render(size: u32) -> Vec<u8> {
    let scale = size as f32 / DESIGN_SIZE;
    // 半个像素在缩放后对应的半宽，以及设计网格坐标下的尺寸。
    let half_pixel = 0.5 / scale;
    let half_extent = DESIGN_SIZE / 2.0 - CORNER_RADIUS;
    let mut rgba = vec![0u8; (size as usize) * (size as usize) * 4];

    for y in 0..size {
        for x in 0..size {
            // 像素中心换算回设计网格坐标
            let px = (x as f32 + 0.5) / scale;
            let py = (y as f32 + 0.5) / scale;

            // 圆角方块的符号距离
            let qx = (px - DESIGN_SIZE / 2.0).abs() - half_extent;
            let qy = (py - DESIGN_SIZE / 2.0).abs() - half_extent;
            let box_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0)
                - CORNER_RADIUS;
            let box_cover = ((half_pixel - box_d) * scale).clamp(0.0, 1.0);
            if box_cover <= 0.0 {
                continue;
            }

            // 白色双向箭头
            let seg = |ax: f32, ay: f32, bx: f32, by: f32| {
                segment_distance(px, py, ax, ay, bx, by) - STROKE_RADIUS
            };
            let arrow_d = seg(17.0, 24.0, 45.0, 24.0)
                .min(seg(36.0, 15.0, 45.0, 24.0))
                .min(seg(36.0, 33.0, 45.0, 24.0))
                .min(seg(47.0, 40.0, 19.0, 40.0))
                .min(seg(28.0, 31.0, 19.0, 40.0))
                .min(seg(28.0, 49.0, 19.0, 40.0));
            let arrow_cover = ((half_pixel - arrow_d) * scale).clamp(0.0, 1.0);

            let i = ((y * size + x) * 4) as usize;
            for c in 0..3 {
                let base = ACCENT[c] as f32;
                let mixed = base + (255.0 - base) * arrow_cover;
                rgba[i + c] = mixed.round() as u8;
            }
            rgba[i + 3] = (box_cover * 255.0).round() as u8;
        }
    }

    rgba
}

/// 点到线段的最短距离。
fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn render_dimensions_and_key_colors() {
        for size in [16, 32, 64, 256] {
            assert_eq!(render(size).len(), (size * size * 4) as usize);
        }

        let size = 64;
        let rgba = render(size);
        // 四角在圆角方块之外，完全透明
        assert_eq!(pixel(&rgba, size, 0, 0)[3], 0);
        assert_eq!(pixel(&rgba, size, size - 1, size - 1)[3], 0);
        // 方块内部底色为强调色
        assert_eq!(
            pixel(&rgba, size, 10, 10),
            [ACCENT[0], ACCENT[1], ACCENT[2], 255]
        );
        // 上方水平箭头的中点为白色
        let arrow = pixel(&rgba, size, 30, 24);
        assert_eq!(&arrow[..3], &[255, 255, 255]);
        assert_eq!(arrow[3], 255);
    }
}

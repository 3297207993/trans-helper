//! 浮窗的视口配置、屏幕定位与原生窗口细节。

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};

use super::{BAR_SIZE, CARD_SIZE, OFFSET, POPUP_TITLE};

/// 浮窗的公共视口配置：无边框、不可缩放、不进任务栏、置顶、初始隐藏。
///
/// 浮窗在应用启动时就以隐藏状态常驻（原生窗口与 wgpu 交换链只创建一次），
/// 划词时只需移动、调整尺寸并发送 `Visible(true)`，不再现场新建窗口。
fn base_builder() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(POPUP_TITLE)
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_has_shadow(true)
        .with_always_on_top()
        .with_visible(false)
}

/// 指定位置与尺寸的浮窗配置（工具条 / 翻译卡片）。
pub(super) fn builder_at(anchor: Pos2, size: Vec2) -> egui::ViewportBuilder {
    base_builder().with_inner_size(size).with_position(anchor)
}

/// 没有浮窗时的隐藏配置：不指定位置，窗口停在上次的位置保持隐藏。
pub fn hidden_builder() -> egui::ViewportBuilder {
    base_builder().with_inner_size(BAR_SIZE)
}

/// 常驻浮窗预创建后的初始化（应用启动时调用一次）：Windows 下给隐藏的浮窗
/// 关闭 DWM 过渡动画，之后每次显示/移动都是瞬时的，不会再播系统弹出动画。
///
/// 返回 `false` 表示窗口还没创建好，调用方下一帧重试。
pub fn prepare_window() -> bool {
    #[cfg(windows)]
    {
        let Some(hwnd) = find_popup_window() else {
            return false;
        };
        disable_transitions(hwnd);
        true
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// 按标题查找隐藏创建的浮窗（`FindWindowW` 也能找到不可见窗口）。
#[cfg(windows)]
fn find_popup_window() -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::PCWSTR;

    let title: Vec<u16> = POPUP_TITLE.encode_utf16().chain([0]).collect();
    match unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) } {
        Ok(hwnd) if !hwnd.0.is_null() => Some(hwnd),
        _ => None,
    }
}

/// 禁用该窗口的 DWM 过渡动画（Windows 8+）。
#[cfg(windows)]
fn disable_transitions(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    use windows::core::BOOL;

    let disable = BOOL(1);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&disable as *const BOOL).cast(),
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

/// 把光标与工作区（均为逻辑点）换算为浮窗左上角：
/// 默认放在光标右下方；右边或下边放不下时向左 / 向上翻转，并夹回工作区之内。
fn place_in_work_area(cursor: Pos2, work: Rect, size: Vec2) -> Pos2 {
    let mut pos = cursor + OFFSET;
    if pos.x + size.x > work.max.x {
        pos.x = work.max.x - size.x;
    }
    if pos.y + size.y > work.max.y {
        pos.y = cursor.y - size.y - OFFSET.y;
    }
    pos.x = pos.x.max(work.min.x);
    pos.y = pos.y.max(work.min.y);
    pos
}

/// 光标附近工具条与翻译卡片的左上角位置（逻辑点），各自按自身尺寸避让屏幕边缘。
pub fn anchors_near_cursor(ctx: &egui::Context, x: f64, y: f64) -> (Pos2, Pos2) {
    let (cursor, work) = cursor_and_work_area(ctx, x, y);
    (
        place_in_work_area(cursor, work, BAR_SIZE),
        place_in_work_area(cursor, work, CARD_SIZE),
    )
}

/// 屏幕坐标 → egui 逻辑点（非 Windows 平台判断自身窗口矩形时使用）。
pub fn screen_to_logical(ctx: &egui::Context, x: f64, y: f64) -> Pos2 {
    cursor_and_work_area(ctx, x, y).0
}

/// 取不到显示器信息时的保守工作区：按主视口报告的显示器尺寸，从原点铺开。
fn fallback_work_area(ctx: &egui::Context) -> Rect {
    let size = ctx
        .input(|i| i.viewport().monitor_size)
        .unwrap_or_else(|| vec2(1280.0, 800.0));
    Rect::from_min_size(Pos2::ZERO, size)
}

/// 把划词松开点的屏幕坐标换算成 egui 逻辑点，并返回所在显示器的工作区（逻辑点）。
#[cfg(windows)]
fn cursor_and_work_area(ctx: &egui::Context, x: f64, y: f64) -> (Pos2, Rect) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    // `monio` 在 Windows 上报告的是物理像素；egui 的视口位置是逻辑点，
    // 需要按光标所在显示器的 DPI 缩放换算。
    let point = POINT {
        x: x.round() as i32,
        y: y.round() as i32,
    };
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    if monitor.0.is_null() {
        return (pos2(x as f32, y as f32), fallback_work_area(ctx));
    }

    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    let scale =
        match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } {
            Ok(()) if dpi_x > 0 => dpi_x as f32 / 96.0,
            _ => 1.0,
        };

    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (work, scale) = if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        let r = info.rcWork;
        (
            Rect::from_min_max(
                pos2(r.left as f32 / scale, r.top as f32 / scale),
                pos2(r.right as f32 / scale, r.bottom as f32 / scale),
            ),
            scale,
        )
    } else {
        (fallback_work_area(ctx), 1.0)
    };

    (pos2(x as f32 / scale, y as f32 / scale), work)
}

/// 非 Windows 平台：`monio` 报告的坐标（macOS 为点数）按逻辑点处理，
/// 工作区取当前显示器大小（取不到时给一个保守的默认值）。
#[cfg(not(windows))]
fn cursor_and_work_area(ctx: &egui::Context, x: f64, y: f64) -> (Pos2, Rect) {
    (pos2(x as f32, y as f32), fallback_work_area(ctx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_placed_below_right_of_cursor() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let pos = place_in_work_area(pos2(200.0, 200.0), work, CARD_SIZE);
        assert_eq!(pos, pos2(200.0 + OFFSET.x, 200.0 + OFFSET.y));
    }

    #[test]
    fn popup_flips_left_and_up_near_screen_edges() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        // 右下角：向右、向下都放不下 → 翻到光标左侧和上方
        let cursor = pos2(1900.0, 1020.0);
        let pos = place_in_work_area(cursor, work, CARD_SIZE);
        assert_eq!(pos.x, 1920.0 - CARD_SIZE.x);
        assert_eq!(pos.y, 1020.0 - CARD_SIZE.y - OFFSET.y);
        assert!(pos.x + CARD_SIZE.x <= work.max.x);
        assert!(pos.y + CARD_SIZE.y <= work.max.y);

        // 左上角：光标贴近甚至略超出工作区左/上边界时，夹回工作区内
        let pos = place_in_work_area(pos2(2.0, 2.0), work, CARD_SIZE);
        assert_eq!(pos, pos2(2.0 + OFFSET.x, 2.0 + OFFSET.y));
        let pos = place_in_work_area(pos2(-50.0, -50.0), work, CARD_SIZE);
        assert_eq!(pos, work.min);
    }

    #[test]
    fn popup_clamped_into_secondary_monitor_work_area() {
        let work = Rect::from_min_max(pos2(1920.0, 0.0), pos2(3840.0, 1000.0));
        let pos = place_in_work_area(pos2(3830.0, 10.0), work, CARD_SIZE);
        assert!(pos.x >= work.min.x && pos.x + CARD_SIZE.x <= work.max.x);
        assert!(pos.y >= work.min.y);
    }

    #[test]
    fn bar_and_card_are_placed_with_their_own_size() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let cursor = pos2(1900.0, 1020.0);
        let bar = place_in_work_area(cursor, work, BAR_SIZE);
        let card = place_in_work_area(cursor, work, CARD_SIZE);
        // 工具条矮，翻到光标上方时紧贴光标；不会像卡片那样被顶到很高的位置
        assert_eq!(bar.x, 1920.0 - BAR_SIZE.x);
        assert_eq!(bar.y, 1020.0 - BAR_SIZE.y - OFFSET.y);
        assert!(bar.y > card.y);
    }
}

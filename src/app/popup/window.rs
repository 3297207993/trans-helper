//! 浮窗的视口配置、屏幕定位与原生窗口细节。

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};

use super::{BAR_SIZE, OFFSET, POPUP_TITLE};

/// 浮窗的公共视口配置：无边框、不可缩放、不进任务栏、置顶、初始隐藏。
///
/// 浮窗在应用启动时就以隐藏状态常驻（原生窗口与 wgpu 交换链只创建一次），
/// 划词时只需移动、调整尺寸并发送 `Visible(true)`，不再现场新建窗口。
fn base_builder() -> egui::ViewportBuilder {
    let builder = egui::ViewportBuilder::default()
        .with_title(POPUP_TITLE)
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_has_shadow(true)
        .with_always_on_top()
        .with_visible(false);
    // Windows 下以「不激活」方式创建：之后每次 `Visible(true)` 都由 winit 走
    // `SW_SHOWNOACTIVATE`，浮窗显示时不抢走源窗口的前台与键盘焦点。
    #[cfg(windows)]
    let builder = builder.with_active(false);
    // Linux/X11 下用 override-redirect 弹窗：窗口管理器完全不接管它，winit 显示时
    // 只做 map + 提到栈顶，不移动 X 输入焦点，点击也不会激活窗口，焦点始终留在源窗口。
    // 只对 X11 会话生效；Wayland 下会被 winit 忽略。
    #[cfg(target_os = "linux")]
    let builder = builder
        .with_override_redirect(true)
        .with_window_type(egui::X11WindowType::PopupMenu);
    builder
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
/// 关闭 DWM 过渡动画，之后每次显示/移动都是瞬时的，不会再播系统弹出动画；
/// 同时让浮窗被点击时也不激活，焦点始终留在源窗口。
///
/// 返回 `false` 表示窗口还没创建好，调用方下一帧重试。
pub fn prepare_window() -> bool {
    #[cfg(windows)]
    {
        let Some(hwnd) = find_popup_window() else {
            return false;
        };
        disable_transitions(hwnd);
        make_non_activating(hwnd);
        true
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// 子类 ID：同一窗口内唯一即可。
#[cfg(windows)]
const SUBCLASS_ID: usize = 1;

/// 让浮窗在被点击时也不抢走源窗口的焦点（Windows）。
///
/// 子类化窗口过程，对 `WM_MOUSEACTIVATE` 返回 `MA_NOACTIVATE`：鼠标消息仍会
/// 正常送达浮窗（按钮照常可点），但不会激活浮窗，前台窗口与键盘焦点保持不动。
#[cfg(windows)]
fn make_non_activating(hwnd: windows::Win32::Foundation::HWND) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::UI::Shell::SetWindowSubclass;

    // 浮窗在进程生命周期内常驻，只需子类化一次
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let ok = unsafe { SetWindowSubclass(hwnd, Some(popup_subclass_proc), SUBCLASS_ID, 0) };
    if !ok.as_bool() {
        INSTALLED.store(false, Ordering::SeqCst);
        eprintln!("划词浮窗子类化失败：点击浮窗可能抢走焦点");
    }
}

/// 浮窗的子类窗口过程：拦截 `WM_MOUSEACTIVATE`，其余消息交还原窗口过程。
#[cfg(windows)]
unsafe extern "system" fn popup_subclass_proc(
    hwnd: windows::Win32::Foundation::HWND,
    umsg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::WindowsAndMessaging::{MA_NOACTIVATE, WM_MOUSEACTIVATE};

    if umsg == WM_MOUSEACTIVATE {
        // 不激活浮窗，但把随后的鼠标消息照常送达
        return LRESULT(MA_NOACTIVATE as isize);
    }
    unsafe { DefSubclassProc(hwnd, umsg, wparam, lparam) }
}

/// 屏幕坐标（物理像素）是否落在划词浮窗上。
///
/// 用于全局鼠标监听判断「点击浮窗外」：点击浮窗内的按钮不应把浮窗收起。
#[cfg(windows)]
pub fn is_popup_at(x: f64, y: f64) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;

    let Some(popup) = find_popup_window() else {
        return false;
    };
    let point = POINT {
        x: x.round() as i32,
        y: y.round() as i32,
    };
    unsafe { WindowFromPoint(point) == popup }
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
/// 翻译卡片的高度随原文行数变化，由 `card_size` 传入。
pub fn anchors_near_cursor(ctx: &egui::Context, x: f64, y: f64, card_size: Vec2) -> (Pos2, Pos2) {
    let (cursor, work) = cursor_and_work_area(ctx, x, y);
    (
        place_in_work_area(cursor, work, BAR_SIZE),
        place_in_work_area(cursor, work, card_size),
    )
}

/// 拖动浮窗时由全局光标位置（与 `monio` 报告的单位一致）计算浮窗左上角的新位置（逻辑点）。
///
/// `grab_offset` 是按下点在浮窗内的位置（逻辑点），拖动全程保持不变；
/// `start_pp` 是按下时视口的缩放系数（Windows 下把按下点的逻辑偏移换算为物理像素）。
/// 窗口跟着光标移动后，浮窗自己的鼠标坐标是相对窗口的，无法累计位移，因此用全局光标算绝对位置。
pub fn dragged_anchor(
    ctx: &egui::Context,
    cursor: (f64, f64),
    grab_offset: Vec2,
    start_pp: f32,
) -> Pos2 {
    #[cfg(windows)]
    {
        // `monio` 报告物理像素；窗口位置是逻辑点，winit 移动窗口时按窗口当前缩放换算回
        // 物理像素，所以这里也按当前像素密度换算并减去按下点相对窗口的物理偏移，
        // 窗口跨显示器导致 DPI 变化时位移仍然一致。
        let pp = ctx.pixels_per_point().max(f32::EPSILON) as f64;
        let offset_x = grab_offset.x as f64 * start_pp as f64;
        let offset_y = grab_offset.y as f64 * start_pp as f64;
        pos2(
            ((cursor.0 - offset_x) / pp) as f32,
            ((cursor.1 - offset_y) / pp) as f32,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (ctx, start_pp);
        pos2(
            cursor.0 as f32 - grab_offset.x,
            cursor.1 as f32 - grab_offset.y,
        )
    }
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
    use crate::app::popup::CARD_WIDTH;

    fn test_card_size() -> Vec2 {
        vec2(CARD_WIDTH, 260.0)
    }

    #[test]
    fn popup_placed_below_right_of_cursor() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let pos = place_in_work_area(pos2(200.0, 200.0), work, test_card_size());
        assert_eq!(pos, pos2(200.0 + OFFSET.x, 200.0 + OFFSET.y));
    }

    #[test]
    fn popup_flips_left_and_up_near_screen_edges() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let card_size = test_card_size();
        // 右下角：向右、向下都放不下 → 翻到光标左侧和上方
        let cursor = pos2(1900.0, 1020.0);
        let pos = place_in_work_area(cursor, work, card_size);
        assert_eq!(pos.x, 1920.0 - card_size.x);
        assert_eq!(pos.y, 1020.0 - card_size.y - OFFSET.y);
        assert!(pos.x + card_size.x <= work.max.x);
        assert!(pos.y + card_size.y <= work.max.y);

        // 左上角：光标贴近甚至略超出工作区左/上边界时，夹回工作区内
        let pos = place_in_work_area(pos2(2.0, 2.0), work, card_size);
        assert_eq!(pos, pos2(2.0 + OFFSET.x, 2.0 + OFFSET.y));
        let pos = place_in_work_area(pos2(-50.0, -50.0), work, card_size);
        assert_eq!(pos, work.min);
    }

    #[test]
    fn popup_clamped_into_secondary_monitor_work_area() {
        let work = Rect::from_min_max(pos2(1920.0, 0.0), pos2(3840.0, 1000.0));
        let card_size = test_card_size();
        let pos = place_in_work_area(pos2(3830.0, 10.0), work, card_size);
        assert!(pos.x >= work.min.x && pos.x + card_size.x <= work.max.x);
        assert!(pos.y >= work.min.y);
    }

    #[test]
    fn bar_and_card_are_placed_with_their_own_size() {
        let work = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let cursor = pos2(1900.0, 1020.0);
        let bar = place_in_work_area(cursor, work, BAR_SIZE);
        let card = place_in_work_area(cursor, work, test_card_size());
        // 工具条矮，翻到光标上方时紧贴光标；不会像卡片那样被顶到很高的位置
        assert_eq!(bar.x, 1920.0 - BAR_SIZE.x);
        assert_eq!(bar.y, 1020.0 - BAR_SIZE.y - OFFSET.y);
        assert!(bar.y > card.y);
    }

    #[test]
    fn dragged_anchor_keeps_grab_offset_from_cursor() {
        let ctx = egui::Context::default();
        let pp = ctx.pixels_per_point();
        // 全局光标按 `monio` 的单位（Windows 为物理像素，其余平台为逻辑点）
        let cursor = (150.0 * pp as f64, 80.0 * pp as f64);
        let anchor = dragged_anchor(&ctx, cursor, vec2(50.0, 20.0), pp);
        assert!((anchor.x - 100.0).abs() < 0.01, "anchor = {anchor:?}");
        assert!((anchor.y - 60.0).abs() < 0.01, "anchor = {anchor:?}");
    }
}

//! 划词检测：监听全局鼠标 / 键盘事件，识别「按住左键拖动一段距离后松开」的划选动作，
//! 并在浮窗打开期间转发收起浮窗用的输入通知。
//!
//! 全局监听由 `monio` 完成（Windows 低层钩子 / macOS CGEventTap / Linux X11 XRecord）。
//! 回调运行在系统钩子线程上，不能做耗时操作，因此这里只维护一个轻量状态机，
//! 结果经通道送回界面线程，与 [`crate::app::tray`] 的 Sink 模式一致。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui;
use monio::{Button, Event, EventType, Hook};

/// 判定为「划选」所需的最小拖动距离（屏幕像素）。
pub const DRAG_THRESHOLD: f64 = 6.0;
/// 选区的最大字符数；超过时忽略（多半是误选了整段长文）。
pub const MAX_SELECTION_CHARS: usize = 600;

/// 松开左键完成一次划选。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragSelect {
    /// 松开位置（屏幕坐标，单位与 `monio` 报告的一致：Windows 为物理像素）。
    pub x: f64,
    pub y: f64,
}

/// 全局光标位置（屏幕坐标，单位与 [`DragSelect`] 一致）。
///
/// 拖动浮窗需要知道「光标此刻在屏幕上的位置」：浮窗自身的鼠标事件坐标是相对窗口的，
/// 窗口跟着光标移动后相对坐标几乎不变，无法据此累计位移。全局监听在处理鼠标事件时
/// 顺手把最新位置写进来，供浮窗拖动时读取（仅浮窗打开期间更新）。
#[derive(Clone, Default)]
pub struct CursorTracker {
    pos: Arc<Mutex<Option<(f64, f64)>>>,
}

impl CursorTracker {
    pub(crate) fn set(&self, x: f64, y: f64) {
        *self
            .pos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((x, y));
    }

    /// 最近一次全局鼠标事件的位置；浮窗打开后尚未收到鼠标事件时为 `None`。
    pub fn get(&self) -> Option<(f64, f64)> {
        *self
            .pos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 浮窗打开期间的全局输入通知，界面线程据此收起浮窗。
///
/// Windows 下浮窗是不激活窗口（显示与点击都不抢源窗口焦点），收不到普通窗口的「失焦」，
/// 因此改由全局监听来判断何时收起：点击浮窗外、或在源窗口里开始键入时关闭浮窗。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputNotice {
    /// 任意鼠标键按下（屏幕坐标，单位与 [`DragSelect`] 一致）。
    Press { x: f64, y: f64 },
    /// 按下了非修饰键（开始键入、按 Esc、Alt+Tab 等）。
    Key,
}

/// 纯状态机：根据按下 / 拖动 / 松开事件判断是否构成一次划选。
#[derive(Debug, Default)]
pub struct DragDetector {
    start: Option<(f64, f64)>,
    dragging: bool,
}

impl DragDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// 左键按下，开始一次潜在划选。
    pub fn press(&mut self, x: f64, y: f64) {
        self.start = Some((x, y));
        self.dragging = false;
    }

    /// 按住左键拖动：离起点超过阈值后标记为拖选。
    pub fn drag(&mut self, x: f64, y: f64) {
        if let Some((sx, sy)) = self.start
            && !self.dragging
        {
            let (dx, dy) = (x - sx, y - sy);
            if dx * dx + dy * dy >= DRAG_THRESHOLD * DRAG_THRESHOLD {
                self.dragging = true;
            }
        }
    }

    /// 左键松开：是一次有效划选时返回松开位置并复位。
    ///
    /// 除了拖动过程中累计的标记，也检查松开点与起点的距离，
    /// 避免「最后一次移动直接到松开点」时漏判。
    pub fn release(&mut self, x: f64, y: f64) -> Option<DragSelect> {
        let dragged = self.dragging
            || self.start.is_some_and(|(sx, sy)| {
                let (dx, dy) = (x - sx, y - sy);
                dx * dx + dy * dy >= DRAG_THRESHOLD * DRAG_THRESHOLD
            });
        self.reset();
        dragged.then_some(DragSelect { x, y })
    }

    /// 复位到初始状态（松开后或中途取消时调用）。
    pub fn reset(&mut self) {
        self.start = None;
        self.dragging = false;
    }
}

/// 清洗并校验取到的选区文本：去掉首尾空白，过滤空串、超长文本和不含任何文字的内容。
pub fn sanitize_selection(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() > MAX_SELECTION_CHARS {
        return None;
    }
    if !text.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    Some(text.to_owned())
}

/// 松开位置是否落在本进程自己的窗口内（主窗口或划词浮窗），
/// 避免在应用内选字时再次触发划词。
///
/// Windows 下按窗口所属进程判断；其他平台没有等价的简单查询，返回 `false`
/// （由调用方用已知窗口矩形兜底）。
pub fn is_own_window_at(x: f64, y: f64) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, WindowFromPoint};

        let point = POINT {
            x: x.round() as i32,
            y: y.round() as i32,
        };
        let hwnd = unsafe { WindowFromPoint(point) };
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        pid == std::process::id()
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        false
    }
}

/// 划词回调与界面线程之间的中转站。
struct Sink {
    tx: Mutex<Sender<DragSelect>>,
    notices: Mutex<Sender<InputNotice>>,
    ctx: egui::Context,
}

impl Sink {
    fn send(&self, selection: DragSelect) {
        self.tx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .send(selection)
            .ok();
        self.wake();
    }

    fn notice(&self, notice: InputNotice) {
        self.notices
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .send(notice)
            .ok();
        self.wake();
    }

    /// 明确唤醒主视口：多视口下 `request_repaint` 只作用于当前视口，
    /// 而这里需要主窗口的 `App::logic` 运行（即使主窗口藏在托盘）。
    fn wake(&self) {
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// 全局划词监听；被 drop 时停止监听线程。
pub struct SelectionListener {
    /// 必须持有，drop 时停止钩子。
    _hook: Hook,
    rx: Receiver<DragSelect>,
    notices: Receiver<InputNotice>,
    /// 是否转发 [`InputNotice`]（浮窗打开时开启）：浮窗关闭时不转发输入通知，
    /// 避免每次按键 / 点击都无谓地唤醒界面线程。
    watching: Arc<AtomicBool>,
    /// 全局光标最新位置，浮窗拖动窗口时读取。
    cursor: CursorTracker,
}

impl SelectionListener {
    /// 启动划词监听。在任意线程上调用均可。
    pub fn new(ctx: &egui::Context) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let (notice_tx, notices) = mpsc::channel();
        let sink = Arc::new(Sink {
            tx: Mutex::new(tx),
            notices: Mutex::new(notice_tx),
            ctx: ctx.clone(),
        });
        let detector = Mutex::new(DragDetector::new());
        let watching = Arc::new(AtomicBool::new(false));
        let hook_watching = Arc::clone(&watching);
        let cursor = CursorTracker::default();
        let hook_cursor = cursor.clone();

        let hook = Hook::new();
        hook.run_async(move |event: &Event| {
            let watching = hook_watching.load(Ordering::Relaxed);
            if event.event_type == EventType::KeyPressed {
                if watching
                    && event
                        .keyboard
                        .as_ref()
                        .is_some_and(|kb| !kb.key.is_modifier())
                {
                    sink.notice(InputNotice::Key);
                }
                return;
            }
            let Some(mouse) = &event.mouse else { return };
            if watching
                && matches!(
                    event.event_type,
                    EventType::MousePressed | EventType::MouseDragged | EventType::MouseMoved
                )
            {
                hook_cursor.set(mouse.x, mouse.y);
            }
            let mut detector = detector
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match event.event_type {
                EventType::MousePressed if mouse.button == Some(Button::Left) => {
                    detector.press(mouse.x, mouse.y);
                    if watching {
                        sink.notice(InputNotice::Press {
                            x: mouse.x,
                            y: mouse.y,
                        });
                    }
                }
                // 按下了其他鼠标键：本次操作不再是单纯的左键划选
                EventType::MousePressed => {
                    detector.reset();
                    if watching {
                        sink.notice(InputNotice::Press {
                            x: mouse.x,
                            y: mouse.y,
                        });
                    }
                }
                EventType::MouseDragged => detector.drag(mouse.x, mouse.y),
                EventType::MouseReleased if mouse.button == Some(Button::Left) => {
                    if let Some(selection) = detector.release(mouse.x, mouse.y) {
                        sink.send(selection);
                    }
                }
                _ => {}
            }
        })
        .map_err(|e| format!("启动划词监听失败：{e}"))?;

        Ok(Self {
            _hook: hook,
            rx,
            notices,
            watching,
            cursor,
        })
    }

    /// 全局光标位置追踪器（浮窗绘制时读取光标位置以拖动窗口）。
    pub fn cursor_tracker(&self) -> CursorTracker {
        self.cursor.clone()
    }

    /// 取出自上次调用以来完成的划选（非阻塞）。
    pub fn poll(&self) -> Vec<DragSelect> {
        self.rx.try_iter().collect()
    }

    /// 取出自上次调用以来的输入通知（非阻塞）。
    pub fn poll_notices(&self) -> Vec<InputNotice> {
        self.notices.try_iter().collect()
    }

    /// 开启 / 关闭输入通知转发（浮窗打开时开启，关闭时关闭）。
    pub fn set_watching(&self, watching: bool) {
        self.watching.store(watching, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_beyond_threshold_counts_as_selection() {
        let mut d = DragDetector::new();
        d.press(100.0, 100.0);
        assert_eq!(d.release(102.0, 100.0), None, "轻微移动不算划选");

        d.press(100.0, 100.0);
        d.drag(105.0, 100.0);
        assert_eq!(
            d.release(106.0, 100.0),
            Some(DragSelect { x: 106.0, y: 100.0 })
        );
    }

    #[test]
    fn drag_state_resets_after_release() {
        let mut d = DragDetector::new();
        d.press(0.0, 0.0);
        d.drag(20.0, 0.0);
        assert!(d.release(20.0, 0.0).is_some());
        // 松开之后再来的事件不应产生第二次划选
        assert_eq!(d.release(30.0, 0.0), None);
        d.drag(40.0, 0.0);
        assert_eq!(d.release(40.0, 0.0), None);
    }

    #[test]
    fn drag_without_press_is_ignored() {
        let mut d = DragDetector::new();
        d.drag(100.0, 100.0);
        assert_eq!(d.release(100.0, 100.0), None);
    }

    #[test]
    fn other_button_press_cancels_drag() {
        let mut d = DragDetector::new();
        d.press(0.0, 0.0);
        d.drag(30.0, 0.0);
        d.reset();
        assert_eq!(d.release(30.0, 0.0), None);
    }

    #[test]
    fn drag_distance_uses_start_position_not_step_size() {
        let mut d = DragDetector::new();
        d.press(0.0, 0.0);
        // 每次只挪 2px，但累计已超过阈值
        d.drag(2.0, 0.0);
        d.drag(4.0, 0.0);
        d.drag(6.0, 0.0);
        assert!(d.release(6.0, 0.0).is_some());
    }

    #[test]
    fn cursor_tracker_keeps_latest_position() {
        let tracker = CursorTracker::default();
        assert_eq!(tracker.get(), None);
        tracker.set(10.0, 20.0);
        tracker.set(30.0, 40.0);
        assert_eq!(tracker.get(), Some((30.0, 40.0)));
    }

    #[test]
    fn sanitize_trims_and_filters() {
        assert_eq!(
            sanitize_selection("  hello world \n").as_deref(),
            Some("hello world")
        );
        assert_eq!(sanitize_selection("你好").as_deref(), Some("你好"));
        assert_eq!(sanitize_selection("   \n\t"), None);
        assert_eq!(sanitize_selection(""), None);
        assert_eq!(
            sanitize_selection("12.34% —— ！？"),
            None,
            "纯数字与符号没有翻译价值"
        );
        let long = "字".repeat(MAX_SELECTION_CHARS + 1);
        assert_eq!(sanitize_selection(&long), None);
        let limit = "字".repeat(MAX_SELECTION_CHARS);
        assert!(sanitize_selection(&limit).is_some());
    }
}

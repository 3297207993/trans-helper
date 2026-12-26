//! 划词浮窗：独立的无边框置顶 egui 视口（`show_viewport_deferred`），分两个阶段：
//!
//! 1. **工具条**（[`Stage::Bar`]）：划选后先在光标旁弹出一条小横条，提供
//!    「翻译 / 在主窗口打开 / 复制」，此时还不会发起翻译请求；
//! 2. **翻译卡片**（[`Stage::Card`]）：点击「翻译」后同一个窗口展开为翻译弹窗。
//!
//! 状态放在 [`Popup`] 中，由 `Arc<Mutex<Popup>>` 在主窗口逻辑与视口回调之间共享。
//! 视口回调只绘制界面、更新共享状态并发出 [`Action`]；后台翻译与窗口开关仍由 `App` 处理。
//! 两个阶段都带一个拖动柄：按住拖动柄可移动窗口，窗口位置由共享状态里的锚点决定，
//! 拖动时按全局光标位置更新。
//!
//! 子模块按职责拆分：`window` 负责视口配置、屏幕定位与原生窗口细节，
//! `bar` 与 `card` 分别绘制工具条和翻译卡片。

mod bar;
mod card;
mod window;

pub use card::card_size;
#[cfg(windows)]
pub use window::is_popup_at;
pub use window::{anchors_near_cursor, hidden_builder, prepare_window, screen_to_logical};

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CursorIcon, PointerButton, Pos2, Rect, Stroke, Ui, Vec2, vec2};
use trans_helper::Lang;

use super::selection::CursorTracker;
use super::theme::Palette;
use crate::app::widgets::hover_press;

/// 浮窗标题；Windows 下也用于按标题找回隐藏创建的浮窗。
const POPUP_TITLE: &str = "trans-helper 划词翻译";
/// 翻译卡片宽度（逻辑点）；高度随原文行数变化，见 [`card_size`]。
pub const CARD_WIDTH: f32 = 400.0;
/// 工具条尺寸（逻辑点）：左侧是拖动柄，按钮组在其余区域按实际字宽居中，宽度留少量余量。
pub const BAR_SIZE: Vec2 = vec2(336.0, 46.0);
/// 「已复制」提示的保留时长。
const COPIED_FEEDBACK: Duration = Duration::from_millis(1600);
/// 拖动开始时的按下点在这段时间内仍被认作「点在浮窗上」。
/// 全局输入监听的通知可能晚于窗口移动才被处理，超时后不再匹配，避免影响之后的点击。
const DRAG_PRESS_GRACE: Duration = Duration::from_millis(1000);
/// 匹配拖动按下点时允许的误差（逻辑点，吸收坐标换算的舍入）。
const DRAG_PRESS_TOLERANCE: f32 = 2.0;
/// 浮窗相对鼠标松开点的偏移（逻辑点）。
const OFFSET: Vec2 = vec2(14.0, 18.0);
/// 翻译卡片的内边距与各区块高度 / 间距（逻辑点）。
const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 12.0;
const HEADER_H: f32 = 22.0;
const FOOTER_H: f32 = 30.0;
const GAP_S: f32 = 8.0;
const GAP_L: f32 = 12.0;

/// 浮窗对应的 egui 视口 ID。
pub fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("trans-helper-selection-popup")
}

/// 浮窗当前所处的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 划选后的小工具条：翻译 / 在主窗口打开 / 复制。
    Bar,
    /// 点击「翻译」后的翻译卡片。
    Card,
}

/// 翻译卡片的内容状态。
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Pending,
    Done(String),
    Failed(String),
}

/// 视口回传给界面线程的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
    /// 工具条上点了「翻译」：开始翻译并展开卡片。
    Translate,
    OpenInMain,
    Retry,
}

/// 正在拖动浮窗时的起始信息。
#[derive(Debug, Clone, Copy)]
struct DragState {
    /// 按下点在浮窗内的位置（逻辑点）；拖动全程保持窗口与光标的相对偏移不变。
    grab_offset: Vec2,
    /// 按下时视口的缩放系数（Windows 下把按下点的逻辑偏移换算为物理像素）。
    start_pp: f32,
}

/// 浮窗共享状态。
pub struct Popup {
    pub dark: bool,
    pub stage: Stage,
    pub source: String,
    pub target: Lang,
    pub state: State,
    /// 「已复制」提示的截止时间（工具条复制原文 / 卡片复制译文共用）。
    pub copied_until: Option<Instant>,
    /// 是否已经获得过焦点：避免窗口刚显示、焦点状态尚未到来时被「失焦关闭」误杀。
    /// Windows 与 Linux/X11 下浮窗不会被激活，这个字段始终为 false，
    /// 自动收起改由全局输入监听负责。
    pub seen_focus: bool,
    /// 视口回调产生、等待 `App::logic` 处理的动作。
    pub action: Option<Action>,
    /// 工具条阶段左上角位置（逻辑点）；拖动工具条会更新它。
    bar_anchor: Pos2,
    /// 翻译卡片阶段左上角位置（逻辑点）；拖动卡片会更新它。
    card_anchor: Pos2,
    /// 翻译卡片尺寸（逻辑点）：宽度固定，高度按原文换行后的内容计算。
    card_size: Vec2,
    /// 正在进行的窗口拖动；松开后清空。
    drag: Option<DragState>,
    /// 最近一次开始拖动时按下点的全局逻辑坐标与时间。
    /// 这次按下会被全局监听报告为 `InputNotice::Press`，而窗口可能已经被拖离原位，
    /// 处理通知时按当前位置判断会误以为点在了浮窗外。
    drag_press: Option<(Pos2, Instant)>,
}

/// 一个打开的浮窗：共享状态与划词代数。
pub struct PopupHandle {
    pub view: Arc<Mutex<Popup>>,
    /// 打开这个浮窗时的划词代数，用于匹配后台翻译结果。
    pub generation: u64,
}

impl PopupHandle {
    pub fn new(
        dark: bool,
        source: String,
        target: Lang,
        bar_anchor: Pos2,
        card_anchor: Pos2,
        card_size: Vec2,
        generation: u64,
    ) -> Self {
        let popup = Popup {
            dark,
            stage: Stage::Bar,
            source,
            target,
            state: State::Pending,
            copied_until: None,
            seen_focus: false,
            action: None,
            bar_anchor,
            card_anchor,
            card_size,
            drag: None,
            drag_press: None,
        };
        Self {
            view: Arc::new(Mutex::new(popup)),
            generation,
        }
    }

    /// 锁定共享状态；即使互斥锁中毒也继续使用，不影响功能。
    pub fn lock(&self) -> MutexGuard<'_, Popup> {
        lock(&self.view)
    }

    /// 当前阶段对应的视口配置（工具条与翻译卡片尺寸、位置不同）。
    pub fn viewport_builder(&self) -> egui::ViewportBuilder {
        let view = self.lock();
        let (anchor, size) = match view.stage {
            Stage::Bar => (view.bar_anchor, BAR_SIZE),
            Stage::Card => (view.card_anchor, view.card_size),
        };
        window::builder_at(anchor, size)
    }

    /// 当前阶段在屏幕上的逻辑矩形（非 Windows 平台过滤自身窗口用）。
    pub fn rect(&self) -> Rect {
        let view = self.lock();
        match view.stage {
            Stage::Bar => Rect::from_min_size(view.bar_anchor, BAR_SIZE),
            Stage::Card => Rect::from_min_size(view.card_anchor, view.card_size),
        }
    }

    /// 处理一次全局监听的「按下」通知是否落在浮窗上。
    ///
    /// `inside_now` 是按浮窗当前位置判断的结果；若按下点是最近一次开始拖动浮窗的起点，
    /// 即使窗口已被拖走也算点在浮窗上（全局监听的通知可能晚于窗口移动才被处理）。
    /// 本次按下通知处理后清除起点记录，避免之后在旧位置点击时被误判为仍点在浮窗上。
    pub fn press_on_popup(&self, point: Pos2, inside_now: bool) -> bool {
        let mut view = self.lock();
        let Some((press, at)) = view.drag_press.take() else {
            return inside_now;
        };
        inside_now
            || (at.elapsed() <= DRAG_PRESS_GRACE
                && (point - press).length() <= DRAG_PRESS_TOLERANCE)
    }

    /// 工具条与翻译卡片两个阶段窗口矩形的并集（非 Windows 平台判断点击是否落在浮窗上）。
    ///
    /// 点击「翻译」会让浮窗切换布局并移动位置；按下点可能按切换后的阶段矩形落在外侧，
    /// 取并集避免把对浮窗自身的点击误判为点在浮窗外。
    #[cfg(not(windows))]
    pub fn hit_rect(&self) -> Rect {
        let view = self.lock();
        Rect::from_min_size(view.bar_anchor, BAR_SIZE)
            .union(Rect::from_min_size(view.card_anchor, view.card_size))
    }
}

/// 锁定浮窗共享状态；互斥锁中毒时也继续使用。
fn lock(view: &Mutex<Popup>) -> MutexGuard<'_, Popup> {
    view.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_han(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF
    )
}

fn is_kana(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF)
}

/// 划词方向：
/// - 中文（有汉字且没有假名）→ 译成英语
/// - 其他文字 → 译成主窗口当前的目标语言；目标本身就是英语时改译简体中文
///
/// 结果再按引擎支持的语言收拢。
pub fn target_for_selection(text: &str, preferred: Lang, supported: &[Lang]) -> Lang {
    let has_han = text.chars().any(is_han);
    let has_kana = text.chars().any(is_kana);
    let desired = if has_han && !has_kana {
        Lang::En
    } else if preferred == Lang::En {
        Lang::ZhHans
    } else {
        preferred
    };
    if supported.contains(&desired) {
        desired
    } else if supported.contains(&preferred) {
        preferred
    } else {
        supported.first().copied().unwrap_or(Lang::ZhHans)
    }
}

/// 让 `App::logic` 处理动作：记录动作并唤醒主视口，同时让当前（浮窗）视口立即重绘。
fn request(popup: &mut Popup, ctx: &egui::Context, action: Action) {
    if popup.action.is_none() {
        popup.action = Some(action);
        // 多视口下 `request_repaint` 只作用于当前（浮窗）视口，
        // 而 `App::logic` 在根视口运行，需要显式唤醒它。
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        ctx.request_repaint();
    }
}

/// 两个颜色之间做线性混合（用于悬停渐变动画）。
pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

/// 拖动柄点阵的排列方向。
#[derive(Clone, Copy)]
pub(super) enum GripDots {
    /// 2 列 × 3 行（竖排，工具条左侧）
    Vertical,
    /// 3 列 × 2 行（横排，翻译卡片顶部中央）
    Horizontal,
}

/// 浮窗的拖动柄：按住它拖动可移动整个窗口，返回本帧是否正被左键按住拖动。
///
/// 只感知拖动、不感知点击，因此按下即开始跟手拖动（没有拖动阈值），也不会与按钮点击冲突。
pub(super) fn drag_grip(
    ui: &mut Ui,
    rect: Rect,
    id_salt: &str,
    p: &Palette,
    dots: GripDots,
) -> bool {
    let response = ui
        .interact(
            rect,
            ui.make_persistent_id(("popup_drag_grip", id_salt)),
            egui::Sense::drag(),
        )
        .on_hover_cursor(CursorIcon::Grab);
    let (hovered, pressed) = hover_press(&response, true);
    let t = ui.ctx().animate_bool_with_time(response.id, hovered, 0.12);
    let painter = ui.painter();
    let bg = if pressed {
        p.surface_hover
    } else {
        mix(p.surface, p.surface_hover, t)
    };
    painter.rect_filled(rect, 8.0, bg);

    // 点阵作为可拖动柄的视觉提示
    let dot = if pressed {
        p.accent_text
    } else {
        mix(p.muted, p.ink_soft, t)
    };
    let (xs, ys): (&[f32], &[f32]) = match dots {
        GripDots::Vertical => (&[-2.6, 2.6], &[-4.2, 0.0, 4.2]),
        GripDots::Horizontal => (&[-6.4, 0.0, 6.4], &[-2.1, 2.1]),
    };
    let center = rect.center();
    for &y in ys {
        for &x in xs {
            painter.circle_filled(center + vec2(x, y), 1.4, dot);
        }
    }
    response.dragged_by(PointerButton::Primary)
}

/// 延迟视口的回调：绘制背景与公共行为，再按阶段绘制工具条或翻译卡片。
pub fn draw(ui: &mut Ui, shared: &Arc<Mutex<Popup>>, cursor: &CursorTracker) {
    let ctx = ui.ctx().clone();
    let mut popup = lock(shared);
    let p = Palette::for_mode(popup.dark);

    let full = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(full, 0.0, p.surface);
    painter.rect_stroke(
        full,
        0.0,
        Stroke::new(1.0, p.border_strong),
        egui::StrokeKind::Inside,
    );

    // Windows 与 Linux/X11 下浮窗是不抢焦点的非激活窗口（显示与点击都不会激活，见
    // `window` 模块），焦点始终留在源窗口；浮窗的自动收起由全局输入监听负责（点击
    // 浮窗外 / 在源窗口开始键入时关闭，见 `App::poll_dismiss`），这里不主动请求焦点。
    // 其他平台（macOS）保持原行为：首次显示时请求焦点，获得过焦点后再失焦就关闭。
    #[cfg(target_os = "macos")]
    if !popup.seen_focus {
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    if let Some(focused) = ui.input(|i| i.viewport().focused) {
        if focused {
            popup.seen_focus = true;
        } else if popup.seen_focus {
            request(&mut popup, &ctx, Action::Close);
        }
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape))
        || ui.input(|i| i.viewport().close_requested())
    {
        request(&mut popup, &ctx, Action::Close);
    }

    // 两个阶段各自绘制拖动柄，并返回拖动柄本帧是否正被按住拖动
    let grabbing = match popup.stage {
        Stage::Bar => bar::draw_bar(ui, &ctx, &mut popup, &p),
        Stage::Card => card::draw_card(ui, &ctx, &mut popup, &p),
    };
    update_drag(&ctx, &mut popup, cursor, grabbing);
}

/// 按住拖动浮窗时按全局光标位置移动窗口。
///
/// 不用 `ViewportCommand::StartDrag`：Windows 与 Linux/X11 下浮窗是不抢焦点的非激活窗口，
/// 而 egui-winit 只在窗口有焦点时才触发系统拖动；这里直接更新当前阶段的左上角，
/// 既能把窗口移到光标处，也保持源窗口的焦点不变。
fn update_drag(ctx: &egui::Context, popup: &mut Popup, cursor: &CursorTracker, grabbing: bool) {
    if !grabbing {
        popup.drag = None;
        return;
    }
    ctx.set_cursor_icon(CursorIcon::Grabbing);
    let drag = match popup.drag {
        Some(drag) => drag,
        None => {
            // 按下时记下按压点在窗口内的位置，拖动全程让窗口相对光标保持同样的偏移。
            let press = ctx
                .input(|i| i.pointer.press_origin())
                .or_else(|| ctx.input(|i| i.pointer.interact_pos()))
                .unwrap_or(Pos2::ZERO);
            // 记下此次按下的全局位置：全局监听随后报告的 Press 通知不能按移动后的窗口位置判断
            let window_anchor = match popup.stage {
                Stage::Bar => popup.bar_anchor,
                Stage::Card => popup.card_anchor,
            };
            popup.drag_press = Some((window_anchor + press.to_vec2(), Instant::now()));
            let drag = DragState {
                grab_offset: press.to_vec2(),
                start_pp: ctx.pixels_per_point(),
            };
            popup.drag = Some(drag);
            drag
        }
    };
    let Some(pos) = cursor.get() else { return };
    let anchor = window::dragged_anchor(ctx, pos, drag.grab_offset, drag.start_pp);
    let moved = match popup.stage {
        Stage::Bar => {
            // 工具条被拖动后，展开的翻译卡片从拖动后的位置展开
            if popup.bar_anchor != anchor || popup.card_anchor != anchor {
                popup.bar_anchor = anchor;
                popup.card_anchor = anchor;
                true
            } else {
                false
            }
        }
        Stage::Card => {
            if popup.card_anchor != anchor {
                popup.card_anchor = anchor;
                true
            } else {
                false
            }
        }
    };
    if moved {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(anchor));
    }
    // 全局光标由输入钩子异步更新，最后一小段移动可能晚于窗口自身的鼠标事件到达；
    // 拖动期间保持重绘，确保窗口能追上光标的最终位置。
    ctx.request_repaint_after(Duration::from_millis(16));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn supported() -> &'static [Lang] {
        Lang::ALL
    }

    #[test]
    fn chinese_selection_translates_to_english() {
        assert_eq!(
            target_for_selection("你好，世界", Lang::ZhHans, supported()),
            Lang::En
        );
    }

    #[test]
    fn non_chinese_selection_uses_preferred_target() {
        assert_eq!(
            target_for_selection("Hello, world", Lang::ZhHans, supported()),
            Lang::ZhHans
        );
        assert_eq!(
            target_for_selection("こんにちは世界", Lang::ZhHans, supported()),
            Lang::ZhHans,
            "带假名的日文不应被当成中文"
        );
    }

    #[test]
    fn english_target_falls_back_to_chinese_for_non_chinese_text() {
        assert_eq!(
            target_for_selection("Hello", Lang::En, supported()),
            Lang::ZhHans
        );
        assert_eq!(
            target_for_selection("你好", Lang::En, supported()),
            Lang::En
        );
    }

    #[test]
    fn unsupported_target_falls_back_to_preferred_or_first() {
        let only_zh = &[Lang::ZhHans, Lang::ZhHant];
        assert_eq!(
            target_for_selection("你好", Lang::ZhHans, only_zh),
            Lang::ZhHans
        );
        let only_ja = &[Lang::Ja];
        assert_eq!(
            target_for_selection("Hello", Lang::ZhHans, only_ja),
            Lang::Ja
        );
    }

    #[test]
    fn popup_handle_switches_geometry_with_stage() {
        let card_size = vec2(CARD_WIDTH, 241.0);
        let handle = PopupHandle::new(
            false,
            "hello".to_owned(),
            Lang::ZhHans,
            pos2(10.0, 20.0),
            pos2(30.0, 40.0),
            card_size,
            1,
        );
        assert_eq!(handle.lock().stage, Stage::Bar);
        assert_eq!(
            handle.rect(),
            Rect::from_min_size(pos2(10.0, 20.0), BAR_SIZE)
        );
        handle.lock().stage = Stage::Card;
        assert_eq!(
            handle.rect(),
            Rect::from_min_size(pos2(30.0, 40.0), card_size)
        );
    }

    #[test]
    fn dragging_bar_moves_window_with_cursor() {
        use crate::app::selection::CursorTracker;

        let ctx = egui::Context::default();
        crate::app::theme::install_fonts(&ctx);
        let start = pos2(100.0, 100.0);
        let handle = PopupHandle::new(
            false,
            "hello".to_owned(),
            Lang::ZhHans,
            start,
            pos2(130.0, 140.0),
            vec2(CARD_WIDTH, 241.0),
            1,
        );
        let view = Arc::clone(&handle.view);
        let cursor = CursorTracker::default();

        let frame = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, BAR_SIZE)),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| draw(ui, &view, &cursor))
        };
        let press = pos2(17.0, 23.0);
        let pp = ctx.pixels_per_point() as f64;
        // 第一帧注册控件，第二帧按下并记录全局光标在按下的位置
        frame(0.0, vec![egui::Event::PointerMoved(press)]);
        cursor.set((start.x as f64 + 17.0) * pp, (start.y as f64 + 23.0) * pp);
        frame(
            0.05,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
        );
        // 按住拖动柄移动：全局光标右移 30、下移 20
        cursor.set(
            (start.x as f64 + 17.0 + 30.0) * pp,
            (start.y as f64 + 23.0 + 20.0) * pp,
        );
        let out = frame(0.15, vec![egui::Event::PointerMoved(pos2(47.0, 43.0))]);

        let moved = pos2(start.x + 30.0, start.y + 20.0);
        {
            let view = handle.lock();
            assert_eq!(view.bar_anchor, moved, "工具条应跟随光标移动");
            assert_eq!(view.card_anchor, moved, "随后展开的翻译卡片应沿用新位置");
            assert_eq!(view.stage, Stage::Bar, "拖动不应触发按钮动作");
            assert!(view.action.is_none());
            assert!(view.drag.is_some());
        }
        let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(
            commands.contains(&egui::ViewportCommand::OuterPosition(moved)),
            "应发出移动窗口的指令，实际指令：{commands:?}"
        );
        // 窗口被快速拖走后，全局监听报告的那次按下仍应被认作点在浮窗上（只匹配一次）
        let press_global = pos2(start.x + 17.0, start.y + 23.0);
        assert!(handle.press_on_popup(press_global, false));
        assert!(!handle.press_on_popup(press_global, false));

        // 松开后拖动状态清空
        frame(
            0.2,
            vec![egui::Event::PointerButton {
                pos: pos2(47.0, 43.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        assert!(handle.lock().drag.is_none());
    }

    #[test]
    fn clicking_bar_button_still_works_with_drag_grip() {
        let ctx = egui::Context::default();
        crate::app::theme::install_fonts(&ctx);
        let handle = PopupHandle::new(
            false,
            "hello".to_owned(),
            Lang::ZhHans,
            pos2(100.0, 100.0),
            pos2(100.0, 100.0),
            vec2(CARD_WIDTH, 241.0),
            1,
        );
        let view = Arc::clone(&handle.view);
        let cursor = CursorTracker::default();
        let frame = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, BAR_SIZE)),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| draw(ui, &view, &cursor))
        };
        // 第一帧找到强调色主按钮「翻译」的位置
        let out = frame(0.0, vec![]);
        let accent = Palette::for_mode(false).accent;
        let translate_rect = out
            .shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r) if r.fill == accent => Some(r.rect),
                _ => None,
            })
            .expect("工具条应绘制强调色主按钮");
        // 左侧拖动柄（x 5..29）与按钮组不应重叠
        assert!(
            translate_rect.left() > 29.0,
            "按钮组应排在拖动柄右侧：{translate_rect:?}"
        );
        let press = translate_rect.center();
        frame(0.05, vec![egui::Event::PointerMoved(press)]);
        frame(
            0.1,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
        );
        frame(
            0.15,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        let view = handle.lock();
        assert_eq!(view.stage, Stage::Card, "点击「翻译」应展开卡片");
        assert_eq!(view.action, Some(Action::Translate));
    }

    #[test]
    fn dragging_from_button_does_not_move_or_click() {
        let ctx = egui::Context::default();
        crate::app::theme::install_fonts(&ctx);
        let start = pos2(100.0, 100.0);
        let handle = PopupHandle::new(
            false,
            "hello".to_owned(),
            Lang::ZhHans,
            start,
            start,
            vec2(CARD_WIDTH, 241.0),
            1,
        );
        let view = Arc::clone(&handle.view);
        let cursor = CursorTracker::default();
        let frame = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, BAR_SIZE)),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| draw(ui, &view, &cursor))
        };
        let out = frame(0.0, vec![]);
        let accent = Palette::for_mode(false).accent;
        let press = out
            .shapes
            .iter()
            .find_map(|cs| match &cs.shape {
                egui::epaint::Shape::Rect(r) if r.fill == accent => Some(r.rect.center()),
                _ => None,
            })
            .expect("工具条应绘制强调色主按钮");
        let pp = ctx.pixels_per_point() as f64;
        frame(0.05, vec![egui::Event::PointerMoved(press)]);
        cursor.set(
            (start.x + press.x) as f64 * pp,
            (start.y + press.y) as f64 * pp,
        );
        frame(
            0.1,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
        );
        // 在按钮上按住并拖动：不移动窗口，也不应触发按钮点击
        cursor.set(
            (start.x + press.x + 30.0) as f64 * pp,
            (start.y + press.y + 20.0) as f64 * pp,
        );
        frame(
            0.2,
            vec![egui::Event::PointerMoved(press + vec2(30.0, 20.0))],
        );

        let view = handle.lock();
        assert_eq!(view.bar_anchor, start, "拖动柄以外的区域不应移动窗口");
        assert_eq!(view.stage, Stage::Bar, "拖动不应触发按钮点击");
        assert!(view.action.is_none());
    }

    #[test]
    fn dragging_card_moves_card_only() {
        use crate::app::selection::CursorTracker;

        let ctx = egui::Context::default();
        crate::app::theme::install_fonts(&ctx);
        let bar_anchor = pos2(100.0, 100.0);
        let card_size = vec2(CARD_WIDTH, 241.0);
        let card_anchor = pos2(120.0, 110.0);
        let handle = PopupHandle::new(
            false,
            "hello".to_owned(),
            Lang::ZhHans,
            bar_anchor,
            card_anchor,
            card_size,
            1,
        );
        handle.lock().stage = Stage::Card;
        let view = Arc::clone(&handle.view);
        let cursor = CursorTracker::default();

        let frame = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, card_size)),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| draw(ui, &view, &cursor))
        };
        // 在顶部中央加宽的拖动柄靠右处按下，拖动（-20, +15）
        let press = pos2(236.0, 23.0);
        let pp = ctx.pixels_per_point() as f64;
        frame(0.0, vec![egui::Event::PointerMoved(press)]);
        cursor.set(
            (card_anchor.x as f64 + 236.0) * pp,
            (card_anchor.y as f64 + 23.0) * pp,
        );
        frame(
            0.05,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
        );
        cursor.set(
            (card_anchor.x as f64 + 236.0 - 20.0) * pp,
            (card_anchor.y as f64 + 23.0 + 15.0) * pp,
        );
        frame(0.15, vec![egui::Event::PointerMoved(pos2(216.0, 38.0))]);

        let moved = pos2(card_anchor.x - 20.0, card_anchor.y + 15.0);
        let view = handle.lock();
        assert_eq!(view.card_anchor, moved, "卡片应跟随光标移动");
        assert_eq!(view.bar_anchor, bar_anchor, "拖动卡片不应改变工具条位置");
    }
}

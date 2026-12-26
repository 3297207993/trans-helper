//! 划词浮窗：独立的无边框置顶 egui 视口（`show_viewport_deferred`），分两个阶段：
//!
//! 1. **工具条**（[`Stage::Bar`]）：划选后先在光标旁弹出一条小横条，提供
//!    「翻译 / 在主窗口打开 / 复制」，此时还不会发起翻译请求；
//! 2. **翻译卡片**（[`Stage::Card`]）：点击「翻译」后同一个窗口展开为翻译弹窗。
//!
//! 状态放在 [`Popup`] 中，由 `Arc<Mutex<Popup>>` 在主窗口逻辑与视口回调之间共享。
//! 视口回调只绘制界面、更新共享状态并发出 [`Action`]；后台翻译与窗口开关仍由 `App` 处理。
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

use eframe::egui::{self, Pos2, Rect, Stroke, Ui, Vec2, vec2};
use trans_helper::Lang;

use super::theme::Palette;

/// 浮窗标题；Windows 下也用于按标题找回隐藏创建的浮窗。
const POPUP_TITLE: &str = "trans-helper 划词翻译";
/// 翻译卡片宽度（逻辑点）；高度随原文行数变化，见 [`card_size`]。
pub const CARD_WIDTH: f32 = 400.0;
/// 工具条尺寸（逻辑点）：按钮按实际字宽居中排布，宽度留少量余量。
pub const BAR_SIZE: Vec2 = vec2(304.0, 46.0);
/// 「已复制」提示的保留时长。
const COPIED_FEEDBACK: Duration = Duration::from_millis(1600);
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
}

/// 一个打开的浮窗：共享状态、两个阶段的左上角位置与划词代数。
pub struct PopupHandle {
    pub view: Arc<Mutex<Popup>>,
    /// 工具条阶段左上角位置（逻辑点）。
    pub bar_anchor: Pos2,
    /// 翻译卡片阶段左上角位置（逻辑点）。
    pub card_anchor: Pos2,
    /// 翻译卡片尺寸（逻辑点）：宽度固定，高度按原文换行后的内容计算。
    pub card_size: Vec2,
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
        };
        Self {
            view: Arc::new(Mutex::new(popup)),
            bar_anchor,
            card_anchor,
            card_size,
            generation,
        }
    }

    /// 锁定共享状态；即使互斥锁中毒也继续使用，不影响功能。
    pub fn lock(&self) -> MutexGuard<'_, Popup> {
        lock(&self.view)
    }

    /// 当前阶段对应的视口配置（工具条与翻译卡片尺寸、位置不同）。
    pub fn viewport_builder(&self) -> egui::ViewportBuilder {
        let (anchor, size) = match self.lock().stage {
            Stage::Bar => (self.bar_anchor, BAR_SIZE),
            Stage::Card => (self.card_anchor, self.card_size),
        };
        window::builder_at(anchor, size)
    }

    /// 当前阶段在屏幕上的逻辑矩形（非 Windows 平台过滤自身窗口用）。
    pub fn rect(&self) -> Rect {
        match self.lock().stage {
            Stage::Bar => Rect::from_min_size(self.bar_anchor, BAR_SIZE),
            Stage::Card => Rect::from_min_size(self.card_anchor, self.card_size),
        }
    }

    /// 工具条与翻译卡片两个阶段窗口矩形的并集（非 Windows 平台判断点击是否落在浮窗上）。
    ///
    /// 点击「翻译」会让浮窗切换布局并移动位置；按下点可能按切换后的阶段矩形落在外侧，
    /// 取并集避免把对浮窗自身的点击误判为点在浮窗外。
    #[cfg(not(windows))]
    pub fn hit_rect(&self) -> Rect {
        Rect::from_min_size(self.bar_anchor, BAR_SIZE)
            .union(Rect::from_min_size(self.card_anchor, self.card_size))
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

/// 延迟视口的回调：绘制背景与公共行为，再按阶段绘制工具条或翻译卡片。
pub fn draw(ui: &mut Ui, shared: &Arc<Mutex<Popup>>) {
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

    match popup.stage {
        Stage::Bar => bar::draw_bar(ui, &ctx, &mut popup, &p),
        Stage::Card => card::draw_card(ui, &ctx, &mut popup, &p),
    }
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
}

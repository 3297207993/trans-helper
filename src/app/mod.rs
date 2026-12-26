//! trans-helper 桌面端：一个基于 egui 的翻译界面。
//!
//! 应用分为两层：`main_window` 负责主窗口（翻译工作区）的状态与绘制；
//! 这里的 [`App`] 是应用外壳，负责托盘、窗口显隐与划词浮窗的调度，
//! 并把后台结果转交给主窗口或浮窗。
mod capture;
mod main_window;
mod popup;
mod selection;
mod theme;
#[cfg(not(target_os = "linux"))]
mod tray;
#[cfg(target_os = "linux")]
#[path = "tray_linux.rs"]
mod tray;
mod widgets;

use std::sync::{Arc, mpsc};

use eframe::egui;
use trans_helper::{Engine, Lang};

use self::main_window::{MainAction, MainWindow};
use self::popup::PopupHandle;
use self::selection::{DragSelect, InputNotice, SelectionListener};
use self::tray::{Tray, TrayAction};

const TITLE: &str = "trans-helper";

/// 启动桌面应用。
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(app_icon())
            .with_inner_size([920.0, 680.0])
            .with_min_inner_size([560.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// 后台取词结果：(代数, 松开位置, 取到的原文)。
type CaptureResult = (u64, DragSelect, Result<String, String>);
/// 后台翻译浮窗原文的结果：(代数, 译文)。
type PopupResult = (u64, Result<String, String>);

/// 应用外壳：主窗口之外，负责托盘、窗口显隐与划词浮窗的调度。
struct App {
    /// 主窗口（翻译工作区），状态与绘制都在内部。
    main: MainWindow,
    /// 异步运行时：由 `App` 持有，主窗口与浮窗的后台任务都跑在上面。
    runtime: tokio::runtime::Runtime,
    /// 是否使用深色主题（主窗口与划词浮窗共用）。
    dark: bool,
    /// 系统托盘；系统不支持或创建失败时为 None，此时关闭窗口直接退出。
    tray: Option<Tray>,
    /// 主窗口当前是否可见（隐藏到托盘后为 false）。
    window_visible: bool,
    /// 是否正在真正退出（由托盘「退出」置位，之后的关闭请求不再拦截）。
    quitting: bool,
    /// 全局划词监听；创建失败时为 None（划词翻译不可用，其余功能不受影响）。
    selection: Option<SelectionListener>,
    /// 是否启用划词翻译（托盘菜单可切换）。
    selection_enabled: bool,
    /// 等待后台取词结果的通道。
    capture_pending: Option<mpsc::Receiver<CaptureResult>>,
    /// 当前打开的划词浮窗。
    popup: Option<PopupHandle>,
    /// 等待浮窗翻译结果的通道。
    popup_pending: Option<mpsc::Receiver<PopupResult>>,
    /// 常驻隐藏的浮窗是否已初始化完成（Windows 下已禁用 DWM 过渡动画）。
    popup_ready: bool,
    /// 划词代数：每次新的取词或关闭浮窗都递增，用于丢弃过期的后台结果。
    selection_gen: u64,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let dark = cc
            .egui_ctx
            .system_theme()
            .map(|theme| theme == egui::Theme::Dark)
            .unwrap_or(false);
        theme::install_fonts(&cc.egui_ctx);
        theme::install_style(&cc.egui_ctx);
        theme::apply_theme(&cc.egui_ctx, dark);

        let runtime = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        let main = MainWindow::new(Engine::Google, runtime.handle().clone());
        // 托盘创建在主线程（事件循环所在线程）上；失败时降级为普通窗口
        let tray = match Tray::new(&cc.egui_ctx) {
            Ok(tray) => Some(tray),
            Err(err) => {
                eprintln!("{err}，关闭窗口将直接退出");
                None
            }
        };
        let selection = match SelectionListener::new(&cc.egui_ctx) {
            Ok(listener) => Some(listener),
            Err(err) => {
                eprintln!("{err}，划词翻译不可用");
                None
            }
        };
        Self {
            main,
            runtime,
            dark,
            tray,
            window_visible: true,
            quitting: false,
            selection,
            selection_enabled: true,
            capture_pending: None,
            popup: None,
            popup_pending: None,
            popup_ready: false,
            selection_gen: 0,
        }
    }

    /// 翻转深色/浅色主题，并同步到已打开的划词浮窗。
    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.dark = !self.dark;
        theme::apply_theme(ctx, self.dark);
        if let Some(popup) = &self.popup {
            popup.lock().dark = self.dark;
            ctx.request_repaint_of(popup::viewport_id());
        }
        ctx.request_repaint();
    }

    // -----------------------------------------------------------------------
    // 托盘与窗口显隐
    // -----------------------------------------------------------------------

    /// 显示并置前主窗口（若被最小化则一并恢复）。
    fn show_window(&mut self, ctx: &egui::Context) {
        self.window_visible = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    /// 把主窗口隐藏到托盘。
    fn hide_window(&mut self, ctx: &egui::Context) {
        self.window_visible = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    /// 左键单击托盘图标：窗口可见且未最小化时隐藏，否则恢复显示。
    fn toggle_window(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if self.window_visible && !minimized {
            self.hide_window(ctx);
        } else {
            self.show_window(ctx);
        }
    }

    /// 收取托盘动作；在 `logic` 中调用，窗口隐藏时也能响应。
    fn poll_tray(&mut self, ctx: &egui::Context) {
        let Some(tray) = &self.tray else { return };
        for action in tray.poll() {
            match action {
                TrayAction::ToggleWindow => self.toggle_window(ctx),
                TrayAction::ShowWindow => self.show_window(ctx),
                TrayAction::SetSelection(enabled) => {
                    self.selection_enabled = enabled;
                    if !enabled {
                        self.close_popup(ctx);
                    }
                }
                TrayAction::Quit => {
                    self.close_popup(ctx);
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx.request_repaint();
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // 划词翻译
    // -----------------------------------------------------------------------

    /// 收取划选事件并发起后台取词。
    fn poll_selection(&mut self, ctx: &egui::Context) {
        let Some(listener) = &self.selection else {
            return;
        };
        let selections = listener.poll();
        for sel in selections {
            if !self.selection_enabled || self.is_own_point(ctx, sel) {
                continue;
            }
            self.start_capture(ctx, sel);
        }
    }

    /// 松开位置是否位于本应用自己的窗口内（在主窗口或浮窗里选字不应再次触发划词）。
    fn is_own_point(&self, ctx: &egui::Context, sel: DragSelect) -> bool {
        if cfg!(windows) {
            return selection::is_own_window_at(sel.x, sel.y);
        }
        // 其他平台没有查询窗口所属进程的简单办法，用已知窗口矩形近似
        let point = popup::screen_to_logical(ctx, sel.x, sel.y);
        if let Some(popup) = &self.popup
            && popup.rect().contains(point)
        {
            return true;
        }
        if self.window_visible
            && let Some(rect) = ctx.input(|i| i.viewport().outer_rect)
            && rect.contains(point)
        {
            return true;
        }
        false
    }

    /// 在后台取词（阻塞调用，放到阻塞线程池）：优先无障碍接口，失败时回退到剪贴板。
    fn start_capture(&mut self, ctx: &egui::Context, sel: DragSelect) {
        self.selection_gen = self.selection_gen.wrapping_add(1);
        let generation = self.selection_gen;
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let result = capture::selected_text(sel.x, sel.y);
            let _ = tx.send((generation, sel, result));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
        self.capture_pending = Some(rx);
    }

    /// 收取后台取词结果；拿到有效文本后弹出工具条（此时还不发起翻译）。
    fn poll_capture(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.capture_pending else {
            return;
        };
        match rx.try_recv() {
            Ok((generation, sel, result)) => {
                self.capture_pending = None;
                if generation != self.selection_gen || !self.selection_enabled {
                    return;
                }
                match result {
                    Ok(raw) => {
                        let Some(text) = selection::sanitize_selection(&raw) else {
                            return;
                        };
                        self.open_popup(ctx, sel, text);
                    }
                    Err(err) => eprintln!("划词取词失败：{err}"),
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.capture_pending = None,
        }
    }

    /// 在光标旁弹出划词工具条（翻译 / 在主窗口打开 / 复制）。工具条在取词完成后才出现，
    /// 不会在模拟 Ctrl+C 之前抢走焦点；Windows 与 Linux/X11 下浮窗本身不激活，显示后
    /// 焦点仍在源窗口，用户可以直接继续键入或删除选中的文字。点击「翻译」后才发起翻译并展开卡片。
    fn open_popup(&mut self, ctx: &egui::Context, sel: DragSelect, text: String) {
        let target = popup::target_for_selection(
            &text,
            self.main.target(),
            self.main.translator().supported_languages(),
        );
        let card_size = popup::card_size(ctx, &text);
        let (bar_anchor, card_anchor) = popup::anchors_near_cursor(ctx, sel.x, sel.y, card_size);
        let generation = self.selection_gen;
        self.popup = Some(PopupHandle::new(
            self.dark,
            text,
            target,
            bar_anchor,
            card_anchor,
            card_size,
            generation,
        ));
        // 浮窗打开期间开启输入通知：点击浮窗外、或在源窗口开始键入时收起浮窗
        if let Some(listener) = &self.selection {
            listener.set_watching(true);
        }
        // 常驻浮窗已预热：同一轮 logic 末尾的 `show_popup` 会更新它的位置和尺寸，
        // 随后处理 `Visible(true)` 直接显示，不再新建窗口。
        ctx.send_viewport_cmd_to(popup::viewport_id(), egui::ViewportCommand::Visible(true));
        ctx.request_repaint_of(popup::viewport_id());
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// 收取全局输入通知：点击浮窗外、或在源窗口开始键入（含 Esc）时收起浮窗。
    ///
    /// Windows 与 Linux/X11 下浮窗是不激活窗口，不会收到「失焦」，自动收起靠这里的
    /// 全局监听。必须在 `poll_capture` 之前调用：先把已经发生的输入消费掉，
    /// 避免刚打开的浮窗被打开之前的旧通知立刻收起。
    fn poll_dismiss(&mut self, ctx: &egui::Context) {
        let notices = match &self.selection {
            Some(listener) => listener.poll_notices(),
            None => return,
        };
        if self.popup.is_none() || notices.is_empty() {
            return;
        }
        let dismiss = notices.iter().any(|notice| match *notice {
            InputNotice::Key => true,
            InputNotice::Press { x, y } => !self.is_popup_point(ctx, x, y),
        });
        if dismiss {
            self.close_popup(ctx);
        }
    }

    /// 屏幕坐标是否落在划词浮窗上（Windows 按窗口命中测试，其他平台按浮窗矩形近似）。
    ///
    /// 从拖动柄开始拖动时窗口会立刻跟着光标移动，全局监听报告的那次「按下」通知可能
    /// 晚于窗口移动才被处理；这种按下按记录下的按下点判断，避免把拖动误判成点在外面。
    fn is_popup_point(&self, ctx: &egui::Context, x: f64, y: f64) -> bool {
        let Some(popup) = &self.popup else {
            return false;
        };
        let point = popup::screen_to_logical(ctx, x, y);
        #[cfg(windows)]
        let inside_now = popup::is_popup_at(x, y);
        #[cfg(not(windows))]
        let inside_now = popup.hit_rect().contains(point);
        popup.press_on_popup(point, inside_now)
    }

    /// 在后台翻译浮窗原文，结果通过通道送回 `App::logic`。
    fn request_popup_translate(&mut self, ctx: &egui::Context, text: String, target: Lang) {
        let Some(generation) = self.popup.as_ref().map(|popup| popup.generation) else {
            return;
        };
        let translator = Arc::clone(self.main.translator());
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.runtime.spawn(async move {
            let result = translator
                .translate(&text, None, target)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send((generation, result));
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
        self.popup_pending = Some(rx);
    }

    /// 收取浮窗翻译结果并更新浮窗状态。
    fn poll_popup_translation(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.popup_pending else {
            return;
        };
        match rx.try_recv() {
            Ok((generation, result)) => {
                self.popup_pending = None;
                let Some(popup) = &self.popup else { return };
                // 浮窗已被新一次划词替换或已关闭时，丢弃过期结果
                if popup.generation != generation {
                    return;
                }
                popup.lock().state = match result {
                    Ok(translated) => popup::State::Done(translated),
                    Err(err) => popup::State::Failed(err),
                };
                ctx.request_repaint_of(popup::viewport_id());
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.popup_pending = None,
        }
    }

    /// 处理浮窗回调产生的动作：关闭、开始翻译、重试、在主窗口打开。
    fn poll_popup(&mut self, ctx: &egui::Context) {
        let Some(action) = self
            .popup
            .as_ref()
            .and_then(|popup| popup.lock().action.take())
        else {
            return;
        };
        match action {
            popup::Action::Close => self.close_popup(ctx),
            popup::Action::Translate => self.restart_popup_translation(ctx, false),
            popup::Action::Retry => self.restart_popup_translation(ctx, true),
            popup::Action::OpenInMain => {
                let Some((source, target)) = self.popup.as_ref().map(|popup| {
                    let view = popup.lock();
                    (view.source.clone(), view.target)
                }) else {
                    return;
                };
                self.close_popup(ctx);
                self.open_in_main(ctx, source, target);
            }
        }
    }

    /// 让浮窗重新进入「翻译中」并发起后台翻译。
    /// `skip_if_pending` 为 true 时（重试）已经在翻译中就不再重复发起。
    fn restart_popup_translation(&mut self, ctx: &egui::Context, skip_if_pending: bool) {
        let Some(popup) = &self.popup else {
            return;
        };
        let (source, target) = {
            let mut view = popup.lock();
            if skip_if_pending && matches!(view.state, popup::State::Pending) {
                return;
            }
            view.state = popup::State::Pending;
            view.copied_until = None;
            (view.source.clone(), view.target)
        };
        ctx.request_repaint_of(popup::viewport_id());
        self.request_popup_translate(ctx, source, target);
    }

    /// 关闭浮窗。
    ///
    /// 只丢弃浮窗自己的翻译结果；仍在进行的取词属于用户刚做的下一次划选，
    /// 不能在这里清掉。过期的浮窗翻译结果会在 `poll_popup_translation` 里按代数丢弃。
    fn close_popup(&mut self, ctx: &egui::Context) {
        if self.popup.take().is_some() {
            self.popup_pending = None;
            // 浮窗已收起，不再需要输入通知
            if let Some(listener) = &self.selection {
                listener.set_watching(false);
            }
            // 只隐藏不销毁：常驻窗口留给下一次划词直接复用
            ctx.send_viewport_cmd_to(popup::viewport_id(), egui::ViewportCommand::Visible(false));
        }
    }

    /// 把浮窗里的原文放进主窗口继续翻译，并置前主窗口。
    fn open_in_main(&mut self, ctx: &egui::Context, text: String, target: Lang) {
        self.show_window(ctx);
        self.main.open_and_translate(ctx, text, target);
        ctx.request_repaint();
    }

    /// 在当前（根）视口的 pass 中声明浮窗视口。必须放在 `logic` 里而不是 `ui` 里：
    /// 主窗口隐藏到托盘时 `ui` 不会被调用，但划词浮窗仍需显示。
    ///
    /// 没有浮窗时也保持视口注册（隐藏），让原生窗口常驻预热；有浮窗时换成
    /// 当前的尺寸/位置与绘制回调，由 `open_popup` 的 `Visible(true)` 显示出来。
    fn show_popup(&self, ctx: &egui::Context) {
        match &self.popup {
            Some(popup) => {
                let view = Arc::clone(&popup.view);
                // 拖动浮窗时读取全局光标位置；没有全局监听（极少数降级情况）时为空追踪器，拖动不生效
                let cursor = self
                    .selection
                    .as_ref()
                    .map(SelectionListener::cursor_tracker)
                    .unwrap_or_default();
                ctx.show_viewport_deferred(
                    popup::viewport_id(),
                    popup.viewport_builder(),
                    move |ui, _class| popup::draw(ui, &view, &cursor),
                );
            }
            None => {
                ctx.show_viewport_deferred(
                    popup::viewport_id(),
                    popup::hidden_builder(),
                    |_ui, _class| {},
                );
            }
        }
    }

    /// 启动后把常驻隐藏的浮窗准备好（Windows 下禁用 DWM 过渡动画）。
    /// 窗口尚未创建好时请求下一帧重试。
    fn prepare_popup_window(&mut self, ctx: &egui::Context) {
        if self.popup_ready {
            return;
        }
        if popup::prepare_window() {
            self.popup_ready = true;
        } else {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    /// 点关闭按钮时隐藏到托盘；托盘不可用或正在退出时放行。
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if self.quitting || self.tray.is_none() {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }
    }
}

impl eframe::App for App {
    /// 每帧必跑的逻辑：窗口隐藏到托盘时 `ui` 不会被调用，但 `logic` 仍会执行。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.main.poll_translation();
        self.poll_tray(ctx);
        self.poll_selection(ctx);
        self.poll_dismiss(ctx);
        self.poll_capture(ctx);
        self.poll_popup(ctx);
        self.poll_popup_translation(ctx);
        self.handle_close_request(ctx);
        self.show_popup(ctx);
        self.prepare_popup_window(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.main.ui(ui, self.dark) == MainAction::ToggleTheme {
            let ctx = ui.ctx().clone();
            self.toggle_theme(&ctx);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::Palette::for_mode(self.dark)
            .canvas
            .to_normalized_gamma_f32()
    }
}

/// 语言的界面显示名（主窗口与划词浮窗共用）。
fn lang_label(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhHans => "简体中文",
        Lang::ZhHant => "繁体中文",
        Lang::En => "英语",
        Lang::Ja => "日语",
        Lang::Ko => "韩语",
        Lang::Fr => "法语",
        Lang::De => "德语",
        Lang::Es => "西班牙语",
        Lang::Ru => "俄语",
        Lang::Pt => "葡萄牙语",
        Lang::It => "意大利语",
        Lang::Ar => "阿拉伯语",
        Lang::Th => "泰语",
        Lang::Vi => "越南语",
        Lang::Id => "印尼语",
        Lang::Nl => "荷兰语",
        Lang::Pl => "波兰语",
        Lang::Tr => "土耳其语",
    }
}

// ---------------------------------------------------------------------------
// 应用图标
// ---------------------------------------------------------------------------

/// 窗体图标资源，由 `cargo run --example generate_icon` 生成；
/// 可执行文件图标在 Windows 上由 `build.rs` 嵌入同一套图形的 ICO。
const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// 解码内嵌的 PNG 作为窗体图标。
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(ICON_PNG).expect("内置应用图标不是有效的 PNG")
}

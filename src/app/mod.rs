//! trans-helper 桌面端：一个基于 egui 的翻译界面。
mod capture;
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
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, FontId, Layout, Rect, pos2, vec2};
use trans_helper::{Engine, Lang, Translator};

use self::popup::PopupHandle;
use self::selection::{DragSelect, SelectionListener};
use self::theme::Palette;
use self::tray::{Tray, TrayAction};
use self::widgets::{CardAction, ChipIcon, ChipVariant, Placeholder, Tone};

const TITLE: &str = "trans-helper";
const INPUT_ID: &str = "trans_helper_input";
const OUTPUT_ID: &str = "trans_helper_output";
/// 复制成功后「已复制」提示的保留时长。
const COPIED_FEEDBACK: Duration = Duration::from_millis(1700);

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

/// 界面当前所处的状态。
enum Status {
    Idle,
    Translating,
    Failed(String),
}

/// 后台取词结果：(代数, 松开位置, 取到的原文)。
type CaptureResult = (u64, DragSelect, Result<String, String>);
/// 后台翻译浮窗原文的结果：(代数, 译文)。
type PopupResult = (u64, Result<String, String>);

struct App {
    engine: Engine,
    translator: Arc<dyn Translator>,
    runtime: tokio::runtime::Runtime,
    input: String,
    output: String,
    source: Option<Lang>,
    target: Lang,
    status: Status,
    /// 正在等待的后台翻译结果。
    pending: Option<mpsc::Receiver<Result<String, String>>>,
    /// 是否使用深色主题。
    dark: bool,
    /// 「已复制」提示的截止时间。
    copied_until: Option<Instant>,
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

        let engine = Engine::Google;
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
            engine,
            translator: engine.create(),
            runtime: tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败"),
            input: String::new(),
            output: String::new(),
            source: None,
            target: Lang::ZhHans,
            status: Status::Idle,
            pending: None,
            dark,
            copied_until: None,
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

    fn palette(&self) -> Palette {
        Palette::for_mode(self.dark)
    }

    fn is_translating(&self) -> bool {
        matches!(self.status, Status::Translating)
    }

    /// 切换翻译引擎，并收拢新引擎不支持的语言选择。
    fn set_engine(&mut self, engine: Engine) {
        if engine == self.engine {
            return;
        }
        self.engine = engine;
        self.translator = engine.create();
        let supported = self.translator.supported_languages();
        if !supported.contains(&self.target) {
            self.target = if supported.contains(&Lang::ZhHans) {
                Lang::ZhHans
            } else {
                supported[0]
            };
        }
        if let Some(source) = self.source
            && !supported.contains(&source)
        {
            self.source = None;
        }
        self.invalidate_result();
    }

    /// 在后台发起一次翻译，结果通过通道送回界面线程。
    fn request_translate(&mut self, ctx: &egui::Context) {
        if self.is_translating() || self.input.trim().is_empty() {
            return;
        }
        let text = self.input.clone();
        let (source, target) = (self.source, self.target);
        let translator = Arc::clone(&self.translator);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();

        self.runtime.spawn(async move {
            let result = translator
                .translate(&text, source, target)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
            // 唤醒主视口的界面线程去读取结果（多视口下 request_repaint 只作用于最后一个视口）
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });

        self.pending = Some(rx);
        self.status = Status::Translating;
        self.copied_until = None;
    }

    /// 收取后台翻译结果（非阻塞）。
    fn poll_translation(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(translated)) => {
                self.pending = None;
                self.output = translated;
                self.status = Status::Idle;
                self.copied_until = None;
            }
            Ok(Err(err)) => {
                self.pending = None;
                self.status = Status::Failed(err);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.status = Status::Failed("翻译任务意外中断".to_owned());
            }
        }
    }

    /// 语言组合变化后，旧的译文与错误提示不再对应当前设置，清掉它们。
    fn invalidate_result(&mut self) {
        if !self.output.is_empty() {
            self.output.clear();
        }
        self.copied_until = None;
        if matches!(self.status, Status::Failed(_)) {
            self.status = Status::Idle;
        }
    }

    /// 交换源/目标语言，并把当前译文挪到输入框。
    fn swap_languages(&mut self) {
        let old_source = self.source;
        self.source = Some(self.target);
        self.target = match old_source {
            Some(lang) if lang != self.target => lang,
            _ => {
                if self.target == Lang::ZhHans {
                    Lang::En
                } else {
                    Lang::ZhHans
                }
            }
        };
        if !self.output.is_empty() {
            self.input = std::mem::take(&mut self.output);
        }
        self.output.clear();
        self.status = Status::Idle;
        self.copied_until = None;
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
    /// 不会在模拟 Ctrl+C 之前抢走焦点；点击「翻译」后才发起翻译并展开卡片。
    fn open_popup(&mut self, ctx: &egui::Context, sel: DragSelect, text: String) {
        let target =
            popup::target_for_selection(&text, self.target, self.translator.supported_languages());
        let (bar_anchor, card_anchor) = popup::anchors_near_cursor(ctx, sel.x, sel.y);
        let generation = self.selection_gen;
        self.popup = Some(PopupHandle::new(
            self.dark,
            text,
            target,
            bar_anchor,
            card_anchor,
            generation,
        ));
        // 常驻浮窗已预热：同一轮 logic 末尾的 `show_popup` 会更新它的位置和尺寸，
        // 随后处理 `Visible(true)` 直接显示，不再新建窗口。
        ctx.send_viewport_cmd_to(popup::viewport_id(), egui::ViewportCommand::Visible(true));
        ctx.request_repaint_of(popup::viewport_id());
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// 在后台翻译浮窗原文，结果通过通道送回 `App::logic`。
    fn request_popup_translate(&mut self, ctx: &egui::Context, text: String, target: Lang) {
        let Some(generation) = self.popup.as_ref().map(|popup| popup.generation) else {
            return;
        };
        let translator = Arc::clone(&self.translator);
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
            popup::Action::Translate => {
                let request = self.popup.as_ref().map(|popup| {
                    let mut view = popup.lock();
                    view.state = popup::State::Pending;
                    view.copied_until = None;
                    (view.source.clone(), view.target)
                });
                if let Some((source, target)) = request {
                    ctx.request_repaint_of(popup::viewport_id());
                    self.request_popup_translate(ctx, source, target);
                }
            }
            popup::Action::Retry => {
                let pending = self.popup.as_ref().and_then(|popup| {
                    let mut view = popup.lock();
                    if matches!(view.state, popup::State::Pending) {
                        return None;
                    }
                    view.state = popup::State::Pending;
                    Some((view.source.clone(), view.target))
                });
                if let Some((source, target)) = pending {
                    ctx.request_repaint_of(popup::viewport_id());
                    self.request_popup_translate(ctx, source, target);
                }
            }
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

    /// 关闭浮窗。
    ///
    /// 只丢弃浮窗自己的翻译结果；仍在进行的取词属于用户刚做的下一次划选，
    /// 不能在这里清掉。过期的浮窗翻译结果会在 `poll_popup_translation` 里按代数丢弃。
    fn close_popup(&mut self, ctx: &egui::Context) {
        if self.popup.take().is_some() {
            self.popup_pending = None;
            // 只隐藏不销毁：常驻窗口留给下一次划词直接复用
            ctx.send_viewport_cmd_to(popup::viewport_id(), egui::ViewportCommand::Visible(false));
        }
    }

    /// 把浮窗里的原文放进主窗口继续翻译，并置前主窗口。
    fn open_in_main(&mut self, ctx: &egui::Context, text: String, target: Lang) {
        self.input = text;
        self.source = None;
        self.target = target;
        self.output.clear();
        self.pending = None;
        self.status = Status::Idle;
        self.copied_until = None;
        self.show_window(ctx);
        self.request_translate(ctx);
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
                ctx.show_viewport_deferred(
                    popup::viewport_id(),
                    popup.viewport_builder(),
                    move |ui, _class| popup::draw(ui, &view),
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

    // -----------------------------------------------------------------------
    // 语言桥
    // -----------------------------------------------------------------------

    fn bridge(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, ctx: &egui::Context) {
        widgets::paint_bridge(ui.painter(), rect, p);

        let inner = rect.shrink2(vec2(12.0, 12.0));
        let cy = inner.center().y;
        let gap = 8.0;
        let swap_size = 42.0;
        let button_w = 122.0;
        let button_h = 52.0;
        let selector_h = 56.0;

        let selectors_w = ((inner.width() - button_w - swap_size - gap * 2.0 - 12.0) / 2.0)
            .floor()
            .clamp(130.0, 300.0);

        let source_rect = Rect::from_min_size(
            pos2(inner.left(), cy - selector_h * 0.5),
            vec2(selectors_w, selector_h),
        );
        let swap_rect = Rect::from_center_size(
            pos2(source_rect.right() + gap + swap_size * 0.5, cy),
            vec2(swap_size, swap_size),
        );
        let target_rect = Rect::from_min_size(
            pos2(swap_rect.right() + gap, cy - selector_h * 0.5),
            vec2(selectors_w, selector_h),
        );
        let button_rect = Rect::from_min_size(
            pos2(inner.right() - button_w, cy - button_h * 0.5),
            vec2(button_w, button_h),
        );

        // 翻译进行中时锁定语言选择，避免结果与界面显示的语言不一致
        let busy = self.is_translating();

        // 源语言
        let supported = self.translator.supported_languages();
        let mut source_options: Vec<(Option<Lang>, &'static str, &'static str)> =
            Vec::with_capacity(supported.len() + 1);
        source_options.push((None, "自动检测", "auto"));
        source_options.extend(
            supported
                .iter()
                .map(|&lang| (Some(lang), lang_label(lang), lang.code())),
        );
        let source_name = self.source.map_or("自动检测", lang_label);
        let source_code = self.source.map_or("auto", Lang::code);
        if let Some(new_source) = widgets::language_picker(
            ui,
            "source_lang",
            source_rect,
            !busy,
            "源语言",
            source_name,
            source_code,
            &source_options,
            self.source,
            p,
        ) && new_source != self.source
        {
            self.source = new_source;
            self.invalidate_result();
        }

        // 交换
        if widgets::swap_button(ui, swap_rect, !busy, p).clicked() {
            self.swap_languages();
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(INPUT_ID)));
            ctx.request_repaint();
        }

        // 目标语言
        let target_options: Vec<(Lang, &'static str, &'static str)> = supported
            .iter()
            .map(|&lang| (lang, lang_label(lang), lang.code()))
            .collect();
        if let Some(new_target) = widgets::language_picker(
            ui,
            "target_lang",
            target_rect,
            !busy,
            "目标语言",
            lang_label(self.target),
            self.target.code(),
            &target_options,
            self.target,
            p,
        ) && new_target != self.target
        {
            self.target = new_target;
            self.invalidate_result();
        }

        // 翻译
        let can_translate = !busy && !self.input.trim().is_empty();
        if widgets::primary_button(ui, button_rect, can_translate, busy, p).clicked() {
            self.request_translate(ctx);
        }
    }

    // -----------------------------------------------------------------------
    // 原文 / 译文卡片
    // -----------------------------------------------------------------------

    fn source_card(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, ctx: &egui::Context) {
        let busy = self.is_translating();
        let focused = ctx.memory(|m| m.has_focus(egui::Id::new(INPUT_ID)));
        let count = format!("{} 字符", self.input.chars().count());
        let detail = self.source.map_or("自动检测", lang_label);
        let action = if self.input.is_empty() {
            None
        } else {
            Some((
                "clear_input",
                CardAction {
                    label: "清空",
                    icon: ChipIcon::Clear,
                    variant: ChipVariant::Subtle,
                    enabled: !busy,
                },
            ))
        };

        let mut changed = false;
        let mut clear_clicked = false;

        widgets::card_in_rect(ui, "source_card", rect, p, focused, |ui| {
            if let Some(resp) = widgets::card_header_row(ui, "原文", detail, &count, action, p) {
                clear_clicked = resp.clicked();
            }

            let body = ui.available_rect_before_wrap();
            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("source_body")
                    .max_rect(body)
                    .layout(Layout::top_down(Align::Min)),
            );

            let mut layouter = body_layouter(p);
            let hint = egui::RichText::new("在这里输入或粘贴要翻译的文字…")
                .size(17.0)
                .line_height(Some(28.0))
                .color(p.muted);

            let scroll = egui::ScrollArea::vertical()
                .id_salt("source_scroll")
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(&mut body_ui, |ui| {
                    let edit = egui::TextEdit::multiline(&mut self.input)
                        .id(egui::Id::new(INPUT_ID))
                        .frame(egui::Frame::new())
                        .margin(egui::Margin::ZERO)
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(body.width(), body.height()))
                        .hint_text(hint)
                        .font(FontId::proportional(17.0))
                        .text_color(p.ink)
                        .layouter(&mut layouter);
                    ui.add(edit)
                });
            changed = scroll.inner.changed();
        });

        if clear_clicked {
            self.input.clear();
            self.output.clear();
            self.status = Status::Idle;
            self.copied_until = None;
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(INPUT_ID)));
            ctx.request_repaint();
        } else if changed && matches!(self.status, Status::Failed(_)) {
            // 用户开始修改原文后收起上一次的错误提示
            self.status = Status::Idle;
            ctx.request_repaint();
        }
    }

    fn target_card(&mut self, ui: &mut egui::Ui, rect: Rect, p: &Palette, ctx: &egui::Context) {
        let busy = self.is_translating();
        let focused = ctx.memory(|m| m.has_focus(egui::Id::new(OUTPUT_ID)));
        let copied = self
            .copied_until
            .is_some_and(|until| Instant::now() < until);
        let count = format!("{} 字符", self.output.chars().count());
        let detail = lang_label(self.target);
        let action = if self.output.is_empty() {
            None
        } else if copied {
            Some((
                "copy_output",
                CardAction {
                    label: "已复制",
                    icon: ChipIcon::Check,
                    variant: ChipVariant::Done,
                    enabled: true,
                },
            ))
        } else {
            Some((
                "copy_output",
                CardAction {
                    label: "复制",
                    icon: ChipIcon::Copy,
                    variant: ChipVariant::Accent,
                    enabled: true,
                },
            ))
        };

        let mut copy_clicked = false;

        widgets::card_in_rect(ui, "target_card", rect, p, focused, |ui| {
            if let Some(resp) = widgets::card_header_row(ui, "译文", detail, &count, action, p) {
                copy_clicked = resp.clicked();
            }

            let body = ui.available_rect_before_wrap();
            if self.output.is_empty() {
                let kind = if busy {
                    Placeholder::Busy
                } else if matches!(self.status, Status::Failed(_)) {
                    Placeholder::Failed
                } else {
                    Placeholder::Idle
                };
                let time = ui.input(|i| i.time);
                widgets::paint_placeholder(ui.painter(), body, kind, p, time);
                if busy {
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
                return;
            }

            let mut body_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("target_body")
                    .max_rect(body)
                    .layout(Layout::top_down(Align::Min)),
            );
            let mut layouter = body_layouter(p);

            // 以只读方式传入译文：可选中、可复制，但不能编辑
            let mut output_text = self.output.as_str();
            egui::ScrollArea::vertical()
                .id_salt("output_scroll")
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(&mut body_ui, |ui| {
                    let edit = egui::TextEdit::multiline(&mut output_text)
                        .id(egui::Id::new(OUTPUT_ID))
                        .frame(egui::Frame::new())
                        .margin(egui::Margin::ZERO)
                        .desired_width(f32::INFINITY)
                        .min_size(vec2(body.width(), body.height()))
                        .font(FontId::proportional(17.0))
                        .text_color(p.ink)
                        .layouter(&mut layouter);
                    ui.add(edit)
                });
        });

        if copy_clicked {
            ctx.copy_text(self.output.clone());
            self.copied_until = Some(Instant::now() + COPIED_FEEDBACK);
            ctx.request_repaint_after(COPIED_FEEDBACK);
            ctx.request_repaint();
        }
    }

    fn footer(&self, ui: &mut egui::Ui, rect: Rect, p: &Palette) {
        let (tone, text) = match &self.status {
            Status::Translating => (Tone::Active, "正在翻译，请稍候…".to_owned()),
            Status::Failed(err) => (Tone::Danger, format!("翻译失败：{err}")),
            Status::Idle if !self.output.is_empty() => (Tone::Success, "译文已生成".to_owned()),
            Status::Idle => (Tone::Neutral, "就绪，输入文字即可开始翻译".to_owned()),
        };
        widgets::footer(ui, rect, p, tone, &text, self.is_translating());
    }
}

impl eframe::App for App {
    /// 每帧必跑的逻辑：窗口隐藏到托盘时 `ui` 不会被调用，但 `logic` 仍会执行。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_translation();
        self.poll_tray(ctx);
        self.poll_selection(ctx);
        self.poll_capture(ctx);
        self.poll_popup(ctx);
        self.poll_popup_translation(ctx);
        self.handle_close_request(ctx);
        self.show_popup(ctx);
        self.prepare_popup_window(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = self.palette();

        // 整窗底色
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, p.canvas);

        // Ctrl + Enter 触发翻译（先于输入框处理，避免同时插入换行）
        let shortcut = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        if shortcut {
            self.request_translate(&ctx);
        }

        // 居中内容区
        let narrow = full.width() < 760.0;
        let pad_x = if narrow { 20.0 } else { 28.0 };
        let pad_top = if full.height() < 600.0 { 16.0 } else { 22.0 };
        let content_w = (full.width() - pad_x * 2.0).clamp(100.0, 1040.0);
        let left = full.center().x - content_w * 0.5;
        let top = full.top() + pad_top;
        let content_h = (full.height() - pad_top - 16.0).max(220.0);

        // 顶部品牌栏
        let header_rect = Rect::from_min_size(pos2(left, top), vec2(content_w, 44.0));
        let engine_options: [(&str, &str, &str); 4] =
            Engine::ALL.map(|engine| (engine.label(), engine.tag(), engine.description()));
        let header_action = widgets::header(
            ui,
            header_rect,
            &p,
            !self.is_translating(),
            &engine_options,
            self.engine.index(),
        );
        if header_action.toggle_theme {
            self.dark = !self.dark;
            theme::apply_theme(&ctx, self.dark);
            if let Some(popup) = &self.popup {
                popup.lock().dark = self.dark;
                ctx.request_repaint_of(popup::viewport_id());
            }
            ctx.request_repaint();
            return;
        }
        if let Some(index) = header_action.selected_engine
            && let Some(&engine) = Engine::ALL.get(index)
        {
            self.set_engine(engine);
            ctx.request_repaint();
        }

        // 语言桥
        let gap = 14.0;
        let bridge_rect = Rect::from_min_size(
            pos2(left, header_rect.bottom() + gap),
            vec2(content_w, widgets::BRIDGE_HEIGHT),
        );
        self.bridge(ui, bridge_rect, &p, &ctx);

        // 原文 / 译文卡片与底部状态栏
        let footer_h = 26.0;
        let panes_top = bridge_rect.bottom() + gap;
        let footer_rect = Rect::from_min_size(
            pos2(left, top + content_h - footer_h),
            vec2(content_w, footer_h),
        );
        let panes_h = (footer_rect.top() - 12.0 - panes_top).max(120.0);

        if narrow {
            let card_gap = 12.0;
            let card_h = ((panes_h - card_gap) * 0.5).floor();
            let top_rect = Rect::from_min_size(pos2(left, panes_top), vec2(content_w, card_h));
            let bottom_rect = Rect::from_min_size(
                pos2(left, panes_top + card_h + card_gap),
                vec2(content_w, panes_h - card_h - card_gap),
            );
            self.source_card(ui, top_rect, &p, &ctx);
            self.target_card(ui, bottom_rect, &p, &ctx);
        } else {
            let card_gap = 14.0;
            let card_w = ((content_w - card_gap) * 0.5).floor();
            let left_rect = Rect::from_min_size(pos2(left, panes_top), vec2(card_w, panes_h));
            let right_rect = Rect::from_min_size(
                pos2(left + card_w + card_gap, panes_top),
                vec2(content_w - card_w - card_gap, panes_h),
            );
            self.source_card(ui, left_rect, &p, &ctx);
            self.target_card(ui, right_rect, &p, &ctx);
        }

        self.footer(ui, footer_rect, &p);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette().canvas.to_normalized_gamma_f32()
    }
}

/// 正文编辑框的排版闭包：17px 正文、28px 行高。
fn body_layouter(
    p: &Palette,
) -> impl FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> Arc<egui::Galley> + 'static {
    let ink = p.ink;
    move |ui, buf, wrap_width| {
        let mut job = egui::text::LayoutJob::simple(
            buf.as_str().to_owned(),
            FontId::proportional(17.0),
            ink,
            wrap_width,
        );
        for section in &mut job.sections {
            section.format.line_height = Some(28.0);
        }
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

/// 语言的界面显示名。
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

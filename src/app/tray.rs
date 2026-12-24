//! 系统托盘图标：左键单击切换主窗口显隐，右键菜单提供「显示主窗口 / 划词翻译 / 退出」。
//!
//! `tray-icon` 的事件回调在托盘自己的消息循环里执行，且会取代全局事件通道，
//! 所以这里在回调中把事件翻译成动作送入本模块的通道，
//! 同时唤醒 egui 界面线程；界面在 [`Tray::poll`] 中非阻塞地取出动作。

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui;
use trans_helper::icon;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// 托盘图标的渲染边长（像素）。
const ICON_SIZE: u32 = 32;
/// 鼠标悬停在图标上时显示的提示文字。
const TOOLTIP: &str = "trans-helper";
/// 菜单项 ID：显示主窗口。
const SHOW_ID: &str = "tray_show";
/// 菜单项 ID：划词翻译开关。
const SELECTION_ID: &str = "tray_selection";
/// 菜单项 ID：退出程序。
const QUIT_ID: &str = "tray_quit";

/// 用户通过托盘触发的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// 左键单击：隐藏或恢复主窗口。
    ToggleWindow,
    /// 菜单「显示主窗口」。
    ShowWindow,
    /// 菜单「划词翻译」勾选状态变化；参数为切换后的状态。
    SetSelection(bool),
    /// 菜单「退出」。
    Quit,
}

/// 回调线程送入通道的原始动作；勾选菜单的最终状态在界面线程的 `poll` 里读取。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawAction {
    ToggleWindow,
    ShowWindow,
    ToggleSelection,
    Quit,
}

/// 托盘回调与界面线程之间的中转站。
struct Sink {
    tx: Mutex<Sender<RawAction>>,
    ctx: egui::Context,
}

impl Sink {
    fn send(&self, action: RawAction) {
        // 接收端在 Tray 里，界面关闭前一直存活；即使发送失败也要唤醒线程
        self.tx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .send(action)
            .ok();
        // 窗口隐藏时 egui 不会自行重绘，需要主动唤醒事件循环。
        // 多视口下 request_repaint 只作用于当前视口，这里要唤醒的是主视口的 App::logic。
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// 托盘图标句柄；被 drop 时图标会从任务栏移除。
pub struct Tray {
    /// 必须持有，否则托盘图标会消失。
    _icon: TrayIcon,
    /// 托盘动作通道的接收端。
    rx: Receiver<RawAction>,
    /// 「划词翻译」勾选菜单项，用于读取点击后的勾选状态。
    selection_item: CheckMenuItem,
}

impl Tray {
    /// 创建托盘图标。必须在事件循环所在线程（即主线程）上调用。
    pub fn new(ctx: &egui::Context) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let sink = Arc::new(Sink {
            tx: Mutex::new(tx),
            ctx: ctx.clone(),
        });

        let show_item = MenuItem::with_id(SHOW_ID, "显示主窗口", true, None);
        // 划词翻译默认开启
        let selection_item = CheckMenuItem::with_id(SELECTION_ID, "划词翻译", true, true, None);
        let separator = PredefinedMenuItem::separator();
        let quit_item = MenuItem::with_id(QUIT_ID, "退出", true, None);
        let menu = Menu::with_items(&[&show_item, &selection_item, &separator, &quit_item])
            .map_err(|e| format!("构建托盘菜单失败：{e}"))?;

        let icon = Icon::from_rgba(icon::render(ICON_SIZE), ICON_SIZE, ICON_SIZE)
            .map_err(|e| format!("生成托盘图标失败：{e}"))?;

        let tray_icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip(TOOLTIP)
            .with_menu(Box::new(menu))
            // 左键直接触发点击事件，只有右键才弹出菜单
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| format!("创建托盘图标失败：{e}"))?;

        // 托盘回调是进程级全局的，只能设置一次
        let click_sink = Arc::clone(&sink);
        TrayIconEvent::set_event_handler(Some(move |event| {
            // 只响应左键松开，避免按下、松开各触发一次
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                click_sink.send(RawAction::ToggleWindow);
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id() == SHOW_ID {
                RawAction::ShowWindow
            } else if event.id() == SELECTION_ID {
                RawAction::ToggleSelection
            } else if event.id() == QUIT_ID {
                RawAction::Quit
            } else {
                return;
            };
            sink.send(action);
        }));

        Ok(Self {
            _icon: tray_icon,
            rx,
            selection_item,
        })
    }

    /// 取出自上次调用以来累积的托盘动作（非阻塞）。
    pub fn poll(&self) -> Vec<TrayAction> {
        self.rx
            .try_iter()
            .map(|raw| match raw {
                RawAction::ToggleWindow => TrayAction::ToggleWindow,
                RawAction::ShowWindow => TrayAction::ShowWindow,
                RawAction::Quit => TrayAction::Quit,
                // muda 的 CheckMenuItem 点击时已自动翻转勾选状态，这里读取翻转后的值
                RawAction::ToggleSelection => {
                    TrayAction::SetSelection(self.selection_item.is_checked())
                }
            })
            .collect()
    }
}

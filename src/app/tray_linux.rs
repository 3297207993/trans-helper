//! Linux 托盘占位实现：`tray-icon` 在 Linux 上依赖 gtk / libappindicator，
//! 为了不引入这些系统依赖，Linux 端暂不提供系统托盘（与其它平台保持同一接口）。
//!
//! 创建总是返回 `Err`，界面据此按「无托盘」模式运行：关闭窗口直接退出。

use eframe::egui;

/// 用户通过托盘触发的动作；Linux 端不会产生，仅为与其它平台接口一致而保留。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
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

/// 托盘占位句柄：创建失败，界面降级为普通窗口。
pub struct Tray;

impl Tray {
    pub fn new(_ctx: &egui::Context) -> Result<Self, String> {
        Err("当前平台暂不支持系统托盘".to_owned())
    }

    pub fn poll(&self) -> Vec<TrayAction> {
        Vec::new()
    }
}

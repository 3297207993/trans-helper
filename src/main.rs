//! trans-helper 桌面端入口。

// release 构建使用 Windows GUI 子系统，启动时不弹出控制台窗口；
// debug 构建保留控制台，便于查看 eprintln! 输出。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

fn main() -> eframe::Result {
    app::run()
}

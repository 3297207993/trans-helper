//! 自绘制界面组件：品牌栏、语言桥、纸面卡片、操作按钮与状态栏。
//!
//! 全部使用显式矩形定位，保证缩放窗口时各区块对齐稳定。
//! 按界面区块拆分为子模块，对外统一从这里导出。

mod cards;
mod controls;
mod footer;
mod header;
mod interact;
mod paint;
mod picker;
mod placeholder;

pub use cards::{BRIDGE_HEIGHT, card_header_row, card_in_rect, paint_bridge};
pub use controls::{CardAction, ChipIcon, ChipVariant, primary_button, swap_button};
pub use footer::{Tone, footer};
pub use header::header;
pub use interact::{button_response, hover_press};
pub use paint::{paint_check_icon, paint_copy_icon, paint_open_icon, paint_swap_glyph};
pub use picker::language_picker;
pub use placeholder::{Placeholder, paint_placeholder};

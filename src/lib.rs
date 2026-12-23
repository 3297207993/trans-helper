//! trans-helper：多引擎翻译工具库。
//!
//! 所有翻译引擎都实现 [`Translator`] trait，调用方只使用统一的 [`Lang`] 表示语言；
//! 各平台的语言代码换算由引擎实现内部完成。也可以装入 `Box<dyn Translator>` 按需切换。

pub mod google;
pub mod icon;
pub mod lang;
pub mod translator;

pub use google::{GoogleClients5, GoogleGtx};
pub use lang::Lang;
pub use translator::{TranslateError, Translator};

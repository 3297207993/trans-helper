//! trans-helper：多引擎翻译工具库。
//!
//! 所有可用的翻译引擎都实现 [`Translator`] trait，可以通过统一接口调用，
//! 也可以装入 `Box<dyn Translator>` 按需切换。

pub mod google;
pub mod translator;

pub use google::{GoogleClients5, GoogleGtx};
pub use translator::{TranslateError, Translator};

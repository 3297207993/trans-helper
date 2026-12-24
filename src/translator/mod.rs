mod bing;
mod deepl;
mod engine;
mod google;
mod lang;
#[allow(clippy::module_inception)]
mod translator;
mod youdao;

pub(crate) use translator::{BROWSER_UA, read_json, read_ok_body, source_code, target_code};

pub use engine::Engine;
pub use lang::Lang;
pub use translator::{TranslateError, Translator};

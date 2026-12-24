mod bing;
mod deepl;
mod engine;
mod google;
mod lang;
mod translator;
mod youdao;

pub(crate) use translator::{
    BROWSER_UA, new_uuid, read_json, read_ok_body, source_code, target_code,
};

pub use engine::Engine;
pub use lang::Lang;
pub use translator::{TranslateError, Translator};
//! 桌面端可切换的翻译引擎注册表。

use std::sync::Arc;

use super::bing::BingTranslator;
use super::deepl::DeepLOneshot;
use super::google::{GoogleClients5, GoogleGtx};
use super::translator::Translator;
use super::youdao::YoudaoWeb;

/// 可切换的翻译引擎。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Google,
    /// Google gtx 端点；仅供备用与测试，不在 [`Engine::ALL`] 的界面列表中。
    GoogleGtx,
    Youdao,
    Bing,
    DeepL,
}

impl Engine {
    pub const ALL: [Engine; 4] = [Engine::Google, Engine::Youdao, Engine::Bing, Engine::DeepL];

    pub fn label(self) -> &'static str {
        match self {
            Engine::Google => "Google 翻译",
            Engine::GoogleGtx => "Google 翻译（gtx）",
            Engine::Youdao => "有道翻译",
            Engine::Bing => "Bing 翻译",
            Engine::DeepL => "DeepL 翻译",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Engine::Google => "clients5",
            Engine::GoogleGtx => "gtx",
            Engine::Youdao => "webtranslate",
            Engine::Bing => "ttranslatev3",
            Engine::DeepL => "oneshot",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Engine::Google => "免登录，Google clients5 端点",
            Engine::GoogleGtx => "免登录，Google gtx 端点（易被 429 限流）",
            Engine::Youdao => "免登录，有道网页版 SSE 端点",
            Engine::Bing => "免登录，Bing 网页版 ttranslatev3 端点",
            Engine::DeepL => "免登录，DeepL oneshot 端点（非官方，可能限流）",
        }
    }

    pub fn create(self) -> Arc<dyn Translator> {
        match self {
            Engine::Google => Arc::new(GoogleClients5::default()),
            Engine::GoogleGtx => Arc::new(GoogleGtx::default()),
            Engine::Youdao => Arc::new(YoudaoWeb::default()),
            Engine::Bing => Arc::new(BingTranslator::default()),
            Engine::DeepL => Arc::new(DeepLOneshot::default()),
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|&engine| engine == self)
            .unwrap_or(0)
    }
}

//! 桌面端可切换的翻译引擎注册表。

use std::sync::Arc;

use trans_helper::{BingTranslator, DeepLOneshot, GoogleClients5, Translator, YoudaoWeb};

/// 可切换的翻译引擎。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Engine {
    Google,
    Youdao,
    Bing,
    DeepL,
}

impl Engine {
    pub(super) const ALL: [Engine; 4] =
        [Engine::Google, Engine::Youdao, Engine::Bing, Engine::DeepL];

    pub(super) fn label(self) -> &'static str {
        match self {
            Engine::Google => "Google 翻译",
            Engine::Youdao => "有道翻译",
            Engine::Bing => "Bing 翻译",
            Engine::DeepL => "DeepL 翻译",
        }
    }

    pub(super) fn tag(self) -> &'static str {
        match self {
            Engine::Google => "clients5",
            Engine::Youdao => "webtranslate",
            Engine::Bing => "ttranslatev3",
            Engine::DeepL => "oneshot",
        }
    }

    pub(super) fn description(self) -> &'static str {
        match self {
            Engine::Google => "免登录，Google clients5 端点",
            Engine::Youdao => "免登录，有道网页版 SSE 端点",
            Engine::Bing => "免登录，Bing 网页版 ttranslatev3 端点",
            Engine::DeepL => "免登录，DeepL oneshot 端点（非官方，可能限流）",
        }
    }

    pub(super) fn create(self) -> Arc<dyn Translator> {
        match self {
            Engine::Google => Arc::new(GoogleClients5::default()),
            Engine::Youdao => Arc::new(YoudaoWeb::default()),
            Engine::Bing => Arc::new(BingTranslator::default()),
            Engine::DeepL => Arc::new(DeepLOneshot::default()),
        }
    }

    pub(super) fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|&engine| engine == self)
            .unwrap_or(0)
    }
}

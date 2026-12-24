//! DeepL 免登录 oneshot 端点（`oneshot-free.www.deepl.com/v1/translate`）。
//!
//! DeepL 网页版已迁移到 protobuf + WebSocket，旧的 `www2.deepl.com/jsonrpc`
//! （`LMT_handle_texts`）会返回“请升级旧版本”的拦截文案。当前可用的是官方 App /
//! 浏览器扩展共用的 stateless oneshot 接口：请求需带 `Authorization: None`
//! （匿名分支）以及一致的 iOS 客户端画像（`x-app-*` 头 + `app_information`）。
//!
//! 注意：
//! - 缺 `app_information` / 使用普通浏览器 UA 会被 429；
//! - `app_version` 过旧也会被 429，需要跟随 DeepL 当前 iOS 版本；
//! - 匿名请求单次总长度上限约 1500 个 UTF-16 码元；
//! - 语言代码需为 `zh-Hans` / `zh-Hant`、`en-US`、`pt-BR` / `pt-PT` 或小写基础代码，
//!   DeepL 不支持泰语。

use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use super::lang::Lang;
use crate::translator::{TranslateError, Translator, read_json};
use crate::util::new_anonymous_uuid;

const ENDPOINT: &str = "https://oneshot-free.www.deepl.com/v1/translate";
const APP_VERSION: &str = "26.52";
const APP_BUILD: &str = "5443737";
const OS_VERSION: &str = "26.0";
const CFNETWORK_VERSION: &str = "3826.600.41";
const DARWIN_VERSION: &str = "25.0.0";

/// DeepL 支持的语言（不支持泰语）。
const SUPPORTED_LANGS: &[Lang] = &[
    Lang::ZhHans,
    Lang::ZhHant,
    Lang::En,
    Lang::Ja,
    Lang::Ko,
    Lang::Fr,
    Lang::De,
    Lang::Es,
    Lang::Ru,
    Lang::Pt,
    Lang::It,
    Lang::Ar,
    Lang::Vi,
    Lang::Id,
    Lang::Nl,
    Lang::Pl,
    Lang::Tr,
];

fn default_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("构建默认 HTTP 客户端失败")
}

fn ios_user_agent() -> String {
    format!("DeepL/{APP_VERSION} CFNetwork/{CFNETWORK_VERSION} Darwin/{DARWIN_VERSION}")
}

/// 目标语言代码：区分大小写与地区变体，需按 DeepL oneshot 的写法提交。
fn target_code(lang: Lang) -> Option<&'static str> {
    Some(match lang {
        Lang::ZhHans => "zh-Hans",
        Lang::ZhHant => "zh-Hant",
        Lang::En => "en-US",
        Lang::Pt => "pt-BR",
        Lang::Ja => "ja",
        Lang::Ko => "ko",
        Lang::Fr => "fr",
        Lang::De => "de",
        Lang::Es => "es",
        Lang::Ru => "ru",
        Lang::It => "it",
        Lang::Ar => "ar",
        Lang::Vi => "vi",
        Lang::Id => "id",
        Lang::Nl => "nl",
        Lang::Pl => "pl",
        Lang::Tr => "tr",
        Lang::Th => return None,
    })
}

/// 源语言代码：英文、葡萄牙语用基础形式，中文统一为 `zh`（简繁仅作为目标语言区分）。
fn source_code(lang: Lang) -> Option<&'static str> {
    Some(match lang {
        Lang::ZhHans | Lang::ZhHant => "zh",
        Lang::En => "en",
        Lang::Pt => "pt",
        other => target_code(other)?,
    })
}

#[derive(Debug, Serialize)]
struct AppInformation<'a> {
    os: &'a str,
    os_version: &'a str,
    app_version: &'a str,
    app_build: &'a str,
    instance_id: &'a str,
}

#[derive(Debug, Serialize)]
struct TranslateRequest<'a> {
    text: [&'a str; 1],
    target_lang: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_lang: Option<&'a str>,
    usage_type: &'a str,
    app_information: AppInformation<'a>,
}

#[derive(Debug, Deserialize)]
struct TranslateResponse {
    translations: Vec<Translation>,
}

#[derive(Debug, Deserialize)]
struct Translation {
    text: String,
}

/// DeepL 翻译（`deepl-oneshot`）。
///
/// 免登录、零凭证；使用 DeepL 客户端同款 oneshot 接口。
///
/// ```no_run
/// # async fn demo() -> Result<(), trans_helper::TranslateError> {
/// use trans_helper::{Engine, Lang, Translator};
///
/// let engine = Engine::DeepL.create();
/// let zh = engine.translate("hello world", Some(Lang::En), Lang::ZhHans).await?;
/// assert!(zh.contains("你好"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct DeepLOneshot {
    client: reqwest::Client,
    instance_id: String,
    session_id: String,
}

impl DeepLOneshot {
    /// 使用给定的 HTTP 客户端创建（匿名设备 / 会话 UUID 在创建时生成并固定）。
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            instance_id: new_anonymous_uuid(),
            session_id: new_anonymous_uuid(),
        }
    }
}

impl Default for DeepLOneshot {
    fn default() -> Self {
        Self::new(default_client())
    }
}

#[async_trait]
impl Translator for DeepLOneshot {
    fn name(&self) -> &'static str {
        "deepl-oneshot"
    }

    fn supported_languages(&self) -> &'static [Lang] {
        SUPPORTED_LANGS
    }

    async fn translate(
        &self,
        text: &str,
        source: Option<Lang>,
        target: Lang,
    ) -> Result<String, TranslateError> {
        let tl = target_code(target).ok_or(TranslateError::UnsupportedLanguage {
            engine: self.name(),
            lang: target,
        })?;
        let sl = match source {
            None => None,
            Some(lang) => Some(
                source_code(lang).ok_or(TranslateError::UnsupportedLanguage {
                    engine: self.name(),
                    lang,
                })?,
            ),
        };

        if text.is_empty() {
            return Ok(String::new());
        }

        let request = TranslateRequest {
            text: [text],
            target_lang: tl,
            source_lang: sl,
            usage_type: "translate",
            app_information: AppInformation {
                os: "iOS",
                os_version: OS_VERSION,
                app_version: APP_VERSION,
                app_build: APP_BUILD,
                instance_id: self.instance_id.as_str(),
            },
        };

        let resp = self
            .client
            .post(ENDPOINT)
            .header("Authorization", "None")
            .header("User-Agent", ios_user_agent())
            .header("x-app-os-version", OS_VERSION)
            .header("x-app-instance-id", self.instance_id.as_str())
            .header("x-app-session-id", self.session_id.as_str())
            .header("Accept", "*/*")
            .header("Accept-Language", "en-US,en;q=0.9")
            .json(&request)
            .send()
            .await?;
        let (parsed, body): (TranslateResponse, String) = read_json(resp, "DeepL ").await?;
        let mut out = String::new();
        for translation in parsed.translations {
            out.push_str(&translation.text);
        }
        if out.is_empty() {
            return Err(TranslateError::invalid_response("DeepL 返回了空译文", body));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_codes() {
        assert_eq!(target_code(Lang::ZhHans), Some("zh-Hans"));
        assert_eq!(target_code(Lang::ZhHant), Some("zh-Hant"));
        assert_eq!(target_code(Lang::En), Some("en-US"));
        assert_eq!(target_code(Lang::Pt), Some("pt-BR"));
        assert_eq!(target_code(Lang::Th), None);
    }

    #[test]
    fn source_codes() {
        assert_eq!(source_code(Lang::ZhHans), Some("zh"));
        assert_eq!(source_code(Lang::ZhHant), Some("zh"));
        assert_eq!(source_code(Lang::En), Some("en"));
        assert_eq!(source_code(Lang::Pt), Some("pt"));
        assert_eq!(source_code(Lang::Ja), Some("ja"));
        assert_eq!(source_code(Lang::Th), None);
    }

    #[test]
    fn request_omits_source_lang_when_auto() {
        let req = TranslateRequest {
            text: ["hi"],
            target_lang: "zh-Hans",
            source_lang: None,
            usage_type: "translate",
            app_information: AppInformation {
                os: "iOS",
                os_version: OS_VERSION,
                app_version: APP_VERSION,
                app_build: APP_BUILD,
                instance_id: "id",
            },
        };
        let json = serde_json::to_value(&req).unwrap();
        assert!(json.get("source_lang").is_none());
        assert_eq!(json["text"][0], "hi");
        assert_eq!(json["app_information"]["app_version"], APP_VERSION);
    }

    #[test]
    fn supported_list_excludes_thai() {
        assert!(!SUPPORTED_LANGS.contains(&Lang::Th));
        assert!(SUPPORTED_LANGS.contains(&Lang::Ar));
        assert!(SUPPORTED_LANGS.contains(&Lang::Vi));
    }

    #[tokio::test]
    async fn unsupported_and_empty_text_short_circuit_without_request() {
        let engine = DeepLOneshot::new(crate::translator::translator::unreachable_client());
        assert!(matches!(
            engine.translate("hello", None, Lang::Th).await,
            Err(TranslateError::UnsupportedLanguage { .. })
        ));
        assert!(matches!(
            engine.translate("hello", Some(Lang::Th), Lang::En).await,
            Err(TranslateError::UnsupportedLanguage { .. })
        ));
        assert_eq!(
            engine
                .translate("", Some(Lang::En), Lang::ZhHans)
                .await
                .unwrap(),
            ""
        );
    }
}

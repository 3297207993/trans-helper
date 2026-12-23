//! 有道翻译新网页版免登录端点（`dict-trans.youdao.com/webtranslate/sse`）。
//!
//! 流程（与 fanyi.youdao.com 文本翻译页面一致）：
//! 1. `POST /translate/key` 取本次会话的 `secretKey` 与 `token`，请求参数按字典序拼接后 MD5 作为 `sign`；
//! 2. `POST /webtranslate/sse`（multipart/form-data）提交原文与语言，字段用 `secretKey` 二次签名；
//! 3. 响应为 server-sent events，逐条累加 `transIncre` 字段即得完整译文。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use md5::{Digest, Md5};
use reqwest::multipart;
use serde::Deserialize;

use crate::lang::Lang;
use crate::translator::{TranslateError, Translator, new_uuid, read_ok_body};

const KEY_ENDPOINT: &str = "https://dict-trans.youdao.com/translate/key";
const TRANSLATE_ENDPOINT: &str = "https://dict-trans.youdao.com/webtranslate/sse";

const KEY_GETTER_ID: &str = "translate-webmain-key-getter";
/// 取密钥接口的签名密钥，写死在前端 JS 中（`app.js` 的 `translate-webmain-key-getter` 调用处）。
const KEY_GETTER_SECRET: &str = "kSy5gtKA4yRUxAVPJPrdYKZ0jBKyd3t1";
const TARGET_KEY_ID: &str = "translate-webfanyi-webmain";
const PRODUCT: &str = "webfanyi";
const CLIENT: &str = "webmain";
const KEYFROM: &str = "webfanyi.webmain";
const MODEL_NAME: &str = "llmLite";
const MODEL_CODE: &str = "M06";

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// 有道网页版支持的语言（波兰语 `pl`、土耳其语 `tr` 不在其语言列表中）。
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
    Lang::Th,
    Lang::Vi,
    Lang::Id,
    Lang::Nl,
];

fn default_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(BROWSER_UA)
        .cookie_store(true)
        .build()
        .expect("构建默认 HTTP 客户端失败")
}

/// 把统一的 [`Lang`] 换算为有道接口使用的语言代码；不支持时返回 `None`。
fn api_code(lang: Lang) -> Option<&'static str> {
    Some(match lang {
        Lang::ZhHans => "zh-CHS",
        Lang::ZhHant => "zh-CHT",
        Lang::En => "en",
        Lang::Ja => "ja",
        Lang::Ko => "ko",
        Lang::Fr => "fr",
        Lang::De => "de",
        Lang::Es => "es",
        Lang::Ru => "ru",
        Lang::Pt => "pt",
        Lang::It => "it",
        Lang::Ar => "ar",
        Lang::Th => "th",
        Lang::Vi => "vi",
        Lang::Id => "id",
        Lang::Nl => "nl",
        Lang::Pl | Lang::Tr => return None,
    })
}

fn source_code(engine: &'static str, source: Option<Lang>) -> Result<&'static str, TranslateError> {
    match source {
        None => Ok("auto"),
        Some(lang) => api_code(lang).ok_or(TranslateError::UnsupportedLanguage { engine, lang }),
    }
}

fn target_code(engine: &'static str, target: Lang) -> Result<&'static str, TranslateError> {
    api_code(target).ok_or(TranslateError::UnsupportedLanguage {
        engine,
        lang: target,
    })
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

fn md5_hex(input: &str) -> String {
    let digest = Md5::digest(input.as_bytes());
    let mut out = String::with_capacity(32);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// 按前端 `genParamV3` 的规则为参数集补上 `sign` 与 `pointParam`：
/// - 去掉值为空字符串的字段后按 key 字典序排序，追加 `key=<secret>`，拼成 `k=v&...` 后取 MD5；
/// - `pointParam` 是参与签名的 key 列表（含末尾的 `key`），以逗号连接。
fn add_sign(params: &mut BTreeMap<String, String>, secret: &str) {
    let mut payload = String::new();
    let mut point_param = String::new();
    for (key, value) in params.iter() {
        if value.is_empty() {
            continue;
        }
        if !payload.is_empty() {
            payload.push('&');
        }
        let _ = write!(payload, "{key}={value}");
        if !point_param.is_empty() {
            point_param.push(',');
        }
        point_param.push_str(key);
    }
    if !payload.is_empty() {
        payload.push('&');
    }
    let _ = write!(payload, "key={secret}");
    if point_param.is_empty() {
        point_param.push_str("key");
    } else {
        point_param.push_str(",key");
    }

    let sign = md5_hex(&payload);
    params.insert("sign".to_owned(), sign);
    params.insert("pointParam".to_owned(), point_param);
}

#[derive(Debug, Deserialize)]
struct KeyResponse {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    msg: String,
    data: Option<KeyData>,
}

#[derive(Debug, Deserialize)]
struct KeyData {
    #[serde(rename = "secretKey")]
    secret_key: String,
    token: String,
}

/// 有道翻译网页版（`youdao-web`）。
///
/// 免登录、零凭证；使用 fanyi.youdao.com 文本翻译页面当前调用的 SSE 端点。
///
/// ```no_run
/// # async fn demo() -> Result<(), trans_helper::TranslateError> {
/// use trans_helper::{Lang, Translator, YoudaoWeb};
///
/// let engine = YoudaoWeb::default();
/// let zh = engine.translate("hello world", Some(Lang::En), Lang::ZhHans).await?;
/// assert!(zh.contains("你好"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct YoudaoWeb {
    client: reqwest::Client,
    /// 每次创建引擎时生成的匿名访客标识，接口要求随请求提交。
    yduuid: String,
}

impl YoudaoWeb {
    /// 使用给定的 HTTP 客户端创建（便于自定义代理、超时或复用连接池）。
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            yduuid: new_uuid(),
        }
    }

    async fn fetch_key(&self) -> Result<KeyData, TranslateError> {
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        for (key, value) in [
            ("product", PRODUCT),
            ("appVersion", "12.0.0"),
            ("client", CLIENT),
            ("mid", "1"),
            ("vendor", "web"),
            ("screen", "1"),
            ("model", "1"),
            ("imei", "1"),
            ("network", "wifi"),
            ("keyfrom", KEYFROM),
            ("keyid", KEY_GETTER_ID),
            ("targetKeyid", TARGET_KEY_ID),
            ("yduuid", self.yduuid.as_str()),
            ("abtest", "0"),
        ] {
            params.insert(key.to_owned(), value.to_owned());
        }
        params.insert("mysticTime".to_owned(), now_millis().to_string());
        add_sign(&mut params, KEY_GETTER_SECRET);

        let resp = self
            .client
            .post(KEY_ENDPOINT)
            .query(&params)
            .header("Referer", "https://fanyi.youdao.com/")
            .header("Origin", "https://fanyi.youdao.com")
            .header("Accept", "application/json")
            .send()
            .await?;
        let body = read_ok_body(resp).await?;
        let parsed: KeyResponse = serde_json::from_str(&body).map_err(|e| {
            TranslateError::invalid_response(
                format!("有道取密钥响应不是合法 JSON: {e}"),
                body.clone(),
            )
        })?;
        let data = parsed
            .data
            .filter(|d| !d.secret_key.is_empty() && !d.token.is_empty());
        match data {
            Some(data) if parsed.code == 0 => Ok(data),
            _ => Err(TranslateError::invalid_response(
                format!("有道取密钥失败（code={}，{}）", parsed.code, parsed.msg),
                body,
            )),
        }
    }
}

impl Default for YoudaoWeb {
    fn default() -> Self {
        Self::new(default_client())
    }
}

#[async_trait]
impl Translator for YoudaoWeb {
    fn name(&self) -> &'static str {
        "youdao-web"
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
        let sl = source_code(self.name(), source)?;
        let tl = target_code(self.name(), target)?;

        if text.is_empty() {
            return Ok(String::new());
        }

        // 1. 取本次翻译的会话密钥
        let key = self.fetch_key().await?;

        // 2. 组装 SSE 请求参数并签名
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        let mystic_time = now_millis().to_string();
        for (name, value) in [
            ("appVersion", "1"),
            ("client", CLIENT),
            ("mid", "1"),
            ("vendor", "web"),
            ("screen", "1"),
            ("model", "1"),
            ("imei", "1"),
            ("network", "wifi"),
            ("keyfrom", KEYFROM),
            ("keyid", TARGET_KEY_ID),
            ("mysticTime", mystic_time.as_str()),
            ("yduuid", self.yduuid.as_str()),
            ("modelName", MODEL_NAME),
            ("useTerm", "false"),
            ("i", text),
            ("from", sl),
            ("to", tl),
            ("modelCode", MODEL_CODE),
            ("signSecretKey", key.secret_key.as_str()),
            ("keyId", TARGET_KEY_ID),
            ("product", PRODUCT),
            ("token", key.token.as_str()),
            ("source", CLIENT),
        ] {
            params.insert(name.to_owned(), value.to_owned());
        }
        add_sign(&mut params, &key.secret_key);

        let mut form = multipart::Form::new();
        for (name, value) in &params {
            form = form.text(name.clone(), value.clone());
        }

        // 3. 发起请求并累加 SSE 增量译文
        let resp = self
            .client
            .post(TRANSLATE_ENDPOINT)
            .header("Referer", "https://fanyi.youdao.com/")
            .header("Origin", "https://fanyi.youdao.com")
            .header("Accept", "*/*")
            .multipart(form)
            .send()
            .await?;
        let body = read_ok_body(resp).await?;

        let mut out = String::new();
        for line in body.lines() {
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
                continue;
            };
            if let Some(errno) = value.get("errno").and_then(serde_json::Value::as_i64)
                && errno != 0
            {
                let msg = value
                    .get("errmsg")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                return Err(TranslateError::invalid_response(
                    format!("有道返回 errno={errno} {msg}"),
                    body,
                ));
            }
            if let Some(piece) = value.get("transIncre").and_then(serde_json::Value::as_str) {
                out.push_str(piece);
            }
        }
        if out.is_empty() {
            return Err(TranslateError::invalid_response("有道返回了空译文", body));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_hex_known_vectors() {
        assert_eq!(md5_hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn add_sign_sorts_keys_and_skips_empty_values() {
        let mut params = BTreeMap::new();
        params.insert("b".to_owned(), "2".to_owned());
        params.insert("a".to_owned(), "1".to_owned());
        params.insert("empty".to_owned(), String::new());
        params.insert("z".to_owned(), "last".to_owned());
        add_sign(&mut params, "secret");

        assert_eq!(
            params.get("pointParam").map(String::as_str),
            Some("a,b,z,key")
        );
        assert_eq!(
            params.get("sign").map(String::as_str),
            Some(md5_hex("a=1&b=2&z=last&key=secret").as_str())
        );
    }

    #[test]
    fn language_mapping_and_support() {
        assert_eq!(api_code(Lang::ZhHans), Some("zh-CHS"));
        assert_eq!(api_code(Lang::ZhHant), Some("zh-CHT"));
        assert_eq!(api_code(Lang::Pl), None);
        assert_eq!(api_code(Lang::Tr), None);
        assert!(!SUPPORTED_LANGS.contains(&Lang::Pl));
        assert!(!SUPPORTED_LANGS.contains(&Lang::Tr));
        assert!(SUPPORTED_LANGS.contains(&Lang::ZhHant));
    }
}

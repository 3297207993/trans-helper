//! Google 翻译免登录端点（见 `docs/接口文档.md` 3.1）。

use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use crate::translator::{TranslateError, Translator};

const CLIENTS5_ENDPOINT: &str = "https://clients5.google.com/translate_a/t";
const GTX_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";

/// 常规桌面浏览器 UA。
///
/// 实测 gtx 端点对 curl 默认 UA 返回 429，而对带浏览器 UA 的 reqwest（HTTP/2 + rustls）返回 200。
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// 默认客户端：浏览器 UA、30 秒超时，读取系统代理环境变量（`HTTP_PROXY` / `HTTPS_PROXY`）。
fn default_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(BROWSER_UA)
        .build()
        .expect("构建默认 HTTP 客户端失败")
}

/// 发送请求并返回 JSON 响应体；非 2xx 状态码转为 [`TranslateError::HttpStatus`]。
async fn read_json_body(resp: reqwest::Response) -> Result<Value, TranslateError> {
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        return Err(TranslateError::HttpStatus { status, body });
    }
    serde_json::from_str(&body)
        .map_err(|e| TranslateError::invalid_response(format!("响应不是合法 JSON: {e}"), body))
}

/// Google clients5 端点（`clients5.google.com/translate_a/t`，`client=dict-chrome-ex`）。
///
/// 免登录、零凭证。响应为 JSON 数组：指定源语言时形如 `["你好世界"]`，
/// `sl=auto` 时形如 `[["你好世界", "en"]]`（带上检测到的源语言），两种结构均已兼容。
///
/// ```no_run
/// # async fn demo() -> Result<(), trans_helper::TranslateError> {
/// use trans_helper::{GoogleClients5, Translator};
///
/// let engine = GoogleClients5::default();
/// let zh = engine.translate("hello world", "en", "zh-CN").await?;
/// assert!(zh.contains("你好"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct GoogleClients5 {
    client: reqwest::Client,
}

impl GoogleClients5 {
    /// 使用给定的 HTTP 客户端创建（便于自定义代理、超时或复用连接池）。
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl Default for GoogleClients5 {
    fn default() -> Self {
        Self::new(default_client())
    }
}

#[async_trait]
impl Translator for GoogleClients5 {
    fn name(&self) -> &'static str {
        "google-clients5"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<String, TranslateError> {
        if text.is_empty() {
            return Ok(String::new());
        }

        let resp = self
            .client
            .get(CLIENTS5_ENDPOINT)
            .query(&[
                ("client", "dict-chrome-ex"),
                ("sl", source),
                ("tl", target),
                ("q", text),
            ])
            .send()
            .await?;
        let body = read_json_body(resp).await?;

        // 响应结构随 sl 变化：
        // - 指定源语言：["你好世界"]
        // - sl=auto：  [["你好世界", "en"]]（第一项为译文，第二项为检测到的源语言）
        // 多句时可能有多项，全部拼接。
        let parts = body.as_array().ok_or_else(|| {
            TranslateError::invalid_response("clients5 应返回 JSON 数组", body.to_string())
        })?;
        let mut out = String::new();
        for part in parts {
            let piece = match part {
                Value::String(s) => s.as_str(),
                Value::Array(inner) => inner.first().and_then(Value::as_str).ok_or_else(|| {
                    TranslateError::invalid_response(
                        "clients5 自动检测模式的下标 0 应为译文",
                        body.to_string(),
                    )
                })?,
                _ => {
                    return Err(TranslateError::invalid_response(
                        "clients5 数组元素应为字符串或 [译文, 源语言] 数组",
                        body.to_string(),
                    ));
                }
            };
            out.push_str(piece);
        }
        if out.is_empty() {
            return Err(TranslateError::invalid_response(
                "clients5 返回了空译文",
                body.to_string(),
            ));
        }
        Ok(out)
    }
}

/// Google gtx 端点（`translate.googleapis.com/translate_a/single`，`client=gtx`）。
///
/// 免登录、零凭证；响应形如 `[[["你好世界","hello world",null,null,10]],null,"en",...]`，
/// 分段译文按顺序拼接后返回。
///
/// ```no_run
/// # async fn demo() -> Result<(), trans_helper::TranslateError> {
/// use trans_helper::{GoogleGtx, Translator};
///
/// let engine = GoogleGtx::default();
/// let zh = engine.translate("hello world", "en", "zh-CN").await?;
/// assert!(zh.contains("你好"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct GoogleGtx {
    client: reqwest::Client,
}

impl GoogleGtx {
    /// 使用给定的 HTTP 客户端创建（便于自定义代理、超时或复用连接池）。
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl Default for GoogleGtx {
    fn default() -> Self {
        Self::new(default_client())
    }
}

#[async_trait]
impl Translator for GoogleGtx {
    fn name(&self) -> &'static str {
        "google-gtx"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<String, TranslateError> {
        if text.is_empty() {
            return Ok(String::new());
        }

        let resp = self
            .client
            .get(GTX_ENDPOINT)
            .query(&[
                ("client", "gtx"),
                ("sl", source),
                ("tl", target),
                ("dt", "t"),
                ("q", text),
            ])
            .send()
            .await?;
        let body = read_json_body(resp).await?;

        // 响应形如 [[["你好世界","hello world",null,null,10]], null, "en", ...]
        // body[0] 为分段数组，每段第 0 项是译文，按顺序拼接即完整译文。
        let segments = body.get(0).and_then(Value::as_array).ok_or_else(|| {
            TranslateError::invalid_response("gtx 响应缺少分段数组 body[0]", body.to_string())
        })?;
        let mut out = String::new();
        for segment in segments {
            if let Some(piece) = segment.get(0).and_then(Value::as_str) {
                out.push_str(piece);
            }
        }
        if out.is_empty() {
            return Err(TranslateError::invalid_response(
                "gtx 返回了空译文",
                body.to_string(),
            ));
        }
        Ok(out)
    }
}

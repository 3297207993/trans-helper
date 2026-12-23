//! 翻译引擎的统一接口。

use std::fmt;

use async_trait::async_trait;
use reqwest::StatusCode;

/// 翻译失败的统一错误类型。
#[derive(Debug)]
pub enum TranslateError {
    /// 网络请求失败（连接失败、超时、TLS 握手失败等）。
    Http(reqwest::Error),
    /// 服务端返回了非 2xx 状态码（如 429 限流、404、401）。
    HttpStatus { status: StatusCode, body: String },
    /// 响应不是预期的 JSON 结构，或没有拿到译文。
    InvalidResponse { reason: String, body: String },
}

impl TranslateError {
    /// 构造 [`TranslateError::InvalidResponse`]。
    pub(crate) fn invalid_response(reason: impl Into<String>, body: impl Into<String>) -> Self {
        Self::InvalidResponse {
            reason: reason.into(),
            body: body.into(),
        }
    }

    /// 如果错误来自非 2xx 的 HTTP 状态码，返回该状态码（便于上层针对 429 做重试）。
    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::HttpStatus { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl fmt::Display for TranslateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(err) => write!(f, "HTTP 请求失败: {err}"),
            Self::HttpStatus { status, body } => {
                write!(f, "接口返回异常状态 {status}: {}", truncate(body, 200))
            }
            Self::InvalidResponse { reason, body } => {
                write!(f, "响应解析失败（{reason}）: {}", truncate(body, 200))
            }
        }
    }
}

impl std::error::Error for TranslateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(err) => Some(err),
            _ => None,
        }
    }
}

impl From<reqwest::Error> for TranslateError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err)
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// 翻译引擎的统一接口。
///
/// 当前实现：
/// - [`GoogleClients5`](crate::GoogleClients5)：Google clients5 端点（推荐）
/// - [`GoogleGtx`](crate::GoogleGtx)：Google gtx 端点
///
/// 语言代码采用 BCP-47 风格（如 `"en"`、`"zh-CN"`、`"ja"`），`"auto"` 表示自动检测源语言。
/// 各引擎的实现负责在内部换算成自己需要的代码。
#[async_trait]
pub trait Translator: Send + Sync {
    /// 引擎标识，如 `"google-clients5"`，用于日志与错误提示。
    fn name(&self) -> &'static str;

    /// 将 `text` 从 `source` 翻译为 `target`。
    ///
    /// `text` 为空字符串时直接返回空字符串，不发起网络请求。
    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<String, TranslateError>;
}

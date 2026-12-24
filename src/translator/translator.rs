//! 翻译引擎的统一接口。

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use reqwest::StatusCode;
use serde::de::DeserializeOwned;

use super::lang::Lang;

/// 常规桌面浏览器 UA，供需要模拟浏览器指纹的端点共用。
pub(crate) const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// 翻译失败的统一错误类型。
#[derive(Debug)]
pub enum TranslateError {
    /// 网络请求失败（连接失败、超时、TLS 握手失败等）。
    Http(reqwest::Error),
    /// 服务端返回了非 2xx 状态码（如 429 限流、404、401）。
    HttpStatus { status: StatusCode, body: String },
    /// 响应不是预期的 JSON 结构，或没有拿到译文。
    InvalidResponse { reason: String, body: String },
    /// 引擎不支持请求的语言；在发起网络请求之前就会返回。
    UnsupportedLanguage { engine: &'static str, lang: Lang },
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
            Self::UnsupportedLanguage { engine, lang } => {
                write!(f, "{engine} 不支持语言 {lang}")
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

/// 读取响应体；非 2xx 状态码转为 [`TranslateError::HttpStatus`]。
pub(crate) async fn read_ok_body(resp: reqwest::Response) -> Result<String, TranslateError> {
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        return Err(TranslateError::HttpStatus { status, body });
    }
    Ok(body)
}

/// 读取并解析 JSON 响应体；非 2xx 状态码转为 [`TranslateError::HttpStatus`]，
/// 解析失败时在错误信息前加 `label` 便于定位端点。
///
/// 同时返回原始响应文本，供调用方在后续校验失败时拼装错误信息。
pub(crate) async fn read_json<T: DeserializeOwned>(
    resp: reqwest::Response,
    label: &str,
) -> Result<(T, String), TranslateError> {
    let body = read_ok_body(resp).await?;
    let parsed = serde_json::from_str(&body).map_err(|e| {
        TranslateError::invalid_response(format!("{label}响应不是合法 JSON: {e}"), body.clone())
    })?;
    Ok((parsed, body))
}

/// 把可选的源语言换算为端点使用的代码；`None` 表示自动检测，写作 `auto_code`。
pub(crate) fn source_code(
    engine: &'static str,
    source: Option<Lang>,
    auto_code: &'static str,
    api_code: fn(Lang) -> Option<&'static str>,
) -> Result<&'static str, TranslateError> {
    match source {
        None => Ok(auto_code),
        Some(lang) => api_code(lang).ok_or(TranslateError::UnsupportedLanguage { engine, lang }),
    }
}

/// 把目标语言换算为端点使用的代码；不支持时返回 [`TranslateError::UnsupportedLanguage`]。
pub(crate) fn target_code(
    engine: &'static str,
    target: Lang,
    api_code: fn(Lang) -> Option<&'static str>,
) -> Result<&'static str, TranslateError> {
    api_code(target).ok_or(TranslateError::UnsupportedLanguage {
        engine,
        lang: target,
    })
}

static UUID_SEQ: AtomicU64 = AtomicU64::new(0);

/// 生成 UUID v4 形式的匿名标识字符串。
///
/// 部分端点（有道、DeepL）要求在参数里带上匿名会话 / 设备 UUID。
/// 这里不引入随机数依赖，只混合当前时间、进程号与自增序号，足以区分不同进程与不同次调用。
pub(crate) fn new_uuid() -> String {
    use std::fmt::Write as _;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or_default();
    let seq = UUID_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    let hi = nanos.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seq.rotate_left(32);
    let lo = (nanos ^ (pid << 32)).rotate_left(13) ^ seq.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_le_bytes());
    bytes[8..].copy_from_slice(&lo.to_le_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let mut out = String::with_capacity(36);
    for (i, byte) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// 翻译引擎的统一接口。
///
/// 调用方只使用统一的 [`Lang`] 表示语言；平台自己的语言代码（百度 `jp`/`kor`、
/// DeepL `ZH`、Bing `zh-Hans` 等）和自动检测写法由各实现内部换算。
///
/// 当前实现（通过 [`Engine`](crate::Engine) 工厂创建）：
/// - `Engine::Google`：Google clients5 端点（推荐）
/// - `Engine::GoogleGtx`：Google gtx 端点
/// - `Engine::Youdao`：有道网页版 `webtranslate` 端点
/// - `Engine::Bing`：Bing 网页版 `ttranslatev3` 端点
/// - `Engine::DeepL`：DeepL `oneshot-free` 端点
#[async_trait]
pub trait Translator: Send + Sync {
    /// 引擎标识，如 `"google-clients5"`，用于日志与错误提示。
    fn name(&self) -> &'static str;

    /// 该引擎支持的语言列表，可用于能力查询、切换引擎或回退。
    fn supported_languages(&self) -> &'static [Lang];

    /// 将 `text` 从 `source` 翻译为 `target`。
    ///
    /// - `source` 为 `None` 表示自动检测源语言，由引擎换算成各自的自动检测写法
    /// - `target` 必填，直接传 [`Lang`] 枚举值
    /// - 引擎不支持的语言返回 [`TranslateError::UnsupportedLanguage`]，不会发起请求
    /// - `text` 为空字符串时直接返回空字符串，不发起网络请求
    async fn translate(
        &self,
        text: &str,
        source: Option<Lang>,
        target: Lang,
    ) -> Result<String, TranslateError>;
}

/// 指向不可用本地代理的客户端：若实现真的发起了请求，测试会因连接失败而报错。
#[cfg(test)]
pub(crate) fn unreachable_client() -> reqwest::Client {
    reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:9").expect("构造代理失败"))
        .build()
        .expect("构建客户端失败")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_language_error_message() {
        let err = TranslateError::UnsupportedLanguage {
            engine: "demo-engine",
            lang: Lang::Ja,
        };
        assert_eq!(err.to_string(), "demo-engine 不支持语言 ja");
    }

    #[test]
    fn truncate_counts_chars_not_bytes() {
        let long = "你好世界".repeat(100);
        let out = truncate(&long, 5);
        assert_eq!(out.chars().count(), 6); // 5 个字符 + 省略号
        assert!(out.ends_with('…'));
        assert_eq!(truncate("短", 5), "短");
    }
}

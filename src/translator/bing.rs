//! Bing 翻译网页版免登录端点（`/translator` 页面同源的 `/ttranslatev3`）。
//!
//! 页面把短期鉴权参数直接嵌在 HTML 里：
//! - `params_AbusePreventionHelper = [<key>,"<token>",<ttl_ms>]`
//! - `_G.IG`（32 位十六进制）与 `data-iid="translator.5023"`
//!
//! 翻译时用浏览器 UA 请求 `www.bing.com/translator` 取这些值（保留 cookie），
//! 再向 `ttranslatev3` 提交表单即可。token 有效期约 1 小时，这里会缓存复用。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::Value;

use super::lang::Lang;
use crate::translator::{
    BROWSER_UA, TranslateError, Translator, read_ok_body, source_code, target_code,
};

const TRANSLATOR_PAGE: &str = "https://www.bing.com/translator";
const TRANSLATE_PATH: &str = "/ttranslatev3";
const DEFAULT_IID: &str = "translator.5023";
/// Bing 端点的自动检测源语言写法。
const AUTO_SOURCE: &str = "auto-detect";

fn default_client() -> reqwest::Client {
    reqwest::Client::builder()
        // 页面本身约 600KB，代理环境下首次加载可能需要十几秒
        .timeout(Duration::from_secs(60))
        .user_agent(BROWSER_UA)
        .cookie_store(true)
        .build()
        .expect("构建默认 HTTP 客户端失败")
}

/// 把统一的 [`Lang`] 换算为 Bing 使用的语言代码；Bing 的代码与 [`Lang::code`] 一致。
fn api_code(lang: Lang) -> Option<&'static str> {
    Some(lang.code())
}

/// 解析 `params_AbusePreventionHelper = [key,"token",ttl]`。
fn parse_abuse_helper(html: &str) -> Option<(String, String, Duration)> {
    const MARKER: &str = "params_AbusePreventionHelper = [";
    let start = html.find(MARKER)? + MARKER.len();
    let rest = &html[start..];
    let end = rest.find(']')?;
    let mut parts = rest[..end].split(',');
    let key = parts.next()?.trim().trim_matches('"').to_owned();
    let token = parts.next()?.trim().trim_matches('"').to_owned();
    let ttl_ms = parts
        .next()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(30 * 60 * 1000);
    if key.is_empty() || token.is_empty() {
        return None;
    }
    Some((key, token, Duration::from_millis(ttl_ms)))
}

/// 解析页面里的 `_G.IG`（形如 `IG:"E9BA..."`）。
fn parse_ig(html: &str) -> Option<String> {
    const MARKER: &str = "IG:\"";
    let start = html.find(MARKER)? + MARKER.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let ig = &rest[..end];
    if ig.len() == 32 && ig.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(ig.to_owned())
    } else {
        None
    }
}

/// 解析页面里的 `data-iid="translator.5023"`。
fn parse_iid(html: &str) -> Option<String> {
    const MARKER: &str = "data-iid=\"translator.";
    let start = html.find(MARKER)?;
    let rest = &html[start + "data-iid=\"".len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

/// 由 `/translator` 页面的最终地址推导翻译端点与站点源。
///
/// Bing 会按地区/网络重定向入口页，方向不固定（国内常见 `www` → `cn`，
/// 境外也可能出现反向或其它地区域名）。页面下发的 token/IG 与最终落地的主机绑定：
/// 页面 JS 用相对路径 `/ttranslatev3` 请求，向其它主机提交会得到 200 空响应。
/// 因此这里只依赖跟随重定向后的最终 URL，不写死任何主机。
fn endpoint_from_page_url(page_url: &reqwest::Url) -> (String, String) {
    let origin = page_url.origin().ascii_serialization();
    (format!("{origin}{TRANSLATE_PATH}"), origin)
}

/// 一次从页面抓取到的鉴权参数。
#[derive(Debug, Clone)]
struct BingAuth {
    key: String,
    token: String,
    ig: String,
    iid: String,
    /// 翻译端点（与页面最终地址同源），如 `https://cn.bing.com/ttranslatev3`。
    endpoint: String,
    /// 页面最终地址的源，如 `https://cn.bing.com`，用于 `Referer` / `Origin`。
    origin: String,
    expires_at: Instant,
}

/// Bing 翻译网页版（`bing-web`）。
///
/// 免登录、零凭证；首次翻译会请求 `/translator` 页面提取短期 token 并缓存（约 1 小时），
/// 之后直接调用 `/ttranslatev3`。若服务端判定 token 失效（返回空响应），会自动刷新并重试一次。
///
/// ```no_run
/// # async fn demo() -> Result<(), trans_helper::TranslateError> {
/// use trans_helper::{Engine, Lang, Translator};
///
/// let engine = Engine::Bing.create();
/// let zh = engine.translate("hello world", Some(Lang::En), Lang::ZhHans).await?;
/// assert!(zh.contains("你好"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct BingTranslator {
    client: reqwest::Client,
    auth: Arc<Mutex<Option<BingAuth>>>,
}

impl BingTranslator {
    /// 使用给定的 HTTP 客户端创建（需开启 cookie 存储，以便保留页面下发的会话 cookie）。
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            auth: Arc::new(Mutex::new(None)),
        }
    }

    fn cached_auth(&self) -> Option<BingAuth> {
        let guard = self.auth.lock().ok()?;
        guard
            .as_ref()
            .filter(|auth| Instant::now() < auth.expires_at)
            .cloned()
    }

    fn invalidate_auth(&self) {
        if let Ok(mut guard) = self.auth.lock() {
            *guard = None;
        }
    }

    async fn fetch_auth(&self) -> Result<BingAuth, TranslateError> {
        let resp = self
            .client
            .get(TRANSLATOR_PAGE)
            .query(&[("mkt", "zh-CN")])
            .header("Accept-Language", "zh-CN,zh;q=0.9")
            .send()
            .await?;
        // 跟随重定向后取最终页面地址（如 cn.bing.com），后续端点必须与其同源
        let page_url = resp.url().clone();
        let html = read_ok_body(resp).await?;

        let (key, token, ttl) = parse_abuse_helper(&html).ok_or_else(|| {
            TranslateError::invalid_response("Bing 页面缺少 params_AbusePreventionHelper", "")
        })?;
        let ig = parse_ig(&html)
            .ok_or_else(|| TranslateError::invalid_response("Bing 页面缺少 _G.IG", ""))?;
        let iid = parse_iid(&html).unwrap_or_else(|| DEFAULT_IID.to_owned());
        let (endpoint, origin) = endpoint_from_page_url(&page_url);

        // 留出 2 分钟余量，避免临界过期
        let ttl = ttl.saturating_sub(Duration::from_secs(120));
        let auth = BingAuth {
            key,
            token,
            ig,
            iid,
            endpoint,
            origin,
            expires_at: Instant::now() + ttl,
        };
        if let Ok(mut guard) = self.auth.lock() {
            *guard = Some(auth.clone());
        }
        Ok(auth)
    }

    async fn current_auth(&self, force_refresh: bool) -> Result<BingAuth, TranslateError> {
        if !force_refresh && let Some(auth) = self.cached_auth() {
            return Ok(auth);
        }
        self.fetch_auth().await
    }

    async fn request_translate(
        &self,
        auth: &BingAuth,
        text: &str,
        from: &str,
        to: &str,
    ) -> Result<String, TranslateError> {
        let url = format!(
            "{}?isVertical=1&&IG={}&IID={}&SFX=2",
            auth.endpoint, auth.ig, auth.iid
        );
        let referer = format!("{}/translator", auth.origin);
        let resp = self
            .client
            .post(url)
            .header("Referer", referer)
            .header("Origin", auth.origin.as_str())
            .header("Accept-Language", "zh-CN,zh;q=0.9")
            .header("Accept", "*/*")
            .form(&[
                ("fromLang", from),
                ("to", to),
                ("tone", "Casual"),
                ("text", text),
                ("token", auth.token.as_str()),
                ("key", auth.key.as_str()),
            ])
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(TranslateError::HttpStatus { status, body });
        }
        // token 失效时接口常返回 HTTP 200 + 空响应体
        if body.trim().is_empty() {
            return Err(TranslateError::invalid_response("Bing 返回了空响应", body));
        }
        let value: Value = serde_json::from_str(&body).map_err(|e| {
            TranslateError::invalid_response(format!("Bing 响应不是合法 JSON: {e}"), body.clone())
        })?;
        let translations = value
            .get(0)
            .and_then(|item| item.get("translations"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                TranslateError::invalid_response("Bing 响应缺少 translations 数组", body.clone())
            })?;
        let mut out = String::new();
        for translation in translations {
            if let Some(piece) = translation.get("text").and_then(Value::as_str) {
                out.push_str(piece);
            }
        }
        if out.is_empty() {
            return Err(TranslateError::invalid_response("Bing 返回了空译文", body));
        }
        Ok(out)
    }
}

impl Default for BingTranslator {
    fn default() -> Self {
        Self::new(default_client())
    }
}

#[async_trait]
impl Translator for BingTranslator {
    fn name(&self) -> &'static str {
        "bing-web"
    }

    fn supported_languages(&self) -> &'static [Lang] {
        Lang::ALL
    }

    async fn translate(
        &self,
        text: &str,
        source: Option<Lang>,
        target: Lang,
    ) -> Result<String, TranslateError> {
        let from = source_code(self.name(), source, AUTO_SOURCE, api_code)?;
        let to = target_code(self.name(), target, api_code)?;

        if text.is_empty() {
            return Ok(String::new());
        }

        let auth = self.current_auth(false).await?;
        match self.request_translate(&auth, text, from, to).await {
            Ok(out) => Ok(out),
            Err(_) => {
                // token 可能刚好过期，刷新一次再试
                self.invalidate_auth();
                let fresh = self.current_auth(true).await?;
                self.request_translate(&fresh, text, from, to).await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_abuse_helper_from_page_snippet() {
        let html = r#"<script>var params_AbusePreventionHelper = [1798032408990,"ipkytkM8QlgqGZrL4etwXdidZ9FDxkBP",3600000]; var x = 1;</script>"#;
        let (key, token, ttl) = parse_abuse_helper(html).expect("应能解析出 key/token");
        assert_eq!(key, "1798032408990");
        assert_eq!(token, "ipkytkM8QlgqGZrL4etwXdidZ9FDxkBP");
        assert_eq!(ttl, Duration::from_secs(3600));
    }

    #[test]
    fn parses_ig_and_iid_from_page_snippet() {
        let html = r#"IG:"E9BA77A8F0CA415B93C3E212FE534D2F",EventID:"6b2b" <div id="rich_tta" data-iid="translator.5023")">"#;
        assert_eq!(
            parse_ig(html).as_deref(),
            Some("E9BA77A8F0CA415B93C3E212FE534D2F")
        );
        assert_eq!(parse_iid(html).as_deref(), Some("translator.5023"));
    }

    #[test]
    fn rejects_missing_or_malformed_fields() {
        assert!(parse_abuse_helper("<html></html>").is_none());
        assert!(parse_abuse_helper("params_AbusePreventionHelper = [1,\"\",100]").is_none());
        assert!(parse_ig(r#"IG:"not-hex""#).is_none());
        assert!(parse_iid("<html></html>").is_none());
    }

    #[test]
    fn language_codes() {
        assert_eq!(api_code(Lang::ZhHans), Some("zh-Hans"));
        assert_eq!(api_code(Lang::ZhHant), Some("zh-Hant"));
        assert_eq!(
            source_code("bing-web", None, AUTO_SOURCE, api_code).unwrap(),
            "auto-detect"
        );
        assert_eq!(
            source_code("bing-web", Some(Lang::En), AUTO_SOURCE, api_code).unwrap(),
            "en"
        );
    }

    #[test]
    fn endpoint_follows_redirected_page_origin() {
        // 无论最终落在哪个主机（www、cn 或其它地区域名），端点与 Origin 都与其同源
        for host in ["www.bing.com", "cn.bing.com", "jp.bing.com"] {
            let url: reqwest::Url = format!("https://{host}/translator?mkt=zh-CN")
                .parse()
                .unwrap();
            let (endpoint, origin) = endpoint_from_page_url(&url);
            assert_eq!(endpoint, format!("https://{host}/ttranslatev3"));
            assert_eq!(origin, format!("https://{host}"));
        }
    }

    #[tokio::test]
    async fn empty_text_short_circuits_without_request() {
        let engine = BingTranslator::new(crate::translator::translator::unreachable_client());
        assert_eq!(
            engine
                .translate("", Some(Lang::En), Lang::ZhHans)
                .await
                .unwrap(),
            ""
        );
    }
}

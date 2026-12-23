//! 对照 `docs/接口文档.md` 的实测用例：用 reqwest 真实请求各翻译平台的免登录端点。
//!
//! - 这些用例依赖外网与本地代理（`HTTP_PROXY` / `HTTPS_PROXY`，reqwest 默认读取系统代理环境变量）。
//! - 文档中标记为“已失效 / 需 token / 不可达”的端点也按文档记录的当前行为做了断言，
//!   上游行为一旦变化，对应测试会失败，提示需要更新接入代码或文档。
//! - 需要官方 API key 的端点不在此列。
//!
//! 运行全部：`cargo test --test api_endpoints -- --nocapture`
//! 只跑某个平台：`cargo test --test api_endpoints google`

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::redirect::Policy;
use serde_json::{Value, json};

/// 常规桌面浏览器 UA；部分平台（如腾讯 TranSmart）会校验。
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(BROWSER_UA)
}

/// 默认客户端：跟随重定向，读取系统代理环境变量。
fn client() -> reqwest::Client {
    client_builder().build().expect("构建 HTTP 客户端失败")
}

/// 截取响应片段，用于断言失败时给出可读信息（按字符截断，避免切到 UTF-8 中间）。
fn snippet(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

// ---------------------------------------------------------------------------
// Google（文档 3.1）
// ---------------------------------------------------------------------------

/// 免登录端点 A（clients5）：实测可用，零凭证，返回 JSON 字符串数组。
#[tokio::test]
async fn google_clients5_translates_en_to_zh() {
    let resp = client()
        .get("https://clients5.google.com/translate_a/t")
        .query(&[
            ("client", "dict-chrome-ex"),
            ("sl", "en"),
            ("tl", "zh-CN"),
            ("q", "hello world"),
        ])
        .send()
        .await
        .expect("请求 Google clients5 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let body: Vec<String> = resp.json().await.expect("clients5 应返回 JSON 字符串数组");
    assert!(!body.is_empty(), "翻译结果为空");
    assert!(body[0].contains("你好"), "翻译结果不符合预期: {body:?}");
}

/// 免登录端点 B（gtx）：文档中 curl 实测为 429 限流页（“Sorry...”），
/// 但用 reqwest（HTTP/2 + rustls）实测返回 200 且能正常翻译，说明 429 与客户端指纹 / HTTP 版本有关。
#[tokio::test]
async fn google_gtx_endpoint_translates_with_reqwest_client() {
    let resp = client()
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[
            ("client", "gtx"),
            ("sl", "en"),
            ("tl", "zh-CN"),
            ("dt", "t"),
            ("q", "hello world"),
        ])
        .send()
        .await
        .expect("请求 Google gtx 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = resp.json().await.expect("gtx 应返回 JSON 数组");
    assert_eq!(body[0][0][0], "你好世界", "翻译结果不符合预期: {body}");
}

// ---------------------------------------------------------------------------
// 百度翻译（文档 3.2）
// ---------------------------------------------------------------------------

/// 词典建议接口 sug：实测可用，返回词条列表。
#[tokio::test]
async fn baidu_sug_returns_dictionary_entries() {
    let resp = client()
        .post("https://fanyi.baidu.com/sug")
        .form(&[("kw", "hello")])
        .send()
        .await
        .expect("请求百度 sug 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = resp.json().await.expect("sug 应返回 JSON");
    assert_eq!(body["errno"].as_i64(), Some(0), "errno 异常: {body}");

    let data = body["data"].as_array().expect("data 应为数组");
    assert!(!data.is_empty(), "data 为空");
    assert_eq!(data[0]["k"], "hello");
    let v = data[0]["v"].as_str().unwrap_or_default();
    assert!(v.contains("你好"), "释义不符合预期: {v}");
}

/// 整句接口 v2transapi：不带 sign / token 时被拒绝（HTTP 200，但 errno 1022）。
#[tokio::test]
async fn baidu_v2transapi_without_sign_is_rejected() {
    let resp = client()
        .post("https://fanyi.baidu.com/v2transapi?from=en&to=zh")
        .form(&[
            ("from", "en"),
            ("to", "zh"),
            ("query", "hello world"),
            ("simple_means_flag", "3"),
            ("domain", "common"),
        ])
        .send()
        .await
        .expect("请求百度 v2transapi 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = resp.json().await.expect("v2transapi 应返回 JSON");
    assert_eq!(
        body["errno"].as_i64(),
        Some(1022),
        "未带 sign/token 应返回 errno 1022: {body}"
    );
}

// ---------------------------------------------------------------------------
// 有道翻译（文档 3.3）
// ---------------------------------------------------------------------------

/// 词典接口 jsonapi：实测可用，返回 JSON 词典数据。
#[tokio::test]
async fn youdao_dict_jsonapi_returns_word_data() {
    let resp = client()
        .get("https://dict.youdao.com/jsonapi")
        .query(&[("q", "hello")])
        .send()
        .await
        .expect("请求有道 jsonapi 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = resp.json().await.expect("jsonapi 应返回 JSON");
    assert_eq!(body["input"], "hello");
    assert!(
        body.get("web_trans").is_some(),
        "缺少 web_trans 字段，顶层键: {:?}",
        body.as_object()
            .map(|o| o.keys().cloned().collect::<Vec<_>>())
    );
    assert!(body.get("simple").is_some(), "缺少 simple 字段");
}

/// 联想接口 suggest：实测可用，返回 XML。
#[tokio::test]
async fn youdao_suggest_returns_xml() {
    let resp = client()
        .get("https://dict.youdao.com/suggest")
        .query(&[("q", "hello"), ("le", "en"), ("num", "1")])
        .send()
        .await
        .expect("请求有道 suggest 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let text = resp.text().await.expect("读取响应失败");
    assert!(
        text.trim_start().starts_with("<suggest>"),
        "响应不是预期的 XML: {}",
        snippet(&text, 120)
    );
    assert!(
        text.contains("hello"),
        "响应中不含查询词: {}",
        snippet(&text, 200)
    );
}

/// 旧整句接口 translate：已失效，302 跳转（文档记录为跳转首页，实测跳到 error.html）。
#[tokio::test]
async fn youdao_legacy_translate_redirects() {
    let resp = client_builder()
        .redirect(Policy::none())
        .build()
        .expect("构建 HTTP 客户端失败")
        .get("https://fanyi.youdao.com/translate")
        .query(&[("doctype", "json"), ("type", "AUTO"), ("i", "hello world")])
        .send()
        .await
        .expect("请求有道 translate 失败");

    assert_eq!(resp.status(), StatusCode::FOUND);
    let location = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(
        location.contains("fanyi.youdao.com"),
        "异常的跳转地址: {location:?}"
    );
}

// ---------------------------------------------------------------------------
// Bing 翻译（文档 3.4）
// ---------------------------------------------------------------------------

/// 旧取 token 端点：已失效（404）。
#[tokio::test]
async fn bing_edge_auth_endpoint_is_gone() {
    let resp = client()
        .get("https://edge.microsoft.com/translate/auth")
        .send()
        .await
        .expect("请求 Bing auth 失败");

    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// 翻译接口：无 token 时返回 401，错误码 401001。
#[tokio::test]
async fn bing_translate_without_token_is_unauthorized() {
    let resp = client()
        .post("https://api-edge.cognitive.microsofttranslator.com/translate")
        .query(&[("api-version", "3.0"), ("from", "en"), ("to", "zh-Hans")])
        .json(&json!([{ "Text": "hello world" }]))
        .send()
        .await
        .expect("请求 Bing translate 失败");

    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let body: Value = resp.json().await.expect("应返回 JSON 错误体");
    assert_eq!(
        body["error"]["code"].as_i64(),
        Some(401001),
        "错误码不符: {body}"
    );
}

// ---------------------------------------------------------------------------
// DeepL（文档 3.5）
// ---------------------------------------------------------------------------

/// 网页可达（301 跳转）。免登录 JSON-RPC 端点需页面生成的 LMT token，暂未接入。
#[tokio::test]
async fn deepl_home_is_reachable() {
    let resp = client_builder()
        .redirect(Policy::none())
        .build()
        .expect("构建 HTTP 客户端失败")
        .get("https://www.deepl.com/")
        .send()
        .await
        .expect("请求 DeepL 首页失败");

    assert!(
        resp.status().is_redirection(),
        "预期 3xx 跳转，实际 {}",
        resp.status()
    );
}

// ---------------------------------------------------------------------------
// 腾讯 TranSmart（文档 3.6）
// ---------------------------------------------------------------------------

/// 免登录端点：文档记录当前网络不可达（curl Schannel TLS 握手失败）。
/// 换网络环境后去掉 `#[ignore]` 复测。
#[ignore = "当前网络环境不可达，见 docs/接口文档.md 3.6"]
#[tokio::test]
async fn tencent_transmart_auto_translation() {
    let resp = client()
        .post("https://transmart.qq.com/api/imt")
        .header("Referer", "https://transmart.qq.com/zh-CN/index")
        .json(&json!({
            "header": {
                "fn": "auto_translation",
                "client_key": "browser-chrome-120.0.0-Windows_10-00000000000000000000000000000000"
            },
            "type": "plain",
            "model_category": "normal",
            "source": { "lang": "en", "text_list": ["hello world"] },
            "target": { "lang": "zh" }
        }))
        .send()
        .await
        .expect("请求腾讯 TranSmart 失败");

    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = resp.json().await.expect("应返回 JSON");
    assert!(
        body.to_string().contains("你好"),
        "翻译结果不符合预期: {body}"
    );
}

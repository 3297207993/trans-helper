//! 通过统一的 `Translator` trait 调用各翻译引擎的集成测试。
//!
//! 需要外网与本地代理（`HTTP_PROXY` / `HTTPS_PROXY`），运行：
//! `cargo test --test translator -- --nocapture`

use trans_helper::{
    BingTranslator, DeepLOneshot, GoogleClients5, GoogleGtx, Lang, Translator, YoudaoWeb,
};

#[tokio::test]
async fn google_clients5_translates_via_trait() {
    let engine = GoogleClients5::default();
    assert_eq!(engine.name(), "google-clients5");

    let zh = engine
        .translate("hello world", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("英译中失败");
    assert!(zh.contains("你好"), "英译中结果不符合预期: {zh:?}");

    let en = engine
        .translate("你好世界", Some(Lang::ZhHans), Lang::En)
        .await
        .expect("中译英失败");
    assert!(
        en.to_lowercase().contains("hello"),
        "中译英结果不符合预期: {en:?}"
    );
}

/// 简繁中文必须在实现内部映射为不同的 Google 代码，而不是都落到同一个 `zh`。
#[tokio::test]
async fn chinese_variants_map_to_distinct_codes() {
    let engine = GoogleClients5::default();

    let hans = engine
        .translate("computer", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("英译简失败");
    let hant = engine
        .translate("computer", Some(Lang::En), Lang::ZhHant)
        .await
        .expect("英译繁失败");

    println!("zh-Hans => {hans} / zh-Hant => {hant}");
    assert!(hans.contains("电脑"), "简体译文不符合预期: {hans:?}");
    assert!(hant.contains("電腦"), "繁体译文不符合预期: {hant:?}");
}

#[tokio::test]
async fn google_gtx_translates_via_trait() {
    let engine = GoogleGtx::default();
    assert_eq!(engine.name(), "google-gtx");

    let zh = engine
        .translate("hello world", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("英译中失败");
    assert!(zh.contains("你好"), "英译中结果不符合预期: {zh:?}");
}

#[tokio::test]
async fn google_gtx_joins_multiple_segments() {
    let engine = GoogleGtx::default();
    let zh = engine
        .translate("Hello world. How are you?", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("请求失败");

    println!("gtx 多句译文: {zh}");
    assert!(zh.contains("你好世界"), "缺少第一句译文: {zh:?}");
    assert!(zh.contains("你好吗"), "缺少第二句译文: {zh:?}");
}

#[tokio::test]
async fn google_engines_support_auto_source_detection() {
    let engines: [&dyn Translator; 2] = [&GoogleClients5::default(), &GoogleGtx::default()];
    for engine in engines {
        let zh = engine
            .translate("hello world", None, Lang::ZhHans)
            .await
            .unwrap_or_else(|e| panic!("{} 自动检测源语言失败: {e}", engine.name()));
        assert!(
            zh.contains("你好"),
            "{} 自动检测源语言结果不符合预期: {zh:?}",
            engine.name()
        );
    }
}

#[test]
fn google_engines_report_supported_languages() {
    let engines: [&dyn Translator; 2] = [&GoogleClients5::default(), &GoogleGtx::default()];
    for engine in engines {
        assert_eq!(engine.supported_languages(), Lang::ALL, "{}", engine.name());
        assert!(engine.supported_languages().contains(&Lang::ZhHans));
        assert!(engine.supported_languages().contains(&Lang::ZhHant));
    }
}

#[tokio::test]
async fn engines_can_be_used_as_dyn_translator() {
    let engines: Vec<Box<dyn Translator>> = vec![
        Box::new(GoogleClients5::default()),
        Box::new(GoogleGtx::default()),
    ];

    for engine in engines {
        let out = engine
            .translate("good morning", Some(Lang::En), Lang::ZhHans)
            .await
            .unwrap_or_else(|e| panic!("{} 调用失败: {e}", engine.name()));
        println!("{} => {out}", engine.name());
        assert!(!out.trim().is_empty(), "{} 返回了空译文", engine.name());
    }
}

#[tokio::test]
async fn youdao_translates_via_trait() {
    let engine = YoudaoWeb::default();
    assert_eq!(engine.name(), "youdao-web");

    let zh = engine
        .translate("hello world", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("有道英译中失败");
    assert!(zh.contains("你好"), "有道英译中结果不符合预期: {zh:?}");

    let en = engine
        .translate("你好世界", None, Lang::En)
        .await
        .expect("有道中译英失败");
    assert!(
        en.to_lowercase().contains("hello"),
        "有道中译英结果不符合预期: {en:?}"
    );

    let hant = engine
        .translate("computer", Some(Lang::En), Lang::ZhHant)
        .await
        .expect("有道英译繁失败");
    assert!(hant.contains("電腦"), "有道英译繁结果不符合预期: {hant:?}");
}

#[tokio::test]
async fn bing_translates_via_trait() {
    let engine = BingTranslator::default();
    assert_eq!(engine.name(), "bing-web");

    let zh = engine
        .translate("hello world", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("Bing 英译中失败");
    assert!(zh.contains("你好"), "Bing 英译中结果不符合预期: {zh:?}");

    // 复用缓存的 token，自动检测源语言
    let en = engine
        .translate("你好世界", None, Lang::En)
        .await
        .expect("Bing 自动检测失败");
    assert!(
        en.to_lowercase().contains("hello"),
        "Bing 自动检测结果不符合预期: {en:?}"
    );
}

#[tokio::test]
async fn deepl_translates_via_trait() {
    let engine = DeepLOneshot::default();
    assert_eq!(engine.name(), "deepl-oneshot");

    let zh = engine
        .translate("hello world", Some(Lang::En), Lang::ZhHans)
        .await
        .expect("DeepL 英译中失败");
    assert!(zh.contains("你好"), "DeepL 英译中结果不符合预期: {zh:?}");

    let hant = engine
        .translate("computer", Some(Lang::En), Lang::ZhHant)
        .await
        .expect("DeepL 英译繁失败");
    assert!(
        hant.contains("電腦"),
        "DeepL 英译繁结果不符合预期: {hant:?}"
    );

    let en = engine
        .translate("你好世界", None, Lang::En)
        .await
        .expect("DeepL 自动检测失败");
    assert!(
        en.to_lowercase().contains("hello"),
        "DeepL 自动检测结果不符合预期: {en:?}"
    );
}

#[test]
fn new_engines_report_supported_languages() {
    let youdao = YoudaoWeb::default();
    assert!(youdao.supported_languages().contains(&Lang::ZhHant));
    assert!(!youdao.supported_languages().contains(&Lang::Pl));
    assert!(!youdao.supported_languages().contains(&Lang::Tr));

    let bing = BingTranslator::default();
    assert_eq!(bing.supported_languages(), Lang::ALL);

    let deepl = DeepLOneshot::default();
    assert!(deepl.supported_languages().contains(&Lang::ZhHant));
    assert!(!deepl.supported_languages().contains(&Lang::Th));
}

#[tokio::test]
async fn unsupported_languages_fail_before_request() {
    // 指向一个不可用的本地代理：如果实现真的发了请求，测试会因连接失败而报错。
    let unreachable = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:9").expect("构造代理失败"))
        .build()
        .expect("构建客户端失败");

    let youdao = YoudaoWeb::new(unreachable.clone());
    assert!(matches!(
        youdao.translate("hello", None, Lang::Pl).await,
        Err(trans_helper::TranslateError::UnsupportedLanguage { .. })
    ));

    let deepl = DeepLOneshot::new(unreachable.clone());
    assert!(matches!(
        deepl.translate("hello", None, Lang::Th).await,
        Err(trans_helper::TranslateError::UnsupportedLanguage { .. })
    ));
    assert!(matches!(
        deepl.translate("hello", Some(Lang::Th), Lang::En).await,
        Err(trans_helper::TranslateError::UnsupportedLanguage { .. })
    ));
}

#[tokio::test]
async fn empty_text_short_circuits_without_request() {
    // 指向一个不可用的本地代理：如果实现真的发了请求，测试会因连接失败而报错。
    let unreachable = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:9").expect("构造代理失败"))
        .build()
        .expect("构建客户端失败");

    let engines: [&dyn Translator; 5] = [
        &GoogleClients5::new(unreachable.clone()),
        &GoogleGtx::new(unreachable.clone()),
        &YoudaoWeb::new(unreachable.clone()),
        &BingTranslator::new(unreachable.clone()),
        &DeepLOneshot::new(unreachable),
    ];
    for engine in engines {
        let out = engine
            .translate("", Some(Lang::En), Lang::ZhHans)
            .await
            .unwrap_or_else(|e| panic!("{} 对空文本不应发起请求: {e}", engine.name()));
        assert_eq!(out, "", "{} 对空文本应返回空字符串", engine.name());
    }
}

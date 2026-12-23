//! 通过统一的 `Translator` trait 调用各翻译引擎的集成测试。
//!
//! 需要外网与本地代理（`HTTP_PROXY` / `HTTPS_PROXY`），运行：
//! `cargo test --test translator -- --nocapture`

use trans_helper::{GoogleClients5, GoogleGtx, Translator};

#[tokio::test]
async fn google_clients5_translates_via_trait() {
    let engine = GoogleClients5::default();
    assert_eq!(engine.name(), "google-clients5");

    let zh = engine
        .translate("hello world", "en", "zh-CN")
        .await
        .expect("英译中失败");
    assert!(zh.contains("你好"), "英译中结果不符合预期: {zh:?}");

    let en = engine
        .translate("你好世界", "zh-CN", "en")
        .await
        .expect("中译英失败");
    assert!(
        en.to_lowercase().contains("hello"),
        "中译英结果不符合预期: {en:?}"
    );
}

#[tokio::test]
async fn google_gtx_translates_via_trait() {
    let engine = GoogleGtx::default();
    assert_eq!(engine.name(), "google-gtx");

    let zh = engine
        .translate("hello world", "en", "zh-CN")
        .await
        .expect("英译中失败");
    assert!(zh.contains("你好"), "英译中结果不符合预期: {zh:?}");
}

#[tokio::test]
async fn google_gtx_joins_multiple_segments() {
    let engine = GoogleGtx::default();
    let zh = engine
        .translate("Hello world. How are you?", "en", "zh-CN")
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
            .translate("hello world", "auto", "zh-CN")
            .await
            .unwrap_or_else(|e| panic!("{} 自动检测源语言失败: {e}", engine.name()));
        assert!(
            zh.contains("你好"),
            "{} 自动检测源语言结果不符合预期: {zh:?}",
            engine.name()
        );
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
            .translate("good morning", "en", "zh-CN")
            .await
            .unwrap_or_else(|e| panic!("{} 调用失败: {e}", engine.name()));
        println!("{} => {out}", engine.name());
        assert!(!out.trim().is_empty(), "{} 返回了空译文", engine.name());
    }
}

#[tokio::test]
async fn empty_text_short_circuits_without_request() {
    // 指向一个不可用的本地代理：如果实现真的发了请求，测试会因连接失败而报错。
    let unreachable = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:9").expect("构造代理失败"))
        .build()
        .expect("构建客户端失败");

    let engines: [&dyn Translator; 2] = [
        &GoogleClients5::new(unreachable.clone()),
        &GoogleGtx::new(unreachable),
    ];
    for engine in engines {
        let out = engine
            .translate("", "en", "zh-CN")
            .await
            .unwrap_or_else(|e| panic!("{} 对空文本不应发起请求: {e}", engine.name()));
        assert_eq!(out, "", "{} 对空文本应返回空字符串", engine.name());
    }
}

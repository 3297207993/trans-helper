//! 构建脚本：在 Windows 上把 `assets/icon.ico` 嵌入可执行文件资源。

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // 图标资源缺失时放行构建，便于先运行 `cargo run --example generate_icon` 生成资源。
    if !Path::new("assets/icon.ico").exists() {
        println!(
            "cargo:warning=缺少 assets/icon.ico，请先运行 `cargo run --example generate_icon`"
        );
        return;
    }

    embed_resource::compile("assets/icon.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("编译图标资源失败");
}

//! 重新生成应用图标资源：`cargo run --example generate_icon`。
//!
//! 输出：
//! - `assets/icon.png`：窗体图标，运行时由主程序内嵌加载；
//! - `assets/icon.ico`：Windows 可执行文件图标，由 `build.rs` 嵌入。

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use trans_helper::icon;

/// PNG 图标的边长。
const PNG_SIZE: u32 = 256;
/// ICO 中包含的各档尺寸；不大于 64 的档位用 BMP 存储以兼容更多场景，更大的用 PNG 压缩。
const ICO_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    fs::create_dir_all(&assets)?;

    let png_path = assets.join("icon.png");
    let rgba = icon::render(PNG_SIZE);
    image::save_buffer(
        &png_path,
        &rgba,
        PNG_SIZE,
        PNG_SIZE,
        image::ExtendedColorType::Rgba8,
    )?;

    let ico_path = assets.join("icon.ico");
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &size in ICO_SIZES {
        let image = ico::IconImage::from_rgba_data(size, size, icon::render(size));
        let entry = if size <= 64 {
            ico::IconDirEntry::encode_as_bmp(&image)?
        } else {
            ico::IconDirEntry::encode_as_png(&image)?
        };
        dir.add_entry(entry);
    }
    dir.write(BufWriter::new(File::create(&ico_path)?))?;

    println!("已生成 {}", png_path.display());
    println!("已生成 {}", ico_path.display());
    Ok(())
}

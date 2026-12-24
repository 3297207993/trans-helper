//! 划词取词：优先用各平台的无障碍接口读取选中文本，失败时回退到剪贴板（模拟 Ctrl+C）。
//!
//! 三个平台各有一套原生无障碍接口，这里用 [`SelectionProvider`] 统一：
//! - Windows：UI Automation（[`windows`] 子模块，依赖 `uiautomation`）
//! - macOS：Accessibility API（[`macos`] 子模块，依赖 `axuielement`）
//! - Linux：AT-SPI2（[`linux`] 子模块，依赖 `atspi`）
//!
//! 无障碍取词不经过剪贴板、不模拟按键，通常十几到几十毫秒；覆盖不到的应用
//! （部分 Qt / Java / 自绘控件、未开启无障碍的 Linux 应用等）再由剪贴板兜底。

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// 屏幕坐标，单位与 `monio` 报告的一致（Windows 为物理像素，macOS 为点数，Linux 为像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPoint {
    pub x: f64,
    pub y: f64,
}

/// 无障碍取词的统一接口：每个平台实现一个。
pub trait SelectionProvider: Send + Sync {
    /// 平台接口名，用于错误提示（如 `"UI Automation"`）。
    fn platform(&self) -> &'static str;

    /// 读取 `point` 处（通常是鼠标松开的位置）控件的选中文本。
    ///
    /// 没有选区、控件不支持无障碍文本接口或权限不足时返回 `Err`，
    /// 由 [`selected_text`] 决定是否回退到剪贴板取词。
    fn selected_text(&self, point: ScreenPoint) -> Result<String, String>;
}

/// 当前平台的无障碍取词实现。
pub fn platform_provider() -> Box<dyn SelectionProvider> {
    #[cfg(windows)]
    {
        Box::new(windows::UiaProvider)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::AxProvider)
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::AtspiProvider)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        Box::new(UnsupportedProvider)
    }
}

/// 没有无障碍实现的平台的占位实现，直接走剪贴板兜底。
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
struct UnsupportedProvider;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl SelectionProvider for UnsupportedProvider {
    fn platform(&self) -> &'static str {
        "当前平台"
    }

    fn selected_text(&self, _point: ScreenPoint) -> Result<String, String> {
        Err("当前平台没有无障碍取词实现".to_owned())
    }
}

/// 取词入口：无障碍接口拿不到文本时回退到模拟 Ctrl+C 的剪贴板方案。
pub fn selected_text(x: f64, y: f64) -> Result<String, String> {
    capture_with(&*platform_provider(), ScreenPoint { x, y }, || {
        get_selected_text::get_selected_text().map_err(|e| e.to_string())
    })
}

/// 取词策略：无障碍优先，返回空文本或出错时调用 `clipboard` 兜底。
fn capture_with(
    provider: &dyn SelectionProvider,
    point: ScreenPoint,
    clipboard: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let accessibility_err = match provider.selected_text(point) {
        Ok(text) if !text.trim().is_empty() => return Ok(text),
        Ok(_) => "无障碍接口没有返回文本".to_owned(),
        Err(err) => err,
    };

    clipboard().map_err(|err| {
        format!(
            "{}无障碍取词失败（{accessibility_err}）；剪贴板兜底也失败（{err}）",
            provider.platform()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockProvider(Result<&'static str, &'static str>);

    impl SelectionProvider for MockProvider {
        fn platform(&self) -> &'static str {
            "Mock"
        }

        fn selected_text(&self, _point: ScreenPoint) -> Result<String, String> {
            self.0.map(str::to_owned).map_err(str::to_owned)
        }
    }

    fn point() -> ScreenPoint {
        ScreenPoint { x: 10.0, y: 20.0 }
    }

    #[test]
    fn uses_accessibility_text_without_touching_clipboard() {
        let provider = MockProvider(Ok("hello"));
        let result = capture_with(&provider, point(), || {
            panic!("无障碍取词成功时不应回退到剪贴板");
        });
        assert_eq!(result.as_deref(), Ok("hello"));
    }

    #[test]
    fn empty_accessibility_text_falls_back_to_clipboard() {
        let provider = MockProvider(Ok("   "));
        let result = capture_with(&provider, point(), || Ok("from clipboard".to_owned()));
        assert_eq!(result.as_deref(), Ok("from clipboard"));
    }

    #[test]
    fn accessibility_error_falls_back_to_clipboard() {
        let provider = MockProvider(Err("控件不支持"));
        let result = capture_with(&provider, point(), || Ok("from clipboard".to_owned()));
        assert_eq!(result.as_deref(), Ok("from clipboard"));
    }

    #[test]
    fn both_failing_reports_both_reasons() {
        let provider = MockProvider(Err("控件不支持"));
        let err = capture_with(&provider, point(), || Err("剪贴板被占用".to_owned())).unwrap_err();
        assert!(err.contains("Mock无障碍取词失败（控件不支持）"), "{err}");
        assert!(err.contains("剪贴板兜底也失败（剪贴板被占用）"), "{err}");
    }
}

//! macOS：Accessibility API（`AXUIElement`）取词。

use axuielement::ax_attribute::{AX_ROLE_ATTRIBUTE, AX_SELECTED_TEXT_ATTRIBUTE};
use axuielement::prelude::*;

use super::{ScreenPoint, SelectionProvider};

pub(super) struct AxProvider;

impl SelectionProvider for AxProvider {
    fn platform(&self) -> &'static str {
        "Accessibility API"
    }

    fn selected_text(&self, point: ScreenPoint) -> Result<String, String> {
        if !is_process_trusted() {
            return Err("未获得「辅助功能」权限".to_owned());
        }
        let system = system_wide().ok_or_else(|| "无法创建系统级辅助功能对象".to_owned())?;

        // 1) 光标下的元素：鼠标刚松开，光标仍在选区附近
        if let Ok(Some(element)) = system.element_at_position(point.x as f32, point.y as f32)
            && let Some(text) = selection_from_element(&element)
        {
            return Ok(text);
        }

        // 2) 当前拥有焦点的控件：松开鼠标时源应用仍是前台
        let focused = system
            .focused_ui_element()
            .map_err(|e| format!("读取焦点控件失败：{e}"))?;
        focused
            .and_then(|element| selection_from_element(&element))
            .ok_or_else(|| "当前控件不支持 Accessibility 文本选区".to_owned())
    }
}

/// 读取元素的选中文本（`AXSelectedText`）；密码框等返回 `None`。
fn selection_from_element(element: &AXUIElement) -> Option<String> {
    if let Ok(Some(role)) = element.string_attribute(AX_ROLE_ATTRIBUTE)
        && role == "AXSecureTextField"
    {
        return None;
    }
    match element.string_attribute(AX_SELECTED_TEXT_ATTRIBUTE) {
        Ok(Some(text)) if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

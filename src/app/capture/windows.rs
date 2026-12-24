//! Windows：UI Automation（`TextPattern`）取词。

use uiautomation::patterns::UITextPattern;
use uiautomation::types::Point;
use uiautomation::{UIAutomation, UIElement, UITreeWalker};

use super::{ScreenPoint, SelectionProvider};

/// 从命中元素沿父链向上查找 `TextPattern` 的最大层数。
/// 很多控件（如网页里的文本片段）本身不实现 `TextPattern`，要往上找到文档级元素。
const MAX_PARENT_HOPS: usize = 8;

pub(super) struct UiaProvider;

impl SelectionProvider for UiaProvider {
    fn platform(&self) -> &'static str {
        "UI Automation"
    }

    fn selected_text(&self, point: ScreenPoint) -> Result<String, String> {
        let automation = UIAutomation::new().map_err(|e| format!("初始化失败：{e}"))?;
        let walker = automation
            .get_control_view_walker()
            .map_err(|e| format!("获取控件视图遍历器失败：{e}"))?;

        // 1) 光标所在元素：鼠标刚松开，光标仍在选区附近
        let at_point = automation
            .element_from_point(Point::new(point.x.round() as i32, point.y.round() as i32));
        if let Ok(element) = at_point
            && let Some(text) = selection_from_element(&walker, &element)
        {
            return Ok(text);
        }

        // 2) 当前拥有焦点的控件：松开鼠标时源应用仍是前台
        let focused = automation
            .get_focused_element()
            .map_err(|e| format!("获取焦点控件失败：{e}"))?;
        selection_from_element(&walker, &focused)
            .ok_or_else(|| "当前控件不支持 UI Automation 文本选区".to_owned())
    }
}

/// 读取元素上的选中文本：沿父链最多找 `MAX_PARENT_HOPS` 层，直到找到支持 `TextPattern` 的元素。
fn selection_from_element(walker: &UITreeWalker, element: &UIElement) -> Option<String> {
    let mut current = element.clone();
    for _ in 0..=MAX_PARENT_HOPS {
        // 密码框绝不取词
        if current.is_password().unwrap_or(false) {
            return None;
        }

        if let Ok(pattern) = current.get_pattern::<UITextPattern>()
            && let Ok(ranges) = pattern.get_selection()
        {
            let mut text = String::new();
            for range in ranges {
                if let Ok(part) = range.get_text(-1) {
                    text.push_str(&part);
                }
            }
            let text = text.trim();
            if text.is_empty() {
                // 找到 TextPattern 但当前没有选区，无需再往上找
                return None;
            }
            return Some(text.to_owned());
        }

        match walker.get_parent(&current) {
            Ok(parent) => current = parent,
            Err(_) => break,
        }
    }
    None
}

//! Windows：UI Automation（`TextPattern`）取词。

use std::cell::RefCell;

use uiautomation::patterns::UITextPattern;
use uiautomation::types::Point;
use uiautomation::{UIAutomation, UIElement, UITreeWalker};

use super::{ScreenPoint, SelectionProvider};

/// 从命中元素沿父链向上查找 `TextPattern` 的最大层数。
/// 很多控件（如网页里的文本片段）本身不实现 `TextPattern`，要往上找到文档级元素。
const MAX_PARENT_HOPS: usize = 8;

thread_local! {
    /// 每个取词线程复用一个 UIA 客户端，避免每次划词都重新创建 COM 实例。
    /// 取词运行在 tokio 的阻塞线程池上，线程会被复用。
    static AUTOMATION: RefCell<Option<UIAutomation>> = const { RefCell::new(None) };
}

pub(super) struct UiaProvider;

impl SelectionProvider for UiaProvider {
    fn platform(&self) -> &'static str {
        "UI Automation"
    }

    fn selected_text(&self, point: ScreenPoint) -> Result<String, String> {
        with_automation(|automation| {
            // 1) 当前拥有焦点的控件：松开鼠标时源应用仍是前台，通常只查元素本身就能拿到选区
            if let Ok(focused) = automation.get_focused_element()
                && let Some(text) = selection_from(&focused, None)
            {
                return Ok(text);
            }

            // 2) 光标所在元素：焦点控件不支持 TextPattern 或没有选区时，再按松开位置命中，
            //    并沿父链向上找到支持 TextPattern 的文档级元素
            let walker = automation
                .get_control_view_walker()
                .map_err(|e| format!("获取控件视图遍历器失败：{e}"))?;
            let at_point = automation
                .element_from_point(Point::new(point.x.round() as i32, point.y.round() as i32))
                .map_err(|e| format!("按光标位置获取控件失败：{e}"))?;
            selection_from(&at_point, Some(&walker))
                .ok_or_else(|| "当前控件不支持 UI Automation 文本选区".to_owned())
        })
    }
}

/// 取出（必要时初始化）当前线程的 UIA 客户端并执行 `f`。
fn with_automation<T>(f: impl FnOnce(&UIAutomation) -> Result<T, String>) -> Result<T, String> {
    AUTOMATION.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            let automation = UIAutomation::new().map_err(|e| format!("初始化失败：{e}"))?;
            *slot = Some(automation);
        }
        match (*slot).as_ref() {
            Some(automation) => f(automation),
            None => Err("初始化失败".to_owned()),
        }
    })
}

/// 读取元素上的选中文本。
///
/// `walker` 为 `None` 时只看元素本身；否则沿父链最多向上找 `MAX_PARENT_HOPS` 层，
/// 直到找到支持 `TextPattern` 的元素（找到后无论有没有选区都不再往上找）。
/// 密码框直接返回 `None`。
fn selection_from(element: &UIElement, walker: Option<&UITreeWalker>) -> Option<String> {
    let mut current = element.clone();
    for hop in 0..=MAX_PARENT_HOPS {
        if current.is_password().unwrap_or(false) {
            return None;
        }

        if let Ok(pattern) = current.get_pattern::<UITextPattern>() {
            let ranges = pattern.get_selection().ok()?;
            let mut text = String::new();
            for range in ranges {
                if let Ok(part) = range.get_text(-1) {
                    text.push_str(&part);
                }
            }
            let text = text.trim();
            return (!text.is_empty()).then(|| text.to_owned());
        }

        let walker = walker?;
        if hop == MAX_PARENT_HOPS {
            break;
        }
        match walker.get_parent(&current) {
            Ok(parent) => current = parent,
            Err(_) => break,
        }
    }
    None
}

//! Linux：AT-SPI2 无障碍取词（经 D-Bus）。
//!
//! 无 `AccessibilityConnection::new()` 连上无障碍总线后，遍历注册表里的每个应用，
//! 在其顶层窗口上按屏幕坐标命中元素，再读取实现 `Text` 接口的对象的当前选区。
//! 命中的元素本身可能不实现 `Text` 接口（例如文本节点在父容器上），所以会沿父链向上再试几层。

use atspi::connection::AccessibilityConnection;
use atspi::proxy::accessible::ObjectRefExt;
use atspi::proxy::component::ComponentProxy;
use atspi::proxy::proxy_ext::ProxyExt;
use atspi::zbus::names::BusName;
use atspi::zbus::proxy::CacheProperties;
use atspi::{CoordType, ObjectRefOwned};

use super::{ScreenPoint, SelectionProvider};

/// 命中的元素沿父链向上查找的最大层数。
const MAX_PARENT_HOPS: usize = 3;

pub(super) struct AtspiProvider;

impl SelectionProvider for AtspiProvider {
    fn platform(&self) -> &'static str {
        "AT-SPI"
    }

    fn selected_text(&self, point: ScreenPoint) -> Result<String, String> {
        // atspi 是基于 zbus 的异步 API；取词运行在 tokio 的阻塞线程上，这里直接阻塞等待
        let handle = tokio::runtime::Handle::try_current()
            .map_err(|_| "当前线程不在 tokio 运行时中".to_owned())?;
        handle.block_on(selected_text_async(point))
    }
}

async fn selected_text_async(point: ScreenPoint) -> Result<String, String> {
    let connection = AccessibilityConnection::new()
        .await
        .map_err(|e| format!("连接无障碍总线失败：{e}"))?;
    let registry = connection
        .root_accessible_on_registry()
        .await
        .map_err(|e| format!("获取无障碍注册表失败：{e}"))?;
    let apps = registry
        .get_children()
        .await
        .map_err(|e| format!("列举无障碍应用失败：{e}"))?;
    let (x, y) = (point.x.round() as i32, point.y.round() as i32);

    for app in apps {
        if app.is_null() {
            continue;
        }
        // 应用根对象一般不承担命中测试，逐个顶层窗口按屏幕坐标命中
        let Ok(accessible) = app.as_accessible_proxy(connection.connection()).await else {
            continue;
        };
        let windows = accessible.get_children().await.unwrap_or_default();
        for window in windows {
            if window.is_null() {
                continue;
            }
            let Some(component) = component_proxy(&window, connection.connection()).await else {
                continue;
            };
            let Ok(target) = component
                .get_accessible_at_point(x, y, CoordType::Screen)
                .await
            else {
                continue;
            };
            if target.is_null() {
                continue;
            }
            if let Some(text) = read_selection(&target, connection.connection()).await {
                return Ok(text);
            }
        }
    }

    Err("未找到支持无障碍文本选区的控件".to_owned())
}

/// 用同一个对象引用构造 `ComponentProxy`（用于 `GetAccessibleAtPoint`）。
async fn component_proxy<'a>(
    object: &ObjectRefOwned,
    connection: &'a atspi::zbus::Connection,
) -> Option<ComponentProxy<'a>> {
    let name: BusName = object.name()?.clone().into();
    ComponentProxy::builder(connection)
        .destination(name)
        .ok()?
        .path(object.path())
        .ok()?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()
}

/// 读取对象及其父级上的选中文本。
async fn read_selection(
    object: &ObjectRefOwned,
    connection: &atspi::zbus::Connection,
) -> Option<String> {
    let mut current = object.clone();
    for _ in 0..=MAX_PARENT_HOPS {
        let (selected, parent) = {
            let Ok(accessible) = current.as_accessible_proxy(connection).await else {
                break;
            };
            let selected = selected_text_from_accessible(&accessible).await;
            let parent = accessible.parent().await.ok();
            (selected, parent)
        };
        if let Some(text) = selected {
            return Some(text);
        }
        match parent {
            Some(parent) if !parent.is_null() => current = parent,
            _ => break,
        }
    }
    None
}

/// 通过 `Text` 接口读取当前选区文本（第一个选区，多数控件只有一个）。
async fn selected_text_from_accessible(
    accessible: &atspi::proxy::accessible::AccessibleProxy<'_>,
) -> Option<String> {
    let proxies = accessible.proxies().await.ok()?;
    let text = proxies.text().await.ok()?;
    let count = text.get_n_selections().await.ok()?;
    if count <= 0 {
        return None;
    }
    let (start, end) = text.get_selection(0).await.ok()?;
    let selected = text.get_text(start, end).await.ok()?;
    if selected.trim().is_empty() {
        None
    } else {
        Some(selected)
    }
}

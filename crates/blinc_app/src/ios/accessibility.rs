use std::ffi::{CStr, CString, c_char};

use super::IOSRenderContext;
use crate::mobile_accessibility::{SnapshotStamp, decode_action, node_json};
use blinc_layout::accessibility::AccessibilityRole;
use blinc_layout::tree::StableNodeId;

/// Copy the current semantic snapshot. Release it with `blinc_accessibility_free`.
///
/// # Safety
/// `ctx` must be a live iOS context, accessed on the main thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blinc_accessibility_snapshot(ctx: *const IOSRenderContext) -> *mut c_char {
    let Some(ctx) = (unsafe { ctx.as_ref() }) else {
        return std::ptr::null_mut();
    };
    static CACHE: std::sync::Mutex<Option<(usize, SnapshotStamp, CString)>> =
        std::sync::Mutex::new(None);
    let key = ctx as *const IOSRenderContext as usize;
    let now = SnapshotStamp::now();
    if let Ok(cache) = CACHE.lock()
        && let Some((k, stamp, json)) = cache.as_ref()
        && *k == key
        && stamp.is_fresh_at(now)
    {
        return json.clone().into_raw();
    }
    let nodes = ctx
        .render_tree
        .as_ref()
        .map(|tree| tree.accessibility_nodes())
        .unwrap_or_default();
    let nodes: Vec<_> = nodes
        .into_iter()
        .map(|n| {
            let paint = if n.role == AccessibilityRole::TextField {
                let tree = ctx.render_tree.as_ref().unwrap();
                let mut pending: Vec<_> = tree.layout_id(n.id).into_iter().collect();
                let mut color = None;
                while let Some(node) = pending.pop() {
                    if let Some(render) = tree.get_render_node(node)
                        && let blinc_layout::renderer::ElementType::Text(text) =
                            &render.element_type
                        && !text.content.is_empty()
                    {
                        color = Some((text.color, text.font_size));
                        break;
                    }
                    pending.extend(tree.layout().children(node).into_iter().rev());
                }
                color
            } else {
                None
            };
            let mut node = node_json(&n);
            if let Some(mut selection) = n.selection {
                selection.sort_unstable();
                node.insert("selection".into(), serde_json::json!(selection));
            }
            node.insert("foreground".into(), serde_json::json!(paint.map(|p| p.0)));
            node.insert("fontSize".into(), serde_json::json!(paint.map(|p| p.1)));
            node
        })
        .collect();
    let json = CString::new(serde_json::to_string(&nodes).unwrap()).unwrap();
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some((key, now, json.clone()));
    }
    json.into_raw()
}

/// Release a semantic snapshot allocated by Blinc.
///
/// # Safety
/// `snapshot` must be null or an unreleased pointer returned by `blinc_accessibility_snapshot`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blinc_accessibility_free(snapshot: *mut c_char) {
    if !snapshot.is_null() {
        drop(unsafe { CString::from_raw(snapshot) });
    }
}

/// Dispatch an accessibility action: activate, focus, replace value, increment or decrement.
///
/// # Safety
/// Access `ctx` on the main thread. A non-null `value` must point to a UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blinc_accessibility_action(
    ctx: *mut IOSRenderContext,
    id: u64,
    action: u32,
    value: *const c_char,
) -> bool {
    let Some(ctx) = (unsafe { ctx.as_mut() }) else {
        return false;
    };
    crate::mobile_paint::request_full_paint();
    let Some(tree) = ctx.render_tree.as_mut() else {
        return false;
    };
    let argument = if value.is_null() {
        None
    } else {
        match (unsafe { CStr::from_ptr(value) }).to_str() {
            Ok(value) => Some(value),
            Err(_) => return false,
        }
    };
    let Some(action) = decode_action(i64::from(action), argument) else {
        return false;
    };
    let handled = tree.perform_accessibility_action(StableNodeId::from_raw(id), action);
    if handled {
        blinc_layout::request_redraw();
    }
    handled
}

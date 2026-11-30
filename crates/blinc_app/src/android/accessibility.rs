use crate::mobile_accessibility::{SnapshotStamp, decode_action, node_json};
use blinc_core::native_bridge::{NativeResult, native_call};
use blinc_layout::accessibility::{
    AccessibilityAction, AccessibilityLive, AccessibilityNode, AccessibilityRole,
};
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;
use blinc_layout::tree::StableNodeId;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

static ENABLED: AtomicBool = AtomicBool::new(false);
static TOUCH_EXPLORATION: AtomicBool = AtomicBool::new(false);
struct PendingAction {
    id: u64,
    action: AccessibilityAction,
    selection_request: Option<u64>,
}

static PENDING: Mutex<VecDeque<PendingAction>> = Mutex::new(VecDeque::new());
const MAX_PENDING_ACTIONS: usize = 16;

// A panic inside an `extern "system"` function aborts the app, and the queue holds plain data.
fn pending() -> MutexGuard<'static, VecDeque<PendingAction>> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Queue an action from the UI thread; the render thread applies it in `drain`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blinc_BlincNativeBridge_nativeAccessibilityAction(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    id: jni::objects::JString,
    action: jni::sys::jint,
    argument: jni::objects::JString,
) -> jni::sys::jboolean {
    let argument = if argument.is_null() {
        None
    } else {
        match env.get_string(&argument) {
            Ok(argument) => Some(String::from(argument)),
            Err(_) => return 0,
        }
    };
    let Some(action) = decode_action(i64::from(action), argument.as_deref()) else {
        return 0;
    };
    let selection_request = if matches!(action, AccessibilityAction::SetSelection { .. }) {
        argument
            .as_deref()
            .and_then(|argument| serde_json::from_str::<serde_json::Value>(argument).ok())
            .and_then(|argument| argument["selectionRequest"].as_u64())
    } else {
        None
    };
    let Ok(id) = env.get_string(&id) else {
        return 0;
    };
    let Ok(id) = String::from(id).parse::<u64>() else {
        return 0;
    };
    let mut queue = pending();
    if queue.len() >= MAX_PENDING_ACTIONS {
        tracing::warn!(
            "Dropping an accessibility action: {MAX_PENDING_ACTIONS} are already queued"
        );
        return 0;
    }
    queue.push_back(PendingAction {
        id,
        action,
        selection_request,
    });
    crate::mobile_paint::request_full_paint();
    1
}

/// Apply queued actions through the widgets' own handlers, the same ones a tap, the
/// keyboard or the slider's step would reach.
pub(super) fn drain(
    tree: &mut RenderTree,
    router: &mut EventRouter,
    published: &mut Published,
) -> bool {
    let actions = std::mem::take(&mut *pending());
    let mut handled = false;
    for PendingAction {
        id,
        action,
        selection_request,
    } in actions
    {
        let activated = matches!(action, AccessibilityAction::Activate);
        let applied = tree.perform_accessibility_action_with_router(
            router,
            StableNodeId::from_raw(id),
            action,
        );
        handled |= applied;
        if activated && applied {
            published.activated.push(id);
        }
        if let Some(token) = selection_request {
            published.selections.push((token, applied));
        }
    }
    handled
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blinc_BlincNativeBridge_nativeAccessibilityEnabled(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    enabled: jni::sys::jboolean,
    touch_exploration: jni::sys::jboolean,
) {
    ENABLED.store(enabled != 0, Ordering::Relaxed);
    TOUCH_EXPLORATION.store(touch_exploration != 0, Ordering::Relaxed);
    crate::mobile_paint::request_full_paint();
}

#[derive(Default)]
pub(super) struct Published {
    snapshot_json: Option<String>,
    activated: Vec<u64>,
    selections: Vec<(u64, bool)>,
    stamp: SnapshotStamp,
}

fn exposed(n: &AccessibilityNode) -> bool {
    match n.role {
        AccessibilityRole::Button
        | AccessibilityRole::Link
        | AccessibilityRole::Checkbox
        | AccessibilityRole::Switch
        | AccessibilityRole::Radio
        | AccessibilityRole::Tab
        | AccessibilityRole::Slider
        | AccessibilityRole::TextField
        | AccessibilityRole::Heading => true,
        AccessibilityRole::Image => !n.label.is_empty(),
        // Other static text stays out: visible labels would duplicate the controls they name.
        AccessibilityRole::Text => n.live.priority != AccessibilityLive::Off,
        _ => false,
    }
}

/// Publish the virtual views to `BlincAccessibility.kt` while an accessibility service is running.
pub(super) fn synchronize(tree: Option<&RenderTree>, scale: f32, published: &mut Published) {
    if !ENABLED.load(Ordering::Relaxed) {
        published.snapshot_json = None;
        published.activated.clear();
        published.selections.clear();
        return;
    }
    let has_feedback = !published.activated.is_empty() || !published.selections.is_empty();
    let now = SnapshotStamp::now();
    if !has_feedback && published.snapshot_json.is_some() && published.stamp.is_fresh_at(now) {
        return;
    }
    published.stamp = now;
    let nodes: Vec<_> = tree
        .map(RenderTree::accessibility_nodes)
        .unwrap_or_default()
        .iter()
        .filter(|n| exposed(n))
        .map(node_json)
        .collect();
    let mut snapshot = serde_json::json!({ "scale": scale, "nodes": nodes });
    let snapshot_json = snapshot.to_string();
    if !has_feedback && published.snapshot_json.as_ref() == Some(&snapshot_json) {
        return;
    }
    // Acknowledge handled activations even when the final checked state is unchanged.
    let clicks: Vec<String> = published.activated.iter().map(u64::to_string).collect();
    snapshot["clicks"] = serde_json::json!(clicks);
    snapshot["selections"] = serde_json::json!(published.selections);
    let message = snapshot.to_string();
    let result: NativeResult<()> = native_call("accessibility", "sync", (message.as_str(),));
    if result.is_ok() {
        published.snapshot_json = Some(snapshot_json);
        published.activated.clear();
        published.selections.clear();
    }
}

/// Forward a touch-exploration hover in logical pixels, or `None` when it ends.
/// Returns false unless touch exploration is on, leaving the event to normal input.
pub(super) fn hover(point: Option<(f32, f32)>) -> bool {
    if !ENABLED.load(Ordering::Relaxed) || !TOUCH_EXPLORATION.load(Ordering::Relaxed) {
        return false;
    }
    let value = match point {
        Some((x, y)) => serde_json::json!({ "x": x, "y": y }),
        None => serde_json::Value::Null,
    };
    let _: NativeResult<()> = native_call("accessibility", "hover", (value.to_string().as_str(),));
    true
}

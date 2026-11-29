use blinc_core::native_bridge::{NativeResult, native_call};
use blinc_layout::accessibility::{AccessibilityAction, AccessibilityLive, AccessibilityRole};
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;
use blinc_layout::tree::StableNodeId;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<VecDeque<(u64, AccessibilityAction)>> = Mutex::new(VecDeque::new());

/// Queue an action from the UI thread; the render thread applies it in `drain`.
/// Action codes match the iOS bridge: 0 activate, 1 focus, 3 increment, 4 decrement.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blinc_BlincNativeBridge_nativeAccessibilityAction(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    id: jni::objects::JString,
    action: jni::sys::jint,
) -> jni::sys::jboolean {
    let Some(action) = crate::mobile_accessibility::decode_action(i64::from(action)) else {
        return 0;
    };
    let Ok(id) = env.get_string(&id) else {
        return 0;
    };
    let Ok(id) = String::from(id).parse::<u64>() else {
        return 0;
    };
    let mut queue = PENDING.lock().unwrap();
    if queue.len() >= 16 {
        return 0;
    }
    queue.push_back((id, action));
    crate::mobile_paint::request_full_paint();
    1
}

/// Apply queued actions through the widgets' own handlers: activation reaches the same
/// pointer handlers as a tap, focusing a text field taps it and so opens the keyboard
/// through the IME sync, and adjustment uses the slider's step.
pub(super) fn drain(
    tree: &mut RenderTree,
    router: &mut EventRouter,
    published: &mut Published,
) -> bool {
    let actions = std::mem::take(&mut *PENDING.lock().unwrap());
    let mut handled = false;
    for (id, action) in actions {
        let activated = matches!(action, AccessibilityAction::Activate);
        if tree.perform_accessibility_action_with_router(router, StableNodeId::from_raw(id), action)
        {
            handled = true;
            if activated {
                published.clicks.push(id.to_string());
            }
        }
    }
    handled
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blinc_BlincNativeBridge_nativeAccessibilityEnabled(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    enabled: jni::sys::jboolean,
) {
    ENABLED.store(enabled != 0, Ordering::Relaxed);
    crate::mobile_paint::request_full_paint();
}

#[derive(Default)]
pub(super) struct Published {
    snapshot: Option<String>,
    clicks: Vec<String>,
    generation: u64,
    at: u64,
}

/// Publish the virtual views to `BlincAccessibility.kt` while an accessibility service is running.
pub(super) fn synchronize(tree: Option<&RenderTree>, scale: f32, published: &mut Published) {
    if !ENABLED.load(Ordering::Relaxed) {
        published.snapshot = None;
        published.clicks.clear();
        return;
    }
    // Same budget as the iOS snapshot: walking the semantic tree is the costliest idle-frame step.
    const MAX_AGE_MS: u64 = 500;
    let generation = crate::mobile_paint::paint_generation();
    let now = blinc_layout::prelude::elapsed_ms();
    if published.clicks.is_empty()
        && published.snapshot.is_some()
        && published.generation == generation
        && now.saturating_sub(published.at) < MAX_AGE_MS
    {
        return;
    }
    published.generation = generation;
    published.at = now;
    let nodes: Vec<_> = tree
        .map(RenderTree::accessibility_nodes)
        .unwrap_or_default()
        .into_iter()
        // Static text stays out for now: visible labels would duplicate the controls they name.
        .filter(|n| match n.role {
            AccessibilityRole::Button
            | AccessibilityRole::Checkbox
            | AccessibilityRole::Slider
            | AccessibilityRole::TextField => true,
            AccessibilityRole::Text => n.live.priority != AccessibilityLive::Off,
            _ => false,
        })
        .map(|n| {
            serde_json::json!({
                "id": n.id.to_raw().to_string(), "label": n.label,
                "x": n.bounds.x, "y": n.bounds.y, "width": n.bounds.width, "height": n.bounds.height,
                "disabled": n.disabled, "role": n.role.as_str(), "checked": n.checked,
                "activatable": n.actions.supports(&AccessibilityAction::Activate),
                "value": n.value,
                "range": n.range.map(|r| serde_json::json!({ "min": r.min, "max": r.max, "value": r.value })),
                "increment": n.actions.supports(&AccessibilityAction::Increment),
                "decrement": n.actions.supports(&AccessibilityAction::Decrement),
                "focusable": n.actions.supports(&AccessibilityAction::Focus),
                "focused": n.focused, "placeholder": n.placeholder, "secure": n.secure,
                "selection": n.selection,
                // View.ACCESSIBILITY_LIVE_REGION_NONE, _POLITE and _ASSERTIVE.
                "live": match n.live.priority {
                    AccessibilityLive::Off => 0,
                    AccessibilityLive::Polite => 1,
                    AccessibilityLive::Assertive => 2,
                },
            })
        })
        .collect();
    let mut snapshot = serde_json::json!({ "scale": scale, "nodes": nodes });
    let value = snapshot.to_string();
    if published.clicks.is_empty() && published.snapshot.as_ref() == Some(&value) {
        return;
    }
    // Acknowledge handled activations even when the final checked state is unchanged.
    snapshot["clicks"] = serde_json::json!(published.clicks);
    let payload = snapshot.to_string();
    let result: NativeResult<()> = native_call("accessibility", "sync", (payload.as_str(),));
    if result.is_ok() {
        published.snapshot = Some(value);
        published.clicks.clear();
    }
}

/// Forward a touch-exploration hover in logical pixels, or `None` when it ends.
/// Returns false when no accessibility service is running, leaving the event to normal input.
pub(super) fn hover(point: Option<(f32, f32)>) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let value = match point {
        Some((x, y)) => serde_json::json!({ "x": x, "y": y }),
        None => serde_json::Value::Null,
    };
    let _: NativeResult<()> = native_call("accessibility", "hover", (value.to_string().as_str(),));
    true
}

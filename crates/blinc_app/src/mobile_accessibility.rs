use blinc_layout::accessibility::{AccessibilityAction, AccessibilityLive, AccessibilityNode};
use serde_json::{Map, Value, json};

pub(crate) fn decode_action(code: i64, argument: Option<&str>) -> Option<AccessibilityAction> {
    let range = |edit: &Value| {
        Some((
            edit["start"].as_u64()? as usize,
            edit["end"].as_u64()? as usize,
        ))
    };
    Some(match code {
        0 => AccessibilityAction::Activate,
        1 => AccessibilityAction::Focus,
        2 => AccessibilityAction::SetValue(argument?.to_owned()),
        3 => AccessibilityAction::Increment,
        4 => AccessibilityAction::Decrement,
        5 => {
            let edit: Value = serde_json::from_str(argument?).ok()?;
            let (start, end) = range(&edit)?;
            let text = edit["text"].as_str()?.to_owned();
            AccessibilityAction::ReplaceText { start, end, text }
        }
        6 => {
            let (start, end) = range(&serde_json::from_str(argument?).ok()?)?;
            AccessibilityAction::SetSelection { start, end }
        }
        _ => return None,
    })
}

/// When a semantic snapshot was taken, so an idle frame can reuse it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SnapshotStamp {
    paint_generation: u64,
    taken_at_ms: u64,
}

impl SnapshotStamp {
    pub(crate) fn now() -> Self {
        Self {
            paint_generation: crate::mobile_paint::paint_generation(),
            taken_at_ms: blinc_layout::prelude::elapsed_ms(),
        }
    }

    /// Walking and serialising the semantic tree is the costliest step of an idle frame, so a
    /// snapshot is reused until something raises a paint request, and at most this long.
    pub(crate) fn is_fresh_at(self, now: Self) -> bool {
        const MAX_AGE_MS: u64 = 500;
        self.paint_generation == now.paint_generation
            && now.taken_at_ms.saturating_sub(self.taken_at_ms) < MAX_AGE_MS
    }
}

/// Serialise the fields both mobile adapters read from a semantic node.
pub(crate) fn node_json(n: &AccessibilityNode) -> Map<String, Value> {
    let Value::Object(map) = json!({
        "id": n.id.to_raw().to_string(), "identifier": n.identifier, "role": n.role.as_str(),
        "label": n.label, "value": n.value, "hint": n.hint, "placeholder": n.placeholder,
        "x": n.bounds.x, "y": n.bounds.y, "width": n.bounds.width, "height": n.bounds.height,
        "disabled": n.disabled, "selected": n.selected, "checked": n.checked,
        "expanded": n.expanded, "secure": n.secure, "focused": n.focused,
        "selection": n.selection,
        "range": n.range.map(|r| json!({ "min": r.min, "max": r.max, "value": r.value })),
        "activatable": n.actions.supports(&AccessibilityAction::Activate),
        "focusable": n.actions.supports(&AccessibilityAction::Focus),
        "editable": n.actions.supports(&AccessibilityAction::SetValue(String::new())),
        "increment": n.actions.supports(&AccessibilityAction::Increment),
        "decrement": n.actions.supports(&AccessibilityAction::Decrement),
        // Ordered as Android's View.ACCESSIBILITY_LIVE_REGION_NONE, _POLITE and _ASSERTIVE.
        "live": match n.live.priority {
            AccessibilityLive::Off => 0,
            AccessibilityLive::Polite => 1,
            AccessibilityLive::Assertive => 2,
        },
    }) else {
        unreachable!()
    };
    map
}

#[test]
fn decodes_shared_mobile_action_codes() {
    use AccessibilityAction::{Activate, Decrement, Focus, Increment};

    assert_eq!(decode_action(0, None), Some(Activate));
    assert_eq!(decode_action(1, None), Some(Focus));
    assert_eq!(decode_action(3, None), Some(Increment));
    assert_eq!(decode_action(4, None), Some(Decrement));
    assert_eq!(
        decode_action(2, Some("Ada")),
        Some(AccessibilityAction::SetValue("Ada".into()))
    );
    assert_eq!(
        decode_action(5, Some(r#"{"start":1,"end":2,"text":"x"}"#)),
        Some(AccessibilityAction::ReplaceText {
            start: 1,
            end: 2,
            text: "x".into()
        })
    );
    assert_eq!(
        decode_action(6, Some(r#"{"start":3,"end":3}"#)),
        Some(AccessibilityAction::SetSelection { start: 3, end: 3 })
    );
    for code in [2, 5, 6] {
        assert_eq!(decode_action(code, None), None);
    }
    for code in [-1, 7] {
        assert_eq!(decode_action(code, Some("{}")), None);
    }
}

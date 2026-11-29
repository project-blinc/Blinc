use blinc_layout::accessibility::AccessibilityAction;

pub(crate) fn decode_action(code: i64) -> Option<AccessibilityAction> {
    match code {
        0 => Some(AccessibilityAction::Activate),
        1 => Some(AccessibilityAction::Focus),
        3 => Some(AccessibilityAction::Increment),
        4 => Some(AccessibilityAction::Decrement),
        _ => None,
    }
}

#[test]
fn decodes_shared_mobile_action_codes() {
    use AccessibilityAction::{Activate, Decrement, Focus, Increment};

    assert_eq!(decode_action(0), Some(Activate));
    assert_eq!(decode_action(1), Some(Focus));
    assert_eq!(decode_action(3), Some(Increment));
    assert_eq!(decode_action(4), Some(Decrement));
    for code in [-1, 2, 5, 6] {
        assert_eq!(decode_action(code), None);
    }
}

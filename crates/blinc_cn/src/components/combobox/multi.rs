//! The trigger of a combobox that holds several values: a chip for each, with a button that
//! removes it, or the placeholder while there are none.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use blinc_core::reactive::{ReactiveGraph, Signal, computed};
use blinc_layout::binding::Reactive;
use blinc_layout::prelude::*;

use super::ComboboxOption;

const REMOVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

/// A row of the trigger.
#[derive(Clone, PartialEq, Eq, Hash)]
enum ChipRow {
    /// Nothing is chosen.
    Placeholder,
    /// A chosen value.
    Chip(String),
}

/// The chips of `values`, in the order they were chosen. A press on a chip's button removes its
/// value and sets `removed`, so that the trigger, which sees the same press, does not toggle the
/// list.
#[allow(clippy::type_complexity)]
pub(super) fn chips(
    values: Signal<Vec<String>>,
    options: Vec<ComboboxOption>,
    placeholder: Reactive<String>,
    font_size: f32,
    disabled: Reactive<bool>,
    on_change: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    removed: Arc<AtomicBool>,
) -> Div {
    let rows = computed(move |g: &ReactiveGraph| {
        let chosen = g.get(values).unwrap_or_default();
        if chosen.is_empty() {
            vec![ChipRow::Placeholder]
        } else {
            chosen.into_iter().map(ChipRow::Chip).collect()
        }
    });
    div()
        .flex_1()
        .min_w(0.0)
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_px(4.0)
        .for_each(
            rows,
            |row: &ChipRow| row.clone(),
            move |row: ChipRow| -> Div {
                match row {
                    ChipRow::Placeholder => div().child(
                        Text::bound(placeholder.clone())
                            .size(font_size)
                            .no_wrap()
                            .no_cursor(),
                    ),
                    ChipRow::Chip(value) => {
                        let label = options
                            .iter()
                            .find(|o| o.value == value)
                            .map_or_else(|| value.clone(), |o| o.label.clone());
                        let disabled = disabled.clone();
                        let removed = removed.clone();
                        let on_change = on_change.clone();
                        div()
                            .class("cn-combobox-chip")
                            .flex_row()
                            .items_center()
                            .child(text(label).size(font_size).no_wrap().no_cursor())
                            .child(
                                div()
                                    .class("cn-combobox-chip-remove")
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .child(svg(REMOVE_SVG).size(12.0, 12.0))
                                    .on_click(move |_ctx| {
                                        removed.store(true, Ordering::Relaxed);
                                        if disabled.now().unwrap_or(false) {
                                            return;
                                        }
                                        values.update(|mut chosen| {
                                            chosen.retain(|v| *v != value);
                                            chosen
                                        });
                                        if let Some(ref callback) = on_change {
                                            callback(&value);
                                        }
                                    }),
                            )
                    }
                }
            },
        )
}

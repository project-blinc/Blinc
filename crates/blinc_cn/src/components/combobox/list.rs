//! The open list of a combobox: the search field and the rows that follow it.

use std::sync::Arc;

use blinc_core::reactive::{ReactiveGraph, Signal, computed};
use blinc_layout::prelude::*;
use blinc_layout::widgets::text_input::SharedTextInputData;
use blinc_theme::ThemeState;

use super::{ComboboxOption, ComboboxValue};

/// A row of the open list.
#[derive(Clone, PartialEq, Eq, Hash)]
enum ListRow {
    /// The option at this index.
    Option(usize),
    /// Nothing matches the search.
    NoResults,
    /// Use the search text as the value.
    Custom(String),
}

/// Build the dropdown content as an absolutely positioned child.
///
/// This includes a search input and filtered options list.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
pub(super) fn build_dropdown_content(
    options: &[ComboboxOption],
    value: ComboboxValue,
    open_state: Signal<bool>,
    on_change: &Option<Arc<dyn Fn(&str) + Send + Sync>>,
    key: &str,
    search_data: &SharedTextInputData,
    search_query_state: Signal<String>,
    width: f32,
    trigger_height: f32,
    font_size: f32,
    padding: f32,
    radius: f32,
    allow_custom: bool,
    placeholder: &Option<blinc_layout::binding::Reactive<String>>,
) -> Div {
    let theme = ThemeState::get();
    let dropdown_id = key;

    let mut dropdown_div = div()
        .class("cn-combobox-content")
        .id(dropdown_id)
        .flex_col()
        .w(width)
        // Fill, border, radius and shadow are `.cn-combobox-content` rules; the
        // radius stays here too because the panel clips its rows to it.
        .rounded(radius)
        .overflow_clip()
        // Absolutely positioned below the trigger, rendered in foreground pass
        // so it appears above all sibling content regardless of tree order
        .absolute()
        .top(4.0)
        .left(0.0)
        .foreground();

    // Search input at the top
    let search_placeholder = placeholder
        .clone()
        .unwrap_or_else(|| blinc_layout::binding::Reactive::Const("Type to search...".to_string()));

    let search_query_for_sync = search_query_state;

    // No `.w_full()` — inside the flex_row container `flex_grow()` distributes
    // the remaining width after the container's padding. `w_full()` would
    // make the input claim 100% of the container's outer (padded) width.
    let search_input = blinc_layout::widgets::text_input::text_input(search_data)
        .id(&format!("{}_search_input", key))
        .h(trigger_height)
        .w(width - (width * padding / width)) // Subtract padding from width to account for container padding (since input is direct child of container)
        .text_size(font_size)
        .rounded(theme.radii().radius_md)
        .placeholder(search_placeholder)
        .class("cn-combobox-search")
        .flex_grow()
        .on_change(move |new_value: &str| {
            search_query_for_sync.set(new_value.to_string());
        });

    // Container is flex_row so the input is a true flex item — without an
    // explicit direction, `w_full()` on the input sizes to the container's
    // full width *including* its padding (border-box), so the right edge
    // got cropped at the dropdown's right border. Flex layout distributes
    // remaining space after padding instead.
    let search_container = div()
        .class("cn-combobox-search-row")
        .w_full()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .px(padding / 8.0)
        .py(padding / 8.0)
        .child(search_input);

    dropdown_div = dropdown_div.child(search_container);

    // The rows follow the search in place: the options that match, else a
    // "no results" row and, when allowed, one to use the search as the value.
    let options_content_key = format!("{}_options_content", key);
    let query = search_query_state;
    let options_for_rows = options.to_vec();
    let rows = computed(move |g: &ReactiveGraph| {
        let search = g.get(query).unwrap_or_default();
        let mut rows: Vec<ListRow> = options_for_rows
            .iter()
            .enumerate()
            .filter(|(_, opt)| opt.matches(&search))
            .map(|(idx, _)| ListRow::Option(idx))
            .collect();
        if rows.is_empty() {
            rows.push(ListRow::NoResults);
            if allow_custom && !search.is_empty() {
                rows.push(ListRow::Custom(search));
            }
        }
        rows
    });

    let options = options.to_vec();
    // The list is built when it opens, so one value's row is marked from what is chosen now.
    let current_selected = match value {
        ComboboxValue::One(value) => value.try_get().unwrap_or_default(),
        ComboboxValue::Many(_) => String::new(),
    };
    let on_change = on_change.clone();
    let search_data = search_data.clone();
    let key = key.to_string();
    // Choosing a value closes the list, or with several values toggles the value and keeps the
    // list open. Either way it clears the search.
    let choose = Arc::new(move |chosen: String| {
        match value {
            ComboboxValue::One(value) => {
                value.set(chosen.clone());
                open_state.set(false);
            }
            ComboboxValue::Many(values) => values.update(|mut list| {
                match list.iter().position(|v| *v == chosen) {
                    Some(at) => {
                        list.remove(at);
                    }
                    None => list.push(chosen.clone()),
                }
                list
            }),
        }
        if let Ok(mut data) = search_data.lock() {
            data.value.clear();
            data.cursor = 0;
        }
        search_query_state.set(String::new());
        if let Some(ref cb) = on_change {
            cb(&chosen);
        }
    });

    let options_content = div()
        .id(&options_content_key)
        .flex_col()
        .max_h(200.0)
        .overflow_y_scroll()
        .w_full()
        .for_each(
            rows,
            |row: &ListRow| row.clone(),
            move |row: ListRow| -> Div {
                match row {
                    ListRow::NoResults => div().w_full().p_px(padding).child(
                        text("No results found")
                            .class("cn-combobox-empty")
                            .size(font_size),
                    ),
                    ListRow::Custom(custom_value) => {
                        let choose = choose.clone();
                        div()
                            .id(format!("{}_custom", key))
                            .class("cn-combobox-item")
                            .w_full()
                            .h_fit()
                            .flex_row()
                            .items_center()
                            .child(
                                div().child(
                                    text(format!("Use \"{}\"", custom_value))
                                        .size(font_size)
                                        .no_cursor(),
                                ),
                            )
                            .on_click(move |_ctx| choose(custom_value.clone()))
                    }
                    ListRow::Option(idx) => {
                        let opt = &options[idx];
                        let is_opt_disabled = opt.disabled;
                        // Fill, text colour and cursor, selected, hovered or
                        // disabled, are `.cn-combobox-item` rules.
                        let mut option_item = div()
                            .id(format!("{}_opt_{}", key, idx))
                            .class("cn-combobox-item")
                            .w_full()
                            .h_fit()
                            .attr_when("disabled", "", is_opt_disabled)
                            .flex_row()
                            .items_center();
                        match value {
                            ComboboxValue::One(_) => {
                                if opt.value == current_selected {
                                    option_item = option_item.class("cn-combobox-item--selected");
                                }
                            }
                            // The list stays open, so the mark follows the values in place.
                            ComboboxValue::Many(values) => {
                                let this = opt.value.clone();
                                option_item = option_item.attr_when(
                                    "data-selected",
                                    "",
                                    computed(move |g: &ReactiveGraph| {
                                        g.get(values).unwrap_or_default().contains(&this)
                                    }),
                                );
                            }
                        }
                        let choose = choose.clone();
                        let value = opt.value.clone();
                        option_item
                            .child(if let Some(ref content_fn) = opt.content {
                                content_fn()
                            } else {
                                div().child(text(&opt.label).size(font_size).no_cursor())
                            })
                            .on_click(move |_ctx| {
                                if !is_opt_disabled {
                                    choose(value.clone());
                                }
                            })
                    }
                }
            },
        );

    dropdown_div = dropdown_div.child(options_content);

    dropdown_div
}

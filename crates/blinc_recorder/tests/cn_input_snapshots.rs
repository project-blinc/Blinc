#![cfg(feature = "headless")]
//! How a cn input looks idle, hovered, focused, in error and disabled. The
//! border and fill per state are rules, so each state is also checked against
//! the theme token its rule names.

use blinc_cn::input;
use blinc_core::Color;
use blinc_layout::div::div;
use blinc_layout::widgets::text_input::{SharedTextInputData, text_input_data};
use blinc_recorder::Headless;
use blinc_recorder::testing::Golden;
use blinc_theme::{ColorScheme, ColorToken, HybridTheme, ThemeState};

const W: u32 = 240;
const H: u32 = 72;

fn session() -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(W, H).ok()?;
    ui.theme(
        HybridTheme::bundle().with_css(blinc_cn::cn_styles::CN_STYLES),
        ColorScheme::Dark,
    );
    Some(ui)
}

fn mount(
    ui: &mut Headless,
    value: &str,
    error: Option<&str>,
    disabled: bool,
) -> SharedTextInputData {
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let data = text_input_data();
    data.lock().unwrap().value = value.to_string();
    let bound = data.clone();
    let error = error.map(str::to_string);
    ui.mount(move |_| {
        let mut field = input(&bound)
            .placeholder("Email")
            .w(200.0)
            .disabled(disabled);
        if let Some(error) = &error {
            field = field.error(error.clone());
        }
        div()
            .w(W as f32)
            .h(H as f32)
            .items_center()
            .justify_center()
            .child(field)
    });
    ui.leave().settle();
    data
}

fn border(ui: &Headless) -> Option<Color> {
    let node = ui.find(".cn-input").expect("the field");
    ui.tree().get_render_node(node).unwrap().props.border_color
}

fn fill(ui: &Headless) -> Option<Color> {
    let node = ui.find(".cn-input").expect("the field");
    match &ui.tree().get_render_node(node).unwrap().props.background {
        Some(blinc_core::Brush::Solid(c)) => Some(*c),
        _ => None,
    }
}

fn close(a: Option<Color>, b: Color) -> bool {
    a.is_some_and(|a| {
        (a.r - b.r).abs() < 0.02 && (a.g - b.g).abs() < 0.02 && (a.b - b.b).abs() < 0.02
    })
}

#[test]
fn idle_hover_and_focus_follow_their_rules() {
    let Some(mut ui) = session() else { return };
    let theme = ThemeState::get();
    mount(&mut ui, "", None, false);
    assert!(close(border(&ui), theme.color(ColorToken::Border)));
    assert!(close(fill(&ui), theme.color(ColorToken::InputBg)));
    ui.assert_snapshot("cn_input_idle");

    ui.hover(".cn-input").settle();
    assert!(close(border(&ui), theme.color(ColorToken::BorderHover)));
    assert!(close(fill(&ui), theme.color(ColorToken::InputBgHover)));
    ui.assert_snapshot("cn_input_hover");

    ui.click(".cn-input").settle();
    assert!(
        close(border(&ui), theme.color(ColorToken::BorderFocus)),
        "focusing did not give the focus border: {:?}",
        border(&ui)
    );
    assert!(close(fill(&ui), theme.color(ColorToken::InputBgFocus)));
    // The caret blinks on the wall clock, so a focused frame differs a little
    // from run to run.
    let frame = ui.snapshot().expect("snapshot");
    Golden::in_crate()
        .tolerance(24)
        .check("cn_input_focus", &frame);

    ui.leave().settle();
    assert!(
        close(border(&ui), theme.color(ColorToken::BorderFocus)),
        "leaving a focused field dropped its focus border"
    );
}

#[test]
fn an_error_keeps_its_border_while_hovered_and_focused() {
    let Some(mut ui) = session() else { return };
    let theme = ThemeState::get();
    mount(&mut ui, "", Some("Required"), false);
    let error = theme.color(ColorToken::BorderError);
    assert!(close(border(&ui), error));
    ui.assert_snapshot("cn_input_error");
    ui.hover(".cn-input").settle();
    assert!(close(border(&ui), error), "hover replaced the error border");
    ui.click(".cn-input").settle();
    assert!(close(border(&ui), error), "focus replaced the error border");
}

#[test]
fn an_invalid_value_shows_the_error_border_without_a_message() {
    let Some(mut ui) = session() else { return };
    let theme = ThemeState::get();
    let data = mount(&mut ui, "nope", None, false);
    assert!(!close(border(&ui), theme.color(ColorToken::BorderError)));
    data.lock().unwrap().is_valid = false;
    blinc_layout::widgets::text_input::refresh_text_input(&data);
    ui.settle();
    assert!(close(border(&ui), theme.color(ColorToken::BorderError)));
}

#[test]
fn a_disabled_field_does_not_respond() {
    let Some(mut ui) = session() else { return };
    let theme = ThemeState::get();
    mount(&mut ui, "", None, true);
    let idle = border(&ui);
    assert!(close(fill(&ui), theme.color(ColorToken::InputBgDisabled)));
    ui.assert_snapshot("cn_input_disabled");
    ui.hover(".cn-input").settle();
    assert_eq!(border(&ui), idle, "hover changed a disabled field");
}

#[test]
fn only_a_focused_caret_asks_for_frames() {
    let Some(mut ui) = session() else { return };
    mount(&mut ui, "", None, false);
    ui.snapshot().expect("snapshot");
    assert!(
        !ui.tree().canvas_wants_frames(),
        "an unfocused field kept its caret asking for frames"
    );

    ui.click(".cn-input").settle();
    ui.snapshot().expect("snapshot");
    assert!(
        ui.tree().canvas_wants_frames(),
        "a focused caret stopped asking for frames to blink"
    );

    blinc_layout::widgets::text_input::blur_all_text_inputs();
    ui.settle().snapshot().expect("snapshot");
    assert!(
        !ui.tree().canvas_wants_frames(),
        "a blurred field kept its caret asking for frames"
    );
}

/// The colour the field draws its suggestion in.
fn suggestion_colour(ui: &Headless) -> Option<[f32; 4]> {
    let node = ui.find(".blinc-input-suggestion")?;
    ui.tree().resolved_text_color(node)
}

#[test]
fn a_suggestion_shows_greyed_after_the_value_and_a_key_makes_it_real() {
    let Some(mut ui) = session() else { return };
    let theme = ThemeState::get();
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let data = text_input_data();
    let bound = data.clone();
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(H as f32)
            .items_center()
            .justify_center()
            .child(
                input(&bound)
                    .placeholder("Email")
                    .suggestion("maria@example.org")
                    .w(200.0),
            )
    });
    ui.leave().settle();
    ui.click(".cn-input").settle();
    ui.type_text("ma").settle();

    assert_eq!(data.lock().unwrap().value, "ma");
    let grey = theme.color(ColorToken::TextTertiary);
    let drawn = suggestion_colour(&ui).expect("the suggestion run");
    assert!(
        close(
            Some(Color::rgba(drawn[0], drawn[1], drawn[2], drawn[3])),
            grey
        ),
        "the suggestion is drawn in {drawn:?}, not the tertiary text colour"
    );
    // The caret blinks on the wall clock, so a focused frame differs a little from run to run.
    let frame = ui.snapshot().expect("snapshot");
    Golden::in_crate()
        .tolerance(24)
        .check("cn_input_suggestion", &frame);

    ui.key(39).settle();
    assert_eq!(data.lock().unwrap().value, "maria@example.org");
}

#[test]
fn tab_accepts_a_suggestion_and_the_next_tab_moves_focus_on() {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return;
    }
    let Ok(mut ui) = Headless::new(W, 160) else {
        return;
    };
    ui.theme(
        HybridTheme::bundle().with_css(blinc_cn::cn_styles::CN_STYLES),
        ColorScheme::Dark,
    );
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let first = text_input_data();
    let second = text_input_data();
    let (a, b) = (first.clone(), second.clone());
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(160.0)
            .flex_col()
            .items_center()
            .justify_center()
            .gap_px(12.0)
            .child(input(&a).suggestion("maria@example.org").w(200.0))
            .child(input(&b).w(200.0))
    });
    ui.leave().settle();
    ui.click(".cn-input").settle();
    ui.type_text("ma").settle();

    ui.key(9).settle();
    assert_eq!(first.lock().unwrap().value, "maria@example.org");
    assert!(
        first.lock().unwrap().visual.is_focused(),
        "Tab moved focus instead of accepting"
    );

    // The suggestion is whole now, so the next Tab moves on.
    ui.key(9).settle();
    assert!(
        !first.lock().unwrap().visual.is_focused(),
        "the second Tab did not move focus"
    );
}

#[test]
fn a_rule_for_the_suggestion_class_sets_its_color() {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return;
    }
    let Ok(mut ui) = Headless::new(W, H) else {
        return;
    };
    let css = format!(
        "{}\n.blinc-input-suggestion {{ color: #ff0000; }}",
        blinc_cn::cn_styles::CN_STYLES
    );
    ui.theme(HybridTheme::bundle().with_css(css), ColorScheme::Dark);
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let data = text_input_data();
    let bound = data.clone();
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(H as f32)
            .items_center()
            .justify_center()
            .child(input(&bound).suggestion("maria@example.org").w(200.0))
    });
    ui.leave().settle();
    ui.click(".cn-input").settle();
    ui.type_text("ma").settle();
    let drawn = suggestion_colour(&ui).expect("the suggestion run");
    assert!(
        close(
            Some(Color::rgba(drawn[0], drawn[1], drawn[2], drawn[3])),
            Color::rgba(1.0, 0.0, 0.0, 1.0)
        ),
        "a rule for the class did not set the color: {drawn:?}"
    );
}

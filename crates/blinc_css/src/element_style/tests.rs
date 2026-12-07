//! `ElementStyle` builder, merge, and macro tests.

use blinc_core::{Brush, Color, PointerEvents, Shadow, Transform};
use blinc_theme::ThemeState;

use crate::element_style::*;
use crate::{css, css_style, style};

#[test]
fn test_style_builder() {
    // Initialize theme (required for shadow_md which uses theme)
    ThemeState::init_default();

    let s = style().bg(Color::BLUE).rounded(8.0).shadow_md().scale(1.05);

    assert!(s.background.is_some());
    assert!(s.corner_radius.is_some());
    assert!(!s.shadow.is_empty());
    assert!(s.transform.is_some());
}

#[test]
fn test_style_merge() {
    // Initialize theme (required for shadow_sm which uses theme)
    ThemeState::init_default();

    let base = style().bg(Color::BLUE).rounded(8.0).shadow_sm();

    let hover = style().bg(Color::GREEN).scale(1.02);

    let merged = base.merge(&hover);

    // Background should be overridden
    assert!(matches!(merged.background, Some(Brush::Solid(c)) if c == Color::GREEN));
    // Corner radius should be preserved from base
    assert!(merged.corner_radius.is_some());
    // Shadow should be preserved from base
    assert!(!merged.shadow.is_empty());
    // Transform should come from hover
    assert!(merged.transform.is_some());
}

#[test]
fn test_style_empty() {
    let empty = ElementStyle::new();
    assert!(empty.is_empty());

    let non_empty = style().bg(Color::RED);
    assert!(!non_empty.is_empty());
}

// =========================================================================
// style! macro tests
// =========================================================================

#[test]
fn test_style_macro_empty() {
    let s = style!();
    assert!(s.is_empty());
}

#[test]
fn test_style_macro_basic() {
    ThemeState::init_default();

    let s = style! {
        bg: Color::BLUE,
        rounded: 8.0,
        opacity: 0.9,
    };

    assert!(matches!(s.background, Some(Brush::Solid(c)) if c == Color::BLUE));
    assert!(s.corner_radius.is_some());
    assert_eq!(s.opacity, Some(0.9));
}

#[test]
fn test_style_macro_presets() {
    ThemeState::init_default();

    let s = style! {
        bg: Color::WHITE,
        rounded_lg,
        shadow_md,
    };

    assert!(s.background.is_some());
    assert!(s.corner_radius.is_some());
    assert!(!s.shadow.is_empty());
}

#[test]
fn test_style_macro_transforms() {
    let s = style! {
        scale: 1.05,
    };
    assert!(s.transform.is_some());

    let s2 = style! {
        translate: (10.0, 20.0),
    };
    assert!(s2.transform.is_some());

    let s3 = style! {
        rotate_deg: 45.0,
    };
    assert!(s3.transform.is_some());

    let s4 = style! {
        scale_xy: (1.1, 0.9),
    };
    assert!(s4.transform.is_some());
}

#[test]
fn test_style_macro_materials() {
    let s = style! {
        glass,
        rounded: 16.0,
    };

    assert!(s.material.is_some());
    assert!(s.corner_radius.is_some());
    // Glass sets render layer to Glass
    assert!(s.render_layer.is_some());
}

#[test]
fn test_style_macro_opacity_presets() {
    let s1 = style! { opaque };
    assert_eq!(s1.opacity, Some(1.0));

    let s2 = style! { translucent };
    assert_eq!(s2.opacity, Some(0.5));

    let s3 = style! { transparent };
    assert_eq!(s3.opacity, Some(0.0));
}

#[test]
fn test_style_macro_combined() {
    ThemeState::init_default();

    // Test combining multiple properties
    let card_style = style! {
        bg: Color::WHITE,
        rounded_lg,
        shadow_md,
        opacity: 0.95,
        scale: 1.0,
    };

    assert!(card_style.background.is_some());
    assert!(card_style.corner_radius.is_some());
    assert!(!card_style.shadow.is_empty());
    assert_eq!(card_style.opacity, Some(0.95));
    assert!(card_style.transform.is_some());
}

#[test]
fn test_style_macro_rounded_variants() {
    ThemeState::init_default();

    let s1 = style! { rounded_sm };
    assert!(s1.corner_radius.is_some());

    let s2 = style! { rounded_md };
    assert!(s2.corner_radius.is_some());

    let s3 = style! { rounded_xl };
    assert!(s3.corner_radius.is_some());

    let s4 = style! { rounded_full };
    assert!(s4.corner_radius.is_some());

    let s5 = style! { rounded_none };
    assert!(s5.corner_radius.is_some());
}

#[test]
fn test_style_macro_shadow_variants() {
    ThemeState::init_default();

    let s1 = style! { shadow_sm };
    assert!(!s1.shadow.is_empty());

    let s2 = style! { shadow_lg };
    assert!(!s2.shadow.is_empty());

    let s3 = style! { shadow_xl };
    assert!(!s3.shadow.is_empty());

    let s4 = style! { shadow_none };
    assert!(!s4.shadow.is_empty()); // shadow_none sets a transparent shadow
}

#[test]
fn test_style_macro_material_variants() {
    let s1 = style! { metallic };
    assert!(s1.material.is_some());

    let s2 = style! { chrome };
    assert!(s2.material.is_some());

    let s3 = style! { gold };
    assert!(s3.material.is_some());

    let s4 = style! { wood };
    assert!(s4.material.is_some());
}

#[test]
fn test_style_macro_layer() {
    let s1 = style! { foreground };
    assert!(s1.render_layer.is_some());

    let s2 = style! { layer_background };
    assert!(s2.render_layer.is_some());
}

#[test]
fn test_style_macro_rounded_corners() {
    let s = style! {
        rounded_corners: (8.0, 8.0, 0.0, 0.0),
    };
    assert!(s.corner_radius.is_some());
    let cr = s.corner_radius.unwrap();
    assert_eq!(cr.top_left, 8.0);
    assert_eq!(cr.top_right, 8.0);
    assert_eq!(cr.bottom_right, 0.0);
    assert_eq!(cr.bottom_left, 0.0);
}

// =========================================================================
// css_style! macro tests - CSS property name compatibility
// =========================================================================

#[test]
fn test_css_macro_empty() {
    let s = css_style!();
    assert!(s.is_empty());
}

#[test]
fn test_css_macro_basic() {
    // Uses CSS property names with semicolon separators
    let s = css_style! {
        background: Color::BLUE;
        border-radius: 8.0;
        opacity: 0.9;
    };

    assert!(matches!(s.background, Some(Brush::Solid(c)) if c == Color::BLUE));
    assert!(s.corner_radius.is_some());
    assert_eq!(s.opacity, Some(0.9));
}

#[test]
fn test_css_macro_shadow() {
    ThemeState::init_default();

    let s = css_style! {
        box-shadow: md;
    };
    assert!(!s.shadow.is_empty());

    let s2 = css_style! {
        box-shadow: Shadow::new(0.0, 4.0, 8.0, Color::BLACK);
    };
    assert!(!s2.shadow.is_empty());
}

#[test]
fn test_css_macro_transform() {
    let s = css_style! {
        transform: Transform::scale(1.05, 1.05);
    };
    assert!(s.transform.is_some());
}

#[test]
fn test_css_macro_backdrop_filter() {
    // Blinc extension for materials
    let s = css_style! {
        backdrop-filter: glass;
    };
    assert!(s.material.is_some());
    assert!(s.render_layer.is_some()); // Glass sets render layer
}

#[test]
fn test_css_macro_combined() {
    ThemeState::init_default();

    // Full CSS-like card style
    let card = css_style! {
        background: Color::WHITE;
        border-radius: 12.0;
        box-shadow: lg;
        opacity: 0.95;
    };

    assert!(card.background.is_some());
    assert!(card.corner_radius.is_some());
    assert!(!card.shadow.is_empty());
    assert_eq!(card.opacity, Some(0.95));
}

#[test]
fn test_css_macro_animation() {
    let s = css_style! {
        animation-name: "fade-in";
        animation-duration: 300;
    };

    assert!(s.animation.is_some());
    let anim = s.animation.unwrap();
    assert_eq!(anim.name, "fade-in");
    assert_eq!(anim.duration_ms, 300);
}

#[test]
fn test_css_and_style_macros_produce_same_result() {
    // Both macros should produce equivalent ElementStyle for same properties
    let from_css = css_style! {
        background: Color::RED;
        border-radius: 10.0;
        opacity: 0.8;
    };

    let from_style = style! {
        bg: Color::RED,
        rounded: 10.0,
        opacity: 0.8,
    };

    // Same background
    assert!(matches!(from_css.background, Some(Brush::Solid(c)) if c == Color::RED));
    assert!(matches!(from_style.background, Some(Brush::Solid(c)) if c == Color::RED));

    // Same corner radius
    assert_eq!(from_css.corner_radius, from_style.corner_radius);

    // Same opacity
    assert_eq!(from_css.opacity, from_style.opacity);
}

#[test]
fn test_css_macro_text_properties() {
    let s = css_style! {
        color: Color::RED;
        font-size: 16.0;
        line-height: 1.5;
        letter-spacing: 0.5;
    };
    assert_eq!(s.text_color, Some(Color::RED));
    assert_eq!(s.font_size, Some(16.0));
    assert_eq!(s.line_height, Some(1.5));
    assert_eq!(s.letter_spacing, Some(0.5));
}

#[test]
fn test_style_macro_text_properties() {
    let s = style! {
        text_color: Color::BLUE,
        font_size: 14.0,
        line_height: 1.2,
        letter_spacing: 1.0,
    };
    assert_eq!(s.text_color, Some(Color::BLUE));
    assert_eq!(s.font_size, Some(14.0));
    assert_eq!(s.line_height, Some(1.2));
    assert_eq!(s.letter_spacing, Some(1.0));
}

#[test]
fn test_css_macro_text_decoration() {
    let s = css_style! {
        text-decoration: TextDecoration::Underline;
        text-decoration-color: Color::RED;
        text-decoration-thickness: 2.0;
    };
    assert_eq!(s.text_decoration, Some(TextDecoration::Underline));
    assert_eq!(s.text_decoration_color, Some(Color::RED));
    assert_eq!(s.text_decoration_thickness, Some(2.0));
}

#[test]
fn test_css_macro_text_overflow() {
    let s = css_style! {
        text-overflow: ellipsis;
        white-space: nowrap;
    };
    assert_eq!(s.text_overflow, Some(TextOverflow::Ellipsis));
    assert_eq!(s.white_space, Some(WhiteSpace::Nowrap));
}

#[test]
fn test_css_macro_position_inset() {
    let s = css_style! {
        position: absolute;
        top: 10.0;
        right: 20.0;
        bottom: 30.0;
        left: 40.0;
        z-index: 5;
    };
    assert_eq!(s.position, Some(StylePosition::Absolute));
    assert_eq!(s.top, Some(SideLength::Px(10.0)));
    assert_eq!(s.right, Some(SideLength::Px(20.0)));
    assert_eq!(s.bottom, Some(SideLength::Px(30.0)));
    assert_eq!(s.left, Some(SideLength::Px(40.0)));
    assert_eq!(s.z_index, Some(5));
}

#[test]
fn test_style_macro_position_inset() {
    let s = style! {
        position: StylePosition::Relative,
        top: 5.0,
        inset: 0.0,
        z_index: 10,
    };
    assert_eq!(s.position, Some(StylePosition::Relative));
    // inset overrides top
    assert_eq!(s.top, Some(SideLength::Px(0.0)));
    assert_eq!(s.right, Some(SideLength::Px(0.0)));
    assert_eq!(s.bottom, Some(SideLength::Px(0.0)));
    assert_eq!(s.left, Some(SideLength::Px(0.0)));
    assert_eq!(s.z_index, Some(10));
}

#[test]
fn test_css_macro_visibility() {
    let s = css_style! {
        visibility: hidden;
    };
    assert_eq!(s.visibility, Some(StyleVisibility::Hidden));
}

#[test]
fn test_css_macro_overflow_axes() {
    let s = css_style! {
        overflow-x: scroll;
        overflow-y: hidden;
    };
    assert_eq!(s.overflow_x, Some(StyleOverflow::Scroll));
    assert_eq!(s.overflow_y, Some(StyleOverflow::Clip));
}

#[test]
fn test_css_macro_outline() {
    let s = css_style! {
        outline: (2.0, Color::RED);
        outline-offset: 4.0;
    };
    assert_eq!(s.outline_width, Some(2.0));
    assert_eq!(s.outline_color, Some(Color::RED));
    assert_eq!(s.outline_offset, Some(4.0));
}

#[test]
fn test_style_macro_outline() {
    let s = style! {
        outline: (3.0, Color::BLUE),
        outline_offset: 2.0,
    };
    assert_eq!(s.outline_width, Some(3.0));
    assert_eq!(s.outline_color, Some(Color::BLUE));
    assert_eq!(s.outline_offset, Some(2.0));
}

#[test]
fn test_css_macro_form_colors() {
    let s = css_style! {
        caret-color: Color::RED;
        selection-color: Color::BLUE;
        placeholder-color: Color::rgba(0.5, 0.5, 0.5, 1.0);
        accent-color: Color::GREEN;
    };
    assert_eq!(s.caret_color, Some(Color::RED));
    assert_eq!(s.selection_color, Some(Color::BLUE));
    assert!(s.placeholder_color.is_some());
    assert_eq!(s.accent_color, Some(Color::GREEN));
}

#[test]
fn test_style_macro_form_colors() {
    let s = style! {
        caret_color: Color::RED,
        accent_color: Color::GREEN,
    };
    assert_eq!(s.caret_color, Some(Color::RED));
    assert_eq!(s.accent_color, Some(Color::GREEN));
}

#[test]
fn test_css_macro_svg_properties() {
    let s = css_style! {
        fill: Color::RED;
        stroke: Color::BLUE;
        stroke-width: 2.0;
        stroke-dashoffset: 10.0;
    };
    assert_eq!(s.fill, Some(Color::RED));
    assert_eq!(s.stroke, Some(Color::BLUE));
    assert_eq!(s.stroke_width, Some(2.0));
    assert_eq!(s.stroke_dashoffset, Some(10.0));
}

#[test]
fn test_style_macro_svg_properties() {
    let s = style! {
        fill: Color::RED,
        stroke: Color::BLUE,
        stroke_width: 3.0,
        stroke_dasharray: vec![5.0, 3.0],
        stroke_dashoffset: 0.0,
    };
    assert_eq!(s.fill, Some(Color::RED));
    assert_eq!(s.stroke, Some(Color::BLUE));
    assert_eq!(s.stroke_width, Some(3.0));
    assert_eq!(s.stroke_dasharray, Some(vec![5.0, 3.0]));
    assert_eq!(s.stroke_dashoffset, Some(0.0));
}

#[test]
fn test_css_macro_transform_extras() {
    let s = css_style! {
        transform-origin: (0.0, 100.0);
    };
    assert_eq!(s.transform_origin, Some([0.0, 100.0]));
}

#[test]
fn test_style_macro_transform_extras() {
    let s = style! {
        skew_x: 15.0,
        skew_y: 10.0,
        transform_origin: (50.0, 50.0),
    };
    assert_eq!(s.skew_x, Some(15.0));
    assert_eq!(s.skew_y, Some(10.0));
    assert_eq!(s.transform_origin, Some([50.0, 50.0]));
}

#[test]
fn test_css_macro_scrollbar() {
    let s = css_style! {
        scrollbar-color: (Color::RED, Color::WHITE);
        scrollbar-width: thin;
    };
    assert_eq!(s.scrollbar_color, Some((Color::RED, Color::WHITE)));
    assert_eq!(s.scrollbar_width, Some(ScrollbarWidth::Thin));
}

#[test]
fn test_css_macro_image_properties() {
    let s = css_style! {
        object-fit: 1;
        object-position: (0.5, 0.0);
    };
    assert_eq!(s.object_fit, Some(1));
    assert_eq!(s.object_position, Some([0.5, 0.0]));
}

#[test]
fn test_style_macro_image_properties() {
    let s = style! {
        object_fit: 0,
        object_position: (0.0, 1.0),
    };
    assert_eq!(s.object_fit, Some(0));
    assert_eq!(s.object_position, Some([0.0, 1.0]));
}

#[test]
fn test_css_macro_filter() {
    let f = CssFilter {
        grayscale: 1.0,
        ..Default::default()
    };
    let s = css_style! {
        filter: f;
    };
    assert!(s.filter.is_some());
    assert_eq!(s.filter.unwrap().grayscale, 1.0);
}

#[test]
fn test_style_macro_filter() {
    let f = CssFilter {
        brightness: 1.5,
        ..Default::default()
    };
    let s = style! {
        filter: f,
    };
    assert!(s.filter.is_some());
    assert_eq!(s.filter.unwrap().brightness, 1.5);
}

#[test]
fn test_css_macro_border_shorthand() {
    let s = css_style! {
        border: (2.0, Color::RED);
    };
    assert_eq!(s.border_width, Some(2.0));
    assert_eq!(s.border_color, Some(Color::RED));
}

#[test]
fn test_css_macro_display_block() {
    let s = css_style! {
        display: block;
    };
    assert_eq!(s.display, Some(StyleDisplay::Block));
}

#[test]
fn test_css_macro_pointer_events() {
    let s = css_style! {
        pointer-events: none;
    };
    assert_eq!(s.pointer_events, Some(PointerEvents::None));
}

#[test]
fn test_style_macro_pointer_events() {
    let s = style! {
        pointer_events_none,
    };
    assert_eq!(s.pointer_events, Some(PointerEvents::None));
}

#[test]
fn test_css_macro_inset() {
    let s = css_style! {
        inset: 10.0;
    };
    assert_eq!(s.top, Some(SideLength::Px(10.0)));
    assert_eq!(s.right, Some(SideLength::Px(10.0)));
    assert_eq!(s.bottom, Some(SideLength::Px(10.0)));
    assert_eq!(s.left, Some(SideLength::Px(10.0)));
}

#[test]
fn test_css_macro_flex_extras() {
    let s = css_style! {
        flex-wrap: nowrap;
        align-items: baseline;
        align-self: stretch;
    };
    assert_eq!(s.flex_wrap, Some(false));
    assert_eq!(s.align_items, Some(StyleAlign::Baseline));
    assert_eq!(s.align_self, Some(StyleAlign::Stretch));
}

#[test]
fn test_css_style_parity_text() {
    let from_css = css_style! {
        color: Color::RED;
        font-size: 16.0;
        letter-spacing: 2.0;
    };
    let from_style = style! {
        text_color: Color::RED,
        font_size: 16.0,
        letter_spacing: 2.0,
    };
    assert_eq!(from_css.text_color, from_style.text_color);
    assert_eq!(from_css.font_size, from_style.font_size);
    assert_eq!(from_css.letter_spacing, from_style.letter_spacing);
}

#[test]
fn test_css_style_parity_position() {
    let from_css = css_style! {
        position: absolute;
        top: 10.0;
        z-index: 5;
    };
    let from_style = style! {
        position: StylePosition::Absolute,
        top: 10.0,
        z_index: 5,
    };
    assert_eq!(from_css.position, from_style.position);
    assert_eq!(from_css.top, from_style.top);
    assert_eq!(from_css.z_index, from_style.z_index);
}

#[test]
fn css_macro_builds_a_stylesheet_of_several_classes() {
    let sheet = css!(
        r#"
        .card { background: #1a2b3c; border-radius: 8px; }
        .card:hover { opacity: 0.5; }
        .title { font-size: 14px; }
        "#
    );
    assert!(sheet.get_class("card").is_some());
    assert!(sheet.get_class("title").is_some());
}

#[test]
fn layer_block_marks_its_rules_as_a_components() {
    let sheet = css!(
        r#"
        @layer components {
            .card { opacity: 0.5; }
            .card:hover { opacity: 0.6; }
        }
        .page { opacity: 0.9; }
        "#
    );
    let card = sheet.get_class("card").expect("layered rule parsed");
    assert!(card.component);
    let page = sheet.get_class("page").expect("unlayered rule parsed");
    assert!(!page.component);
    let hover = sheet
        .get_class_with_state("card", crate::parser::ElementState::Hover)
        .expect("layered state rule parsed");
    assert!(hover.component);
}

#[test]
fn merging_sheets_keeps_properties_the_later_rule_leaves_unset() {
    let mut sheet = css!(r#"@layer components { .card { opacity: 0.5; border-radius: 8px; } }"#);
    sheet.merge(css!(r#".card { border-radius: 0px; }"#));
    let card = sheet.get_class("card").expect("card");
    assert_eq!(card.opacity, Some(0.5), "the layer's opacity was dropped");
    assert_eq!(card.corner_radius.map(|r| r.top_left), Some(0.0));
    assert!(
        !card.component,
        "a merged entry with an app rule is the app's"
    );
}

#[test]
fn color_mix_blends_in_srgb_with_premultiplied_alpha() {
    let rgba = |v: &str| {
        let sheet =
            crate::parser::Stylesheet::parse(&format!(".x {{ background: {v}; }}")).expect("css");
        match sheet.get_class("x").and_then(|s| s.background.clone()) {
            Some(Brush::Solid(c)) => [c.r, c.g, c.b, c.a].map(|v| (v * 255.0).round() as i32),
            other => panic!("{v}: {other:?}"),
        }
    };
    assert_eq!(rgba("color-mix(in srgb, red, blue)"), [128, 0, 128, 255]);
    assert_eq!(rgba("color-mix(in srgb, red 25%, blue)"), [64, 0, 191, 255]);
    assert_eq!(
        rgba("color-mix(in srgb, #ff0000 20%, blue 20%)"),
        [128, 0, 128, 102]
    );
    assert_eq!(
        rgba("color-mix(in srgb, red 8%, transparent)"),
        [255, 0, 0, 20]
    );
}

#[test]
fn shadow_tokens_resolve_through_css_variables() {
    ThemeState::init_default();
    let vars = ThemeState::get().to_css_variable_map();
    let sheet = crate::parser::Stylesheet::parse_with_variables(
        ".x { box-shadow: var(--ui-x-shadow, var(--shadow-md)); }",
        &vars,
    )
    .expect("css");
    let x = sheet.get_class("x").expect("x");
    assert!(!x.shadow.is_empty() || !x.inner_shadow.is_empty());
}

#[test]
fn transform_none_resets_to_identity() {
    let sheet = crate::parser::Stylesheet::parse(".x { transform: none; }").expect("css");
    let t = sheet.get_class("x").and_then(|s| s.transform.clone());
    assert!(matches!(t, Some(Transform::Affine2D(a)) if a == blinc_core::Affine2D::IDENTITY));
}

#[test]
fn em_letter_spacing_and_inherit_keywords_parse() {
    let sheet = crate::parser::Stylesheet::parse(
        ".x { font-size: 20px; letter-spacing: -0.05em; color: currentColor; } .y { font-size: inherit; }",
    )
    .expect("css");
    let x = sheet.get_class("x").expect("x");
    assert_eq!(x.letter_spacing, Some(-1.0));
    assert_eq!(
        x.text_color, None,
        "currentColor leaves the colour inherited"
    );
    assert_eq!(sheet.get_class("y").expect("y").font_size, None);
}

#[test]
fn three_value_spacing_shorthand_is_top_horizontal_bottom() {
    let sheet = crate::parser::Stylesheet::parse(".x { padding: 8px 12px 4px; }").expect("css");
    let p = sheet
        .get_class("x")
        .and_then(|s| s.padding)
        .expect("padding");
    assert_eq!(
        p.sides(),
        [8.0, 12.0, 4.0, 12.0].map(|px| Some(SideLength::Px(px)))
    );
}

#[test]
fn an_unsupported_selector_is_reported_not_dropped_silently() {
    let r = crate::parser::Stylesheet::parse_with_errors(
        ".a { opacity: 0.5; } .b[data-x { opacity: 0.2; } .c { opacity: 0.1; }",
    );
    assert!(r.stylesheet.get_class("a").is_some());
    assert!(
        r.stylesheet.get_class("c").is_some(),
        "the rule after it survives"
    );
    assert!(
        r.errors
            .iter()
            .any(|e| e.message.contains("unsupported selector") && e.message.contains("data-x")),
        "{:?}",
        r.errors.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn animation_none_names_no_keyframes() {
    let sheet = crate::parser::Stylesheet::parse(".x { animation: none; }").expect("css");
    let a = sheet
        .get_class("x")
        .and_then(|s| s.animation.clone())
        .expect("animation");
    assert!(a.name.is_empty());
}

#[test]
fn font_family_keeps_the_stack_up_to_the_first_generic() {
    let sheet = crate::parser::Stylesheet::parse(
        r#".a { font-family: "Noto Sans", system-ui, sans-serif; } .b { font-family: 'JetBrains Mono', monospace; } .c { font-family: serif; }"#,
    )
    .expect("css");
    let fam = |c: &str| {
        sheet
            .get_class(c)
            .and_then(|s| s.font_family.clone())
            .expect(c)
    };
    assert_eq!(fam("a").name.as_deref(), Some("Noto Sans"));
    assert_eq!(fam("a").generic, StyleGenericFont::System);
    assert_eq!(fam("b").name.as_deref(), Some("JetBrains Mono"));
    assert_eq!(fam("b").generic, StyleGenericFont::Monospace);
    assert_eq!(fam("c").name, None);
    assert_eq!(fam("c").generic, StyleGenericFont::Serif);
}

#[test]
fn font_family_stacks_keep_their_order_and_stop_at_a_generic() {
    let sheet = crate::parser::Stylesheet::parse(
        r#".a { font-family: "Inter", 'Helvetica Neue', Arial, sans-serif; } .b { font-family: system-ui, "Inter"; } .c { font-family: Georgia, serif, Arial; }"#,
    )
    .expect("css");
    let fam = |c: &str| {
        sheet
            .get_class(c)
            .and_then(|s| s.font_family.clone())
            .expect(c)
    };
    assert_eq!(
        fam("a").name.as_deref(),
        Some("Inter, Helvetica Neue, Arial")
    );
    assert_eq!(fam("a").generic, StyleGenericFont::SansSerif);
    // `system-ui` always resolves, so the names after it are never reached.
    assert_eq!(fam("b").name, None);
    assert_eq!(fam("b").generic, StyleGenericFont::System);
    assert_eq!(fam("c").name.as_deref(), Some("Georgia"));
    assert_eq!(fam("c").generic, StyleGenericFont::Serif);
}

#[test]
fn a_quoted_family_may_hold_a_comma_and_is_never_a_keyword() {
    let sheet = crate::parser::Stylesheet::parse(
        r#".a { font-family: "Foo, Bar", Arial, sans-serif; } .b { font-family: "serif", Georgia; }"#,
    )
    .expect("css");
    let fam = |c: &str| {
        sheet
            .get_class(c)
            .and_then(|s| s.font_family.clone())
            .expect(c)
    };
    // A name with a comma is written in quotes in the stack so the registry reads it back whole.
    assert_eq!(fam("a").name.as_deref(), Some("\"Foo, Bar\", Arial"));
    assert_eq!(fam("a").generic, StyleGenericFont::SansSerif);
    // Quoted, `serif` is a family called serif, not the generic.
    assert_eq!(fam("b").name.as_deref(), Some("serif, Georgia"));
    assert_eq!(fam("b").generic, StyleGenericFont::System);
}

#[test]
fn border_radius_takes_one_to_four_corner_values() {
    let sheet = crate::parser::Stylesheet::parse(
        ".a { border-radius: 0 0 24px 24px; } .b { border-radius: 4px 8px; } .c { border-radius: 4px 8px 12px; }",
    )
    .expect("css");
    let r = |c: &str| {
        let r = sheet.get_class(c).and_then(|s| s.corner_radius).expect(c);
        (r.top_left, r.top_right, r.bottom_right, r.bottom_left)
    };
    assert_eq!(r("a"), (0.0, 0.0, 24.0, 24.0));
    assert_eq!(r("b"), (4.0, 8.0, 4.0, 8.0));
    assert_eq!(r("c"), (4.0, 8.0, 12.0, 8.0));
}

#[test]
fn percent_calcs_compare_by_form_and_expressions_by_identity() {
    use crate::calc::{CalcContext, parse_calc};
    use crate::element_style::{PercentCalc, PercentExpr};

    let linear = PercentCalc::linear(0.5, 4.0);
    assert_eq!(linear, PercentCalc::linear(0.5, 4.0));
    assert_ne!(linear, PercentCalc::linear(0.6, 4.0));
    assert_ne!(linear, PercentCalc::linear(0.5, 5.0));

    let made = |source: &str| {
        PercentCalc::Expr(PercentExpr::intern(
            parse_calc(source).unwrap(),
            &CalcContext::default(),
        ))
    };
    assert_eq!(made("min(50%, 300px)"), made("min(50%, 300px)"));
    assert_ne!(made("min(50%, 300px)"), made("min(50%, 301px)"));
    assert_ne!(made("min(50%, 300px)"), linear);
}

#[test]
fn an_expression_keeps_its_font_units_and_takes_the_window_when_it_is_resolved() {
    use crate::calc::{CalcContext, parse_calc};
    use crate::element_style::{PercentCalc, PercentExpr};

    let with_font = |font_size, source: &str| {
        let ctx = CalcContext {
            font_size,
            ..CalcContext::default()
        };
        PercentCalc::Expr(PercentExpr::intern(parse_calc(source).unwrap(), &ctx))
    };
    assert_ne!(
        with_font(16.0, "min(50%, 2em)"),
        with_font(20.0, "min(50%, 2em)")
    );
    assert_eq!(
        with_font(16.0, "min(50%, 2em)").resolve(1000.0, (0.0, 0.0)),
        32.0
    );
    assert_eq!(
        with_font(20.0, "min(50%, 2em)").resolve(1000.0, (0.0, 0.0)),
        40.0
    );

    let by_window = with_font(16.0, "min(50%, 10vw)");
    assert_eq!(by_window, with_font(16.0, "min(50%, 10vw)"));
    assert_eq!(by_window.resolve(1000.0, (800.0, 600.0)), 80.0);
    assert_eq!(by_window.resolve(1000.0, (2000.0, 600.0)), 200.0);
    assert!(by_window.uses_viewport());
    assert!(!with_font(16.0, "min(50%, 10px)").uses_viewport());
    assert!(!PercentCalc::linear(0.5, 4.0).uses_viewport());
}

//! Sizes that depend on the parent or on the window, such as `calc(100% - 40px)`,
//! `min(50%, 300px)` or `calc(100vw - 300px)`.
//!
//! Taffy takes such a size as a handle that it passes back, with the size of the parent, to the
//! tree that is laying out. The tree adds the size of the window. Each distinct value is allocated once and lives as long as the
//! process, so a handle is valid in any copy of any style, and two equal values have equal
//! handles.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use taffy::style::{CompactLength, Dimension, LengthPercentage, LengthPercentageAuto, Style};

use crate::element_style::{PercentCalc, SideLength, StyleDimension};

/// Taffy keeps the low 3 bits of a handle for a tag.
#[repr(align(8))]
struct Interned(PercentCalc);

/// What makes two calcs the same handle: the bits of a linear one, the address of an expression.
#[derive(PartialEq, Eq, Hash)]
enum Key {
    Linear(u32, u32),
    Expr(usize),
}

static CALCS: Mutex<Option<HashMap<Key, &'static Interned>>> = Mutex::new(None);

/// Whether any handle that follows the window size exists. While none does, no style is searched
/// for one.
static VIEWPORT_HANDLES: AtomicBool = AtomicBool::new(false);

fn handle(calc: PercentCalc) -> *const () {
    if calc.uses_viewport() {
        VIEWPORT_HANDLES.store(true, Ordering::Relaxed);
    }
    let mut guard = CALCS.lock().unwrap_or_else(|e| e.into_inner());
    let calcs = guard.get_or_insert_with(HashMap::new);
    let key = match calc {
        PercentCalc::Linear { percent, px } => Key::Linear(percent.to_bits(), px.to_bits()),
        PercentCalc::Expr(expr) => Key::Expr(std::ptr::from_ref(expr) as usize),
    };
    let interned = *calcs
        .entry(key)
        .or_insert_with(|| Box::leak(Box::new(Interned(calc))));
    std::ptr::from_ref(interned).cast()
}

/// The length of the size `handle` stands for, in a parent of size `basis` and a window of size
/// `viewport`, as (width, height).
///
/// `handle` must come from this module: the styles of a tree hold no other calc handle.
pub(crate) fn resolve(handle: *const (), basis: f32, viewport: (f32, f32)) -> f32 {
    // SAFETY: `handle` points to an `Interned` that `handle()` leaked, so it is valid and
    // aligned for the rest of the process.
    let interned = unsafe { &*handle.cast::<Interned>() };
    interned.0.resolve(basis, viewport)
}

/// Whether a length is a handle for a size that follows the window.
fn follows_window(length: CompactLength) -> bool {
    // SAFETY: as in `resolve`, a calc handle in a style comes from `handle()`.
    length.is_calc()
        && unsafe { &*length.calc_value().cast::<Interned>() }
            .0
            .uses_viewport()
}

/// Whether any length of `style` follows the window size, so that the style lays out differently
/// when the window is resized.
pub(crate) fn style_follows_window(style: &Style) -> bool {
    if !VIEWPORT_HANDLES.load(Ordering::Relaxed) {
        return false;
    }
    let dimensions = [style.size.width, style.size.height, style.flex_basis];
    let with_auto = [
        style.min_size.width,
        style.min_size.height,
        style.max_size.width,
        style.max_size.height,
        style.margin.left,
        style.margin.right,
        style.margin.top,
        style.margin.bottom,
        style.inset.left,
        style.inset.right,
        style.inset.top,
        style.inset.bottom,
    ];
    let plain = [
        style.padding.left,
        style.padding.right,
        style.padding.top,
        style.padding.bottom,
        style.gap.width,
        style.gap.height,
    ];
    dimensions.iter().any(|d| follows_window(d.into_raw()))
        || with_auto.iter().any(|d| follows_window(d.into_raw()))
        || plain.iter().any(|d| follows_window(d.into_raw()))
}

/// The taffy size for a CSS dimension.
pub(crate) fn dimension(d: StyleDimension) -> Dimension {
    match d {
        StyleDimension::Length(px) => Dimension::length(px),
        StyleDimension::Percent(p) => Dimension::percent(p),
        StyleDimension::Calc(c) => Dimension::calc(handle(c)),
        StyleDimension::Auto => Dimension::auto(),
    }
}

/// The taffy length for one side of padding, or for a gap.
pub(crate) fn length_percentage(side: SideLength) -> LengthPercentage {
    match side {
        SideLength::Px(px) => LengthPercentage::length(px),
        SideLength::Calc(PercentCalc::Linear { percent, px: 0.0 }) => {
            LengthPercentage::percent(percent)
        }
        SideLength::Calc(c) => LengthPercentage::calc(handle(c)),
        // Padding and gaps never hold `auto`. With no length to give, it adds nothing.
        SideLength::Auto => LengthPercentage::length(0.0),
    }
}

/// The taffy length for one side of margin, or for an inset.
pub(crate) fn length_percentage_auto(side: SideLength) -> LengthPercentageAuto {
    match side {
        SideLength::Px(px) => LengthPercentageAuto::length(px),
        SideLength::Calc(PercentCalc::Linear { percent, px: 0.0 }) => {
            LengthPercentageAuto::percent(percent)
        }
        SideLength::Calc(c) => LengthPercentageAuto::calc(handle(c)),
        SideLength::Auto => LengthPercentageAuto::auto(),
    }
}

/// The taffy limit for a CSS dimension, as `min-width` and its kin take it.
pub(crate) fn limit(d: StyleDimension) -> LengthPercentageAuto {
    match d {
        StyleDimension::Length(px) => LengthPercentageAuto::length(px),
        StyleDimension::Percent(p) => LengthPercentageAuto::percent(p),
        StyleDimension::Calc(c) => LengthPercentageAuto::calc(handle(c)),
        StyleDimension::Auto => LengthPercentageAuto::auto(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc(percent: f32, px: f32) -> PercentCalc {
        PercentCalc::linear(percent, px)
    }

    #[test]
    fn equal_values_share_a_handle_and_resolve_against_the_parent() {
        let a = handle(calc(1.0, -40.0));
        assert_eq!(a, handle(calc(1.0, -40.0)));
        assert_ne!(a, handle(calc(1.0, -41.0)));
        assert_eq!(resolve(a, 500.0, (0.0, 0.0)), 460.0);
        assert_eq!(resolve(handle(calc(0.25, 2.0)), 400.0, (0.0, 0.0)), 102.0);
    }

    #[test]
    fn a_handle_has_the_alignment_taffy_needs() {
        for px in 0..20 {
            assert_eq!(handle(calc(0.5, px as f32)) as usize & 0b111, 0);
        }
    }

    use crate::css_parser::Stylesheet;
    use crate::div::div;
    use crate::renderer::RenderTree;

    /// A page of `w` x `h` with a box of height 20 that the rules style.
    fn laid_out(css: &str, w: f32, h: f32) -> RenderTree {
        let page = div().w(w).h(h).child(div().id("box").class("box").h(20.0));
        let mut tree = RenderTree::from_element(&page);
        tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(w, h);
        tree
    }

    fn size_of(tree: &RenderTree) -> (f32, f32) {
        let b = tree
            .get_absolute_bounds(tree.query_by_id("box").expect("box"))
            .expect("bounds");
        (b.width, b.height)
    }

    #[test]
    fn a_width_that_is_a_share_of_the_parent_plus_a_length_follows_the_parent() {
        let mut tree = laid_out(".box { width: calc(100% - 40px); }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 460.0);
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(size_of(&tree).0, 260.0, "laid out again for the new parent");
    }

    #[test]
    fn a_third_of_the_parent_and_a_height_that_is_a_share_of_it() {
        let tree = laid_out(
            ".box { width: calc(100% / 3); height: calc(50% - 4px); }",
            300.0,
            200.0,
        );
        assert_eq!(size_of(&tree), (100.0, 96.0));
    }

    #[test]
    fn min_and_max_width_take_a_share_of_the_parent_plus_a_length() {
        let capped = laid_out(
            ".box { width: 100%; max-width: calc(50% + 10px); }",
            500.0,
            300.0,
        );
        assert_eq!(size_of(&capped).0, 260.0);
        let floored = laid_out(
            ".box { width: 10px; min-width: calc(50% - 10px); }",
            500.0,
            300.0,
        );
        assert_eq!(size_of(&floored).0, 240.0);
    }

    /// A page of `w` x `h` holding a box that the rules style, with a 10 x 10 child.
    fn boxed(css: &str, w: f32, h: f32) -> RenderTree {
        let page = div().w(w).h(h).child(
            div()
                .id("box")
                .class("box")
                .child(div().id("child").w(10.0).h(10.0))
                .child(div().id("second").w(10.0).h(10.0)),
        );
        let mut tree = RenderTree::from_element(&page);
        tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(w, h);
        tree
    }

    fn position_of(tree: &RenderTree, id: &str) -> (f32, f32) {
        let b = tree
            .get_absolute_bounds(tree.query_by_id(id).expect(id))
            .expect("bounds");
        (b.x, b.y)
    }

    #[test]
    fn a_percentage_padding_is_a_share_of_the_width_of_the_parent_on_every_side() {
        let tree = boxed(".box { padding: 10%; }", 500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (50.0, 50.0));
        let tree = boxed(".box { padding: calc(10% + 4px) 0 0 2px; }", 500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (2.0, 54.0));
    }

    #[test]
    fn a_percentage_margin_moves_the_box() {
        let tree = boxed(
            ".box { margin-left: 10%; margin-top: calc(5% - 1px); }",
            500.0,
            300.0,
        );
        assert_eq!(position_of(&tree, "box"), (50.0, 24.0));
    }

    #[test]
    fn a_percentage_gap_separates_the_children() {
        let tree = boxed(
            ".box { display: flex; flex-direction: row; width: 100%; gap: 10%; }",
            500.0,
            300.0,
        );
        assert_eq!(
            position_of(&tree, "second").0 - position_of(&tree, "child").0,
            60.0
        );
        let tree = boxed(
            ".box { display: flex; flex-direction: row; width: 100%; column-gap: calc(10% - 10px); }",
            500.0,
            300.0,
        );
        assert_eq!(
            position_of(&tree, "second").0 - position_of(&tree, "child").0,
            50.0
        );
    }

    #[test]
    fn a_percentage_row_gap_separates_the_rows_of_a_box_with_a_height() {
        let tree = boxed(
            ".box { display: flex; flex-direction: column; height: 100%; row-gap: calc(10% - 10px); }",
            500.0,
            300.0,
        );
        assert_eq!(
            position_of(&tree, "second").1 - position_of(&tree, "child").1,
            30.0
        );
    }

    #[test]
    fn a_percentage_flex_basis_is_a_share_of_the_parent_along_the_flex() {
        let page = |direction: &str| {
            let page = div().w(500.0).h(300.0).child(
                div()
                    .id("box")
                    .class("box")
                    .w_full()
                    .h_full()
                    .child(div().id("child").class("item")),
            );
            let mut tree = RenderTree::from_element(&page);
            tree.set_stylesheet(
                Stylesheet::parse(&format!(
                    ".box {{ display: flex; flex-direction: {direction}; }}
                     .item {{ flex-basis: calc(50% - 10px); flex-grow: 0; flex-shrink: 0; }}"
                ))
                .expect("css"),
            );
            tree.apply_all_stylesheet_styles();
            tree.compute_layout(500.0, 300.0);
            let b = tree
                .get_absolute_bounds(tree.query_by_id("child").unwrap())
                .unwrap();
            (b.width, b.height)
        };
        assert_eq!(page("row").0, 240.0);
        assert_eq!(page("column").1, 140.0);
    }

    #[test]
    fn a_percentage_inset_places_a_positioned_box() {
        let tree = boxed(
            ".box { position: absolute; top: 50%; left: calc(100% - 8px); }",
            500.0,
            300.0,
        );
        assert_eq!(position_of(&tree, "box"), (492.0, 150.0));
    }

    #[test]
    fn the_layout_pass_that_follows_an_update_takes_percentages_too() {
        let page = div().w(500.0).h(300.0).child(
            div()
                .id("box")
                .class("box")
                .child(div().id("child").w(10.0).h(10.0))
                .child(div().id("second").w(10.0).h(10.0)),
        );
        let mut tree = RenderTree::from_element(&page);
        tree.set_stylesheet(
            Stylesheet::parse(
                ".box { position: absolute; top: 50%; left: calc(100% - 8px); width: 200px;
                        display: flex; flex-direction: row; padding: 5%; gap: 10%; }",
            )
            .expect("css"),
        );
        tree.apply_stylesheet_layout_overrides();
        tree.compute_layout(500.0, 300.0);
        assert_eq!(position_of(&tree, "box"), (492.0, 150.0));
        assert_eq!(position_of(&tree, "child"), (492.0 + 25.0, 150.0 + 25.0));
        // The gap is a tenth of the content width: 200 less the padding of 25 on each side.
        assert_eq!(position_of(&tree, "second").0, 492.0 + 25.0 + 10.0 + 15.0);
    }

    #[test]
    fn a_percentage_inset_on_a_sticky_box_has_no_effect() {
        let tree = boxed(
            ".box { position: sticky; top: 50%; left: 10%; }",
            500.0,
            300.0,
        );
        assert_eq!(position_of(&tree, "box"), (0.0, 0.0));
        let node = tree.query_by_id("box").expect("box");
        assert_eq!(
            tree.get_render_node(node).expect("node").props.sticky_top,
            None
        );
    }

    #[test]
    fn a_state_style_maps_percentages_to_taffy_as_the_base_style_does() {
        use taffy::style::{LengthPercentage as Lp, LengthPercentageAuto as Lpa};

        let sheet = Stylesheet::parse(
            ".x { gap: 10%; top: 25%; left: calc(50% - 4px); padding-top: 5%; margin-left: 2%; }",
        )
        .expect("css");
        let es = sheet.get_class("x").expect("rule");
        let mut style = taffy::Style::default();
        RenderTree::apply_element_style_to_taffy(&mut style, es);
        assert_eq!(style.gap.width, Lp::percent(0.1));
        assert_eq!(style.gap.height, Lp::percent(0.1));
        assert_eq!(style.inset.top, Lpa::percent(0.25));
        assert_eq!(
            style.inset.left,
            Lpa::calc(handle(calc(0.5, -4.0))),
            "a share and a length is one handle"
        );
        assert_eq!(style.padding.top, Lp::percent(0.05));
        assert_eq!(style.margin.left, Lpa::percent(0.02));
    }

    #[test]
    fn a_percentage_spacing_follows_the_parent_when_it_changes() {
        let mut tree = boxed(".box { padding: 10%; margin-left: 10%; }", 500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (100.0, 50.0));
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(position_of(&tree, "child"), (60.0, 30.0));
    }

    #[test]
    fn a_div_styled_with_a_share_of_the_parent_takes_it() {
        use crate::element_style::ElementStyle;

        let style = {
            let mut value = ElementStyle::default();
            value.width = Some(StyleDimension::Calc(calc(1.0, -40.0)));
            value.height = Some(StyleDimension::Calc(calc(0.5, 0.0)));
            value
        };
        let mut boxed = div().id("box");
        boxed.set_style(&style);
        let page = div().w(500.0).h(300.0).child(boxed);
        let mut tree = RenderTree::from_element(&page);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(size_of(&tree), (460.0, 150.0));
    }

    /// A page with a box whose width is a share of the page plus `width_px`, and whose
    /// max-width is a share plus `max_px`.
    fn styled_page(width_px: f32, max_px: f32) -> crate::div::Div {
        use crate::element_style::ElementStyle;

        let style = {
            let mut value = ElementStyle::default();
            value.width = Some(StyleDimension::Calc(calc(1.0, width_px)));
            value.max_width = Some(StyleDimension::Calc(calc(1.0, max_px)));
            value
        };
        let mut boxed = div().id("box").h(20.0);
        boxed.set_style(&style);
        div().w(500.0).h(300.0).child(boxed)
    }

    #[test]
    fn a_changed_calc_width_is_a_change_to_the_element() {
        use crate::UpdateResult;

        let mut tree = RenderTree::from_element(&styled_page(-40.0, -10.0));
        tree.compute_layout(500.0, 300.0);
        assert_eq!(size_of(&tree).0, 460.0);
        let result = tree.incremental_update(&styled_page(-50.0, -10.0));
        assert_ne!(result, UpdateResult::NoChanges);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(size_of(&tree).0, 450.0);
    }

    #[test]
    fn a_changed_calc_max_width_is_a_change_to_the_element() {
        use crate::UpdateResult;

        let mut tree = RenderTree::from_element(&styled_page(0.0, -40.0));
        tree.compute_layout(500.0, 300.0);
        assert_eq!(size_of(&tree).0, 460.0);
        let result = tree.incremental_update(&styled_page(0.0, -60.0));
        assert_ne!(result, UpdateResult::NoChanges);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(size_of(&tree).0, 440.0);
    }

    /// A page with a box padded by a share of the page plus `px`, and spaced by the same gap.
    fn padded_page(px: f32) -> crate::div::Div {
        use crate::element_style::{ElementStyle, SideLength, SpacingRect};

        let side = SideLength::Calc(calc(0.1, px));
        let style = {
            let mut value = ElementStyle::default();
            value.padding = Some(SpacingRect::of(side, side, side, side));
            value.gap = Some(side);
            value
        };
        let mut boxed = div().id("box").child(div().id("child").w(10.0).h(10.0));
        boxed.set_style(&style);
        div().w(500.0).h(300.0).child(boxed)
    }

    #[test]
    fn a_div_styled_with_a_calc_gap_takes_it() {
        use crate::element_style::{ElementStyle, SideLength};

        let style = {
            let mut value = ElementStyle::default();
            value.gap = Some(SideLength::Calc(calc(0.1, 4.0)));
            value
        };
        let mut boxed = div()
            .id("box")
            .w(400.0)
            .flex_row()
            .child(div().id("child").w(10.0).h(10.0))
            .child(div().id("second").w(10.0).h(10.0));
        boxed.set_style(&style);
        let page = div().w(500.0).h(300.0).child(boxed);
        let mut tree = RenderTree::from_element(&page);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(position_of(&tree, "second").0, 10.0 + 44.0);
    }

    #[test]
    fn a_changed_calc_padding_or_gap_is_a_change_to_the_element() {
        use crate::UpdateResult;

        let mut tree = RenderTree::from_element(&padded_page(4.0));
        tree.compute_layout(500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (54.0, 54.0));
        let result = tree.incremental_update(&padded_page(6.0));
        assert_ne!(result, UpdateResult::NoChanges);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (56.0, 56.0));
    }

    #[test]
    fn dimensions_keep_the_form_they_were_given() {
        assert_eq!(
            dimension(StyleDimension::Length(8.0)),
            Dimension::length(8.0)
        );
        assert_eq!(
            dimension(StyleDimension::Percent(0.5)),
            Dimension::percent(0.5)
        );
        assert_eq!(dimension(StyleDimension::Auto), Dimension::auto());
        let c = dimension(StyleDimension::Calc(calc(1.0, -40.0)));
        assert_eq!(c, dimension(StyleDimension::Calc(calc(1.0, -40.0))));
        assert_ne!(c, Dimension::length(0.0));
    }

    /// The calc that a width declaration comes to.
    fn width_calc(value: &str) -> PercentCalc {
        let sheet = Stylesheet::parse(&format!("#a {{ width: {value}; }}")).expect("css");
        match sheet.get("a").and_then(|s| s.width) {
            Some(StyleDimension::Calc(c)) => c,
            other => panic!("{value}: {other:?}"),
        }
    }

    #[test]
    fn an_expression_has_one_handle_however_often_it_is_parsed() {
        let a = handle(width_calc("min(50%, 300px)"));
        assert_eq!(a, handle(width_calc("min(50%, 300px)")));
        assert_eq!(a, handle(width_calc("calc(min(50%, 300px))")));
        assert_ne!(a, handle(width_calc("min(50%, 301px)")));
        assert_ne!(a, handle(calc(0.5, 300.0)));
        assert_eq!(a as usize & 0b111, 0);
        assert_eq!(resolve(a, 400.0, (0.0, 0.0)), 200.0);
        assert_eq!(resolve(a, 1000.0, (0.0, 0.0)), 300.0);
    }

    #[test]
    fn a_width_with_min_stops_at_the_length_and_follows_the_parent() {
        let mut tree = laid_out(".box { width: min(50%, 300px); }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 250.0);
        assert!(tree.resize_in_place(1000.0, 300.0));
        assert_eq!(size_of(&tree).0, 300.0);
        assert!(tree.resize_in_place(400.0, 300.0));
        assert_eq!(size_of(&tree).0, 200.0);
    }

    #[test]
    fn clamp_bounds_a_width_on_both_sides() {
        let css = ".box { width: clamp(200px, 50%, 600px); }";
        assert_eq!(size_of(&laid_out(css, 300.0, 300.0)).0, 200.0);
        assert_eq!(size_of(&laid_out(css, 600.0, 300.0)).0, 300.0);
        assert_eq!(size_of(&laid_out(css, 2000.0, 300.0)).0, 600.0);
    }

    #[test]
    fn a_full_width_box_with_a_cap_is_one_declaration() {
        let css = ".box { width: min(100%, 600px); }";
        assert_eq!(size_of(&laid_out(css, 900.0, 300.0)).0, 600.0);
        assert_eq!(size_of(&laid_out(css, 500.0, 300.0)).0, 500.0);
    }

    #[test]
    fn a_height_takes_min_max_and_clamp_too() {
        let tree = laid_out(".box { height: max(10px, 20%); }", 500.0, 300.0);
        assert_eq!(size_of(&tree).1, 60.0);
    }

    #[test]
    fn min_and_max_width_take_min_max_and_clamp() {
        let capped = laid_out(
            ".box { width: 100%; max-width: min(50%, 300px); }",
            1000.0,
            300.0,
        );
        assert_eq!(size_of(&capped).0, 300.0);
        let floored = laid_out(
            ".box { width: 10px; min-width: max(30%, 100px); }",
            500.0,
            300.0,
        );
        assert_eq!(size_of(&floored).0, 150.0);
    }

    #[test]
    fn padding_and_margin_take_min_max_and_clamp() {
        let css = ".box { padding: max(8px, 2%); }";
        assert_eq!(
            position_of(&boxed(css, 500.0, 300.0), "child"),
            (10.0, 10.0)
        );
        assert_eq!(position_of(&boxed(css, 200.0, 300.0), "child"), (8.0, 8.0));
        let css = ".box { margin-left: min(10%, 20px); }";
        assert_eq!(position_of(&boxed(css, 500.0, 300.0), "box").0, 20.0);
        assert_eq!(position_of(&boxed(css, 100.0, 300.0), "box").0, 10.0);
    }

    #[test]
    fn gaps_take_min_max_and_clamp() {
        let between = |css: &str, w: f32| {
            let tree = boxed(css, w, 300.0);
            position_of(&tree, "second").0 - position_of(&tree, "child").0
        };
        let css =
            ".box { display: flex; flex-direction: row; width: 100%; gap: clamp(4px, 2%, 12px); }";
        assert_eq!(between(css, 500.0), 20.0);
        assert_eq!(between(css, 1000.0), 22.0);
        assert_eq!(between(css, 100.0), 14.0);

        let tree = boxed(
            ".box { display: flex; flex-direction: column; height: 100%; row-gap: max(4px, 10%); }",
            500.0,
            300.0,
        );
        assert_eq!(
            position_of(&tree, "second").1 - position_of(&tree, "child").1,
            40.0
        );
    }

    #[test]
    fn insets_take_min_max_and_clamp() {
        let tree = boxed(
            ".box { position: absolute; top: max(2px, 5%); left: min(100%, 120px); }",
            500.0,
            300.0,
        );
        assert_eq!(position_of(&tree, "box"), (120.0, 15.0));
    }

    #[test]
    fn flex_basis_takes_min_max_and_clamp() {
        let page = div().w(500.0).h(300.0).child(
            div()
                .id("box")
                .class("box")
                .w_full()
                .h_full()
                .child(div().id("child").class("item")),
        );
        let mut tree = RenderTree::from_element(&page);
        tree.set_stylesheet(
            Stylesheet::parse(
                ".box { display: flex; flex-direction: row; }
                 .item { flex-basis: min(50%, 120px); flex-grow: 0; flex-shrink: 0; }",
            )
            .expect("css"),
        );
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(500.0, 300.0);
        let b = tree
            .get_absolute_bounds(tree.query_by_id("child").unwrap())
            .unwrap();
        assert_eq!(b.width, 120.0);
    }

    #[test]
    fn a_state_style_maps_an_expression_to_taffy_as_the_base_style_does() {
        use taffy::style::{LengthPercentage as Lp, LengthPercentageAuto as Lpa};

        let sheet = Stylesheet::parse(
            ".x { gap: max(4px, 1%); top: min(10%, 5px); padding-top: clamp(1px, 2%, 9px);
                 margin-left: max(2px, 3%); }",
        )
        .expect("css");
        let es = sheet.get_class("x").expect("rule");
        let mut style = taffy::Style::default();
        RenderTree::apply_element_style_to_taffy(&mut style, es);
        let gap = Lp::calc(handle(width_calc("max(4px, 1%)")));
        assert_eq!((style.gap.width, style.gap.height), (gap, gap));
        assert_eq!(
            style.inset.top,
            Lpa::calc(handle(width_calc("min(10%, 5px)")))
        );
        assert_eq!(
            style.padding.top,
            Lp::calc(handle(width_calc("clamp(1px, 2%, 9px)")))
        );
        assert_eq!(
            style.margin.left,
            Lpa::calc(handle(width_calc("max(2px, 3%)")))
        );
    }

    /// A page whose box takes the padding and gap of a stylesheet through `set_style`.
    fn styled_by_expression(declarations: &str) -> crate::div::Div {
        let sheet = Stylesheet::parse(&format!("#a {{ {declarations} }}")).expect("css");
        let style = sheet.get("a").expect("rule").clone();
        let mut boxed = div()
            .id("box")
            .w(400.0)
            .flex_row()
            .child(div().id("child").w(10.0).h(10.0))
            .child(div().id("second").w(10.0).h(10.0));
        boxed.set_style(&style);
        div().w(500.0).h(300.0).child(boxed)
    }

    #[test]
    fn a_div_styled_with_an_expression_takes_it_and_a_changed_one_is_a_change() {
        use crate::UpdateResult;

        let mut tree = RenderTree::from_element(&styled_by_expression(
            "padding: min(10%, 4px); gap: max(2px, 25%);",
        ));
        tree.compute_layout(500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (4.0, 4.0));
        // The gap is a quarter of the content width, which is 400 less the padding.
        assert_eq!(position_of(&tree, "second").0, 4.0 + 10.0 + 98.0);

        let result = tree.incremental_update(&styled_by_expression(
            "padding: min(10%, 6px); gap: max(2px, 25%);",
        ));
        assert_ne!(result, UpdateResult::NoChanges);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (6.0, 6.0));
    }

    #[test]
    fn a_width_in_vw_and_a_height_in_vh_follow_the_window() {
        // The sheet is parsed here with no window set, and the lengths wait for the layout.
        let mut tree = laid_out(
            ".box { width: 50vw; height: calc(50vh - 10px); }",
            500.0,
            300.0,
        );
        assert_eq!(size_of(&tree), (250.0, 140.0));
        assert!(tree.resize_in_place(300.0, 200.0));
        assert_eq!(size_of(&tree), (150.0, 90.0));
        assert!(tree.resize_in_place(800.0, 600.0));
        assert_eq!(size_of(&tree), (400.0, 290.0));
    }

    /// A page whose box sits in a parent of a fixed size, which a resize does not change.
    fn fixed_parent(css: &str, w: f32, h: f32) -> RenderTree {
        let page = div().w(w).h(h).child(
            div()
                .w(400.0)
                .h(100.0)
                .child(div().id("box").class("box").h(20.0)),
        );
        let mut tree = RenderTree::from_element(&page);
        tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(w, h);
        tree
    }

    #[test]
    fn a_node_whose_parent_keeps_its_size_still_follows_the_window() {
        let mut tree = fixed_parent(".box { width: 50vw; }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 250.0);
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(size_of(&tree).0, 150.0);
    }

    #[test]
    fn a_layout_for_another_size_gives_the_window_to_the_lengths_too() {
        let mut tree = fixed_parent(".box { width: 50vw; }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 250.0);
        // The root is not resized: only the space the layout is for changes.
        tree.compute_layout(300.0, 300.0);
        assert_eq!(size_of(&tree).0, 150.0);
        tree.compute_layout(500.0, 300.0);
        assert_eq!(size_of(&tree).0, 250.0);
    }

    #[test]
    fn min_and_max_width_in_vw_follow_the_window() {
        let mut tree = laid_out(".box { width: 100%; max-width: 40vw; }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 200.0);
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(size_of(&tree).0, 120.0);

        let mut tree = laid_out(".box { width: 10px; min-width: 40vw; }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 200.0);
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(size_of(&tree).0, 120.0);
    }

    #[test]
    fn padding_margin_and_gap_in_vw_follow_the_window() {
        let mut tree = boxed(".box { padding: 5vw; }", 500.0, 300.0);
        assert_eq!(position_of(&tree, "child"), (25.0, 25.0));
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(position_of(&tree, "child"), (15.0, 15.0));

        let mut tree = boxed(
            ".box { margin-left: 10vw; margin-top: 10vh; }",
            500.0,
            300.0,
        );
        assert_eq!(position_of(&tree, "child"), (50.0, 30.0));
        assert!(tree.resize_in_place(300.0, 200.0));
        assert_eq!(position_of(&tree, "child"), (30.0, 20.0));

        let mut tree = boxed(".box { display: flex; gap: 10vw; }", 500.0, 300.0);
        assert_eq!(position_of(&tree, "second").0, 10.0 + 50.0);
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(position_of(&tree, "second").0, 10.0 + 30.0);
    }

    #[test]
    fn an_inset_in_vh_moves_a_positioned_box_with_the_window() {
        let css = ".box { position: absolute; left: 10vw; top: 10vh; width: 20px; }";
        let mut tree = laid_out(css, 500.0, 300.0);
        let b = tree
            .get_absolute_bounds(tree.query_by_id("box").unwrap())
            .unwrap();
        assert_eq!((b.x, b.y), (50.0, 30.0));
        assert!(tree.resize_in_place(300.0, 200.0));
        let b = tree
            .get_absolute_bounds(tree.query_by_id("box").unwrap())
            .unwrap();
        assert_eq!((b.x, b.y), (30.0, 20.0));
    }

    #[test]
    fn a_percentage_and_a_window_length_in_one_expression_take_both_sizes() {
        let mut tree = laid_out(".box { width: min(50%, 20vw); }", 500.0, 300.0);
        assert_eq!(size_of(&tree).0, 100.0);
        assert!(tree.resize_in_place(300.0, 300.0));
        assert_eq!(size_of(&tree).0, 60.0);
        assert!(tree.resize_in_place(100.0, 300.0));
        assert_eq!(size_of(&tree).0, 20.0);
    }

    #[test]
    fn a_style_follows_the_window_when_one_of_its_lengths_does() {
        let follows = |declaration: &str| {
            let sheet = Stylesheet::parse(&format!(".x {{ {declaration} }}")).expect("css");
            let mut style = taffy::Style::default();
            RenderTree::apply_element_style_to_taffy(&mut style, sheet.get_class("x").unwrap());
            style_follows_window(&style)
        };
        for property in [
            "width",
            "height",
            "min-width",
            "min-height",
            "max-width",
            "max-height",
            "flex-basis",
            "margin-left",
            "margin-right",
            "margin-top",
            "margin-bottom",
            "padding-left",
            "padding-right",
            "padding-top",
            "padding-bottom",
            "top",
            "right",
            "bottom",
            "left",
            "gap",
            "row-gap",
            "column-gap",
        ] {
            assert!(
                follows(&format!("{property}: calc(2vw + 1px);")),
                "{property}"
            );
        }
        for declaration in [
            "width: 50%;",
            "padding: 4px;",
            "width: min(50%, 300px);",
            "gap: max(2px, 3%);",
            "margin: calc(100% - 4px) 0;",
        ] {
            assert!(!follows(declaration), "{declaration}");
        }
        assert!(!style_follows_window(&taffy::Style::default()));
    }
}

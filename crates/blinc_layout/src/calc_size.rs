//! Sizes that are a share of the parent plus a length, such as `calc(100% - 40px)`.
//!
//! Taffy takes such a size as a handle that it passes back, with the size of the parent, to the
//! tree that is laying out. Each distinct value is allocated once and lives as long as the
//! process, so a handle is valid in any copy of any style, and two equal values have equal
//! handles.

use std::collections::HashMap;
use std::sync::Mutex;

use taffy::style::{Dimension, LengthPercentageAuto};

use crate::element_style::{PercentCalc, StyleDimension};

/// Taffy keeps the low 3 bits of a handle for a tag.
#[repr(align(8))]
struct Interned(PercentCalc);

static CALCS: Mutex<Option<HashMap<(u32, u32), &'static Interned>>> = Mutex::new(None);

fn handle(calc: PercentCalc) -> *const () {
    let mut guard = CALCS.lock().unwrap_or_else(|e| e.into_inner());
    let calcs = guard.get_or_insert_with(HashMap::new);
    let key = (calc.percent.to_bits(), calc.px.to_bits());
    let interned = *calcs
        .entry(key)
        .or_insert_with(|| Box::leak(Box::new(Interned(calc))));
    std::ptr::from_ref(interned).cast()
}

/// The length of the size `handle` stands for, in a parent of size `basis`.
///
/// `handle` must come from this module: the styles of a tree hold no other calc handle.
pub(crate) fn resolve(handle: *const (), basis: f32) -> f32 {
    // SAFETY: `handle` points to an `Interned` that `handle()` leaked, so it is valid and
    // aligned for the rest of the process.
    let interned = unsafe { &*handle.cast::<Interned>() };
    interned.0.resolve(basis)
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
        PercentCalc { percent, px }
    }

    #[test]
    fn equal_values_share_a_handle_and_resolve_against_the_parent() {
        let a = handle(calc(1.0, -40.0));
        assert_eq!(a, handle(calc(1.0, -40.0)));
        assert_ne!(a, handle(calc(1.0, -41.0)));
        assert_eq!(resolve(a, 500.0), 460.0);
        assert_eq!(resolve(handle(calc(0.25, 2.0)), 400.0), 102.0);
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

    #[test]
    fn a_div_styled_with_a_share_of_the_parent_takes_it() {
        use crate::element_style::ElementStyle;

        let style = ElementStyle {
            width: Some(StyleDimension::Calc(calc(1.0, -40.0))),
            height: Some(StyleDimension::Calc(calc(0.5, 0.0))),
            ..Default::default()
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

        let style = ElementStyle {
            width: Some(StyleDimension::Calc(calc(1.0, width_px))),
            max_width: Some(StyleDimension::Calc(calc(1.0, max_px))),
            ..Default::default()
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
}

//! The viewport a tree's stylesheet is resolved for.
//!
//! A stylesheet can hold `@media` blocks. The tree keeps the sheet as it was set and the sheet
//! it reads rules from, which is the first with the blocks that match the viewport put in. While
//! a resize crosses no breakpoint the two stay the same.
//!
//! The tree applies rules onto the props of the nodes it builds, so a rule that stops matching
//! cannot be taken back in place. When [`RenderTree::set_viewport`] reports a different set of
//! matching blocks, the caller must build the tree again.

use std::sync::Arc;

use crate::css_parser::{MediaEnvironment, Stylesheet, Viewport, set_active_stylesheet};

use super::super::RenderTree;

impl RenderTree {
    /// Tells the tree the size of the area it is laid out in, in logical pixels.
    ///
    /// Returns `true` if the `@media` blocks that match are not the ones that matched before.
    /// The tree then reads its rules from the sheet resolved for the new size, and the nodes
    /// it holds still carry the old rules: the caller builds the tree again.
    ///
    /// A tree with no stylesheet, or one without `@media` blocks, only keeps the size and
    /// returns `false`.
    pub fn set_viewport(&mut self, width: f32, height: f32) -> bool {
        self.resolve_for(Viewport::new(width, height).with_environment(self.media_environment))
    }

    /// Tells the tree what the device reports: the pointer, the pixel density, the colour scheme
    /// and the motion setting that the media features read. A device that reports nothing leaves
    /// those features unmatched.
    ///
    /// Returns `true` under the same terms as [`Self::set_viewport`]. Before a size is set it
    /// only keeps the environment and returns `false`.
    pub fn set_media_environment(&mut self, environment: MediaEnvironment) -> bool {
        if self.media_environment == environment {
            return false;
        }
        self.media_environment = environment;
        match self.viewport {
            Some(viewport) => self.resolve_for(viewport.with_environment(environment)),
            None => false,
        }
    }

    fn resolve_for(&mut self, viewport: Viewport) -> bool {
        if self.viewport == Some(viewport) {
            return false;
        }
        self.viewport = Some(viewport);
        let Some(authored) = self.authored_stylesheet.clone() else {
            return false;
        };
        if !authored.has_media_queries() {
            return false;
        }
        let matches = authored.media_matches(viewport);
        // Before a size is known nothing matches, which is the empty list.
        let unchanged = matches == self.media_matches
            || (self.media_matches.is_empty() && !matches.iter().any(|&on| on));
        if unchanged {
            return false;
        }
        tracing::debug!(
            width = viewport.width,
            height = viewport.height,
            ?matches,
            "the matching @media blocks changed"
        );
        self.use_resolved(&authored, matches);
        true
    }

    /// Lays the tree out for a new window size without building it again.
    ///
    /// Only right for a page whose build does not read the size: the root takes the new size,
    /// and the rest follows from CSS and layout. Returns `false`, and leaves the tree as it is,
    /// when the size changes which `@media` blocks match. The caller then builds the tree again.
    pub fn resize_in_place(&mut self, width: f32, height: f32) -> bool {
        if self.set_viewport(width, height) {
            return false;
        }
        self.resize_root(width, height);
        self.compute_layout(width, height);
        self.update_flip_bounds();
        self.clamp_resting_scroll_offsets();
        true
    }

    /// The size the stylesheet is resolved for, if the tree was told one.
    pub fn viewport(&self) -> Option<Viewport> {
        self.viewport
    }

    /// Keeps `authored` as the sheet that was set, and reads rules from it resolved for the
    /// viewport.
    pub(in crate::renderer) fn install_stylesheet(&mut self, authored: Arc<Stylesheet>) {
        let matches = self
            .viewport
            .filter(|_| authored.has_media_queries())
            .map(|viewport| authored.media_matches(viewport))
            .unwrap_or_default();
        self.authored_stylesheet = Some(Arc::clone(&authored));
        self.use_resolved(&authored, matches);
    }

    fn use_resolved(&mut self, authored: &Arc<Stylesheet>, matches: Vec<bool>) {
        let resolved = match authored.resolve_media(&matches) {
            Some(resolved) => Arc::new(resolved),
            None => Arc::clone(authored),
        };
        self.media_matches = matches;
        self.stylesheet = Some(resolved);
        self.invalidate_mouse_move_pipeline_cache();
        self.rebuild_state_style_table();
    }
}

#[cfg(test)]
mod tests {
    use crate::css_parser::{MediaEnvironment, SchemePreference, Stylesheet};
    use crate::div::{Div, div};
    use crate::renderer::RenderTree;
    use blinc_core::{Brush, Color};

    const CSS: &str = "\
        .panel { background: #ff0000; }\n\
        @media (min-width: 600px) { .panel { background: #0000ff; } }\n";

    fn page() -> Div {
        div()
            .w(800.0)
            .h(600.0)
            .child(div().id("panel").class("panel").w(50.0).h(20.0))
    }

    fn background(tree: &RenderTree) -> Option<Color> {
        let node = tree.query_by_id("panel").expect("panel");
        match tree.get_render_node(node)?.props.background {
            Some(Brush::Solid(color)) => Some(color),
            _ => None,
        }
    }

    /// A tree built the way a runner builds one: the size first, then the sheet, then the pass.
    fn tree_at(width: f32, height: f32) -> RenderTree {
        let mut tree = RenderTree::from_element(&page());
        tree.set_viewport(width, height);
        tree.set_stylesheet(Stylesheet::parse(CSS).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree
    }

    #[test]
    fn a_block_applies_while_its_query_matches_the_size() {
        assert_eq!(background(&tree_at(700.0, 500.0)), Some(Color::BLUE));
        assert_eq!(background(&tree_at(500.0, 500.0)), Some(Color::RED));
    }

    #[test]
    fn a_size_set_after_the_sheet_resolves_it() {
        let mut tree = RenderTree::from_element(&page());
        tree.set_stylesheet(Stylesheet::parse(CSS).expect("css"));
        assert!(tree.set_viewport(700.0, 500.0), "no size was known before");
        tree.apply_all_stylesheet_styles();
        assert_eq!(background(&tree), Some(Color::BLUE));
    }

    #[test]
    fn a_first_size_that_matches_no_block_is_not_a_change() {
        let mut tree = RenderTree::from_element(&page());
        tree.set_stylesheet(Stylesheet::parse(CSS).expect("css"));
        assert!(
            !tree.set_viewport(500.0, 500.0),
            "nothing matched before or now"
        );
        assert!(tree.set_viewport(700.0, 500.0));
    }

    #[test]
    fn a_size_that_crosses_no_breakpoint_changes_nothing() {
        let mut tree = tree_at(700.0, 500.0);
        assert!(!tree.set_viewport(900.0, 500.0));
        assert!(!tree.set_viewport(601.0, 100.0));
        assert!(!tree.set_viewport(601.0, 100.0), "the same size again");
        assert_eq!(tree.viewport().map(|v| v.width), Some(601.0));
    }

    #[test]
    fn crossing_a_breakpoint_reports_it_and_a_new_build_takes_the_rules() {
        let mut tree = tree_at(700.0, 500.0);
        assert!(tree.set_viewport(500.0, 500.0));
        assert!(tree.set_viewport(700.0, 500.0), "and back");

        assert!(tree.set_viewport(500.0, 500.0));
        // The nodes keep what they were styled with, so the caller builds again.
        assert_eq!(background(&tree), Some(Color::BLUE));
        let mut fresh = RenderTree::from_element(&page());
        fresh.set_viewport(500.0, 500.0);
        fresh.set_stylesheet_arc(tree.authored_stylesheet.clone().expect("sheet"));
        fresh.apply_all_stylesheet_styles();
        assert_eq!(background(&fresh), Some(Color::RED));
    }

    #[test]
    fn the_tree_reads_its_rules_from_the_resolved_sheet() {
        let mut tree = tree_at(500.0, 500.0);
        let rules = |tree: &RenderTree| tree.stylesheet().unwrap().complex_rules().len();
        assert_eq!(rules(&tree), 1);
        assert!(tree.set_viewport(700.0, 500.0));
        assert_eq!(
            rules(&tree),
            2,
            "the rule of the block is in the sheet in use"
        );
        assert!(tree.set_viewport(500.0, 500.0));
        assert_eq!(rules(&tree), 1);
    }

    /// A root of the size it was built for, with a child that fills it.
    fn filled(width: f32, height: f32) -> RenderTree {
        let page = div()
            .w(width)
            .h(height)
            .child(div().id("fill").w_full().h_full());
        let mut tree = RenderTree::from_element(&page);
        tree.set_viewport(width, height);
        tree.set_stylesheet(Stylesheet::parse(CSS).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(width, height);
        tree
    }

    fn fill_size(tree: &RenderTree) -> (f32, f32) {
        let b = tree
            .get_absolute_bounds(tree.query_by_id("fill").expect("fill"))
            .expect("bounds");
        (b.width, b.height)
    }

    #[test]
    fn resizing_in_place_lays_the_page_out_for_the_new_size() {
        let mut tree = filled(500.0, 400.0);
        assert_eq!(fill_size(&tree), (500.0, 400.0));
        assert!(tree.resize_in_place(580.0, 450.0));
        assert_eq!(fill_size(&tree), (580.0, 450.0));
        assert!(tree.resize_in_place(520.0, 300.0));
        assert_eq!(fill_size(&tree), (520.0, 300.0));
    }

    #[test]
    fn resizing_in_place_stops_at_a_breakpoint_and_leaves_the_tree_alone() {
        let mut tree = filled(500.0, 400.0);
        assert!(!tree.resize_in_place(700.0, 400.0));
        assert_eq!(
            fill_size(&tree),
            (500.0, 400.0),
            "the page was not laid out"
        );
        assert_eq!(tree.viewport().map(|v| v.width), Some(700.0));
    }

    const DARK_CSS: &str = "\
        .panel { background: #ff0000; }\n\
        @media (prefers-color-scheme: dark) { .panel { background: #0000ff; } }\n";

    fn scheme(scheme: SchemePreference) -> MediaEnvironment {
        MediaEnvironment {
            color_scheme: Some(scheme),
            ..Default::default()
        }
    }

    fn dark_tree(environment: MediaEnvironment) -> RenderTree {
        let mut tree = RenderTree::from_element(&page());
        tree.set_media_environment(environment);
        tree.set_viewport(800.0, 600.0);
        tree.set_stylesheet(Stylesheet::parse(DARK_CSS).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree
    }

    #[test]
    fn what_the_device_reports_picks_the_blocks() {
        assert_eq!(
            background(&dark_tree(scheme(SchemePreference::Dark))),
            Some(Color::BLUE)
        );
        assert_eq!(
            background(&dark_tree(scheme(SchemePreference::Light))),
            Some(Color::RED)
        );
        assert_eq!(
            background(&dark_tree(MediaEnvironment::default())),
            Some(Color::RED),
            "a device that reports nothing matches no device block"
        );
    }

    #[test]
    fn a_change_of_the_environment_reports_a_change_of_blocks() {
        let mut tree = dark_tree(scheme(SchemePreference::Light));
        assert!(!tree.set_media_environment(scheme(SchemePreference::Light)));
        assert!(tree.set_media_environment(scheme(SchemePreference::Dark)));
        assert!(!tree.set_viewport(800.0, 600.0), "the size did not change");
        assert!(tree.set_media_environment(scheme(SchemePreference::Light)));

        let other = MediaEnvironment {
            hover: Some(true),
            ..scheme(SchemePreference::Light)
        };
        assert!(
            !tree.set_media_environment(other),
            "a change that matches the same blocks is not a change of blocks"
        );
        assert_eq!(tree.viewport().map(|v| v.environment), Some(other));
    }

    #[test]
    fn an_environment_set_before_the_size_is_kept_for_it() {
        let mut tree = RenderTree::from_element(&page());
        tree.set_stylesheet(Stylesheet::parse(DARK_CSS).expect("css"));
        assert!(!tree.set_media_environment(scheme(SchemePreference::Dark)));
        assert!(
            tree.set_viewport(800.0, 600.0),
            "the first size matches the block"
        );
    }

    #[test]
    fn a_resize_in_place_keeps_the_environment() {
        let mut tree = dark_tree(scheme(SchemePreference::Dark));
        assert!(tree.resize_in_place(900.0, 600.0));
        assert_eq!(
            tree.viewport().map(|v| v.environment),
            Some(scheme(SchemePreference::Dark))
        );
    }

    #[test]
    fn a_sheet_without_a_block_keeps_the_arc_it_was_given() {
        let sheet = std::sync::Arc::new(Stylesheet::parse(".a { opacity: 0.5; }").expect("css"));
        let mut tree = RenderTree::from_element(&page());
        tree.set_viewport(300.0, 300.0);
        tree.set_stylesheet_arc(std::sync::Arc::clone(&sheet));
        assert!(std::ptr::eq(tree.stylesheet().unwrap(), &*sheet));
        assert!(!tree.set_viewport(900.0, 900.0));
        assert!(std::ptr::eq(tree.stylesheet().unwrap(), &*sheet));
    }
}

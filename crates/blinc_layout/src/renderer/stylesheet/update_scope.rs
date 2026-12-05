//! The stylesheet pass that follows an incremental update, run on the nodes the update can have changed.
//!
//! An update that builds nodes applies the rules to them as it builds them. Two other groups of
//! nodes still need the rules again:
//! - The nodes whose props the update replaced.
//! - The nodes whose matches the new shape can change while the nodes stay as they are. These are
//!   the siblings of a changed node, for `:nth-child`, `:last-child` and the sibling combinators,
//!   and the ancestors, for `:has`.
//!
//! The pass runs the rules on these nodes only. Its cost follows the change and not the size of
//! the tree.
//!
//! When the children of a node change, these nodes can change matches:
//! - The node and its children, for `:nth-child`, `:last-child` and the sibling combinators.
//! - Everything under the node, for a rule like `.row:last-child .cell`, which depends on where an
//!   ancestor sits among its siblings.
//! - The ancestors of the node, for a rule like `.card:has(.badge)`.
//!
//! A rule like `.page:has(.flag) .panel` can match nodes outside these sets, and this pass does not
//! look for them. A stylesheet with such a rule takes the whole-tree pass.

use crate::tree::{LayoutNodeId, NodeSet};

use super::super::{RenderTree, UpdateResult};
use super::layout_scope::{Restyle, has_beyond_subject, has_in_subject};

impl RenderTree {
    /// The stylesheet work that follows `RenderTree::incremental_update`, by what the update
    /// reported.
    pub fn restyle_after_update(
        &mut self,
        result: UpdateResult,
        router: Option<&crate::event_router::EventRouter>,
    ) {
        match result {
            UpdateResult::NoChanges => {}
            UpdateResult::VisualOnly | UpdateResult::LayoutChanged => {
                self.restyle_replaced_nodes(router);
            }
            UpdateResult::ChildrenChanged => self.restyle_after_children_changed(router),
        }
    }

    /// The stylesheet work after an update that built nodes. The nodes whose props the update
    /// replaced take their rules, as after any update. The subtrees it built take what the build
    /// left out. The nodes whose matches the change of children can move take their rules again.
    /// A tree with no record of where the update built, as after the first build, takes the
    /// whole-tree pass.
    pub fn restyle_after_children_changed(
        &mut self,
        router: Option<&crate::event_router::EventRouter>,
    ) {
        let parents = std::mem::take(&mut self.children_changed);
        let roots = std::mem::take(&mut self.subtrees_rebuilt);
        let Some(stylesheet) = self.stylesheet.clone() else {
            self.layout_restyle.clear();
            return;
        };
        let rules = stylesheet.complex_rules();
        if parents.is_empty() || rules.iter().any(|(s, _)| has_beyond_subject(s)) {
            self.props_replaced.clear();
            self.apply_stylesheet_base_styles();
            self.apply_stylesheet_layout_overrides();
            return;
        }

        self.restyle_replaced_nodes(router);

        // What the build of a subtree leaves out: the SVG tag rules, the baked text alignment
        // and the text properties its parent resolved to once the parent was restyled.
        let mut built = Vec::new();
        for &root in &roots {
            if self.render_nodes.contains_key(&root) {
                self.collect_subtree_ids(root, &mut built);
            }
        }
        let built: NodeSet = built.into_iter().collect();

        let reach = self.children_reach(&parents, &stylesheet);
        let reach_nodes: Vec<LayoutNodeId> = reach.iter().copied().collect();
        self.invalidate_mouse_move_pipeline_cache();
        self.apply_base_rules_to_nodes(&stylesheet, &reach_nodes);

        let touched: Vec<LayoutNodeId> = built.union(&reach).copied().collect();
        self.apply_svg_tag_rules(&stylesheet, Some(&touched));
        self.sync_text_align(Some(&touched));
        for &root in &roots {
            if self.render_nodes.contains_key(&root) {
                self.inherit_text_below(root);
            }
        }

        for &parent in &parents {
            self.note_layout_restyle(Restyle::Rows(parent));
        }
        self.apply_stylesheet_layout_overrides_scoped(false);

        if let Some(router) = router {
            self.apply_state_styles_for_subtree(&reach_nodes, router);
        }
    }

    /// The nodes whose matches a change of children under `parents` can move.
    fn children_reach(
        &self,
        parents: &[LayoutNodeId],
        stylesheet: &crate::css_parser::Stylesheet,
    ) -> NodeSet {
        let ancestors = stylesheet
            .complex_rules()
            .iter()
            .any(|(s, _)| has_in_subject(s));
        let positional = stylesheet.reads_ancestor_position();
        let mut nodes = NodeSet::default();
        let mut subtree = Vec::new();
        for &parent in parents {
            if !self.render_nodes.contains_key(&parent) {
                continue;
            }
            if positional {
                subtree.clear();
                self.collect_subtree_ids(parent, &mut subtree);
                nodes.extend(subtree.iter().copied());
            } else {
                nodes.insert(parent);
                nodes.extend(self.layout_tree.children(parent));
            }
            if ancestors {
                nodes.extend(self.layout_tree.ancestors(parent));
            }
        }
        nodes.retain(|node| self.render_nodes.contains_key(node));
        nodes
    }
}

#[cfg(test)]
mod tests {
    use crate::css_parser::Stylesheet;
    use crate::div::{Div, div};
    use crate::renderer::{ElementType, RenderTree, UpdateResult};
    use crate::text::text;
    use blinc_core::{Brush, Color};

    fn tree_of(ui: &Div, css: &str) -> RenderTree {
        let mut tree = RenderTree::from_element(ui);
        tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(400.0, 300.0);
        tree
    }

    fn background_is(tree: &RenderTree, id: &str, color: Color) -> bool {
        let node = tree.query_by_id(id).expect("node");
        let node = tree.get_render_node(node).expect("render node");
        matches!(node.props.background, Some(Brush::Solid(c)) if c == color)
    }

    /// Drops the background of `id`, as if a pass had not run on it since.
    fn clear_background(tree: &mut RenderTree, id: &str) {
        let node = tree.query_by_id(id).expect("node");
        tree.render_nodes
            .get_mut(&node)
            .expect("render node")
            .props
            .background = None;
    }

    /// A witness beside a list of unkeyed rows, `rows` of them.
    fn list_page(rows: usize) -> Div {
        let mut list = div().id("list").w(300.0);
        for _ in 0..rows {
            list = list.child(div().class("row").w(100.0).h(20.0));
        }
        div()
            .w(400.0)
            .h(300.0)
            .child(div().id("witness").class("panel").w(50.0).h(20.0))
            .child(list)
    }

    const LIST_CSS: &str = ".panel { background: #ff0000; } .row { background: #0000ff; }";

    fn row_ids(tree: &RenderTree) -> Vec<crate::tree::LayoutNodeId> {
        let list = tree.query_by_id("list").expect("list");
        tree.layout_tree.children(list)
    }

    fn row_is_blue(tree: &RenderTree, row: crate::tree::LayoutNodeId) -> bool {
        let node = tree.get_render_node(row).expect("row");
        matches!(node.props.background, Some(Brush::Solid(c)) if c == Color::BLUE)
    }

    /// Rows added to a list take their class rules, and a node the update did not touch is left
    /// as it was.
    #[test]
    fn a_node_outside_the_change_is_not_restyled() {
        let mut tree = tree_of(&list_page(2), LIST_CSS);
        clear_background(&mut tree, "witness");

        let result = tree.incremental_update(&list_page(4));
        assert_eq!(result, UpdateResult::ChildrenChanged);
        tree.restyle_after_update(result, None);

        let rows = row_ids(&tree);
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|&row| row_is_blue(&tree, row)));
        assert!(
            tree.get_render_node(tree.query_by_id("witness").unwrap())
                .unwrap()
                .props
                .background
                .is_none(),
            "the whole tree was restyled"
        );
    }

    /// The whole-tree pass is what runs after the first build, which records no change.
    #[test]
    fn a_first_build_takes_the_whole_tree_pass() {
        let mut tree = RenderTree::new();
        tree.set_stylesheet(Stylesheet::parse(LIST_CSS).expect("css"));
        let result = tree.incremental_update(&list_page(2));
        assert_eq!(result, UpdateResult::ChildrenChanged);
        tree.restyle_after_update(result, None);
        assert!(background_is(&tree, "witness", Color::RED));
        assert!(row_ids(&tree).iter().all(|&row| row_is_blue(&tree, row)));
    }

    /// A `:has` before the subject reaches nodes the scoped pass does not follow.
    #[test]
    fn a_has_before_the_subject_takes_the_whole_tree_pass() {
        let css = format!("{LIST_CSS} .page:has(.flag) .panel {{ opacity: 0.5; }}");
        let page = |rows| list_page(rows).class("page");
        let mut tree = tree_of(&page(2), &css);
        clear_background(&mut tree, "witness");

        let result = tree.incremental_update(&page(4));
        assert_eq!(result, UpdateResult::ChildrenChanged);
        tree.restyle_after_update(result, None);
        assert!(background_is(&tree, "witness", Color::RED));
    }

    /// A node that a replaced sibling newly matches beside, by `+`, takes the rule.
    #[test]
    fn a_sibling_of_a_replaced_node_takes_the_rules_it_now_matches() {
        let css = ".a + .b { background: #00ff00; }";
        // No ids among the children of `shell`: an id would key them, and a keyed parent
        // rebuilds its children whole.
        let page = |first: bool| {
            let head: Box<dyn crate::div::ElementBuilder> = if first {
                Box::new(div().w(50.0).h(20.0))
            } else {
                Box::new(text("head").class("a"))
            };
            div().w(400.0).h(300.0).child(
                div()
                    .id("shell")
                    .child_box(head)
                    .child(div().class("b").w(50.0).h(20.0)),
            )
        };
        let mut tree = tree_of(&page(true), css);
        let shell = tree.query_by_id("shell").unwrap();
        let tail = tree.layout_tree.children(shell)[1];
        assert!(
            tree.get_render_node(tail)
                .unwrap()
                .props
                .background
                .is_none()
        );

        let result = tree.incremental_update(&page(false));
        assert_eq!(result, UpdateResult::ChildrenChanged);
        assert_eq!(
            tree.layout_tree.children(shell)[1],
            tail,
            "the sibling keeps its node"
        );
        tree.restyle_after_update(result, None);
        let green = matches!(
            tree.get_render_node(tail).unwrap().props.background,
            Some(Brush::Solid(c)) if c == Color::GREEN
        );
        assert!(green, "the sibling did not take the `+` rule");
    }

    /// A text node built by an update takes the text alignment its class rule sets, in the data
    /// the renderer reads.
    #[test]
    fn a_built_text_node_takes_its_aligned_text_data() {
        let css = ".centered { text-align: center; }";
        let page = |count: usize| {
            let mut shell = div().id("shell");
            for _ in 0..count {
                shell = shell.child(text("hello").class("centered"));
            }
            div().w(400.0).h(300.0).child(shell)
        };
        let mut tree = tree_of(&page(1), css);
        let result = tree.incremental_update(&page(2));
        assert_eq!(result, UpdateResult::ChildrenChanged);
        tree.restyle_after_update(result, None);

        let shell = tree.query_by_id("shell").unwrap();
        let built = tree.layout_tree.children(shell)[1];
        let node = tree.get_render_node(built).unwrap();
        let ElementType::Text(data) = &node.element_type else {
            panic!("a text node");
        };
        assert_eq!(data.align, crate::div::TextAlign::Center);
    }
}

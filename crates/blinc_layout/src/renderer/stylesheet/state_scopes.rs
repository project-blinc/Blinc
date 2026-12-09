//! Rules that read a custom property, the `color` or the `font-size` of a node that a rule with a
//! pointer or focus state sets.
//!
//! `.button:hover { --tint: red }` sets `--tint` on the button while the pointer is over it, and
//! the rules that read `--tint` on the button and below it give something else for as long. The
//! rules with a state apply to the nodes they match, and these rules match what they matched
//! before, so they are found from the scope: a node whose scope under the state differs from
//! its scope without it, and that a rule reads the difference of, is read again under the state.
//! The node is among those that the state pass puts back to their base when the state ends.
//!
//! The cost follows the rules that set such a value, not the tree: a sheet with none has none, and
//! with one a state change reads the scopes of the nodes it matches and of the nodes under them.

use crate::css_parser::Stylesheet;
use crate::tree::{LayoutNodeId, NodeMap, NodeSet};

use super::super::RenderTree;
use super::custom_scope::ScopeCache;

impl RenderTree {
    /// The nodes whose scope differs under the state `scopes` holds, with the base rules of each
    /// that read what differs, in the order of the stylesheet. `holders` are the nodes that hold
    /// the state, and `state` is the same state as the sets the rules are matched with. `within`
    /// limits it to those nodes.
    pub(super) fn state_scope_nodes(
        &self,
        stylesheet: &Stylesheet,
        holders: &[LayoutNodeId],
        state: (&NodeSet, &NodeSet, Option<LayoutNodeId>),
        within: Option<&NodeSet>,
        scopes: &mut ScopeCache,
    ) -> NodeMap<Vec<usize>> {
        let mut out = NodeMap::default();
        let scoped = stylesheet.state_scope_rules();
        if scoped.is_empty() || holders.is_empty() || !stylesheet.needs_custom_scopes() {
            return out;
        }
        let (hovered, pressed, focused) = state;
        let rules = stylesheet.complex_rules();

        // The nodes that match a rule which sets a value, and every node under them.
        let mut reached = NodeSet::default();
        for &index in scoped {
            let selector = &rules[index as usize].0;
            for node in self.state_rule_candidates(selector, holders, hovered, pressed, focused) {
                if self.complex_selector_matches(selector, node, hovered, pressed, focused) {
                    reached.insert(node);
                    reached.extend(self.descendants_of(node));
                }
            }
        }
        if let Some(within) = within {
            reached.retain(|node| within.contains(node));
        }

        let mut without_state = ScopeCache::default();
        let mut nodes: Vec<LayoutNodeId> = reached.into_iter().collect();
        nodes.sort_unstable();
        for node in nodes {
            let under = self.custom_scope(stylesheet, node, scopes);
            let outside = self.custom_scope(stylesheet, node, &mut without_state);
            let differing = outside.differing(&under);
            if differing.is_empty() {
                continue;
            }
            let read: Vec<usize> = self
                .matching_base_rules(node, stylesheet)
                .into_iter()
                .filter(|&i| {
                    rules[i].1.deferred.as_ref().is_some_and(|deferred| {
                        deferred.reads().iter().any(|name| differing.contains(name))
                    })
                })
                .collect();
            if !read.is_empty() {
                out.insert(node, read);
            }
        }
        out
    }
}

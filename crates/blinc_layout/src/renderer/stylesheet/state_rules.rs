//! The rules a pointer or focus state brings to a node: which nodes a rule with a state can
//! match, and the rules that go over a node's base, in cascade order.

use std::borrow::Cow;

use crate::css_parser::{Combinator, ComplexSelector, CompoundSelector};
use crate::element_style::ElementStyle;
use crate::tree::{LayoutNodeId, NodeSet};

use super::super::RenderTree;
use super::custom_scope::ScopeCache;

impl RenderTree {
    /// What goes over a node's base for the state rules `state` that match it, in cascade order
    /// (a component's own rules first, then by specificity, then as written): those rules, with
    /// each other rule of the node's that ranks above the first of them. What ranks below is in
    /// the base already.
    pub(super) fn state_cascade<'s>(
        &self,
        node: LayoutNodeId,
        stylesheet: &'s crate::css_parser::Stylesheet,
        state: &[usize],
        scopes: &mut ScopeCache,
    ) -> Vec<std::borrow::Cow<'s, ElementStyle>> {
        let rules = stylesheet.complex_rules();
        let rank = |i: usize| (Self::rule_order(&rules[i].0, &rules[i].1), i);
        let Some(first) = state.iter().map(|&i| rank(i)).min() else {
            return Vec::new();
        };
        let mut ranked: Vec<_> = state
            .iter()
            .copied()
            .chain(
                self.matching_base_rules(node, stylesheet)
                    .into_iter()
                    .filter(|&i| rank(i) > first),
            )
            .map(|i| {
                (
                    rank(i),
                    self.rule_style(stylesheet, &rules[i].1, node, scopes),
                )
            })
            .collect();
        // The `#id` rule is kept apart from the others, with the specificity of one id.
        if let Some(style) = self
            .element_registry
            .get_id(node)
            .and_then(|id| stylesheet.get(&id))
        {
            let id_rank = ((!style.component, (1, 0, 0)), usize::MAX);
            if id_rank > first {
                ranked.push((id_rank, self.rule_style(stylesheet, style, node, scopes)));
            }
        }
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked.into_iter().map(|(_, style)| style).collect()
    }

    /// The nodes a rule with a pointer or focus state can match: those reachable from a node that
    /// holds the state, through the combinators that follow the state's compound, each step kept
    /// only if it matches the next compound. A superset of the matches, which
    /// `complex_selector_matches` then decides, so what the rule matches is what matching every
    /// node finds, in a cost that follows the nodes holding the state and not the tree.
    pub(super) fn state_rule_candidates(
        &self,
        selector: &ComplexSelector,
        holders: &[LayoutNodeId],
        hovered: &NodeSet,
        pressed: &NodeSet,
        focused: Option<LayoutNodeId>,
    ) -> Vec<LayoutNodeId> {
        let segments = &selector.segments;
        let Some(from) = segments
            .iter()
            .rposition(|(compound, _)| compound.has_state())
        else {
            return Vec::new();
        };
        let matches = |compound: &CompoundSelector, node: LayoutNodeId| {
            self.compound_matches(compound, node, hovered, pressed, focused)
        };
        let mut frontier: Vec<LayoutNodeId> = holders
            .iter()
            .copied()
            .filter(|n| matches(&segments[from].0, *n))
            .collect();
        for i in from..segments.len() - 1 {
            if frontier.is_empty() {
                break;
            }
            let combinator = segments[i].1.unwrap_or(Combinator::Descendant);
            let next = &segments[i + 1].0;
            let mut reached: Vec<LayoutNodeId> = Vec::new();
            for &node in &frontier {
                match combinator {
                    Combinator::Child => reached.extend(self.element_registry.get_children(node)),
                    Combinator::Descendant => {
                        let mut stack = self.element_registry.get_children(node);
                        while let Some(n) = stack.pop() {
                            // Only what matches the next compound is kept, but the walk goes on
                            // through everything under the node.
                            stack.extend(self.element_registry.get_children(n));
                            reached.push(n);
                        }
                    }
                    Combinator::AdjacentSibling => reached.extend(
                        self.element_registry
                            .get_following_siblings(node)
                            .into_iter()
                            .take(1),
                    ),
                    Combinator::GeneralSibling => {
                        reached.extend(self.element_registry.get_following_siblings(node))
                    }
                }
            }
            reached.retain(|n| matches(next, *n));
            reached.sort_unstable();
            reached.dedup();
            frontier = reached;
        }
        frontier
    }
}

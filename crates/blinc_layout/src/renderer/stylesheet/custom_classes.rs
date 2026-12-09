//! Rules that read a custom property, the `color` or the font size of a node, when a class that
//! follows a signal changes one of them.
//!
//! A class that a signal turns on or off changes which rules match the node, and a rule it
//! brings can set a custom property, `color` or `font-size`. Every rule that reads that value,
//! on the node and below it, then gives something else, though what it matches is the same. The
//! rules of a class are layers over the snapshot of the node, and a rule that matched before is
//! in the snapshot. So the rules that read what changed go in a layer of their own, which is
//! read with the new values and dropped with the class, and the rules already in a layer are
//! read again in place.
//!
//! Only the rules that read a value that differs are touched, so a class that changes `--w`
//! leaves the rules that read `--h` as they are.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::css_parser::{CustomScope, Stylesheet};
use crate::element_style::ElementStyle;
use crate::tree::LayoutNodeId;

use super::super::RenderTree;
use super::classes::{Position, rules_naming};
use super::custom_scope::ScopeCache;

/// What a class did, and the layer it owns: the node that has the class and the class.
pub(super) enum ScopeChange {
    Added((LayoutNodeId, Arc<str>)),
    Removed((LayoutNodeId, Arc<str>)),
}

impl RenderTree {
    /// Whether a class coming or going can change the scope of a node: the sheet reads custom
    /// properties, `currentColor` or `em`, and a rule names the class.
    pub(super) fn class_reaches_scopes(&self, stylesheet: &Stylesheet, class: &str) -> bool {
        stylesheet.needs_custom_scopes()
            && (!rules_naming(stylesheet, class, Position::Subject).is_empty()
                || !rules_naming(stylesheet, class, Position::Ancestor).is_empty())
    }

    /// The scopes of `node` and of `descendants`, in that order.
    pub(super) fn scopes_of(
        &self,
        stylesheet: &Stylesheet,
        node: LayoutNodeId,
        descendants: &[LayoutNodeId],
    ) -> Vec<Arc<CustomScope>> {
        let mut cache = ScopeCache::default();
        std::iter::once(node)
            .chain(descendants.iter().copied())
            .map(|n| self.custom_scope(stylesheet, n, &mut cache))
            .collect()
    }

    /// After a class changed on `node`: read again the rules of `node` and of `descendants` that
    /// read a value their scope changed. `before` holds the scopes from before the change, as
    /// [`Self::scopes_of`] returns them.
    pub(super) fn reread_scopes(
        &mut self,
        stylesheet: &Stylesheet,
        node: LayoutNodeId,
        descendants: &[LayoutNodeId],
        before: Vec<Arc<CustomScope>>,
        change: &ScopeChange,
        ease: bool,
    ) {
        let mut cache = ScopeCache::default();
        let nodes = std::iter::once(node).chain(descendants.iter().copied());
        for (at, before) in nodes.zip(before) {
            let after = self.custom_scope(stylesheet, at, &mut cache);
            let changed = before.differing(&after);
            if changed.is_empty() && !matches!(change, ScopeChange::Removed(_)) {
                continue;
            }
            self.eased(at, stylesheet, ease, |tree| {
                tree.reread_node(stylesheet, at, &changed, change)
            });
        }
    }

    fn reread_node(
        &mut self,
        stylesheet: &Stylesheet,
        node: LayoutNodeId,
        changed: &[String],
        change: &ScopeChange,
    ) {
        let rules = stylesheet.complex_rules();
        let reads_changed =
            |i: usize| {
                rules[i].1.deferred.as_ref().is_some_and(|deferred| {
                    deferred.reads().iter().any(|name| changed.contains(name))
                })
            };

        // The layer a removed class owned goes with it, on the node that had the class too.
        if let ScopeChange::Removed(key) = change
            && let Some(entry) = self.dynamic_classes.get_mut(&node)
        {
            entry.inherited.retain(|(k, _)| k != key);
        }

        // Rules already in a layer are read again where they are.
        let layered: HashSet<usize> = self
            .dynamic_classes
            .get(&node)
            .map(|entry| entry.rule_indices().filter(|&i| reads_changed(i)).collect())
            .unwrap_or_default();
        let mut scopes = ScopeCache::default();
        let fresh: HashMap<usize, ElementStyle> = layered
            .iter()
            .map(|&i| {
                let style = self.rule_style(stylesheet, &rules[i].1, node, &mut scopes);
                (i, style.into_owned())
            })
            .collect();
        if let Some(entry) = self.dynamic_classes.get_mut(&node) {
            let layers = entry
                .applied
                .iter_mut()
                .map(|(_, rules)| rules)
                .chain(entry.inherited.iter_mut().map(|(_, rules)| rules));
            for layer in layers {
                for ((_, _, index), style) in layer {
                    if let Some(style_now) = fresh.get(index) {
                        *style = style_now.clone();
                    }
                }
            }
        }

        // The rules that read it go in a layer of this class, which goes with the class. A
        // rule that another class holds in a layer goes in too: when that class goes first,
        // this one still gives the value.
        if let ScopeChange::Added(key) = change {
            let matched = self.matching_base_rules(node, stylesheet);
            let held: HashSet<usize> = self
                .dynamic_classes
                .get(&node)
                .map(|entry| {
                    let own = entry
                        .applied
                        .iter()
                        .filter(|(class, _)| node == key.0 && *class == key.1)
                        .map(|(_, rules)| rules);
                    let inherited = entry
                        .inherited
                        .iter()
                        .filter(|(k, _)| k == key)
                        .map(|(_, rules)| rules);
                    own.chain(inherited)
                        .flatten()
                        .map(|((_, _, index), _)| *index)
                        .collect()
                })
                .unwrap_or_default();
            let stale: Vec<usize> = matched
                .iter()
                .copied()
                .filter(|&i| reads_changed(i) && !held.contains(&i))
                .collect();
            if !stale.is_empty() {
                let rest: Vec<usize> = matched
                    .iter()
                    .copied()
                    .filter(|i| !stale.contains(i))
                    .collect();
                let styles = self.layer_rules(node, stylesheet, &rest, stale);
                self.keep_snapshots(node);
                let entry = self.dynamic_classes.entry(node).or_default();
                match entry.inherited.iter_mut().find(|(k, _)| k == key) {
                    Some((_, rules)) => rules.extend(styles),
                    None => entry.inherited.push((key.clone(), styles)),
                }
            }
        }
        self.refold_node(node);
    }
}

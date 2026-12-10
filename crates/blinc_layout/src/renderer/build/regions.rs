//! Bringing the rows of a list or branch up to date in place.

use std::collections::{HashMap, HashSet};

use crate::div::ElementBuilder;
use crate::region::{RowId, RowNode};
use crate::renderer::RenderTree;
use crate::tree::LayoutNodeId;

impl RenderTree {
    /// Read the source of the region `parent` holds and make the rows match.
    ///
    /// A row that stays keeps its node, so its handlers, bindings, scroll
    /// position and animations stay too. A new row is built and put at its
    /// place, and a row that went is torn down before the scope it was built
    /// under is disposed. Children before and after the rows are not touched.
    pub(crate) fn reconcile_region(
        &mut self,
        parent: LayoutNodeId,
        region_id: u64,
    ) -> crate::property::SideEffects {
        use crate::property::SideEffects;
        let _tree_scope = self.layout_tree.enter_scope();
        let Some(region) = crate::region::region_of(parent, region_id) else {
            return SideEffects::VISUAL;
        };
        if !self.render_nodes.contains_key(&parent) {
            return SideEffects::VISUAL;
        }
        let mut effects = SideEffects::VISUAL;
        let evaluation = region.logic.borrow_mut().evaluate();
        // What a row's `start` queued (a class that takes it out of flow, say)
        // lands in this pass, so the frame never shows the old row and the
        // new one together. Region updates wait for the next drain.
        if evaluation.started {
            let (regions, writes): (Vec<_>, Vec<_>) = self
                .take_pending_property_updates()
                .into_iter()
                .partition(|update| update.region_update.is_some());
            crate::stateful::requeue_partial_updates(regions);
            effects = effects.or(self.apply_partial_property_updates(writes));
        }
        // A row that is leaving is asked again next frame.
        if region.logic.borrow().is_leaving() {
            crate::stateful::queue_region_update(parent, region_id);
        }

        let old_live: Vec<(RowId, Option<LayoutNodeId>)> = region.live.borrow().clone();
        let node_of: HashMap<RowId, Option<LayoutNodeId>> = old_live.iter().copied().collect();
        let old_count = old_live.iter().filter(|(_, node)| node.is_some()).count();

        let children = self.layout_tree.children(parent);
        let start = region.start.min(children.len());
        let end = (start + old_count).min(children.len());
        let head = children[..start].to_vec();
        let tail = children[end..].to_vec();

        // Rows that went: their nodes first, then what they created.
        for id in &evaluation.removed {
            if let Some(Some(node)) = node_of.get(id) {
                self.remove_subtree_nodes(*node);
                self.layout_tree.remove_subtree(*node);
            }
        }
        for id in &evaluation.removed {
            region.logic.borrow_mut().dispose_row(*id);
        }

        // A row that is leaving keeps its place: after the nearest row before
        // it that is still there, or first if there is none.
        let kept: HashSet<RowId> = evaluation
            .rows
            .iter()
            .filter(|plan| matches!(plan.node, RowNode::Keep))
            .map(|plan| plan.id)
            .collect();
        let mut first: Vec<RowId> = Vec::new();
        let mut after: HashMap<RowId, Vec<RowId>> = HashMap::new();
        let mut anchor: Option<RowId> = None;
        for (id, _) in &old_live {
            if kept.contains(id) {
                anchor = Some(*id);
            } else if evaluation.lingering.contains(id) {
                match anchor {
                    Some(anchor) => after.entry(anchor).or_default().push(*id),
                    None => first.push(*id),
                }
            }
        }

        let mut live = Vec::with_capacity(evaluation.rows.len() + evaluation.lingering.len());
        let mut row_nodes: Vec<LayoutNodeId> = Vec::new();
        let mut built: Vec<(Box<dyn ElementBuilder>, LayoutNodeId, RowId)> = Vec::new();
        let linger = |ids: &[RowId], live: &mut Vec<_>, row_nodes: &mut Vec<LayoutNodeId>| {
            for id in ids {
                let node = node_of.get(id).copied().flatten();
                row_nodes.extend(node);
                live.push((*id, node));
            }
        };
        linger(&first, &mut live, &mut row_nodes);
        for plan in evaluation.rows {
            match plan.node {
                RowNode::Keep => {
                    let node = node_of.get(&plan.id).copied().flatten();
                    row_nodes.extend(node);
                    live.push((plan.id, node));
                    if let Some(ids) = after.get(&plan.id) {
                        linger(ids, &mut live, &mut row_nodes);
                    }
                }
                RowNode::Build(builder) => {
                    let node = builder.build(&mut self.layout_tree);
                    crate::region::set_row_key(node, region.id, plan.id);
                    row_nodes.push(node);
                    live.push((plan.id, Some(node)));
                    built.push((builder, node, plan.id));
                }
                RowNode::Empty => live.push((plan.id, None)),
            }
        }
        *region.live.borrow_mut() = live;

        let mut all = head;
        all.extend(row_nodes);
        all.extend(tail);
        // Waiting for an exit to finish does not change the tree's child order or identity.
        if all == children && built.is_empty() && evaluation.removed.is_empty() {
            return effects;
        }
        self.property_paint_revision = self.property_paint_revision.wrapping_add(1);
        effects = effects.or(SideEffects::ALL);
        self.layout_tree.replace_children(parent, all.clone());
        self.element_registry.replace_children(parent, &all);

        if built.is_empty() && evaluation.removed.is_empty() && all.len() == children.len() {
            // Same rows, in whatever order: only the layout moved.
            self.build_generation = self.build_generation.wrapping_add(1);
            self.mint_stable_ids_under(parent);
            self.refresh_stored_hashes_from(parent);
            return effects;
        }

        self.invalidate_mouse_move_pipeline_cache();
        for (builder, node, _) in &built {
            self.register_element_ids_walk(builder.as_ref(), *node);
        }
        self.build_generation = self.build_generation.wrapping_add(1);
        // Only `parent`'s children changed, and the removed rows' ids went with their nodes.
        self.mint_stable_ids_under(parent);
        for (builder, node, _) in &built {
            self.collect_render_props_boxed(builder.as_ref(), *node);
        }
        self.auto_fill_animation_stable_keys();
        self.sweep_stale_handlers();
        self.sweep_stale_css_animations();
        for (_, node, _) in &built {
            self.apply_stylesheet_base_styles_for_subtree(*node, None);
            self.apply_stylesheet_layout_overrides_for_subtree(*node);
        }
        // A row's `start` ran while these were being built, and what it wrote reached no binding
        // that was not registered yet: read the sources again.
        if evaluation.started {
            for (_, node, _) in &built {
                self.refresh_bindings_in_subtree(*node);
            }
        }
        self.refresh_stored_hashes_from(parent);
        effects
    }

    fn refresh_bindings_in_subtree(&self, node: LayoutNodeId) {
        crate::binding::refresh_node(node);
        for child in self.layout_tree.children(node) {
            self.refresh_bindings_in_subtree(child);
        }
    }
}

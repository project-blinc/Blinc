//! Structural Diff and Merge Algorithm for Div Elements
//!
//! This module provides efficient tree diffing and reconciliation for UI elements:
//!
//! - **Hash-based identity**: Content hashes for stable child matching across rebuilds
//! - **Category-level change detection**: Layout, Visual, Children, Handlers
//! - **Tree reconciliation**: Update existing trees with minimal changes
//!
//! # Example
//!
//! ```ignore
//! use blinc_layout::diff::{diff, reconcile, ChangeCategory};
//!
//! let old = div().w(100.0).bg(Color::RED);
//! let new = div().w(100.0).bg(Color::BLUE);
//!
//! let result = diff(&old, &new);
//! assert!(result.changes.visual);      // Background changed
//! assert!(!result.changes.layout);     // Width unchanged
//! ```

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hash, Hasher};

use foldhash::quality::{FixedState, FoldHasher};

use blinc_core::{
    Brush, Color, CornerRadius, GlassStyle, Gradient, GradientStop, ImageBrush, Shadow, Transform,
};
use taffy::Style;

use crate::div::{Div, ElementBuilder, ElementTypeId};
use crate::element::{Material, RenderLayer, RenderProps};
use crate::event_handler::EventHandlers;
use crate::tree::LayoutNodeId;

// =============================================================================
// DivHash - Content Hash for Identity
// =============================================================================

/// Content hash for stable element identity matching.
///
/// Used to detect whether elements have changed and to match children
/// across tree rebuilds even when reordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DivHash(pub u64);

impl DivHash {
    /// Compute hash of a Div's own properties (excluding children).
    ///
    /// This is useful for detecting if a node's properties changed
    /// without considering its descendants.
    pub fn compute(div: &Div) -> Self {
        let mut hasher = element_hasher();
        hash_div_props(div, &mut hasher);
        DivHash(hasher.finish())
    }

    /// Compute hash including the entire subtree (recursive).
    ///
    /// This produces a unique hash for the entire tree structure,
    /// useful for quick equality checks.
    pub fn compute_tree(div: &Div) -> Self {
        let mut hasher = element_hasher();
        hash_div_tree(div, &mut hasher);
        DivHash(hasher.finish())
    }

    /// Compute hash for a trait object ElementBuilder.
    ///
    /// Works with any element type (Div, Text, SVG, etc.)
    pub fn compute_element(element: &dyn ElementBuilder) -> Self {
        let mut hasher = element_hasher();
        hash_element(element, &mut hasher);
        DivHash(hasher.finish())
    }

    /// Compute tree hash for a boxed ElementBuilder: its own hash and its children's tree
    /// hashes, so a subtree's hash is computed once however deep it sits.
    pub fn compute_element_tree(element: &dyn ElementBuilder) -> Self {
        let children: Vec<DivHash> = element
            .children_builders()
            .iter()
            .map(|child| Self::compute_element_tree(child.as_ref()))
            .collect();
        Self::tree_of(
            Self::compute_element(element),
            children.into_iter().map(|c| c.0),
        )
    }

    /// The own, tree and topology hashes of every element below `element` and of `element`
    /// itself, each computed once, keyed by the element's address. Returns the tree and
    /// topology hashes of `element`.
    pub(crate) fn compute_table(
        element: &dyn ElementBuilder,
        table: &mut HashMap<usize, (DivHash, DivHash, DivHash)>,
    ) -> (DivHash, DivHash) {
        let own = Self::compute_element(element);
        let (trees, topologies): (Vec<_>, Vec<_>) = element
            .children_builders()
            .iter()
            .map(|child| Self::compute_table(child.as_ref(), table))
            .unzip();
        let tree = Self::tree_of(own, trees.into_iter().map(|c| c.0));
        let topology = Self::topology_of(element, topologies.into_iter().map(|c| c.0));
        table.insert(element_key(element), (own, tree, topology));
        (tree, topology)
    }

    /// The tree hash of an element with hash `own` whose children have the tree hashes
    /// `children`, in order.
    pub(crate) fn tree_of(own: DivHash, children: impl ExactSizeIterator<Item = u64>) -> Self {
        let mut hasher = element_hasher();
        own.0.hash(&mut hasher);
        children.len().hash(&mut hasher);
        for child in children {
            child.hash(&mut hasher);
        }
        DivHash(hasher.finish())
    }

    /// Compute a structural hash that excludes visual-only properties.
    ///
    /// Two elements with the same structural hash have the same layout,
    /// children structure, and content identity — even if visual properties
    /// (transform, opacity, background, shadow, etc.) differ.
    ///
    /// Used to decide whether a stateful rebuild can take the fast visual-only
    /// update path or needs a full subtree rebuild.
    pub fn compute_structural_tree(element: &dyn ElementBuilder) -> Self {
        let mut hasher = element_hasher();
        hash_element_structural(element, &mut hasher);
        DivHash(hasher.finish())
    }

    /// Compute a hash of the element's *topology* — element type, identity,
    /// content (text / SVG / image source), and the same recursive shape of
    /// the child tree, but **excluding** the taffy layout style.
    ///
    /// Pair with [`Self::compute_structural_tree`] to discriminate three
    /// stateful-refresh paths:
    /// - topology matches AND structural matches → visual-only update
    ///   (just re-apply render props in place)
    /// - topology matches AND structural differs → layout-prop update
    ///   (patch taffy `Style` on existing nodes + recompute layout; no
    ///   children teardown)
    /// - topology differs → full structural rebuild
    ///
    /// The middle path is what makes spring-animated `.w()` / `.h()` /
    /// `.left()` cheap. Without it, every spring tick tears down and
    /// reconstructs the entire Stateful subtree because the layout
    /// dimensions flow through the structural hash.
    pub fn compute_topology_tree(element: &dyn ElementBuilder) -> Self {
        let children: Vec<DivHash> = element
            .children_builders()
            .iter()
            .map(|child| Self::compute_topology_tree(child.as_ref()))
            .collect();
        Self::topology_of(element, children.into_iter().map(|c| c.0))
    }

    /// The part of the topology hash that belongs to `element` alone: its kind, identity and
    /// content, without its children.
    pub(crate) fn own_topology_of(element: &dyn ElementBuilder) -> Self {
        let mut hasher = element_hasher();
        hash_element_topology(element, &mut hasher);
        DivHash(hasher.finish())
    }

    /// The topology hash of `element` whose children have the topology hashes `children`,
    /// in order.
    pub(crate) fn topology_of(
        element: &dyn ElementBuilder,
        children: impl ExactSizeIterator<Item = u64>,
    ) -> Self {
        Self::topology_with_own(Self::own_topology_of(element), children)
    }

    /// The topology hash of a node whose own part, see [`Self::own_topology_of`], is `own` and
    /// whose children have the topology hashes `children`, in order. It is what
    /// [`Self::topology_of`] gives for the element, so a stored hash can be worked out again
    /// from the stored hashes of the children.
    pub(crate) fn topology_with_own(
        own: DivHash,
        children: impl ExactSizeIterator<Item = u64>,
    ) -> Self {
        let mut hasher = element_hasher();
        own.0.hash(&mut hasher);
        children.len().hash(&mut hasher);
        for child in children {
            child.hash(&mut hasher);
        }
        DivHash(hasher.finish())
    }
}

/// A hasher for the element hashes. They only tell two element trees apart inside one process, so
/// a fixed seed is enough, and the speed matters because an update hashes every element.
fn element_hasher() -> FoldHasher<'static> {
    const STATE: FixedState = FixedState::with_seed(0);
    STATE.build_hasher()
}

/// What a table of element hashes is keyed by: where the element is, which holds for as long as
/// the tree it was computed from does.
pub(crate) fn element_key(element: &dyn ElementBuilder) -> usize {
    element as *const dyn ElementBuilder as *const () as usize
}

// =============================================================================
// ChangeCategory - What Changed
// =============================================================================

/// Categories of changes between two Div elements.
///
/// Used to determine what kind of update is needed:
/// - Visual-only changes can use prop updates (no layout)
/// - Layout changes require re-layout computation
/// - Children changes may require subtree rebuilds
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChangeCategory {
    /// Layout-affecting properties changed (size, padding, margin, flex, position).
    /// Requires layout recomputation.
    pub layout: bool,

    /// Visual-only properties changed (background, shadow, opacity, transform).
    /// Can be updated via prop update without layout.
    pub visual: bool,

    /// Children changed (added, removed, reordered, or modified).
    pub children: bool,

    /// Event handlers changed (handlers added or removed).
    pub handlers: bool,
}

impl ChangeCategory {
    /// Create a ChangeCategory with no changes.
    pub fn none() -> Self {
        Self::default()
    }

    /// Returns true if any category has changes.
    pub fn any(&self) -> bool {
        self.layout || self.visual || self.children || self.handlers
    }

    /// Returns true if only visual properties changed.
    ///
    /// When true, the change can be applied via prop update without layout.
    pub fn visual_only(&self) -> bool {
        self.visual && !self.layout && !self.children
    }

    /// Returns true if layout needs recomputation.
    pub fn needs_layout(&self) -> bool {
        self.layout || self.children
    }
}

// =============================================================================
// DiffResult - Diff Output
// =============================================================================

/// Result of diffing two Div elements.
#[derive(Clone, Debug)]
pub struct DiffResult {
    /// What categories of changes occurred.
    pub changes: ChangeCategory,

    /// Children diff results (how children changed).
    pub child_diffs: Vec<ChildDiff>,

    /// Hash of the old element.
    pub old_hash: DivHash,

    /// Hash of the new element.
    pub new_hash: DivHash,
}

/// Result of diffing a single child position.
#[derive(Clone, Debug)]
pub enum ChildDiff {
    /// Child was unchanged (same hash, same position).
    Unchanged { index: usize },

    /// Child moved from one position to another (same hash).
    Moved {
        old_index: usize,
        new_index: usize,
        hash: DivHash,
    },

    /// Child was modified (content changed, matched by position).
    Modified {
        old_index: usize,
        new_index: usize,
        diff: Box<DiffResult>,
    },

    /// New child was added.
    Added { index: usize, hash: DivHash },

    /// Old child was removed.
    Removed { index: usize, hash: DivHash },
}

// =============================================================================
// ReconcileActions - What to Do
// =============================================================================

/// Actions to take after reconciling a diff.
#[derive(Default)]
pub struct ReconcileActions {
    /// Prop updates to queue (visual-only changes).
    /// Routed through `queue_prop_update` → the unified property channel
    /// drained by every platform runner.
    pub prop_updates: Vec<(LayoutNodeId, RenderProps)>,

    /// Node IDs of subtrees that need rebuilding.
    /// The caller should use these with `PendingSubtreeRebuild`.
    pub subtree_rebuild_ids: Vec<LayoutNodeId>,

    /// Whether layout needs recomputation.
    pub needs_layout: bool,
}

// =============================================================================
// Core Diff Functions
// =============================================================================

/// Compare two Div elements and produce a DiffResult.
///
/// # Example
///
/// ```ignore
/// let old = div().w(100.0).bg(Color::RED);
/// let new = div().w(200.0).bg(Color::RED);
///
/// let result = diff(&old, &new);
/// assert!(result.changes.layout);  // Width changed
/// assert!(!result.changes.visual); // Background unchanged
/// ```
pub fn diff(old: &Div, new: &Div) -> DiffResult {
    let old_hash = DivHash::compute(old);
    let new_hash = DivHash::compute(new);

    let mut changes = ChangeCategory::none();

    // Quick path: if hashes match, only diff children
    if old_hash == new_hash {
        let child_diffs = diff_children(&old.children, &new.children);
        if child_diffs
            .iter()
            .any(|d| !matches!(d, ChildDiff::Unchanged { .. }))
        {
            changes.children = true;
        }

        return DiffResult {
            changes,
            child_diffs,
            old_hash,
            new_hash,
        };
    }

    // Detailed comparison for changed elements
    changes.layout = detect_layout_changes(&old.style, &new.style);
    changes.visual = detect_visual_changes(old, new);
    changes.handlers = detect_handler_changes(&old.event_handlers, &new.event_handlers);

    // Diff children
    let child_diffs = diff_children(&old.children, &new.children);
    if child_diffs
        .iter()
        .any(|d| !matches!(d, ChildDiff::Unchanged { .. }))
    {
        changes.children = true;
    }

    DiffResult {
        changes,
        child_diffs,
        old_hash,
        new_hash,
    }
}

/// Diff children using content-hash-based matching.
///
/// This algorithm:
/// 1. Computes hashes for all children
/// 2. Matches children by hash (handles reordering)
/// 3. Detects additions, removals, and modifications
pub fn diff_children(
    old_children: &[Box<dyn ElementBuilder>],
    new_children: &[Box<dyn ElementBuilder>],
) -> Vec<ChildDiff> {
    // Compute hashes for all children
    let old_hashes: Vec<DivHash> = old_children
        .iter()
        .map(|c| DivHash::compute_element_tree(c.as_ref()))
        .collect();

    let new_hashes: Vec<DivHash> = new_children
        .iter()
        .map(|c| DivHash::compute_element_tree(c.as_ref()))
        .collect();

    // Build hash -> indices map for old children
    let mut old_hash_map: HashMap<DivHash, Vec<usize>> = HashMap::new();
    for (i, hash) in old_hashes.iter().enumerate() {
        old_hash_map.entry(*hash).or_default().push(i);
    }

    let mut results = Vec::new();
    let mut matched_old_indices: HashSet<usize> = HashSet::new();
    let mut added_indices: Vec<usize> = Vec::new();

    // First pass: match by hash (finds unchanged/moved children)
    for (new_idx, new_hash) in new_hashes.iter().enumerate() {
        if let Some(old_indices) = old_hash_map.get_mut(new_hash)
            && let Some(old_idx) = old_indices.pop()
        {
            matched_old_indices.insert(old_idx);
            if old_idx == new_idx {
                results.push(ChildDiff::Unchanged { index: new_idx });
            } else {
                results.push(ChildDiff::Moved {
                    old_index: old_idx,
                    new_index: new_idx,
                    hash: *new_hash,
                });
            }
            continue;
        }

        // No hash match - mark as potentially added
        added_indices.push(new_idx);
        results.push(ChildDiff::Added {
            index: new_idx,
            hash: *new_hash,
        });
    }

    // Second pass: find removed children
    let mut removed_indices: Vec<usize> = Vec::new();
    for (old_idx, old_hash) in old_hashes.iter().enumerate() {
        if !matched_old_indices.contains(&old_idx) {
            removed_indices.push(old_idx);
            results.push(ChildDiff::Removed {
                index: old_idx,
                hash: *old_hash,
            });
        }
    }

    // Third pass: try to match Added with Removed at same index (Modified detection)
    // This handles cases where a child changed content at the same position
    let mut modified_pairs: Vec<(usize, usize)> = Vec::new(); // (result_idx_add, result_idx_rem)

    for (add_result_idx, add_diff) in results.iter().enumerate() {
        if let ChildDiff::Added { index: new_idx, .. } = add_diff {
            for (rem_result_idx, rem_diff) in results.iter().enumerate() {
                if let ChildDiff::Removed { index: old_idx, .. } = rem_diff
                    && new_idx == old_idx
                {
                    // Same position: likely a modification
                    modified_pairs.push((add_result_idx, rem_result_idx));
                }
            }
        }
    }

    // Replace Add/Remove pairs at same index with Modified
    // We need to do this carefully to not invalidate indices
    let mut indices_to_remove: HashSet<usize> = HashSet::new();
    let mut modifications: Vec<(usize, ChildDiff)> = Vec::new();

    for (add_idx, rem_idx) in modified_pairs {
        if let (
            ChildDiff::Added { index: new_idx, .. },
            ChildDiff::Removed { index: old_idx, .. },
        ) = (&results[add_idx], &results[rem_idx])
        {
            // Recursively diff the children to get detailed changes
            let child_diff = diff_elements(
                old_children[*old_idx].as_ref(),
                new_children[*new_idx].as_ref(),
            );

            modifications.push((
                add_idx,
                ChildDiff::Modified {
                    old_index: *old_idx,
                    new_index: *new_idx,
                    diff: Box::new(child_diff),
                },
            ));
            indices_to_remove.insert(add_idx);
            indices_to_remove.insert(rem_idx);
        }
    }

    // Apply modifications
    for (idx, modification) in modifications {
        results[idx] = modification;
    }

    // Remove replaced entries (in reverse order to preserve indices)
    let mut indices_vec: Vec<usize> = indices_to_remove.into_iter().collect();
    indices_vec.sort_by(|a, b| b.cmp(a)); // Sort descending

    // Only remove the Removed entries, as Modified replaced Added
    for idx in indices_vec {
        if matches!(results[idx], ChildDiff::Removed { .. }) {
            results.remove(idx);
        }
    }

    results
}

/// Diff two ElementBuilder trait objects.
pub fn diff_elements(old: &dyn ElementBuilder, new: &dyn ElementBuilder) -> DiffResult {
    let old_hash = DivHash::compute_element(old);
    let new_hash = DivHash::compute_element(new);

    let mut changes = ChangeCategory::none();

    // Quick path
    if old_hash == new_hash {
        let child_diffs = diff_children(old.children_builders(), new.children_builders());
        if child_diffs
            .iter()
            .any(|d| !matches!(d, ChildDiff::Unchanged { .. }))
        {
            changes.children = true;
        }
        return DiffResult {
            changes,
            child_diffs,
            old_hash,
            new_hash,
        };
    }

    // Check element type
    if old.element_type_id() != new.element_type_id() {
        // Different types - everything changed
        changes.layout = true;
        changes.visual = true;
        changes.children = true;
        return DiffResult {
            changes,
            child_diffs: vec![],
            old_hash,
            new_hash,
        };
    }

    // Compare render props for visual changes
    let old_props = old.render_props();
    let new_props = new.render_props();
    changes.visual = !render_props_eq(&old_props, &new_props);

    // For layout changes, we'd need access to the style
    // Since ElementBuilder doesn't expose style directly, mark as layout change
    // if the element hash changed and visual didn't explain it
    if !changes.visual && old_hash != new_hash {
        changes.layout = true;
    }

    // Diff children
    let child_diffs = diff_children(old.children_builders(), new.children_builders());
    if child_diffs
        .iter()
        .any(|d| !matches!(d, ChildDiff::Unchanged { .. }))
    {
        changes.children = true;
    }

    DiffResult {
        changes,
        child_diffs,
        old_hash,
        new_hash,
    }
}

// =============================================================================
// Change Detection Functions
// =============================================================================

/// Detect if layout-affecting properties changed.
pub fn detect_layout_changes(old: &Style, new: &Style) -> bool {
    // Display & position
    old.display != new.display
        || old.position != new.position
        || old.overflow != new.overflow
        // Flex container
        || old.flex_direction != new.flex_direction
        || old.flex_wrap != new.flex_wrap
        || old.justify_content != new.justify_content
        || old.align_items != new.align_items
        || old.align_content != new.align_content
        || old.gap != new.gap
        // Flex item
        || old.flex_grow != new.flex_grow
        || old.flex_shrink != new.flex_shrink
        || old.flex_basis != new.flex_basis
        || old.align_self != new.align_self
        // Size
        || old.size != new.size
        || old.min_size != new.min_size
        || old.max_size != new.max_size
        || old.aspect_ratio != new.aspect_ratio
        // Spacing
        || old.margin != new.margin
        || old.padding != new.padding
        || old.border != new.border
        || old.inset != new.inset
}

/// Detect if visual-only properties changed.
pub fn detect_visual_changes(old: &Div, new: &Div) -> bool {
    !brush_eq(&old.background, &new.background)
        || old.border_radius != new.border_radius
        || old.render_layer != new.render_layer
        || !material_eq(&old.material, &new.material)
        || !shadow_stack_eq(&old.shadow, &new.shadow)
        || !transform_eq(&old.transform, &new.transform)
        || !f32_eq(old.opacity, new.opacity)
}

/// Detect if event handlers changed (by registered event types).
pub fn detect_handler_changes(old: &EventHandlers, new: &EventHandlers) -> bool {
    let old_types: HashSet<_> = old.event_types().collect();
    let new_types: HashSet<_> = new.event_types().collect();
    old_types != new_types
}

// =============================================================================
// Reconciliation Functions
// =============================================================================

/// Apply a diff result to reconcile old into new.
///
/// Returns the actions needed to update the render tree.
pub fn reconcile(
    diff: &DiffResult,
    old: &mut Div,
    new: &Div,
    node_id: Option<LayoutNodeId>,
) -> ReconcileActions {
    let mut actions = ReconcileActions::default();

    // If only visual changes, queue prop update
    if diff.changes.visual_only() {
        if let Some(id) = node_id {
            actions.prop_updates.push((id, new.render_props()));
        }
        // Apply visual changes to old
        apply_visual_changes(old, new);
        return actions;
    }

    // If layout changed, apply layout changes and mark for relayout
    if diff.changes.layout {
        apply_layout_changes(old, new);
        actions.needs_layout = true;
    }

    // Also apply visual changes if they exist
    if diff.changes.visual {
        apply_visual_changes(old, new);
    }

    // If children changed, handle child reconciliation
    if diff.changes.children {
        reconcile_children(&diff.child_diffs, old, new, node_id, &mut actions);
    }

    actions
}

/// Apply visual-only changes from new to old.
fn apply_visual_changes(old: &mut Div, new: &Div) {
    old.background = new.background.clone();
    old.border_radius = new.border_radius;
    old.border_color = new.border_color;
    old.border_width = new.border_width;
    old.render_layer = new.render_layer;
    old.material = new.material.clone();
    old.shadow = new.shadow.clone();
    old.transform = new.transform.clone();
    old.opacity = new.opacity;
}

/// Apply layout-affecting changes from new to old.
fn apply_layout_changes(old: &mut Div, new: &Div) {
    old.style = new.style.clone();
}

/// Reconcile children based on diff results.
fn reconcile_children(
    _diffs: &[ChildDiff],
    _old: &mut Div,
    _new: &Div,
    parent_node_id: Option<LayoutNodeId>,
    actions: &mut ReconcileActions,
) {
    // For now, we trigger a subtree rebuild when children change
    // A more sophisticated implementation could reorder/update in place
    if let Some(parent_id) = parent_node_id {
        // Mark that layout needs to be recomputed
        actions.needs_layout = true;
        // The actual subtree rebuild would be queued by the caller
        // using the PendingSubtreeRebuild mechanism
        let _ = parent_id; // Suppress unused warning
    }
}

// =============================================================================
// Hash Helper Functions
// =============================================================================

/// Hash a Div's own properties (not including children).
fn hash_accessibility(element: &dyn ElementBuilder, hasher: &mut impl Hasher) {
    if let Some(s) = element.accessibility_semantics() {
        1_u8.hash(hasher);
        s.role.hash(hasher);
        s.children.hash(hasher);
        s.actions.hash(hasher);
        s.live.hash(hasher);
        if let Some(binding) = &s.binding {
            (std::sync::Arc::as_ptr(&binding.read) as *const () as usize).hash(hasher);
            (std::sync::Arc::as_ptr(&binding.action) as *const () as usize).hash(hasher);
        }
    } else {
        0_u8.hash(hasher);
    }
}

fn hash_div_props(div: &Div, hasher: &mut impl Hasher) {
    hash_accessibility(div, hasher);
    hash_style(&div.style, hasher);
    hash_option_brush(&div.background, hasher);
    hash_corner_radius(&div.border_radius, hasher);
    // Hash border properties
    if let Some(color) = &div.border_color {
        1u8.hash(hasher);
        hash_color(color, hasher);
    } else {
        0u8.hash(hasher);
    }
    hash_f32(div.border_width, hasher);
    hash_render_layer(&div.render_layer, hasher);
    hash_option_material(&div.material, hasher);
    hash_shadow_stack(&div.shadow, hasher);
    hash_option_transform(&div.transform, hasher);
    hash_f32(div.opacity, hasher);
    div.classes.len().hash(hasher);
    for class in &div.classes {
        class.hash(hasher);
    }
}

/// Hash a Div including its entire subtree.
fn hash_div_tree(div: &Div, hasher: &mut impl Hasher) {
    hash_div_props(div, hasher);

    // Hash children count and each child
    div.children.len().hash(hasher);
    for child in &div.children {
        DivHash::compute_element_tree(child.as_ref()).0.hash(hasher);
    }
}

/// Hash an ElementBuilder (without children).
fn hash_element(element: &dyn ElementBuilder, hasher: &mut impl Hasher) {
    hash_accessibility(element, hasher);
    // Hash element type using discriminant
    std::mem::discriminant(&element.element_type_id()).hash(hasher);

    // Hash layout style (size, padding, margin, flex, etc.)
    // This is critical for detecting layout changes like resize
    if let Some(style) = element.layout_style() {
        1u8.hash(hasher); // Marker that style is present
        hash_style(style, hasher);
    } else {
        0u8.hash(hasher); // Marker that style is absent
    }

    // Hash render props (visual properties). A Div's come from its fields, with no RenderProps built.
    match element.as_div() {
        Some(div) => div.hash_render_inputs(hasher),
        None => hash_render_props(&element.render_props(), hasher),
    }

    // Classes select the stylesheet rules that apply, so a change of class is a visual change
    // even when nothing else differs.
    let classes = element.element_classes();
    classes.len().hash(hasher);
    for class in classes {
        class.hash(hasher);
    }

    // Hash type-specific data
    if let Some(text_info) = element.text_render_info() {
        text_info.content.hash(hasher);
        hash_f32(text_info.font_size, hasher);
        // color is [f32; 4]
        for c in &text_info.color {
            hash_f32(*c, hasher);
        }
    }

    if let Some(svg_info) = element.svg_render_info() {
        svg_info.source.hash(hasher);
        if let Some(tint) = &svg_info.tint {
            hash_color(tint, hasher);
        }
    }

    if let Some(image_info) = element.image_render_info() {
        image_info.source.hash(hasher);
        image_info.object_fit.hash(hasher);
        hash_f32(image_info.object_position[0], hasher);
        hash_f32(image_info.object_position[1], hasher);
        hash_f32(image_info.opacity, hasher);
        hash_f32(image_info.border_radius, hasher);
    }
}

/// Hash an ElementBuilder's structural properties (excluding visual-only props).
///
/// Includes: element type, layout style, element ID, text content, SVG/image source,
/// children count and their structural hashes.
/// Excludes: transform, opacity, background, shadow, material, corner_radius, render_layer.
fn hash_element_structural(element: &dyn ElementBuilder, hasher: &mut impl Hasher) {
    // Element type
    std::mem::discriminant(&element.element_type_id()).hash(hasher);

    // Layout style (all layout-affecting properties)
    if let Some(style) = element.layout_style() {
        1u8.hash(hasher);
        hash_style(style, hasher);
    } else {
        0u8.hash(hasher);
    }

    // Element ID (identity)
    if let Some(id) = element.element_id() {
        1u8.hash(hasher);
        id.hash(hasher);
    } else {
        0u8.hash(hasher);
    }

    // Type-specific structural content
    if let Some(text_info) = element.text_render_info() {
        text_info.content.hash(hasher);
        hash_f32(text_info.font_size, hasher);
    }

    if let Some(svg_info) = element.svg_render_info() {
        svg_info.source.hash(hasher);
    }

    if let Some(image_info) = element.image_render_info() {
        image_info.source.hash(hasher);
    }

    // Children (recursive)
    let children = element.children_builders();
    children.len().hash(hasher);
    for child in children {
        hash_element_structural(child.as_ref(), hasher);
    }
}

/// The element's own part of [`DivHash::compute_topology_tree`]: like
/// [`hash_element_structural`] without its children, and skipping `hash_style` so that
/// animated layout dimensions don't bump the hash. Element identity, element type and
/// text / SVG / image content participate; the children's topology hashes are added by
/// [`DivHash::topology_of`], so anything that would actually require rebuilding nodes
/// (a child added, a text content change, a new element_id) still trips the hash.
fn hash_element_topology(element: &dyn ElementBuilder, hasher: &mut impl Hasher) {
    std::mem::discriminant(&element.element_type_id()).hash(hasher);

    if let Some(id) = element.element_id() {
        1u8.hash(hasher);
        id.hash(hasher);
    } else {
        0u8.hash(hasher);
    }

    if let Some(text_info) = element.text_render_info() {
        text_info.content.hash(hasher);
        hash_f32(text_info.font_size, hasher);
    }

    if let Some(svg_info) = element.svg_render_info() {
        svg_info.source.hash(hasher);
    }

    if let Some(image_info) = element.image_render_info() {
        image_info.source.hash(hasher);
    }
}

/// Hash RenderProps.
fn hash_render_props(props: &RenderProps, hasher: &mut impl Hasher) {
    // Every field is named, so a new field does not compile until it is hashed or listed as left
    // out. What the hash misses is not seen when it changes, and a node that keeps its props
    // through an incremental update keeps it stale.
    let RenderProps {
        background,
        border_radius,
        border_radius_explicit,
        corner_shape,
        corner_shape_locked,
        corner_shape_animated,
        notch,
        border_color,
        border_width,
        border_sides,
        outline_color,
        outline_width,
        outline_offset,
        layer,
        material,
        shadow,
        inner_shadow,
        transform,
        opacity,
        clips_content,
        overflow_fade,
        motion_stable_id,
        motion_should_replay,
        motion_is_suspended,
        motion_on_ready_callback,
        is_stack_layer,
        is_overlay_root,
        cursor,
        text_hit_spans,
        pointer_events_none,
        is_fixed,
        is_sticky,
        scroll_handler_axis,
        sticky_top,
        sticky_bottom,
        z_index,
        text_color,
        font_family,
        font_size,
        text_shadow,
        font_weight,
        font_style,
        text_decoration,
        line_height,
        text_align,
        letter_spacing,
        word_spacing,
        fill,
        stroke,
        stroke_width,
        stroke_dasharray,
        stroke_dashoffset,
        svg_path_data,
        svg_tint,
        transform_origin,
        layer_effects,
        rotate_x,
        rotate_y,
        perspective,
        shape_3d,
        depth,
        light_direction,
        light_intensity,
        ambient,
        specular,
        translate_z,
        op_3d,
        blend_3d,
        clip_path,
        filter,
        motion_is_exiting,
        visible,
        object_fit,
        object_position,
        loading_strategy,
        placeholder_type,
        placeholder_color,
        placeholder_image,
        fade_duration_ms,
        svg_tag_styles,
        mix_blend_mode,
        text_decoration_color,
        text_decoration_thickness,
        text_overflow,
        white_space,
        mask_image,
        mask_mode,
        // Left out: the tree assigns the id, the parent sets the motion, and the style tiers and
        // important colours record what the stylesheet applied.
        node_id: _,
        motion: _,
        tiers: _,
        important_colors: _,
    } = props;

    hash_option_brush(background, hasher);
    hash_corner_radius(border_radius, hasher);
    border_radius_explicit.hash(hasher);
    hash_corner_shape(corner_shape, hasher);
    corner_shape_locked.hash(hasher);
    corner_shape_animated.hash(hasher);
    hash_debug_option(notch, hasher);
    hash_option_color(border_color, hasher);
    hash_f32(*border_width, hasher);
    hash_border_sides(border_sides, hasher);
    hash_option_color(outline_color, hasher);
    hash_f32(*outline_width, hasher);
    hash_f32(*outline_offset, hasher);
    hash_render_layer(layer, hasher);
    hash_option_material(material, hasher);
    hash_shadow_stack(shadow, hasher);
    hash_shadow_stack(inner_shadow, hasher);
    hash_option_transform(transform, hasher);
    hash_f32(*opacity, hasher);
    clips_content.hash(hasher);
    hash_overflow_fade(overflow_fade, hasher);
    motion_stable_id.hash(hasher);
    motion_should_replay.hash(hasher);
    motion_is_suspended.hash(hasher);
    // Set by the tree builder, not by `render_props()`; a closure has no content to compare.
    motion_on_ready_callback.is_some().hash(hasher);
    is_stack_layer.hash(hasher);
    is_overlay_root.hash(hasher);
    hash_debug_option(cursor, hasher);
    hash_debug(text_hit_spans, hasher);
    pointer_events_none.hash(hasher);
    is_fixed.hash(hasher);
    is_sticky.hash(hasher);
    hash_debug_option(scroll_handler_axis, hasher);
    hash_option_f32(sticky_top, hasher);
    hash_option_f32(sticky_bottom, hasher);
    z_index.hash(hasher);
    hash_option_floats(text_color, hasher);
    hash_debug_option(font_family, hasher);
    hash_option_f32(font_size, hasher);
    if let Some(shadow) = text_shadow {
        1u8.hash(hasher);
        hash_shadow(shadow, hasher);
    } else {
        0u8.hash(hasher);
    }
    hash_debug_option(font_weight, hasher);
    hash_debug_option(font_style, hasher);
    hash_debug_option(text_decoration, hasher);
    hash_option_f32(line_height, hasher);
    hash_debug_option(text_align, hasher);
    hash_option_f32(letter_spacing, hasher);
    hash_option_f32(word_spacing, hasher);
    hash_option_floats(fill, hasher);
    hash_option_floats(stroke, hasher);
    hash_option_f32(stroke_width, hasher);
    match stroke_dasharray {
        Some(dashes) => {
            1u8.hash(hasher);
            dashes.len().hash(hasher);
            for d in dashes {
                hash_f32(*d, hasher);
            }
        }
        None => 0u8.hash(hasher),
    }
    hash_option_f32(stroke_dashoffset, hasher);
    svg_path_data.hash(hasher);
    hash_option_floats(svg_tint, hasher);
    hash_option_floats(transform_origin, hasher);
    hash_debug(layer_effects, hasher);
    for v in [
        rotate_x,
        rotate_y,
        perspective,
        shape_3d,
        depth,
        light_intensity,
        ambient,
        specular,
        translate_z,
        op_3d,
        blend_3d,
    ] {
        hash_option_f32(v, hasher);
    }
    hash_option_floats(light_direction, hasher);
    hash_debug_option(clip_path, hasher);
    hash_debug_option(filter, hasher);
    motion_is_exiting.hash(hasher);
    visible.hash(hasher);
    object_fit.hash(hasher);
    hash_option_floats(object_position, hasher);
    loading_strategy.hash(hasher);
    placeholder_type.hash(hasher);
    hash_option_floats(placeholder_color, hasher);
    placeholder_image.hash(hasher);
    fade_duration_ms.hash(hasher);
    // A map iterates in an order that differs between two equal maps, so its entries are summed.
    svg_tag_styles.len().hash(hasher);
    let mut entries = 0u64;
    for (tag, style) in svg_tag_styles {
        let mut entry = element_hasher();
        tag.hash(&mut entry);
        hash_debug(style, &mut entry);
        entries = entries.wrapping_add(entry.finish());
    }
    entries.hash(hasher);
    hash_debug_option(mix_blend_mode, hasher);
    hash_option_floats(text_decoration_color, hasher);
    hash_option_f32(text_decoration_thickness, hasher);
    hash_debug_option(text_overflow, hasher);
    hash_debug_option(white_space, hasher);
    hash_debug_option(mask_image, hasher);
    hash_debug_option(mask_mode, hasher);
}

/// Feeds a value's `Debug` text to the hasher without building a string. Equal values print the
/// same text, and an absent optional value is one byte.
pub(crate) fn hash_debug<T: std::fmt::Debug>(value: &T, hasher: &mut impl Hasher) {
    use std::fmt::Write;
    struct Feed<'a, H: Hasher>(&'a mut H);
    impl<H: Hasher> Write for Feed<'_, H> {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0.write(text.as_bytes());
            Ok(())
        }
    }
    let _ = write!(Feed(hasher), "{value:?}");
}

/// [`hash_debug`] for an optional value. An absent one is one byte and is not formatted.
pub(crate) fn hash_debug_option<T: std::fmt::Debug>(value: &Option<T>, hasher: &mut impl Hasher) {
    match value {
        None => 0u8.hash(hasher),
        Some(value) => {
            1u8.hash(hasher);
            hash_debug(value, hasher);
        }
    }
}

pub(crate) fn hash_option_floats<const N: usize>(
    value: &Option<[f32; N]>,
    hasher: &mut impl Hasher,
) {
    match value {
        Some(values) => {
            1u8.hash(hasher);
            for v in values {
                hash_f32(*v, hasher);
            }
        }
        None => 0u8.hash(hasher),
    }
}

pub(crate) fn hash_option_color(value: &Option<Color>, hasher: &mut impl Hasher) {
    match value {
        Some(color) => {
            1u8.hash(hasher);
            hash_color(color, hasher);
        }
        None => 0u8.hash(hasher),
    }
}

// =============================================================================
// Type-Specific Hash Helpers
// =============================================================================

pub(crate) fn hash_f32(value: f32, hasher: &mut impl Hasher) {
    value.to_bits().hash(hasher);
}

fn hash_color(color: &Color, hasher: &mut impl Hasher) {
    hash_f32(color.r, hasher);
    hash_f32(color.g, hasher);
    hash_f32(color.b, hasher);
    hash_f32(color.a, hasher);
}

pub(crate) fn hash_corner_shape(shape: &blinc_core::CornerShape, hasher: &mut impl Hasher) {
    let blinc_core::CornerShape {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    } = shape;
    for v in [top_left, top_right, bottom_right, bottom_left] {
        hash_f32(*v, hasher);
    }
}

pub(crate) fn hash_overflow_fade(fade: &blinc_core::OverflowFade, hasher: &mut impl Hasher) {
    let blinc_core::OverflowFade {
        top,
        right,
        bottom,
        left,
    } = fade;
    for v in [top, right, bottom, left] {
        hash_f32(*v, hasher);
    }
}

pub(crate) fn hash_border_sides(sides: &crate::element::BorderSides, hasher: &mut impl Hasher) {
    let crate::element::BorderSides {
        top,
        right,
        bottom,
        left,
    } = sides;
    for side in [top, right, bottom, left] {
        match side {
            Some(crate::element::BorderSide { width, color }) => {
                1u8.hash(hasher);
                hash_f32(*width, hasher);
                hash_color(color, hasher);
            }
            None => 0u8.hash(hasher),
        }
    }
}

pub(crate) fn hash_corner_radius(radius: &CornerRadius, hasher: &mut impl Hasher) {
    hash_f32(radius.top_left, hasher);
    hash_f32(radius.top_right, hasher);
    hash_f32(radius.bottom_right, hasher);
    hash_f32(radius.bottom_left, hasher);
}

pub(crate) fn hash_render_layer(layer: &RenderLayer, hasher: &mut impl Hasher) {
    layer.hash(hasher);
}

fn hash_shadow(shadow: &Shadow, hasher: &mut impl Hasher) {
    hash_f32(shadow.offset_x, hasher);
    hash_f32(shadow.offset_y, hasher);
    hash_f32(shadow.blur, hasher);
    hash_f32(shadow.spread, hasher);
    hash_color(&shadow.color, hasher);
}

pub(crate) fn hash_shadow_stack(shadows: &[Shadow], hasher: &mut impl Hasher) {
    (shadows.len() as u32).hash(hasher);
    for s in shadows {
        hash_shadow(s, hasher);
    }
}

fn hash_glass_style(glass: &GlassStyle, hasher: &mut impl Hasher) {
    hash_f32(glass.blur, hasher);
    hash_color(&glass.tint, hasher);
    hash_f32(glass.saturation, hasher);
    hash_f32(glass.brightness, hasher);
    hash_f32(glass.noise, hasher);
    hash_f32(glass.border_thickness, hasher);
    glass.simple.hash(hasher);
    hash_f32(glass.aberration, hasher);
    hash_f32(glass.bevel, hasher);
    glass.depth.hash(hasher);
    if let Some(color) = &glass.border_color {
        1u8.hash(hasher);
        hash_color(color, hasher);
    } else {
        0u8.hash(hasher);
    }
    if let Some(s) = &glass.shadow {
        1u8.hash(hasher);
        hash_shadow(s, hasher);
    } else {
        0u8.hash(hasher);
    }
}

fn hash_gradient_stop(stop: &GradientStop, hasher: &mut impl Hasher) {
    hash_f32(stop.offset, hasher);
    hash_color(&stop.color, hasher);
}

fn hash_gradient(gradient: &Gradient, hasher: &mut impl Hasher) {
    match gradient {
        Gradient::Linear {
            start,
            end,
            stops,
            space,
            spread,
        } => {
            0u8.hash(hasher);
            hash_f32(start.x, hasher);
            hash_f32(start.y, hasher);
            hash_f32(end.x, hasher);
            hash_f32(end.y, hasher);
            stops.len().hash(hasher);
            for stop in stops {
                hash_gradient_stop(stop, hasher);
            }
            std::mem::discriminant(space).hash(hasher);
            std::mem::discriminant(spread).hash(hasher);
        }
        Gradient::Radial {
            center,
            radius,
            focal,
            stops,
            space,
            spread,
        } => {
            1u8.hash(hasher);
            hash_f32(center.x, hasher);
            hash_f32(center.y, hasher);
            hash_f32(*radius, hasher);
            // Hash optional focal point
            if let Some(f) = focal {
                1u8.hash(hasher);
                hash_f32(f.x, hasher);
                hash_f32(f.y, hasher);
            } else {
                0u8.hash(hasher);
            }
            stops.len().hash(hasher);
            for stop in stops {
                hash_gradient_stop(stop, hasher);
            }
            std::mem::discriminant(space).hash(hasher);
            std::mem::discriminant(spread).hash(hasher);
        }
        Gradient::Conic {
            center,
            start_angle,
            stops,
            space,
        } => {
            2u8.hash(hasher);
            hash_f32(center.x, hasher);
            hash_f32(center.y, hasher);
            hash_f32(*start_angle, hasher);
            stops.len().hash(hasher);
            for stop in stops {
                hash_gradient_stop(stop, hasher);
            }
            std::mem::discriminant(space).hash(hasher);
        }
    }
}

fn hash_image_brush(brush: &ImageBrush, hasher: &mut impl Hasher) {
    brush.source.hash(hasher);
    std::mem::discriminant(&brush.fit).hash(hasher);
    hash_f32(brush.position.x, hasher);
    hash_f32(brush.position.y, hasher);
    hash_f32(brush.opacity, hasher);
    hash_color(&brush.tint, hasher);
}

fn hash_brush(brush: &Brush, hasher: &mut impl Hasher) {
    match brush {
        Brush::Solid(color) => {
            0u8.hash(hasher);
            hash_color(color, hasher);
        }
        Brush::Gradient(gradient) => {
            1u8.hash(hasher);
            hash_gradient(gradient, hasher);
        }
        Brush::Glass(glass) => {
            2u8.hash(hasher);
            hash_glass_style(glass, hasher);
        }
        Brush::Image(image) => {
            3u8.hash(hasher);
            hash_image_brush(image, hasher);
        }
        Brush::Blur(blur) => {
            4u8.hash(hasher);
            hash_f32(blur.radius, hasher);
            hash_f32(blur.opacity, hasher);
            if let Some(tint) = &blur.tint {
                hash_color(tint, hasher);
            }
        }
    }
}

pub(crate) fn hash_option_brush(brush: &Option<Brush>, hasher: &mut impl Hasher) {
    match brush {
        Some(b) => {
            1u8.hash(hasher);
            hash_brush(b, hasher);
        }
        None => {
            0u8.hash(hasher);
        }
    }
}

fn hash_transform(transform: &Transform, hasher: &mut impl Hasher) {
    match transform {
        Transform::Affine2D(affine) => {
            0u8.hash(hasher);
            for elem in &affine.elements {
                hash_f32(*elem, hasher);
            }
        }
        Transform::Mat4(mat) => {
            1u8.hash(hasher);
            for row in &mat.cols {
                for elem in row {
                    hash_f32(*elem, hasher);
                }
            }
        }
    }
}

pub(crate) fn hash_option_transform(transform: &Option<Transform>, hasher: &mut impl Hasher) {
    match transform {
        Some(t) => {
            1u8.hash(hasher);
            hash_transform(t, hasher);
        }
        None => {
            0u8.hash(hasher);
        }
    }
}

fn hash_material(material: &Material, hasher: &mut impl Hasher) {
    match material {
        Material::Glass(glass) => {
            0u8.hash(hasher);
            hash_f32(glass.blur, hasher);
            hash_color(&glass.tint, hasher);
            hash_f32(glass.saturation, hasher);
            hash_f32(glass.brightness, hasher);
            hash_f32(glass.noise, hasher);
            hash_f32(glass.border_thickness, hasher);
            glass.simple.hash(hasher);
            hash_option_material_shadow(&glass.shadow, hasher);
        }
        Material::Metallic(metal) => {
            1u8.hash(hasher);
            hash_color(&metal.color, hasher);
            hash_f32(metal.roughness, hasher);
            hash_f32(metal.metallic, hasher);
            hash_f32(metal.reflection, hasher);
        }
        Material::Wood(wood) => {
            2u8.hash(hasher);
            hash_color(&wood.color, hasher);
            hash_f32(wood.grain, hasher);
            hash_f32(wood.gloss, hasher);
        }
        Material::Solid(solid) => {
            3u8.hash(hasher);
            // SolidMaterial only has shadow field
            hash_option_material_shadow(&solid.shadow, hasher);
        }
    }
}

fn hash_option_material_shadow(
    shadow: &Option<crate::element::MaterialShadow>,
    hasher: &mut impl Hasher,
) {
    match shadow {
        Some(s) => {
            1u8.hash(hasher);
            hash_f32(s.offset.0, hasher);
            hash_f32(s.offset.1, hasher);
            hash_f32(s.blur, hasher);
            hash_f32(s.opacity, hasher);
            hash_color(&s.color, hasher);
        }
        None => {
            0u8.hash(hasher);
        }
    }
}

pub(crate) fn hash_option_material(material: &Option<Material>, hasher: &mut impl Hasher) {
    match material {
        Some(m) => {
            1u8.hash(hasher);
            hash_material(m, hasher);
        }
        None => {
            0u8.hash(hasher);
        }
    }
}

fn hash_style(style: &Style, hasher: &mut impl Hasher) {
    // Display & position
    std::mem::discriminant(&style.display).hash(hasher);
    std::mem::discriminant(&style.position).hash(hasher);
    std::mem::discriminant(&style.overflow.x).hash(hasher);
    std::mem::discriminant(&style.overflow.y).hash(hasher);

    // Flex container
    std::mem::discriminant(&style.flex_direction).hash(hasher);
    std::mem::discriminant(&style.flex_wrap).hash(hasher);
    hash_option_justify(&style.justify_content, hasher);
    hash_option_align(&style.align_items, hasher);
    hash_option_align_content(&style.align_content, hasher);
    hash_taffy_size_lp(&style.gap, hasher);

    // Flex item
    hash_f32(style.flex_grow, hasher);
    hash_f32(style.flex_shrink, hasher);
    hash_dimension(&style.flex_basis, hasher);
    hash_option_align_self(&style.align_self, hasher);

    // Size
    hash_taffy_size_dim(&style.size, hasher);
    hash_taffy_size_lpa(&style.min_size, hasher);
    hash_taffy_size_lpa(&style.max_size, hasher);
    hash_option_f32(&style.aspect_ratio, hasher);

    // Spacing
    hash_rect_lpa(&style.margin, hasher);
    hash_rect_lp(&style.padding, hasher);
    hash_rect_lp(&style.border, hasher);
    hash_rect_lpa(&style.inset, hasher);
}

// Taffy type hashers
fn hash_dimension(dim: &taffy::Dimension, hasher: &mut impl Hasher) {
    use taffy::style::ExpandedDimension as D;
    let d = dim.expand();
    std::mem::discriminant(&d).hash(hasher);
    if let D::Length(v) | D::Percent(v) | D::FitContentPx(v) | D::FitContentPercent(v) = d {
        hash_f32(v, hasher);
    }
    // Equal calc values share a handle, so the address stands for the value.
    if let D::Calc(handle) = d {
        (handle as usize).hash(hasher);
    }
}

fn hash_length_percentage(lp: &taffy::LengthPercentage, hasher: &mut impl Hasher) {
    use taffy::style::ExpandedLengthPercentage as L;
    let l = lp.expand();
    std::mem::discriminant(&l).hash(hasher);
    if let L::Length(v) | L::Percent(v) = l {
        hash_f32(v, hasher);
    }
    if let L::Calc(handle) = l {
        (handle as usize).hash(hasher);
    }
}

fn hash_length_percentage_auto(lpa: &taffy::LengthPercentageAuto, hasher: &mut impl Hasher) {
    use taffy::style::ExpandedLengthPercentageAuto as L;
    let l = lpa.expand();
    std::mem::discriminant(&l).hash(hasher);
    if let L::Length(v) | L::Percent(v) = l {
        hash_f32(v, hasher);
    }
    if let L::Calc(handle) = l {
        (handle as usize).hash(hasher);
    }
}

fn hash_taffy_size_dim(size: &taffy::Size<taffy::Dimension>, hasher: &mut impl Hasher) {
    hash_dimension(&size.width, hasher);
    hash_dimension(&size.height, hasher);
}

fn hash_taffy_size_lpa(size: &taffy::Size<taffy::LengthPercentageAuto>, hasher: &mut impl Hasher) {
    hash_length_percentage_auto(&size.width, hasher);
    hash_length_percentage_auto(&size.height, hasher);
}

fn hash_taffy_size_lp(size: &taffy::Size<taffy::LengthPercentage>, hasher: &mut impl Hasher) {
    hash_length_percentage(&size.width, hasher);
    hash_length_percentage(&size.height, hasher);
}

fn hash_rect_lp(rect: &taffy::Rect<taffy::LengthPercentage>, hasher: &mut impl Hasher) {
    hash_length_percentage(&rect.left, hasher);
    hash_length_percentage(&rect.right, hasher);
    hash_length_percentage(&rect.top, hasher);
    hash_length_percentage(&rect.bottom, hasher);
}

fn hash_rect_lpa(rect: &taffy::Rect<taffy::LengthPercentageAuto>, hasher: &mut impl Hasher) {
    hash_length_percentage_auto(&rect.left, hasher);
    hash_length_percentage_auto(&rect.right, hasher);
    hash_length_percentage_auto(&rect.top, hasher);
    hash_length_percentage_auto(&rect.bottom, hasher);
}

pub(crate) fn hash_option_f32(opt: &Option<f32>, hasher: &mut impl Hasher) {
    match opt {
        Some(v) => {
            1u8.hash(hasher);
            hash_f32(*v, hasher);
        }
        None => 0u8.hash(hasher),
    }
}

fn hash_option_justify(opt: &Option<taffy::JustifyContent>, hasher: &mut impl Hasher) {
    match opt {
        Some(v) => {
            1u8.hash(hasher);
            std::mem::discriminant(&v.keyword()).hash(hasher);
            v.is_safe().hash(hasher);
        }
        None => 0u8.hash(hasher),
    }
}

fn hash_option_align(opt: &Option<taffy::AlignItems>, hasher: &mut impl Hasher) {
    match opt {
        Some(v) => {
            1u8.hash(hasher);
            std::mem::discriminant(&v.keyword()).hash(hasher);
            v.is_safe().hash(hasher);
        }
        None => 0u8.hash(hasher),
    }
}

fn hash_option_align_content(opt: &Option<taffy::AlignContent>, hasher: &mut impl Hasher) {
    match opt {
        Some(v) => {
            1u8.hash(hasher);
            std::mem::discriminant(&v.keyword()).hash(hasher);
            v.is_safe().hash(hasher);
        }
        None => 0u8.hash(hasher),
    }
}

fn hash_option_align_self(opt: &Option<taffy::AlignSelf>, hasher: &mut impl Hasher) {
    match opt {
        Some(v) => {
            1u8.hash(hasher);
            std::mem::discriminant(&v.keyword()).hash(hasher);
            v.is_safe().hash(hasher);
        }
        None => 0u8.hash(hasher),
    }
}

// =============================================================================
// Equality Helpers (for change detection)
// =============================================================================

fn f32_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < f32::EPSILON
}

fn color_eq(a: &Color, b: &Color) -> bool {
    f32_eq(a.r, b.r) && f32_eq(a.g, b.g) && f32_eq(a.b, b.b) && f32_eq(a.a, b.a)
}

fn option_color_eq(a: &Option<Color>, b: &Option<Color>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => color_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn shadow_eq(a: &Shadow, b: &Shadow) -> bool {
    f32_eq(a.offset_x, b.offset_x)
        && f32_eq(a.offset_y, b.offset_y)
        && f32_eq(a.blur, b.blur)
        && f32_eq(a.spread, b.spread)
        && color_eq(&a.color, &b.color)
}

fn shadow_stack_eq(a: &[Shadow], b: &[Shadow]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| shadow_eq(x, y))
}

fn transform_eq(a: &Option<Transform>, b: &Option<Transform>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Transform::Affine2D(a)), Some(Transform::Affine2D(b))) => a
            .elements
            .iter()
            .zip(b.elements.iter())
            .all(|(x, y)| f32_eq(*x, *y)),
        (Some(Transform::Mat4(a)), Some(Transform::Mat4(b))) => a
            .cols
            .iter()
            .flatten()
            .zip(b.cols.iter().flatten())
            .all(|(x, y)| f32_eq(*x, *y)),
        _ => false,
    }
}

fn brush_eq(a: &Option<Brush>, b: &Option<Brush>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Brush::Solid(a)), Some(Brush::Solid(b))) => color_eq(a, b),
        (Some(Brush::Glass(a)), Some(Brush::Glass(b))) => {
            f32_eq(a.blur, b.blur)
                && color_eq(&a.tint, &b.tint)
                && f32_eq(a.saturation, b.saturation)
                && f32_eq(a.brightness, b.brightness)
                && f32_eq(a.noise, b.noise)
                && f32_eq(a.border_thickness, b.border_thickness)
                && a.simple == b.simple
                && a.depth == b.depth
                && option_color_eq(&a.border_color, &b.border_color)
                && match (&a.shadow, &b.shadow) {
                    (None, None) => true,
                    (Some(x), Some(y)) => shadow_eq(x, y),
                    _ => false,
                }
        }
        (Some(Brush::Image(a)), Some(Brush::Image(b))) => {
            a.source == b.source
                && a.fit == b.fit
                && a.position == b.position
                && f32_eq(a.opacity, b.opacity)
                && color_eq(&a.tint, &b.tint)
        }
        (Some(Brush::Gradient(_)), Some(Brush::Gradient(_))) => {
            // For gradients, fall back to hash comparison
            let mut ha = element_hasher();
            let mut hb = element_hasher();
            hash_brush(a.as_ref().unwrap(), &mut ha);
            hash_brush(b.as_ref().unwrap(), &mut hb);
            ha.finish() == hb.finish()
        }
        _ => false,
    }
}

fn material_eq(a: &Option<Material>, b: &Option<Material>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Material::Glass(a)), Some(Material::Glass(b))) => {
            f32_eq(a.blur, b.blur)
                && color_eq(&a.tint, &b.tint)
                && f32_eq(a.saturation, b.saturation)
                && f32_eq(a.brightness, b.brightness)
                && f32_eq(a.noise, b.noise)
                && f32_eq(a.border_thickness, b.border_thickness)
                && a.simple == b.simple
                && material_shadow_eq(&a.shadow, &b.shadow)
        }
        (Some(Material::Metallic(a)), Some(Material::Metallic(b))) => {
            color_eq(&a.color, &b.color)
                && f32_eq(a.roughness, b.roughness)
                && f32_eq(a.metallic, b.metallic)
                && f32_eq(a.reflection, b.reflection)
        }
        (Some(Material::Wood(a)), Some(Material::Wood(b))) => {
            color_eq(&a.color, &b.color) && f32_eq(a.grain, b.grain) && f32_eq(a.gloss, b.gloss)
        }
        (Some(Material::Solid(a)), Some(Material::Solid(b))) => {
            material_shadow_eq(&a.shadow, &b.shadow)
        }
        _ => false,
    }
}

fn material_shadow_eq(
    a: &Option<crate::element::MaterialShadow>,
    b: &Option<crate::element::MaterialShadow>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            f32_eq(a.offset.0, b.offset.0)
                && f32_eq(a.offset.1, b.offset.1)
                && f32_eq(a.blur, b.blur)
                && f32_eq(a.opacity, b.opacity)
                && color_eq(&a.color, &b.color)
        }
        _ => false,
    }
}

/// Compare two RenderProps for equality.
///
/// This is used for visual change detection - comparing render-only
/// properties to determine if only visual aspects changed.
pub fn render_props_eq(a: &RenderProps, b: &RenderProps) -> bool {
    brush_eq(&a.background, &b.background)
        && a.border_radius == b.border_radius
        && a.layer == b.layer
        && material_eq(&a.material, &b.material)
        && shadow_stack_eq(&a.shadow, &b.shadow)
        && transform_eq(&a.transform, &b.transform)
        && f32_eq(a.opacity, b.opacity)
        && a.clips_content == b.clips_content
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::div::div;
    use crate::text::text;

    #[test]
    fn test_hash_stability() {
        let div1 = div().w(100.0).h(50.0);
        let div2 = div().w(100.0).h(50.0);

        let hash1 = DivHash::compute(&div1);
        let hash2 = DivHash::compute(&div2);

        assert_eq!(hash1, hash2, "Same properties should produce same hash");
    }

    /// Each of these properties used to be left out of the hash, so a change of it went unseen.
    #[test]
    fn the_hash_sees_the_props_it_once_missed() {
        use crate::element::CursorStyle;
        let hash = |d: Div| DivHash::compute_element(&d);
        let base = hash(div());
        for (name, changed) in [
            ("z_index", hash(div().z_index(3))),
            ("cursor", hash(div().cursor(CursorStyle::Pointer))),
            ("outline_width", hash(div().outline_width(2.0))),
            ("pointer_events_none", hash(div().pointer_events_none())),
        ] {
            assert_ne!(changed, base, "{name} is not in the hash");
        }
        assert_eq!(hash(div().z_index(3)), hash(div().z_index(3)));
    }

    /// A Div hashes its render props from its fields, without building them. Each field the props
    /// are built from is changed alone: the hash must see the change as the hash of the built props
    /// does, and two changes must be alike in one hash exactly when they are alike in the other.
    #[test]
    fn a_divs_props_hash_from_its_fields_as_they_do_built() {
        use crate::element::CursorStyle;
        use blinc_core::{ClipLength, ClipPath, Color, Shadow};

        let built = |d: &Div| {
            let mut hasher = element_hasher();
            hash_render_props(&d.render_props(), &mut hasher);
            hasher.finish()
        };
        let direct = |d: &Div| {
            let mut hasher = element_hasher();
            d.hash_render_inputs(&mut hasher);
            hasher.finish()
        };
        type Change = (&'static str, fn(Div) -> Div);
        let changes: Vec<Change> = vec![
            ("background", |d| d.bg(Color::RED)),
            ("another background", |d| d.bg(Color::BLUE)),
            ("radius", |d| d.rounded(4.0)),
            ("a radius set to zero", |d| d.rounded(0.0)),
            ("corner radii", |d| d.rounded_corners(1.0, 2.0, 3.0, 4.0)),
            ("corner shape", |d| d.corner_shape(2.0)),
            ("locked corner shape", |d| d.lock_corner_shape()),
            ("border", |d| d.border(2.0, Color::RED)),
            ("border colour", |d| d.border_color(Color::GREEN)),
            ("border width", |d| d.border_width(3.0)),
            ("one border side", |d| d.border_left(2.0, Color::RED)),
            ("outline width", |d| d.outline_width(2.0)),
            ("outline colour", |d| d.outline_color(Color::RED)),
            ("outline offset", |d| d.outline_offset(2.0)),
            ("layer", |d| d.layer(RenderLayer::Foreground)),
            ("glass", |d| d.glass()),
            ("material alone", |mut d| {
                d.material = Some(Material::Solid(Default::default()));
                d
            }),
            ("shadow", |d| {
                d.shadow(Shadow::new(1.0, 2.0, 3.0, Color::BLACK))
            }),
            ("inner shadow", |mut d| {
                d.inner_shadow = vec![Shadow::new(1.0, 2.0, 3.0, Color::BLACK)];
                d
            }),
            ("transform", |d| d.scale(2.0)),
            ("transform origin", |d| d.transform_origin(10.0, 20.0)),
            ("opacity", |d| d.opacity(0.5)),
            ("clipped overflow", |d| d.overflow_clip()),
            ("scrolled overflow", |d| d.overflow_scroll()),
            ("overflow fade", |d| d.overflow_fade(8.0)),
            ("stack layer", |d| d.stack_layer()),
            ("overlay root", |mut d| {
                d.is_overlay_root = true;
                d
            }),
            ("cursor", |d| d.cursor(CursorStyle::Pointer)),
            ("pointer events", |d| d.pointer_events_none()),
            ("fixed", |d| d.fixed()),
            ("sticky", |d| d.sticky(10.0)),
            ("sticky top alone", |mut d| {
                d.sticky_top = Some(5.0);
                d
            }),
            ("sticky flag alone", |mut d| {
                d.is_sticky = true;
                d
            }),
            ("scroll axis", |mut d| {
                d.scroll_axis = Some(crate::scroll::ScrollDirection::Horizontal);
                d
            }),
            ("z index", |d| d.z_index(3)),
            ("layer effect", |d| d.blur(4.0)),
            ("rotate x", |mut d| {
                d.rotate_x = Some(1.0);
                d
            }),
            ("rotate y", |mut d| {
                d.rotate_y = Some(1.0);
                d
            }),
            ("perspective", |mut d| {
                d.perspective_3d = Some(1.0);
                d
            }),
            ("shape 3d", |mut d| {
                d.shape_3d = Some(1.0);
                d
            }),
            ("depth", |mut d| {
                d.depth = Some(1.0);
                d
            }),
            ("light direction", |mut d| {
                d.light_direction = Some([1.0, 0.0, 0.0]);
                d
            }),
            ("light intensity", |mut d| {
                d.light_intensity = Some(1.0);
                d
            }),
            ("ambient", |mut d| {
                d.ambient = Some(1.0);
                d
            }),
            ("specular", |mut d| {
                d.specular = Some(1.0);
                d
            }),
            ("translate z", |mut d| {
                d.translate_z = Some(1.0);
                d
            }),
            ("op 3d", |mut d| {
                d.op_3d = Some(1.0);
                d
            }),
            ("blend 3d", |mut d| {
                d.blend_3d = Some(1.0);
                d
            }),
            ("clip path", |d| {
                d.clip_path(ClipPath::Circle {
                    radius: Some(ClipLength::Px(4.0)),
                    center: (ClipLength::Percent(50.0), ClipLength::Percent(50.0)),
                })
            }),
        ];
        let (built_base, direct_base) = (built(&div()), direct(&div()));
        let mut hashes = Vec::new();
        for (name, change) in &changes {
            let changed = change(div());
            assert_ne!(
                built(&changed),
                built_base,
                "{name}: the built props do not see the change, so this does not test it"
            );
            assert_ne!(
                direct(&changed),
                direct_base,
                "{name}: the hash of the fields misses it"
            );
            assert_eq!(
                direct(&changed),
                direct(&change(div())),
                "{name}: the same change hashes differently"
            );
            hashes.push((*name, built(&changed), direct(&changed)));
        }
        for (i, a) in hashes.iter().enumerate() {
            for b in &hashes[i + 1..] {
                assert_eq!(
                    a.1 == b.1,
                    a.2 == b.2,
                    "{} and {} are alike in one hash and not in the other",
                    a.0,
                    b.0
                );
            }
        }
        // A value the default already holds changes nothing in either.
        let unchanged = div().opacity(1.0);
        assert_eq!(built(&unchanged), built_base);
        assert_eq!(direct(&unchanged), direct_base);
    }

    /// The direct hash leaves some of the Div's fields out. They must not be among what
    /// `render_props` is built from, or a change of one would go unseen by the hash of a Div.
    #[test]
    fn the_fields_the_direct_hash_leaves_out_are_not_in_the_built_props() {
        let built = |d: &Div| {
            let mut hasher = element_hasher();
            hash_render_props(&d.render_props(), &mut hasher);
            hasher.finish()
        };
        type Change = (&'static str, fn(Div) -> Div);
        let changes: Vec<Change> = vec![
            ("width", |d| d.w(10.0)),
            ("element id", |d| d.id("a")),
            ("class", |d| d.class("a")),
            ("child", |d| d.child(div())),
            ("click handler", |d| d.on_click(|_| {})),
            ("incidental align self", |mut d| {
                d.incidental_align_self = true;
                d
            }),
            ("stateful context key", |mut d| {
                d.stateful_context_key = Some("a".into());
                d
            }),
        ];
        let base = built(&div());
        for (name, change) in changes {
            assert_eq!(
                built(&change(div())),
                base,
                "{name} is in the built props, and the direct hash leaves it out"
            );
        }
    }

    /// The direct hash is the one used for a `Div`, behind a box too.
    #[test]
    fn a_div_in_a_box_is_hashed_from_its_fields() {
        let boxed: Box<dyn ElementBuilder> = Box::new(div().bg(blinc_core::Color::RED));
        assert!(boxed.as_div().is_some());
        let text: Box<dyn ElementBuilder> = Box::new(text("a"));
        assert!(text.as_div().is_none());
    }

    #[test]
    fn test_hash_different_props() {
        let div1 = div().w(100.0);
        let div2 = div().w(200.0);

        let hash1 = DivHash::compute(&div1);
        let hash2 = DivHash::compute(&div2);

        assert_ne!(
            hash1, hash2,
            "Different properties should produce different hashes"
        );
    }

    #[test]
    fn test_change_category_visual_only() {
        let cat = ChangeCategory {
            layout: false,
            visual: true,
            children: false,
            handlers: false,
        };

        assert!(cat.visual_only());
        assert!(!cat.needs_layout());
    }

    #[test]
    fn test_change_category_needs_layout() {
        let cat = ChangeCategory {
            layout: true,
            visual: false,
            children: false,
            handlers: false,
        };

        assert!(!cat.visual_only());
        assert!(cat.needs_layout());
    }

    #[test]
    fn test_diff_unchanged() {
        let div1 = div().w(100.0).h(50.0);
        let div2 = div().w(100.0).h(50.0);

        let result = diff(&div1, &div2);

        assert!(
            !result.changes.any(),
            "Identical divs should have no changes"
        );
    }

    #[test]
    fn test_diff_layout_change() {
        let div1 = div().w(100.0);
        let div2 = div().w(200.0);

        let result = diff(&div1, &div2);

        assert!(
            result.changes.layout,
            "Width change should be detected as layout change"
        );
    }

    #[test]
    fn test_diff_visual_change() {
        let div1 = div().opacity(1.0);
        let div2 = div().opacity(0.5);

        let result = diff(&div1, &div2);

        assert!(
            result.changes.visual,
            "Opacity change should be detected as visual change"
        );
    }

    #[test]
    fn test_structural_hash_ignores_text_color() {
        let div1 = div().child(text("2").color(Color::WHITE));
        let div2 = div().child(text("2").color(Color::BLACK));
        let div3 = div().child(text("3").color(Color::WHITE));

        assert_eq!(
            DivHash::compute_structural_tree(&div1),
            DivHash::compute_structural_tree(&div2),
            "Text color is visual-only and should not force a structural rebuild"
        );
        assert_ne!(
            DivHash::compute_structural_tree(&div1),
            DivHash::compute_structural_tree(&div3),
            "Text content changes must still force a structural rebuild"
        );
    }

    #[test]
    fn topology_hash_ignores_layout_dimensions() {
        // The whole point of the topology hash: spring-animated `.w()`
        // / `.h()` / `.left()` must NOT trip it. Without this guarantee,
        // every animation frame would full-rebuild the Stateful subtree.
        let div1 = div().w(100.0).h(50.0).child(text("x"));
        let div2 = div().w(200.0).h(80.0).child(text("x"));

        assert_eq!(
            DivHash::compute_topology_tree(&div1),
            DivHash::compute_topology_tree(&div2),
            "Width / height changes must not bump the topology hash — that's what enables the layout-prop fast path"
        );
        assert_ne!(
            DivHash::compute_structural_tree(&div1),
            DivHash::compute_structural_tree(&div2),
            "Width / height changes still bump the structural hash, so we know to recompute layout"
        );
    }

    #[test]
    fn topology_hash_catches_real_structural_changes() {
        // Adding/removing a child, changing text content, swapping
        // element type — all must trip the topology hash so the
        // layout-prop fast path doesn't try to patch a tree whose
        // shape actually changed.
        let one_child = div().w(100.0).child(text("x"));
        let two_children = div().w(100.0).child(text("x")).child(text("y"));
        let different_text = div().w(100.0).child(text("z"));

        assert_ne!(
            DivHash::compute_topology_tree(&one_child),
            DivHash::compute_topology_tree(&two_children),
            "Adding a child must bump the topology hash"
        );
        assert_ne!(
            DivHash::compute_topology_tree(&one_child),
            DivHash::compute_topology_tree(&different_text),
            "Text content change must bump the topology hash"
        );
    }
}

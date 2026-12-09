//! CSS keyframe animation + transition machinery on `RenderTree`.
//!
//! Three responsibilities:
//!
//! - **Lifecycle**: `start_css_animation_for_element`,
//!   `start_css_animation_for_state`, `stop_css_animation`,
//!   `start_all_css_animations`. Each starts a `MultiKeyframeAnimation`
//!   from the stylesheet's `animation:` declaration and registers it
//!   in the shared `CssAnimationStore`.
//! - **Per-frame application**: `apply_all_css_animation_props`,
//!   `apply_all_css_transition_props`, `apply_css_animation_to_props`,
//!   `apply_keyframe_props_to_render`. These advance the time-driven
//!   value into the target node's `RenderProps`.
//! - **Transition detection**: `detect_and_start_transitions`,
//!   `render_props_to_keyframe_properties`,
//!   `remove_completed_transitions`. Compares before/after snapshots
//!   to start a `transition:`-driven `ActiveCssAnimation`.
//!
//! Transition snapshots are taken in `mod.rs` via
//! `snapshot_keyframe_properties` / `snapshot_before_keyframe_properties`
//! before / after the state-style apply pass. Those still live in
//! `mod.rs` because the snapshot is part of the stylesheet flow,
//! not the CSS-anim flow itself; they'd move with `stylesheet.rs`.

use std::collections::HashSet;

use crate::renderer::stylesheet::apply::tune_glass_rim;
use blinc_core::{BlurQuality, LayerEffect, Shadow};

use crate::css_parser::ElementState;
use crate::element::{GlassMaterial, Material, RenderLayer, RenderProps};
use crate::tree::LayoutNodeId;

use super::super::RenderTree;

/// The ids of the elements whose CSS animation was playing as of the last
/// frame.
static PLAYING_ANIMATIONS: std::sync::LazyLock<std::sync::Mutex<HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// Whether the element with `id` had a CSS animation playing as of the last
/// frame: for code that must wait out an animation a rule started, such as
/// an overlay's exit.
pub fn css_animation_playing(id: &str) -> bool {
    PLAYING_ANIMATIONS.lock().unwrap().contains(id)
}

impl RenderTree {
    pub fn start_css_animation_for_element(&mut self, node_id: LayoutNodeId) -> bool {
        let stylesheet = match &self.stylesheet {
            Some(s) => s.clone(),
            None => return false,
        };

        let element_id = match self.element_registry.get_id(node_id) {
            Some(id) => id,
            None => return false,
        };

        // Resolve the full keyframe animation
        let scope = self.keyframe_scope(&stylesheet, node_id);
        if let Some(mut animation) =
            stylesheet.resolve_keyframe_animation_in(&element_id, None, &scope)
        {
            self.resolve_animation_colors(node_id, &mut animation);
            let stable_id = self.stable_id_or_warn(node_id);
            self.css_anim_store.lock().unwrap().animations.insert(
                stable_id,
                crate::render_state::ActiveCssAnimation::new(animation),
            );
            return true;
        }

        false
    }

    /// Start a CSS keyframe animation for a node driven by a class rule.
    ///
    /// `start_css_animation_for_element` only looks up `#id` rules,
    /// so class-only animations like `.cn-popover-content {
    /// animation: cn-popover-enter ... }` never started even though
    /// the rule existed in the stylesheet. This helper bridges the
    /// gap: given a `node_id` whose class has an `animation` rule,
    /// it resolves the keyframes block and registers the
    /// `ActiveCssAnimation` against the node's stable id.
    pub fn start_css_animation_for_class(&mut self, node_id: LayoutNodeId, class: &str) -> bool {
        let stylesheet = match &self.stylesheet {
            Some(s) => s.clone(),
            None => return false,
        };
        let Some(style) = stylesheet.get_class(class) else {
            return false;
        };
        let Some(anim_config) = style.animation.clone() else {
            return false;
        };
        self.start_css_animation_from(node_id, &anim_config)
    }

    /// Gives an animation's `currentColor` keyframes the node's colour.
    fn resolve_animation_colors(
        &self,
        node_id: LayoutNodeId,
        animation: &mut blinc_animation::MultiKeyframeAnimation,
    ) {
        let current = self.current_color(node_id);
        animation.map_properties(|properties| {
            super::super::current_color::resolve_keyframe_colors(properties, current)
        });
    }

    /// Start the keyframes `anim_config` names on a node, replacing any
    /// animation it is playing.
    pub(crate) fn start_css_animation_from(
        &mut self,
        node_id: LayoutNodeId,
        anim_config: &crate::css_parser::CssAnimation,
    ) -> bool {
        let Some(stylesheet) = self.stylesheet.clone() else {
            return false;
        };
        let scope = self.keyframe_scope(&stylesheet, node_id);
        let Some(keyframes) = stylesheet.keyframes_in_scope(&anim_config.name, &scope) else {
            return false;
        };

        // A translate in percent is of this element's size.
        let size = self
            .layout_tree
            .get_bounds(node_id, (0.0, 0.0))
            .map(|b| (b.width, b.height))
            .unwrap_or_default();
        let mut animation = keyframes.to_multi_keyframe_animation_sized(
            anim_config.duration_ms,
            anim_config.timing.to_easing(),
            size,
        );
        let iterations = if anim_config.iteration_count == 0 {
            -1
        } else {
            anim_config.iteration_count as i32
        };
        self.resolve_animation_colors(node_id, &mut animation);
        animation.set_iterations(iterations);
        animation.set_delay(anim_config.delay_ms);
        animation.set_direction(anim_config.direction.to_play_direction());
        animation.set_fill_mode(anim_config.fill_mode.to_fill_mode());
        if anim_config.direction.starts_reversed() {
            animation.set_reversed(true);
        }

        let stable_id = self.stable_id_or_warn(node_id);
        let mut active = crate::render_state::ActiveCssAnimation::new(animation);
        active.name = Some(anim_config.name.clone());
        self.css_anim_store
            .lock()
            .unwrap()
            .animations
            .insert(stable_id, active);
        true
    }

    /// Start a CSS keyframe animation for a node with a specific state
    ///
    /// Used when element state changes (hover, active, etc.) and the state
    /// has an animation defined.
    pub fn start_css_animation_for_state(
        &mut self,
        node_id: LayoutNodeId,
        state: ElementState,
    ) -> bool {
        let stylesheet = match &self.stylesheet {
            Some(s) => s.clone(),
            None => return false,
        };

        let element_id = match self.element_registry.get_id(node_id) {
            Some(id) => id,
            None => return false,
        };

        // Resolve animation for the specific state
        let scope = self.keyframe_scope(&stylesheet, node_id);
        if let Some(mut animation) =
            stylesheet.resolve_keyframe_animation_in(&element_id, Some(state), &scope)
        {
            self.resolve_animation_colors(node_id, &mut animation);
            let stable_id = self.stable_id_or_warn(node_id);
            self.css_anim_store.lock().unwrap().animations.insert(
                stable_id,
                crate::render_state::ActiveCssAnimation::new(animation),
            );
            return true;
        }

        false
    }

    /// Apply current CSS animation values to a node's render props
    ///
    /// Call this during rendering to apply animated values.
    pub fn apply_css_animation_to_props(&self, node_id: LayoutNodeId, props: &mut RenderProps) {
        let Some(stable_id) = self.stable_id(node_id) else {
            return;
        };
        let store = self.css_anim_store.lock().unwrap();
        if let Some(active_anim) = store.animations.get(&stable_id) {
            let anim_props = &active_anim.current_properties;

            // Apply animated opacity
            if let Some(opacity) = anim_props.opacity {
                props.opacity = opacity;
            }

            // Apply animated transform components
            let has_transform = anim_props.translate_x.is_some()
                || anim_props.translate_y.is_some()
                || anim_props.scale_x.is_some()
                || anim_props.scale_y.is_some()
                || anim_props.rotate.is_some();

            if has_transform {
                use blinc_core::{Affine2D, Transform};

                // translate * rotate * scale: the translation is taken as it
                // is, and the scale and rotation apply about the element.
                let mut affine = Affine2D::IDENTITY;

                if let (Some(tx), Some(ty)) = (anim_props.translate_x, anim_props.translate_y) {
                    affine = affine.then(&Affine2D::translation(tx, ty));
                } else if let Some(tx) = anim_props.translate_x {
                    affine = affine.then(&Affine2D::translation(tx, 0.0));
                } else if let Some(ty) = anim_props.translate_y {
                    affine = affine.then(&Affine2D::translation(0.0, ty));
                }

                if let Some(rotate) = anim_props.rotate {
                    affine = affine.then(&Affine2D::rotation(rotate.to_radians()));
                }

                if let (Some(sx), Some(sy)) = (anim_props.scale_x, anim_props.scale_y) {
                    affine = affine.then(&Affine2D::scale(sx, sy));
                } else if let Some(sx) = anim_props.scale_x {
                    affine = affine.then(&Affine2D::scale(sx, 1.0));
                } else if let Some(sy) = anim_props.scale_y {
                    affine = affine.then(&Affine2D::scale(1.0, sy));
                }

                props.transform = Some(Transform::Affine2D(affine));
            }
        }
    }

    /// Get current CSS animation properties for a node (if any)
    pub fn get_css_animation_properties(
        &self,
        node_id: LayoutNodeId,
    ) -> Option<blinc_animation::KeyframeProperties> {
        let stable_id = self.stable_id(node_id)?;
        let store = self.css_anim_store.lock().unwrap();
        store
            .animations
            .get(&stable_id)
            .map(|a| a.current_properties.clone())
    }

    /// Check if a node has an active CSS animation
    pub fn has_css_animation(&self, node_id: LayoutNodeId) -> bool {
        let Some(stable_id) = self.stable_id(node_id) else {
            return false;
        };
        let store = self.css_anim_store.lock().unwrap();
        store
            .animations
            .get(&stable_id)
            .map(|a| a.is_playing)
            .unwrap_or(false)
    }

    /// Stop CSS animation for a node
    pub fn stop_css_animation(&mut self, node_id: LayoutNodeId) {
        let Some(stable_id) = self.stable_id(node_id) else {
            return;
        };
        self.css_anim_store
            .lock()
            .unwrap()
            .animations
            .remove(&stable_id);
    }

    /// Check if there are no active CSS animations
    pub fn css_animations_empty(&self) -> bool {
        self.css_anim_store.lock().unwrap().animations.is_empty()
    }

    /// Every playing CSS animation and transition, for a motion trace: the
    /// node's stable id, which kind, how far through it is, its opacity now,
    /// and whether the last paint reached the node.
    pub fn css_samples(&self) -> Vec<(u64, &'static str, f32, Option<f32>, bool)> {
        let painted = self.painted_stable_ids();
        let store = self.css_anim_store.lock().unwrap();
        let mut out: Vec<_> = store
            .animations
            .iter()
            .map(|entry| (entry, "animation"))
            .chain(store.transitions.iter().map(|entry| (entry, "transition")))
            .filter(|((_, a), _)| a.is_playing)
            .map(|((stable, a), kind)| {
                (
                    stable.to_raw(),
                    kind,
                    a.animation.progress(),
                    a.current_properties.opacity,
                    painted.contains(stable),
                )
            })
            .collect();
        out.sort_by_key(|sample| sample.0);
        out
    }

    /// The stable ids of the playing CSS animations a motion binding carries, for a motion trace.
    pub fn css_carried_samples(&self) -> Vec<u64> {
        let store = self.css_anim_store.lock().unwrap();
        let mut carried: Vec<u64> = store
            .animations
            .iter()
            .chain(store.transitions.iter())
            .filter(|(_, a)| a.is_playing)
            .filter(|(stable, _)| {
                self.stable_to_layout
                    .get(*stable)
                    .is_some_and(|node| self.css_bound.contains_key(node))
            })
            .map(|(stable, _)| stable.to_raw())
            .collect();
        carried.sort_unstable();
        carried
    }

    /// Check if the CSS animation store has any active work (animations or
    /// transitions), or an animation has stopped whose final values are still
    /// to be written (see [`Self::apply_all_css_animation_props`]).
    pub fn css_has_active(&self) -> bool {
        if !self.css_anim_written.is_empty() || !self.css_trans_written.is_empty() {
            return true;
        }
        let store = self.css_anim_store.lock().unwrap();
        store.has_active_animations() || store.has_active_transitions()
    }

    /// Whether an open overlay has a CSS animation or transition to keep drawing for: one that is
    /// bound to end, or one inside an overlay. An animation that repeats with no end elsewhere,
    /// a spinner in the page behind a menu, does not keep an overlay drawing; it is drawn while it
    /// is visible, by the signal that is gated on what was painted.
    pub fn css_has_active_for_overlay(&self) -> bool {
        let store = self.css_anim_store.lock().unwrap();
        // One that has stopped, with its final values still to be written, wants a frame.
        if self
            .css_anim_written
            .iter()
            .any(|id| store.animations.get(id).is_some_and(|a| !a.is_playing))
            || self
                .css_trans_written
                .iter()
                .any(|id| store.transitions.get(id).is_some_and(|t| !t.is_playing))
        {
            return true;
        }
        let counts = |stable: &crate::tree::StableNodeId,
                      a: &crate::render_state::ActiveCssAnimation| {
            a.is_playing
                && (!a.is_infinite()
                    || self
                        .stable_to_layout
                        .get(stable)
                        .is_some_and(|node| self.inside_overlay_root(*node)))
        };
        store.animations.iter().any(|(s, a)| counts(s, a))
            || store.transitions.iter().any(|(s, a)| counts(s, a))
    }

    /// Whether a CSS-animated subtree can be baked into a texture and moved
    /// at composite time: its animated properties are ones a blit can apply,
    /// and nothing under it is drawn outside the texture. Text, SVG, images
    /// and canvas are drawn in passes of their own, which would not move,
    /// scale, turn or fade with it about its `transform-origin`, so such a
    /// subtree is painted with the animation applied instead.
    pub(crate) fn css_layer_bakeable(
        &self,
        node: LayoutNodeId,
        props: &blinc_animation::KeyframeProperties,
    ) -> bool {
        props.is_composite_promotable()
            && !self.css_bound.contains_key(&node)
            && !self.subtree_draws_outside_layer(node)
            && !self.inside_overlay_root(node)
    }

    /// Whether `node` is in an overlay root's subtree, which paints in a pass
    /// of its own that baked layers are not composited into.
    pub(in crate::renderer) fn inside_overlay_root(&self, node: LayoutNodeId) -> bool {
        std::iter::once(node)
            .chain(self.layout_tree.ancestors(node))
            .any(|n| {
                self.render_nodes
                    .get(&n)
                    .is_some_and(|r| r.props.is_overlay_root)
            })
    }

    /// [`Self::css_layer_bakeable`] for a transition. A transition's node
    /// holds its final transform, which a baked layer would carry along with
    /// the animated one the blit applies, so a transition that moves or
    /// scales its node is painted with the animation applied instead.
    pub(crate) fn css_transition_bakeable(
        &self,
        node: LayoutNodeId,
        props: &blinc_animation::KeyframeProperties,
    ) -> bool {
        !props.animates_transform() && self.css_layer_bakeable(node, props)
    }

    fn subtree_draws_outside_layer(&self, node: LayoutNodeId) -> bool {
        use crate::renderer::ElementType;
        let mut stack = vec![node];
        while let Some(current) = stack.pop() {
            if let Some(render) = self.render_nodes.get(&current)
                && !matches!(render.element_type, ElementType::Div)
            {
                return true;
            }
            stack.extend(self.layout_tree.children(current));
        }
        false
    }

    /// Whether every playing CSS animation and transition can be shown by
    /// patching the primitives of the last paint. Text, SVG, images and
    /// canvas are kept from that paint as they were, so a subtree holding
    /// any of them has to be painted again on each frame.
    pub fn css_active_patchable(&self) -> bool {
        let store = self.css_anim_store.lock().unwrap();
        store
            .animations
            .iter()
            .filter(|(_, a)| a.is_playing)
            .map(|(stable, _)| stable)
            .chain(
                store
                    .transitions
                    .iter()
                    .filter(|(_, t)| t.is_playing)
                    .map(|(stable, _)| stable),
            )
            .filter_map(|stable| self.stable_to_layout.get(stable).copied())
            .filter(|layout| !self.css_bound.contains_key(layout))
            .all(|layout| !self.subtree_draws_outside_layer(layout))
    }

    /// Whether the CSS animation of `node` is carried by a motion binding of its own.
    pub fn css_carried(&self, node: LayoutNodeId) -> bool {
        self.css_bound.contains_key(&node)
    }

    /// Whether the binding of `node` carries all that a source with `props` changes: its move,
    /// and with a fill that changes alongside it, the retained fill.
    fn binding_carries(
        &self,
        node: LayoutNodeId,
        props: &blinc_animation::KeyframeProperties,
    ) -> bool {
        self.css_bound.contains_key(&node)
            && (props.background_color.is_none() || self.has_retained_fill(node))
    }

    /// Whether a CSS animation or transition is playing that a binding does not carry, or one has
    /// stopped and its final values are still to be written: what keeps a frame off the rows.
    pub fn css_active_off_rows(&self) -> bool {
        let store = self.css_anim_store.lock().unwrap();
        if self
            .css_anim_written
            .iter()
            .any(|id| store.animations.get(id).is_some_and(|a| !a.is_playing))
            || self
                .css_trans_written
                .iter()
                .any(|id| store.transitions.get(id).is_some_and(|t| !t.is_playing))
        {
            return true;
        }
        let off_rows = |stable: &crate::tree::StableNodeId,
                        props: &blinc_animation::KeyframeProperties| {
            self.stable_to_layout.get(stable).is_none_or(|node| {
                !self.binding_carries(*node, props) && !self.retains_css_background(*node, props)
            })
        };
        store
            .animations
            .iter()
            .any(|(stable, a)| a.is_playing && off_rows(stable, &a.current_properties))
            || store
                .transitions
                .iter()
                .any(|(stable, t)| t.is_playing && off_rows(stable, &t.current_properties))
    }

    /// Whether every currently-playing CSS animation / transition on
    /// a *visible* node is composite-promotable per
    /// [`blinc_animation::KeyframeProperties::is_composite_promotable`].
    ///
    /// Used by the windowed frame loop's fast-path gate: when this is
    /// true and there's no other dynamic activity, the walker can be
    /// skipped — the cached layer textures already hold the subtree
    /// pixels at base state, and the per-frame composite step
    /// (`composite_css_layers_overlay`) blits them with the current
    /// translate / scale / opacity applied at compose time.
    ///
    /// **Viewport gating**: animations on nodes that didn't paint
    /// during the most recent walker pass (i.e. were scrolled
    /// off-screen or otherwise culled) are ignored. The CSS animation
    /// store keeps ticking them — their `current_properties` keep
    /// advancing and `apply_all_css_animation_props` keeps mutating
    /// `render_node.props` — but their pixel output isn't on the
    /// surface this frame, so they don't block the fast path. The
    /// moment one scrolls back into view, the scroll input
    /// invalidates the cache (see `windowed::Event::Input` ->
    /// `app.invalidate_render_cache_tagged("had_scroll")`), forcing
    /// a slow paint that re-walks the now-visible node.
    ///
    /// Returns `true` when no visible animation is playing (vacuously
    /// satisfied) so callers can use it as a single predicate without
    /// also checking `css_has_active`.
    pub fn css_active_all_composite_promotable(&self) -> bool {
        let store = self.css_anim_store.lock().unwrap();
        // Stopped sources must write their final properties before cache reuse.
        if self
            .css_anim_written
            .iter()
            .any(|id| store.animations.get(id).is_some_and(|a| !a.is_playing))
            || self
                .css_trans_written
                .iter()
                .any(|id| store.transitions.get(id).is_some_and(|t| !t.is_playing))
        {
            return false;
        }
        let painted = self.painted_node_ids.borrow();
        for (stable, anim) in store.animations.iter() {
            if !anim.is_playing {
                continue;
            }
            let Some(layout) = self.stable_to_layout.get(stable).copied() else {
                continue;
            };
            if !painted.contains(&layout)
                || self.binding_carries(layout, &anim.current_properties)
                || self.retains_css_background(layout, &anim.current_properties)
            {
                continue;
            }
            // Layout-affecting animations on a *visible* node force
            // the slow path: `apply_animated_layout_props` will write
            // to taffy and `compute_layout` will shift bounds the
            // cache hasn't captured. Off-screen layout animations
            // (e.g. styling_demo's `grow-shrink` / `constraint-pulse`
            // ticking in unrelated sections) are tolerated — their
            // bounds shift affects only their own off-screen flex
            // container, and a scroll input invalidates the cache
            // before the user can see the discrepancy.
            if Self::keyframe_props_affect_layout(&anim.current_properties) {
                return false;
            }
            if !self.css_layer_bakeable(layout, &anim.current_properties) {
                return false;
            }
        }
        for (stable, trans) in store.transitions.iter() {
            if !trans.is_playing {
                continue;
            }
            let Some(layout) = self.stable_to_layout.get(stable).copied() else {
                continue;
            };
            if !painted.contains(&layout)
                || self.binding_carries(layout, &trans.current_properties)
                || self.retains_css_background(layout, &trans.current_properties)
            {
                continue;
            }
            if Self::keyframe_props_affect_layout(&trans.current_properties) {
                return false;
            }
            if !self.css_transition_bakeable(layout, &trans.current_properties) {
                return false;
            }
        }
        true
    }

    /// True iff the keyframe properties touch any taffy style that
    /// would force a `compute_layout` (and therefore potentially
    /// reshuffle visible nodes via flex / grid). Mirrors the
    /// `has_layout_props` check inside `apply_animated_layout_props`.
    fn keyframe_props_affect_layout(p: &blinc_animation::KeyframeProperties) -> bool {
        p.width.is_some()
            || p.height.is_some()
            || p.padding.is_some()
            || p.margin.is_some()
            || p.gap.is_some()
            || p.min_width.is_some()
            || p.max_width.is_some()
            || p.min_height.is_some()
            || p.max_height.is_some()
            || p.flex_grow.is_some()
            || p.flex_shrink.is_some()
            || p.inset_top.is_some()
            || p.inset_right.is_some()
            || p.inset_bottom.is_some()
            || p.inset_left.is_some()
    }

    /// Start CSS animations for all registered elements that have animations defined
    ///
    /// Scans all registered element IDs, checks the stylesheet for animation properties,
    /// and starts `ActiveCssAnimation` instances for each matching element.
    pub fn start_all_css_animations(&mut self) {
        let Some(stylesheet) = self.stylesheet.clone() else {
            return;
        };

        // Only an id whose rule names an animation can start one.
        let registered_ids = self.element_registry.ids_where(|id| {
            stylesheet
                .get(id)
                .is_some_and(|style| style.animation.is_some())
        });

        for (element_id, node_id) in &registered_ids {
            // Skip if already has an active animation (lock briefly, release before calling start)
            let Some(stable_id) = self.stable_id(*node_id) else {
                continue;
            };
            let already_has = self
                .css_anim_store
                .lock()
                .unwrap()
                .animations
                .contains_key(&stable_id);
            if already_has {
                continue;
            }
            let started = self.start_css_animation_for_element(*node_id);
            if started {
                tracing::debug!(
                    "CSS animation started for element '{}' (node={:?})",
                    element_id,
                    node_id
                );
            }
        }

        // Class-based animations: iterate the registry's class index and
        // start any class style that carries an `animation:` rule.
        // Without this, `.cn-popover-content { animation: ... }` and the
        // other cn overlay/toast keyframes would never fire on nodes
        // that don't also have a matching `#id` rule. Skip nodes that
        // already have an animation (id-based path wins, matching CSS
        // specificity).
        let rules = stylesheet.complex_rules();
        let mut rule_classes = HashSet::new();
        let mut rule_attributes = HashSet::new();
        for (i, (selector, style)) in rules.iter().enumerate() {
            if style.animation.is_none() || selector.has_state() {
                continue;
            }
            match stylesheet.rule_key(i) {
                crate::css_parser::RuleKey::Class(class) => {
                    rule_classes.insert(class);
                }
                crate::css_parser::RuleKey::Attribute(name) => {
                    rule_attributes.insert(name);
                }
                _ => {}
            }
        }
        // Only the class entries an animation can be keyed on are indexed: a class rule's class,
        // and the class or attribute that `start_rule_animations` looks up for a complex rule.
        let class_to_nodes = self.element_registry.class_to_nodes_index_where(|class| {
            rule_classes.contains(class)
                || class
                    .split_once('=')
                    .is_some_and(|(name, _)| rule_attributes.contains(name))
                || stylesheet
                    .get_class(class)
                    .is_some_and(|style| style.animation.is_some())
        });
        for (class, node_ids) in &class_to_nodes {
            // Cheap pre-check: the stylesheet has no class rule for this
            // class name — skip the inner loop entirely.
            let has_animation = self
                .stylesheet
                .as_ref()
                .and_then(|s| s.get_class(class))
                .and_then(|st| st.animation.as_ref())
                .is_some();
            if !has_animation {
                continue;
            }
            for &node_id in node_ids {
                let Some(stable_id) = self.stable_id(node_id) else {
                    continue;
                };
                let already_has = self
                    .css_anim_store
                    .lock()
                    .unwrap()
                    .animations
                    .contains_key(&stable_id);
                if already_has {
                    continue;
                }
                let started = self.start_css_animation_for_class(node_id, class);
                if started {
                    tracing::debug!(
                        "CSS animation started for class '.{}' (node={:?})",
                        class,
                        node_id
                    );
                }
            }
        }

        // Rules keyed on more than one class: attributes, compounds,
        // descendants.
        self.start_rule_animations(&class_to_nodes);
    }

    /// Write the playing CSS animations' current values onto their nodes.
    ///
    /// A subtree that is baked is skipped: it is rasterized at its base
    /// values and the composite applies the animated ones. Every sampled source
    /// writes its final values once after stopping, including baked sources.
    pub fn apply_all_css_animation_props(&mut self) {
        let written = std::mem::take(&mut self.css_anim_written);
        self.css_anim_written = self.apply_css_driven_props(written, false);
        self.publish_playing_animations();
    }

    /// Record which elements with an id have a CSS animation playing, for
    /// [`css_animation_playing`].
    fn publish_playing_animations(&self) {
        let playing: HashSet<String> = {
            let store = self.css_anim_store.lock().unwrap();
            store
                .animations
                .iter()
                .filter(|(_, a)| a.is_playing)
                .filter_map(|(stable, _)| self.stable_to_layout.get(stable).copied())
                .filter_map(|node| self.element_registry.get_id(node))
                .collect()
        };
        *PLAYING_ANIMATIONS.lock().unwrap() = playing;
    }

    /// Write the values of the store's animations (or, with `transitions`,
    /// its transitions) onto their nodes: playing sources that are not baked,
    /// and final values of previously sampled sources that have stopped.
    /// Returns the sampled sources that are still playing.
    ///
    /// Settled entries stay in the store for the same-target restart guard;
    /// re-applying their unchanging values each frame would be wasted work,
    /// so only the ones that just stopped are applied.
    fn apply_css_driven_props(
        &mut self,
        written: crate::tree::StableSet,
        transitions: bool,
    ) -> crate::tree::StableSet {
        type Entry = (
            crate::tree::StableNodeId,
            blinc_animation::KeyframeProperties,
        );
        let (playing, stopped): (Vec<Entry>, Vec<(_, _, bool)>) = {
            let store = self.css_anim_store.lock().unwrap();
            let entries = if transitions {
                &store.transitions
            } else {
                &store.animations
            };
            let playing = entries
                .iter()
                .filter(|(_, a)| a.is_playing)
                .map(|(sid, a)| (*sid, a.current_properties.clone()))
                .collect();
            let stopped = written
                .iter()
                .filter_map(|sid| {
                    let a = entries.get(sid).filter(|a| !a.is_playing)?;
                    // A transition ends on the shape the node's style gives it.
                    let holds_shape = !transitions && a.animation.holds_end();
                    Some((*sid, a.current_properties.clone(), holds_shape))
                })
                .collect();
            (playing, stopped)
        };
        for (stable_id, props, holds_shape) in stopped {
            if let Some(node_id) = self.layout_id(stable_id)
                && let Some(mut render_node) = self.render_nodes.get_mut(&node_id)
            {
                Self::apply_keyframe_props_to_render(&mut render_node.props, &props);
                render_node.props.corner_shape_animated &= holds_shape;
            }
        }
        let mut still_playing = crate::tree::StableSet::default();
        let mut carried = crate::tree::StableSet::default();
        for (stable_id, props) in playing {
            let Some(node_id) = self.layout_id(stable_id) else {
                continue;
            };
            still_playing.insert(stable_id);
            // The animation is a binding where the node allows one, which the renderer moves as
            // a row; otherwise it is baked or written into the node's props. A transition is a
            // binding that carries the change from the pose its node ends on.
            if transitions {
                if let Some(delta) = self.css_transition_delta(node_id, stable_id, &props) {
                    self.drive_css_binding(node_id, stable_id, &delta, true);
                    carried.insert(stable_id);
                    // The binding carries the move; the colour is written for the renderer to
                    // put in the retained fill.
                    if props.background_color.is_some()
                        && let Some(mut render_node) = self.render_nodes.get_mut(&node_id)
                    {
                        let fill = blinc_animation::KeyframeProperties {
                            background_color: props.background_color,
                            ..Default::default()
                        };
                        Self::apply_keyframe_props_to_render(&mut render_node.props, &fill);
                    }
                    continue;
                }
            } else if self.css_can_bind(node_id, &props) {
                self.drive_css_binding(node_id, stable_id, &props, false);
                carried.insert(stable_id);
                continue;
            }
            let bakeable = if transitions {
                self.css_transition_bakeable(node_id, &props)
            } else {
                self.css_layer_bakeable(node_id, &props)
            };
            if bakeable {
                continue;
            }
            if let Some(mut render_node) = self.render_nodes.get_mut(&node_id) {
                Self::apply_keyframe_props_to_render(&mut render_node.props, &props);
            }
        }
        self.release_css_bindings(&carried, transitions);
        still_playing
    }

    /// Whether the CSS animation of `node` can be carried by a motion binding: the renderer moves
    /// bound nodes by rows (not baked into textures), the animation only moves, scales or turns
    /// the node, and nothing else owns a binding on it. The animation replaces the node's
    /// transform, and a binding is applied over it, so a node that has its own is left to the
    /// props. Opacity keeps the native group when one is needed; rows update its layer command
    /// and move the captured content together. Unsupported output still repaints.
    fn css_can_bind(
        &self,
        node: LayoutNodeId,
        props: &blinc_animation::KeyframeProperties,
    ) -> bool {
        let moves = props.translate_x.is_some()
            || props.translate_y.is_some()
            || props.scale_x.is_some()
            || props.scale_y.is_some()
            || props.rotate.is_some();
        // The same properties the bake takes, and a turn as well, which rows apply and a blit
        // does not.
        let without_turn = blinc_animation::KeyframeProperties {
            rotate: None,
            // Something the bake takes, so that a turn alone is not an empty set.
            translate_x: props.translate_x.or(Some(0.0)),
            ..props.clone()
        };
        // A group keeps its opacity command; a single primitive takes its alpha.
        let fades = props.opacity.is_some();
        if !(moves || fades)
            || !without_turn.is_composite_promotable()
            || self.motion_promotion.get()
            || blinc_animation::try_get_scheduler().is_none()
            || (self.motion_bindings.contains_key(&node) && !self.css_bound.contains_key(&node))
            || self.css_trans_bound.contains(&node)
        {
            return false;
        }
        self.render_nodes.get(&node).is_some_and(|render| {
            // A completed keyframe can leave an explicit identity pose.
            let identity = render.props.transform.as_ref().is_none_or(|transform| {
                matches!(transform, blinc_core::Transform::Affine2D(matrix)
                    if matrix.elements == blinc_core::Affine2D::IDENTITY.elements)
            });
            // CSS opacity replaces the base value; a binding multiplies it.
            (!fades || render.props.opacity == 1.0) && (!moves || identity)
        })
    }

    /// Give the node a motion binding with the values of its CSS animation, or update the one it
    /// has. The values are written as playing: the animation has its own end, which the binding
    /// does not know. The map is borrowed mutably only to add a binding or a value, since each
    /// mutable borrow counts as a change and invalidates what the renderer derived from it.
    fn drive_css_binding(
        &mut self,
        node: LayoutNodeId,
        stable: crate::tree::StableNodeId,
        props: &blinc_animation::KeyframeProperties,
        transition: bool,
    ) {
        let Some(handle) = blinc_animation::try_get_scheduler() else {
            return;
        };
        let wants = [
            props.translate_x.is_some(),
            props.translate_y.is_some(),
            props.scale_x.is_some(),
            props.scale_y.is_some(),
            props.rotate.is_some(),
            props.opacity.is_some(),
        ];
        let has = |b: &crate::motion::MotionBindings| {
            [
                b.translate_x.is_some(),
                b.translate_y.is_some(),
                b.scale_x.is_some(),
                b.scale_y.is_some(),
                b.rotation.is_some(),
                b.opacity.is_some(),
            ]
        };
        let complete = self
            .motion_bindings
            .get(&node)
            .is_some_and(|b| has(b).iter().zip(wants).all(|(have, want)| *have || !want));
        if !complete {
            self.motion_bindings.entry(node).or_default();
            let value = |initial: Option<f32>| {
                initial.map(|v| {
                    std::sync::Arc::new(std::sync::Mutex::new(
                        blinc_animation::AnimatedValue::with_default(handle.clone(), v),
                    ))
                })
            };
            if let Some(bindings) = self.motion_bindings.get_mut(&node) {
                bindings.translate_x = bindings
                    .translate_x
                    .take()
                    .or_else(|| value(props.translate_x));
                bindings.translate_y = bindings
                    .translate_y
                    .take()
                    .or_else(|| value(props.translate_y));
                bindings.scale_x = bindings.scale_x.take().or_else(|| value(props.scale_x));
                bindings.scale_y = bindings.scale_y.take().or_else(|| value(props.scale_y));
                bindings.rotation = bindings.rotation.take().or_else(|| value(props.rotate));
                bindings.opacity = bindings.opacity.take().or_else(|| value(props.opacity));
            }
        }
        self.css_bound.insert(node, stable);
        if transition {
            self.css_trans_bound.insert(node);
        } else {
            self.css_trans_bound.remove(&node);
        }
        let Some(bindings) = self.motion_bindings.get(&node) else {
            return;
        };
        let drive = |slot: &Option<blinc_animation::SharedAnimatedValue>, value: Option<f32>| {
            if let (Some(shared), Some(value)) = (slot, value)
                && let Ok(mut shared) = shared.lock()
            {
                shared.drive_playing(value);
            }
        };
        drive(&bindings.translate_x, props.translate_x);
        drive(&bindings.translate_y, props.translate_y);
        drive(&bindings.scale_x, props.scale_x);
        drive(&bindings.scale_y, props.scale_y);
        drive(&bindings.rotation, props.rotate);
        drive(&bindings.opacity, props.opacity);
    }

    /// The playback of the source that the binding of `node` carries.
    fn css_bound_playback(
        &self,
        store: &crate::render_state::CssAnimationStore,
        node: LayoutNodeId,
        stable: crate::tree::StableNodeId,
    ) -> Option<u64> {
        let sources = if self.css_trans_bound.contains(&node) {
            &store.transitions
        } else {
            &store.animations
        };
        sources
            .get(&stable)
            .map(|source| source.animation.playback_id())
    }

    /// A full paint draws each bound node for the playback its binding carries now.
    pub(crate) fn note_css_bindings_painted(&self) {
        let store = self.css_anim_store.lock().unwrap();
        let mut painted = self.css_painted.borrow_mut();
        painted.clear();
        painted.extend(self.css_bound.iter().filter_map(|(node, stable)| {
            Some((*node, self.css_bound_playback(&store, *node, *stable)?))
        }));
    }

    /// Whether a binding carries a CSS animation or transition that the last full paint did not
    /// draw its node for: one that has begun, or a transition that has turned to another end. A
    /// binding moves what was painted for the pose its source ends on, so the cached paint cannot
    /// be moved until the node is painted again.
    pub fn css_bindings_need_paint(&self) -> bool {
        if self.css_bound.is_empty() {
            return false;
        }
        let store = self.css_anim_store.lock().unwrap();
        let painted = self.css_painted.borrow();
        self.css_bound.iter().any(|(node, stable)| {
            let now = self.css_bound_playback(&store, *node, *stable);
            now.is_some() && now.as_ref() != painted.get(node)
        })
    }

    /// Take away the bindings of CSS animations, or of transitions, that are not carried this
    /// frame: those that have stopped, and those of nodes that were replaced. The node is painted
    /// in full without them.
    fn release_css_bindings(&mut self, carried: &crate::tree::StableSet, transitions: bool) {
        if self.css_bound.is_empty() {
            return;
        }
        let gone: Vec<LayoutNodeId> = self
            .css_bound
            .iter()
            .filter(|(node, _)| self.css_trans_bound.contains(*node) == transitions)
            .filter(|(node, stable)| {
                !carried.contains(*stable) || self.stable_to_layout.get(*stable) != Some(*node)
            })
            .map(|(node, _)| *node)
            .collect();
        for node in gone {
            self.css_bound.remove(&node);
            self.css_trans_bound.remove(&node);
            self.motion_bindings.remove(&node);
        }
    }

    /// The values of the binding that carries the CSS transition of `node`, or `None` when the
    /// transition changes what neither a row can move nor a retained fill can show.
    ///
    /// The node is painted at the pose its rules end on, which its props hold: a transition
    /// carried by a binding does not write its own values into them. The binding is applied over
    /// that pose, so it carries the transform that takes the end pose to the current one. That is
    /// a translation, a uniform scale and a turn about the node's `transform-origin` unless the
    /// transition shears or stretches one axis alone. Opacity is the ratio of the current value to
    /// the end one, on a node that fades without a group. A background may change with a move on a
    /// node whose fill can be retained.
    fn css_transition_delta(
        &self,
        node: LayoutNodeId,
        stable: crate::tree::StableNodeId,
        props: &blinc_animation::KeyframeProperties,
    ) -> Option<blinc_animation::KeyframeProperties> {
        use blinc_animation::KeyframeProperties;
        use blinc_core::{Affine2D, Transform};

        let target = {
            let store = self.css_anim_store.lock().unwrap();
            // An animation on the node has its own claim on a binding.
            if store.animations.get(&stable).is_some_and(|a| a.is_playing) {
                return None;
            }
            store.transitions.get(&stable)?.target()
        };
        let unsheared = |p: &KeyframeProperties| {
            p.skew_x.is_none_or(|v| v.abs() < 1e-3) && p.skew_y.is_none_or(|v| v.abs() < 1e-3)
        };
        // Only transform, opacity and a fill that moves may be changing.
        let mut rest = props.clone();
        rest.background_color = None;
        rest.translate_x = None;
        rest.translate_y = None;
        rest.scale_x = None;
        rest.scale_y = None;
        rest.rotate = None;
        rest.skew_x = None;
        rest.skew_y = None;
        rest.opacity = None;
        let moves = props.translate_x.is_some()
            || props.translate_y.is_some()
            || props.scale_x.is_some()
            || props.scale_y.is_some()
            || props.rotate.is_some();
        let fades = props.opacity.is_some();
        if rest != KeyframeProperties::default()
            || !(moves || fades)
            || !unsheared(props)
            || !unsheared(&target)
            || self.motion_promotion.get()
            || blinc_animation::try_get_scheduler().is_none()
            || (self.motion_bindings.contains_key(&node) && !self.css_trans_bound.contains(&node))
            // A fill alone is retained without a binding, and one that fades is not retained.
            || (props.background_color.is_some() && (fades || !self.fill_retainable(node)))
        {
            return None;
        }
        let render = self.render_nodes.get(&node)?;
        let mut delta = KeyframeProperties::default();
        if moves {
            let now = transition_affine(props);
            let end = transition_affine(&target);
            let painted = match &render.props.transform {
                Some(Transform::Affine2D(a)) => *a,
                None => Affine2D::IDENTITY,
                Some(_) => return None,
            };
            if painted
                .elements
                .iter()
                .zip(end.elements)
                .any(|(a, b)| (a - b).abs() > 1e-3)
            {
                return None;
            }
            let [a, b, c, d, tx, ty] = now.then(&affine_inverse(&end)?).elements;
            let scale = a.hypot(b);
            if scale < 1e-4
                || (a - d).abs() > 1e-3 * scale.max(1.0)
                || (b + c).abs() > 1e-3 * scale.max(1.0)
            {
                return None;
            }
            delta.translate_x = Some(tx);
            delta.translate_y = Some(ty);
            delta.scale_x = Some(scale);
            delta.scale_y = Some(scale);
            delta.rotate = Some(b.atan2(a).to_degrees());
        }
        if fades {
            let end = target.opacity?;
            if end < 0.05
                || (render.props.opacity - end).abs() > 1e-3
                || !self.fades_without_group(node)
            {
                return None;
            }
            delta.opacity = Some(props.opacity? / end);
        }
        Some(delta)
    }

    /// Apply animated layout properties from CSS animations/transitions to taffy styles
    ///
    /// Returns true if any layout properties were modified (requiring layout recomputation).
    pub fn apply_animated_layout_props(&mut self) -> bool {
        use taffy::prelude::*;
        let mut needs_layout = false;

        // Collect all stable ids with ACTIVE animations or transitions
        // that have layout properties. Settled entries stay in the
        // store for the same-target guard but their values don't
        // change frame-to-frame, and `apply_animated_layout_props` is
        // the most expensive of the three per-frame applies — it
        // potentially triggers `compute_layout()` whenever `changed`
        // flips true, which would happen every frame for any settled
        // size / padding / margin / inset value reapplied on top of
        // the base style. Filter on `is_playing` to skip them; one written
        // last frame that has just stopped is written once more, with its
        // final value.
        let written = std::mem::take(&mut self.css_layout_written);
        let anim_nodes: Vec<(
            crate::tree::StableNodeId,
            blinc_animation::KeyframeProperties,
            bool,
        )> = {
            let store = self.css_anim_store.lock().unwrap();
            store
                .animations
                .iter()
                .chain(store.transitions.iter())
                .filter(|(sid, anim)| anim.is_playing || written.contains(sid))
                .map(|(sid, anim)| (*sid, anim.current_properties.clone(), anim.is_playing))
                .collect()
        };

        for (stable_id, anim_props, playing) in anim_nodes {
            let Some(node_id) = self.layout_id(stable_id) else {
                continue;
            };
            let has_layout_props = anim_props.width.is_some()
                || anim_props.height.is_some()
                || anim_props.padding.is_some()
                || anim_props.margin.is_some()
                || anim_props.gap.is_some()
                || anim_props.min_width.is_some()
                || anim_props.max_width.is_some()
                || anim_props.min_height.is_some()
                || anim_props.max_height.is_some()
                || anim_props.flex_grow.is_some()
                || anim_props.flex_shrink.is_some()
                || anim_props.inset_top.is_some()
                || anim_props.inset_right.is_some()
                || anim_props.inset_bottom.is_some()
                || anim_props.inset_left.is_some();

            if !has_layout_props {
                continue;
            }
            if playing {
                self.css_layout_written.insert(stable_id);
            }

            if let Some(mut style) = self.layout_tree.get_style(node_id) {
                let mut changed = false;

                if let Some(w) = anim_props.width {
                    style.size.width = Dimension::length(w);
                    changed = true;
                }
                if let Some(h) = anim_props.height {
                    style.size.height = Dimension::length(h);
                    changed = true;
                }
                if let Some(v) = anim_props.min_width {
                    style.min_size.width = LengthPercentageAuto::length(v);
                    changed = true;
                }
                if let Some(v) = anim_props.max_width {
                    style.max_size.width = LengthPercentageAuto::length(v);
                    changed = true;
                }
                if let Some(v) = anim_props.min_height {
                    style.min_size.height = LengthPercentageAuto::length(v);
                    changed = true;
                }
                if let Some(v) = anim_props.max_height {
                    style.max_size.height = LengthPercentageAuto::length(v);
                    changed = true;
                }
                if let Some([top, right, bottom, left]) = anim_props.padding {
                    let rect = &mut style.padding;
                    for (side, px) in [
                        (&mut rect.top, top),
                        (&mut rect.right, right),
                        (&mut rect.bottom, bottom),
                        (&mut rect.left, left),
                    ] {
                        if let Some(px) = px {
                            *side = LengthPercentage::length(px);
                            changed = true;
                        }
                    }
                }
                if let Some([top, right, bottom, left]) = anim_props.margin {
                    let rect = &mut style.margin;
                    for (side, px) in [
                        (&mut rect.top, top),
                        (&mut rect.right, right),
                        (&mut rect.bottom, bottom),
                        (&mut rect.left, left),
                    ] {
                        if let Some(px) = px {
                            *side = LengthPercentageAuto::length(px);
                            changed = true;
                        }
                    }
                }
                if let Some(g) = anim_props.gap {
                    style.gap = taffy::geometry::Size {
                        width: LengthPercentage::length(g),
                        height: LengthPercentage::length(g),
                    };
                    changed = true;
                }
                if let Some(v) = anim_props.flex_grow {
                    style.flex_grow = v;
                    changed = true;
                }
                if let Some(v) = anim_props.flex_shrink {
                    style.flex_shrink = v;
                    changed = true;
                }
                if anim_props.inset_top.is_some()
                    || anim_props.inset_right.is_some()
                    || anim_props.inset_bottom.is_some()
                    || anim_props.inset_left.is_some()
                {
                    if let Some(v) = anim_props.inset_top {
                        style.inset.top = LengthPercentageAuto::length(v);
                    }
                    if let Some(v) = anim_props.inset_right {
                        style.inset.right = LengthPercentageAuto::length(v);
                    }
                    if let Some(v) = anim_props.inset_bottom {
                        style.inset.bottom = LengthPercentageAuto::length(v);
                    }
                    if let Some(v) = anim_props.inset_left {
                        style.inset.left = LengthPercentageAuto::length(v);
                    }
                    changed = true;
                }

                if changed {
                    self.layout_tree.set_style(node_id, style);
                    needs_layout = true;
                }
            }
        }

        needs_layout
    }

    // =========================================================================
    // CSS Transition Methods
    // =========================================================================

    /// Detect property changes and start transitions where applicable
    ///
    /// Compares before/after keyframe properties, finds changed properties that
    /// have a matching `transition:` spec, and creates a 2-keyframe animation
    /// for each transitioning property group.
    pub(crate) fn detect_and_start_transitions(
        &mut self,
        node_id: LayoutNodeId,
        before: &blinc_animation::KeyframeProperties,
        after: &blinc_animation::KeyframeProperties,
        transition_set: &crate::css_parser::CssTransitionSet,
    ) {
        use blinc_animation::{
            FillMode, KeyframeProperties, MultiKeyframe, MultiKeyframeAnimation,
        };

        // Resolve once at the top so every `store.transitions[&_]`
        // access below uses the stable id (the store migrated to
        // stable keys in Phase 5).
        let stable_id = self.stable_id_or_warn(node_id);

        // Lock the shared store for the duration of this method
        let mut store = self.css_anim_store.lock().unwrap();

        // Changed properties grouped by the timing that governs them: each
        // group becomes one animation, so every property keeps its own
        // duration, delay and easing.
        let mut groups: Vec<TransitionGroup> = Vec::new();

        // Helper macro: check if a property changed and is covered by transition
        macro_rules! check_transition {
            ($field:ident, $prop_name:expr) => {
                if before.$field != after.$field {
                    if let Some(t) = transition_set.get($prop_name) {
                        // If a transition is already active, use current interpolated value as "from"
                        let from_val = if let Some(active) = store.transitions.get(&stable_id) {
                            if active.current_properties.$field.is_some() {
                                active.current_properties.$field.clone()
                            } else {
                                before.$field.clone()
                            }
                        } else {
                            before.$field.clone()
                        };
                        let group = TransitionGroup::of(&mut groups, t);
                        group.from.$field = from_val;
                        group.to.$field = after.$field.clone();
                    }
                }
            };
            // Variant with an identity default — used for filter properties where
            // None means "use default" (e.g. brightness=1.0) rather than "not set"
            ($field:ident, $prop_name:expr, default $def:expr) => {
                check_transition!($field, $prop_name, or $prop_name, default $def)
            };
            // The same for a value that a second property also writes.
            ($field:ident, $prop_name:expr, or $other:expr, default $def:expr) => {
                if before.$field.unwrap_or($def) != after.$field.unwrap_or($def) {
                    if let Some(t) = transition_set
                        .get($prop_name)
                        .or_else(|| transition_set.get($other))
                    {
                        let from_val = if let Some(active) = store.transitions.get(&stable_id) {
                            if active.current_properties.$field.is_some() {
                                active.current_properties.$field.clone()
                            } else {
                                Some(before.$field.unwrap_or($def))
                            }
                        } else {
                            Some(before.$field.unwrap_or($def))
                        };
                        let group = TransitionGroup::of(&mut groups, t);
                        group.from.$field = from_val;
                        group.to.$field = Some(after.$field.unwrap_or($def));
                    }
                }
            };
        }

        check_transition!(opacity, "opacity");
        check_transition!(background_color, "background");
        check_transition!(gradient_start_color, "background");
        check_transition!(gradient_end_color, "background");
        check_transition!(gradient_angle, "background");
        check_transition!(text_color, "color");
        check_transition!(text_shadow_params, "text-shadow");
        check_transition!(text_shadow_color, "text-shadow");
        check_transition!(font_size, "font-size");
        check_transition!(border_color, "border-color");
        check_transition!(border_width, "border-width");
        check_transition!(outline_color, "outline-color");
        check_transition!(outline_width, "outline-width");
        check_transition!(outline_offset, "outline-offset");
        check_transition!(corner_radius, "border-radius");
        check_transition!(corner_shape, "corner-shape");
        check_transition!(overflow_fade, "overflow-fade");
        check_transition!(shadow_params, "box-shadow");
        check_transition!(shadow_color, "box-shadow");
        check_transition!(shadow_stack, "box-shadow");
        check_transition!(clip_inset, "clip-path");
        check_transition!(clip_circle_radius, "clip-path");
        check_transition!(clip_ellipse_radii, "clip-path");
        check_transition!(translate_x, "transform", default 0.0);
        check_transition!(translate_y, "transform", default 0.0);
        check_transition!(scale_x, "transform", default 1.0);
        check_transition!(scale_y, "transform", default 1.0);
        check_transition!(rotate, "transform", default 0.0);
        check_transition!(rotate_x, "rotate-x", default 0.0);
        check_transition!(rotate_y, "rotate-y", default 0.0);
        check_transition!(perspective, "perspective");
        check_transition!(depth, "depth");
        check_transition!(translate_z, "translate-z", default 0.0);
        check_transition!(light_intensity, "light-intensity");
        check_transition!(ambient, "ambient");
        check_transition!(specular, "specular");
        check_transition!(light_direction, "light-direction");
        check_transition!(filter_grayscale, "filter", default 0.0);
        check_transition!(filter_invert, "filter", default 0.0);
        check_transition!(filter_sepia, "filter", default 0.0);
        check_transition!(filter_brightness, "filter", default 1.0);
        check_transition!(filter_contrast, "filter", default 1.0);
        check_transition!(filter_saturate, "filter", default 1.0);
        check_transition!(filter_hue_rotate, "filter", default 0.0);
        check_transition!(filter_blur, "filter", default 0.0);

        // Backdrop filter
        check_transition!(backdrop_blur, "backdrop-filter", default 0.0);
        check_transition!(backdrop_saturation, "backdrop-filter", default 1.0);
        check_transition!(backdrop_brightness, "backdrop-filter", default 1.0);
        check_transition!(
            glass_aberration,
            "glass-aberration",
            or "backdrop-filter",
            default 0.0
        );
        check_transition!(glass_bevel, "glass-bevel", or "backdrop-filter", default 1.0);

        // Layout properties (require layout recomputation when transitioning)
        check_transition!(width, "width");
        check_transition!(height, "height");
        check_transition!(padding, "padding");
        check_transition!(margin, "margin");
        check_transition!(gap, "gap");
        check_transition!(min_width, "min-width");
        check_transition!(max_width, "max-width");
        check_transition!(min_height, "min-height");
        check_transition!(max_height, "max-height");
        check_transition!(flex_grow, "flex-grow", default 0.0);
        check_transition!(flex_shrink, "flex-shrink");
        check_transition!(inset_top, "top");
        check_transition!(inset_right, "right");
        check_transition!(inset_bottom, "bottom");
        check_transition!(inset_left, "left");
        check_transition!(z_index, "z-index");
        check_transition!(skew_x, "transform", default 0.0);
        check_transition!(skew_y, "transform", default 0.0);

        // The transform is composed from every component when it is written,
        // so one that changes brings the others along with their values:
        // easing only the scale of a translated element would drop the
        // translation.
        if let Some(t) = transition_set.get("transform") {
            let changed = before.translate_x.unwrap_or(0.0) != after.translate_x.unwrap_or(0.0)
                || before.translate_y.unwrap_or(0.0) != after.translate_y.unwrap_or(0.0)
                || before.scale_x.unwrap_or(1.0) != after.scale_x.unwrap_or(1.0)
                || before.scale_y.unwrap_or(1.0) != after.scale_y.unwrap_or(1.0)
                || before.rotate.unwrap_or(0.0) != after.rotate.unwrap_or(0.0)
                || before.skew_x.unwrap_or(0.0) != after.skew_x.unwrap_or(0.0)
                || before.skew_y.unwrap_or(0.0) != after.skew_y.unwrap_or(0.0);
            if changed {
                macro_rules! carry_component {
                    ($field:ident, $def:expr) => {
                        let group = TransitionGroup::of(&mut groups, t);
                        if group.to.$field.is_none() {
                            group.from.$field = Some(before.$field.unwrap_or($def));
                            group.to.$field = Some(after.$field.unwrap_or($def));
                        }
                    };
                }
                carry_component!(translate_x, 0.0);
                carry_component!(translate_y, 0.0);
                carry_component!(scale_x, 1.0);
                carry_component!(scale_y, 1.0);
                carry_component!(rotate, 0.0);
                carry_component!(skew_x, 0.0);
                carry_component!(skew_y, 0.0);
            }
        }
        check_transition!(transform_origin, "transform-origin");

        // Mask gradient
        check_transition!(mask_gradient, "mask-image");

        // SVG properties
        check_transition!(svg_fill, "fill");
        check_transition!(svg_stroke, "stroke");
        check_transition!(svg_stroke_width, "stroke-width");
        check_transition!(svg_stroke_dashoffset, "stroke-dashoffset");

        // A zero duration is a change that lands at once.
        groups.retain(|g| g.timing_duration > 0);
        if groups.is_empty() {
            return;
        }
        let mut target = KeyframeProperties::default();
        for group in &groups {
            target.overlay(&group.to);
        }

        // A transition already heading to this target carries on rather than
        // restarting with a fresh duration each frame.
        if let Some(existing) = store.transitions.get(&stable_id)
            && existing.target() == target
        {
            return;
        }

        let mut lanes: Vec<MultiKeyframeAnimation> = groups
            .into_iter()
            .map(|g| {
                let easing = g.timing.to_easing();
                MultiKeyframeAnimation::new(g.timing_duration)
                    .keyframe(0.0, g.from, easing)
                    .keyframe(1.0, g.to, easing)
                    .delay(g.timing_delay)
                    .fill_mode(FillMode::Forwards)
            })
            .collect();

        // A property already easing that this change leaves alone keeps going.
        if let Some(existing) = store.transitions.remove(&stable_id) {
            let carried = std::iter::once(existing.animation)
                .chain(existing.lanes)
                .filter(|lane| lane.is_playing())
                .filter(|lane| {
                    lane.last_keyframe()
                        .is_some_and(|last| !last.properties.overlaps(&target))
                });
            lanes.extend(carried);
        }
        store.transitions.insert(
            stable_id,
            crate::render_state::ActiveCssAnimation::with_lanes(lanes),
        );
    }

    /// Write the playing CSS transitions' current values onto their nodes,
    /// as [`Self::apply_all_css_animation_props`] does for animations.
    pub fn apply_all_css_transition_props(&mut self) {
        let written = std::mem::take(&mut self.css_trans_written);
        self.css_trans_written = self.apply_css_driven_props(written, true);
    }

    /// Check if there are no active CSS transitions
    pub fn css_transitions_empty(&self) -> bool {
        !self.css_anim_store.lock().unwrap().has_active_transitions()
    }

    /// Retain settled targets until their nodes retire.
    pub fn remove_completed_transitions(&mut self) {
        self.css_anim_store
            .lock()
            .unwrap()
            .remove_completed_transitions();
    }

    /// Rebuild gradient stops, interpolating the first and last stop colors
    /// while preserving the positions of any intermediate stops.
    fn rebuild_two_stop_gradient(
        existing_stops: &[blinc_core::GradientStop],
        start_color: blinc_core::Color,
        end_color: blinc_core::Color,
    ) -> Vec<blinc_core::GradientStop> {
        if existing_stops.len() <= 2 {
            vec![
                blinc_core::GradientStop::new(0.0, start_color),
                blinc_core::GradientStop::new(1.0, end_color),
            ]
        } else {
            // Keep intermediate stops but lerp their colors proportionally
            let mut new_stops = Vec::with_capacity(existing_stops.len());
            for stop in existing_stops {
                let t = stop.offset;
                let c = blinc_core::Color::rgba(
                    start_color.r + (end_color.r - start_color.r) * t,
                    start_color.g + (end_color.g - start_color.g) * t,
                    start_color.b + (end_color.b - start_color.b) * t,
                    start_color.a + (end_color.a - start_color.a) * t,
                );
                new_stops.push(blinc_core::GradientStop::new(stop.offset, c));
            }
            new_stops
        }
    }

    /// Apply keyframe animation properties to render props
    pub(crate) fn apply_keyframe_props_to_render(
        props: &mut RenderProps,
        anim_props: &blinc_animation::KeyframeProperties,
    ) {
        if let Some(opacity) = anim_props.opacity {
            props.opacity = opacity;
        }

        let has_transform = anim_props.translate_x.is_some()
            || anim_props.translate_y.is_some()
            || anim_props.scale_x.is_some()
            || anim_props.scale_y.is_some()
            || anim_props.rotate.is_some()
            || anim_props.skew_x.is_some()
            || anim_props.skew_y.is_some();

        if has_transform {
            use blinc_core::{Affine2D, Transform};

            // translate * rotate * skew * scale: the translation is taken as
            // it is, and the rest apply about the element.
            let mut affine = Affine2D::IDENTITY;

            if let (Some(tx), Some(ty)) = (anim_props.translate_x, anim_props.translate_y) {
                affine = affine.then(&Affine2D::translation(tx, ty));
            } else if let Some(tx) = anim_props.translate_x {
                affine = affine.then(&Affine2D::translation(tx, 0.0));
            } else if let Some(ty) = anim_props.translate_y {
                affine = affine.then(&Affine2D::translation(0.0, ty));
            }

            if let Some(rotate) = anim_props.rotate {
                affine = affine.then(&Affine2D::rotation(rotate.to_radians()));
            }

            if let Some(skx) = anim_props.skew_x {
                affine = affine.then(&Affine2D::skew_x(skx.to_radians()));
            }
            if let Some(sky) = anim_props.skew_y {
                affine = affine.then(&Affine2D::skew_y(sky.to_radians()));
            }

            if let (Some(sx), Some(sy)) = (anim_props.scale_x, anim_props.scale_y) {
                affine = affine.then(&Affine2D::scale(sx, sy));
            } else if let Some(sx) = anim_props.scale_x {
                affine = affine.then(&Affine2D::scale(sx, 1.0));
            } else if let Some(sy) = anim_props.scale_y {
                affine = affine.then(&Affine2D::scale(1.0, sy));
            }

            props.transform = Some(Transform::Affine2D(affine));
        }

        // 3D animation properties
        if let Some(rx) = anim_props.rotate_x {
            props.rotate_x = Some(rx);
        }
        if let Some(ry) = anim_props.rotate_y {
            props.rotate_y = Some(ry);
        }
        if let Some(p) = anim_props.perspective {
            props.perspective = Some(p);
        }
        if let Some(d) = anim_props.depth {
            props.depth = Some(d);
        }
        if let Some(tz) = anim_props.translate_z {
            props.translate_z = Some(tz);
        }
        if let Some(b) = anim_props.blend_3d {
            props.blend_3d = Some(b);
        }

        // Clip-path animation
        if let Some(inset) = &anim_props.clip_inset {
            use blinc_core::{ClipLength, ClipPath};
            props.clip_path = Some(ClipPath::Inset {
                top: ClipLength::Percent(inset[0]),
                right: ClipLength::Percent(inset[1]),
                bottom: ClipLength::Percent(inset[2]),
                left: ClipLength::Percent(inset[3]),
                round: None,
            });
        }
        if let Some(r) = anim_props.clip_circle_radius {
            use blinc_core::{ClipLength, ClipPath};
            props.clip_path = Some(ClipPath::Circle {
                radius: Some(ClipLength::Percent(r)),
                center: (ClipLength::Percent(50.0), ClipLength::Percent(50.0)),
            });
        }
        if let Some(radii) = &anim_props.clip_ellipse_radii {
            use blinc_core::{ClipLength, ClipPath};
            props.clip_path = Some(ClipPath::Ellipse {
                rx: Some(ClipLength::Percent(radii[0])),
                ry: Some(ClipLength::Percent(radii[1])),
                center: (ClipLength::Percent(50.0), ClipLength::Percent(50.0)),
            });
        }

        // Background color (solid)
        if let Some([r, g, b, a]) = anim_props.background_color {
            props.background = Some(blinc_core::Brush::Solid(blinc_core::Color::rgba(
                r, g, b, a,
            )));
        }

        // Gradient color stops animation
        if anim_props.gradient_start_color.is_some() || anim_props.gradient_end_color.is_some() {
            // Derive fallback colors from existing gradient stops to avoid
            // flashing to black/white when only one color is in the transition
            let (existing_start, existing_end) = match &props.background {
                Some(blinc_core::Brush::Gradient(g)) => {
                    let stops = g.stops();
                    let s = stops
                        .first()
                        .map(|s| [s.color.r, s.color.g, s.color.b, s.color.a]);
                    let e = stops
                        .last()
                        .map(|s| [s.color.r, s.color.g, s.color.b, s.color.a]);
                    (
                        s.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                        e.unwrap_or([0.0, 0.0, 0.0, 1.0]),
                    )
                }
                _ => ([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]),
            };
            let start_color = anim_props.gradient_start_color.unwrap_or(existing_start);
            let end_color = anim_props.gradient_end_color.unwrap_or(existing_end);
            let sc = blinc_core::Color::rgba(
                start_color[0],
                start_color[1],
                start_color[2],
                start_color[3],
            );
            let ec =
                blinc_core::Color::rgba(end_color[0], end_color[1], end_color[2], end_color[3]);

            // Reconstruct gradient preserving the existing type if possible
            match &props.background {
                Some(blinc_core::Brush::Gradient(existing)) => {
                    let new_gradient = match existing {
                        blinc_core::Gradient::Linear {
                            start,
                            end,
                            stops,
                            space,
                            spread,
                        } => {
                            let (start_pt, end_pt) = if let Some(angle) = anim_props.gradient_angle
                            {
                                crate::css_parser::angle_to_gradient_points(angle)
                            } else {
                                (*start, *end)
                            };
                            let new_stops = Self::rebuild_two_stop_gradient(stops, sc, ec);
                            blinc_core::Gradient::Linear {
                                start: start_pt,
                                end: end_pt,
                                stops: new_stops,
                                space: *space,
                                spread: *spread,
                            }
                        }
                        blinc_core::Gradient::Radial {
                            center,
                            radius,
                            focal,
                            stops,
                            space,
                            spread,
                        } => {
                            let new_stops = Self::rebuild_two_stop_gradient(stops, sc, ec);
                            blinc_core::Gradient::Radial {
                                center: *center,
                                radius: *radius,
                                focal: *focal,
                                stops: new_stops,
                                space: *space,
                                spread: *spread,
                            }
                        }
                        blinc_core::Gradient::Conic {
                            center,
                            start_angle,
                            stops,
                            space,
                        } => {
                            let new_stops = Self::rebuild_two_stop_gradient(stops, sc, ec);
                            blinc_core::Gradient::Conic {
                                center: *center,
                                start_angle: *start_angle,
                                stops: new_stops,
                                space: *space,
                            }
                        }
                    };
                    props.background = Some(blinc_core::Brush::Gradient(new_gradient));
                }
                _ => {
                    // No existing gradient — create a linear from the animated angle
                    let angle = anim_props.gradient_angle.unwrap_or(180.0);
                    let (start_pt, end_pt) = crate::css_parser::angle_to_gradient_points(angle);
                    props.background =
                        Some(blinc_core::Brush::Gradient(blinc_core::Gradient::Linear {
                            start: start_pt,
                            end: end_pt,
                            stops: vec![
                                blinc_core::GradientStop::new(0.0, sc),
                                blinc_core::GradientStop::new(1.0, ec),
                            ],
                            space: blinc_core::GradientSpace::ObjectBoundingBox,
                            spread: blinc_core::GradientSpread::Pad,
                        }));
                }
            }
        }

        // Text color
        if let Some(tc) = anim_props.text_color {
            props.text_color = Some(tc);
        }

        // Text shadow
        if let Some([ox, oy, blur, spread]) = anim_props.text_shadow_params {
            let color = anim_props
                .text_shadow_color
                .map(|[r, g, b, a]| blinc_core::Color::rgba(r, g, b, a))
                .or_else(|| props.text_shadow.as_ref().map(|s| s.color))
                .unwrap_or(blinc_core::Color::rgba(0.0, 0.0, 0.0, 0.5));
            props.text_shadow = Some(Shadow {
                offset_x: ox,
                offset_y: oy,
                blur,
                spread,
                color,
            });
        } else if let Some([r, g, b, a]) = anim_props.text_shadow_color
            && let Some(ts) = &mut props.text_shadow
        {
            ts.color = blinc_core::Color::rgba(r, g, b, a);
        }

        // Font size
        if let Some(fs) = anim_props.font_size {
            props.font_size = Some(fs);
        }

        // Corner radius
        if let Some([tl, tr, br, bl]) = anim_props.corner_radius {
            let radius = &mut props.border_radius;
            for (corner, px) in [
                (&mut radius.top_left, tl),
                (&mut radius.top_right, tr),
                (&mut radius.bottom_right, br),
                (&mut radius.bottom_left, bl),
            ] {
                if let Some(px) = px {
                    *corner = px;
                }
            }
        }

        // Corner shape (superellipse)
        if let Some([tl, tr, br, bl]) = anim_props.corner_shape {
            props.corner_shape = blinc_core::CornerShape::new(tl, tr, br, bl);
            props.corner_shape_animated = true;
        }

        // Overflow fade
        if let Some([t, r, b, l]) = anim_props.overflow_fade {
            props.overflow_fade = blinc_core::OverflowFade::new(t, r, b, l);
        }

        // Border
        if let Some(bw) = anim_props.border_width {
            props.border_width = bw;
        }
        if let Some([r, g, b, a]) = anim_props.border_color {
            let color = blinc_core::Color::rgba(r, g, b, a);
            props.border_color = Some(color);
            if props
                .important_colors
                .as_ref()
                .is_some_and(|colors| colors.border_color().is_some())
            {
                for side in [
                    &mut props.border_sides.top,
                    &mut props.border_sides.right,
                    &mut props.border_sides.bottom,
                    &mut props.border_sides.left,
                ]
                .into_iter()
                .flatten()
                {
                    side.color = color;
                }
            }
        }

        // Outline
        if let Some(ow) = anim_props.outline_width {
            props.outline_width = ow;
        }
        if let Some([r, g, b, a]) = anim_props.outline_color {
            props.outline_color = Some(blinc_core::Color::rgba(r, g, b, a));
        }
        if let Some(offset) = anim_props.outline_offset {
            props.outline_offset = offset;
        }

        // Shadow — prefer the full compound stack when the snapshot
        // carried one; fall back to the single-layer fields for
        // animations that originated from `shadow_params/shadow_color`
        // alone (older snapshots, programmatic Spring/Tween drivers
        // that don't populate the stack).
        if let Some(ref stack) = anim_props.shadow_stack {
            props.shadow = stack
                .iter()
                .map(|l| blinc_core::Shadow {
                    offset_x: l[0],
                    offset_y: l[1],
                    blur: l[2],
                    spread: l[3],
                    color: blinc_core::Color::rgba(l[4], l[5], l[6], l[7]),
                })
                .collect();
        } else if let Some([ox, oy, blur, spread]) = anim_props.shadow_params {
            let color = if let Some([r, g, b, a]) = anim_props.shadow_color {
                blinc_core::Color::rgba(r, g, b, a)
            } else if let Some(existing) = props.shadow.first() {
                existing.color
            } else {
                blinc_core::Color::rgba(0.0, 0.0, 0.0, 0.5)
            };
            let layer = blinc_core::Shadow {
                offset_x: ox,
                offset_y: oy,
                blur,
                spread,
                color,
            };
            if let Some(first) = props.shadow.first_mut() {
                *first = layer;
            } else {
                props.shadow = vec![layer];
            }
        } else if let Some([r, g, b, a]) = anim_props.shadow_color
            && let Some(first) = props.shadow.first_mut()
        {
            first.color = blinc_core::Color::rgba(r, g, b, a);
        }

        // 3D lighting
        if let Some(li) = anim_props.light_intensity {
            props.light_intensity = Some(li);
        }
        if let Some(a) = anim_props.ambient {
            props.ambient = Some(a);
        }
        if let Some(s) = anim_props.specular {
            props.specular = Some(s);
        }
        if let Some(ld) = anim_props.light_direction {
            props.light_direction = Some(ld);
        }

        // CSS filter properties
        let has_filter = anim_props.filter_grayscale.is_some()
            || anim_props.filter_invert.is_some()
            || anim_props.filter_sepia.is_some()
            || anim_props.filter_brightness.is_some()
            || anim_props.filter_contrast.is_some()
            || anim_props.filter_saturate.is_some()
            || anim_props.filter_hue_rotate.is_some()
            || anim_props.filter_blur.is_some();
        if has_filter {
            let existing = props.filter.unwrap_or_default();
            let blur = anim_props.filter_blur.unwrap_or(existing.blur);
            props.filter = Some(crate::element_style::CssFilter {
                grayscale: anim_props.filter_grayscale.unwrap_or(existing.grayscale),
                invert: anim_props.filter_invert.unwrap_or(existing.invert),
                sepia: anim_props.filter_sepia.unwrap_or(existing.sepia),
                hue_rotate: anim_props.filter_hue_rotate.unwrap_or(existing.hue_rotate),
                brightness: anim_props.filter_brightness.unwrap_or(existing.brightness),
                contrast: anim_props.filter_contrast.unwrap_or(existing.contrast),
                saturate: anim_props.filter_saturate.unwrap_or(existing.saturate),
                blur,
                drop_shadow: existing.drop_shadow,
            });
            // Update LayerEffect for blur
            if blur > 0.0 {
                props
                    .layer_effects
                    .retain(|e| !matches!(e, LayerEffect::Blur { .. }));
                props.layer_effects.push(LayerEffect::Blur {
                    radius: blur,
                    quality: BlurQuality::Medium,
                });
            } else {
                props
                    .layer_effects
                    .retain(|e| !matches!(e, LayerEffect::Blur { .. }));
            }
        }

        // Backdrop filter (glass material)
        let has_backdrop = anim_props.backdrop_blur.is_some()
            || anim_props.backdrop_saturation.is_some()
            || anim_props.backdrop_brightness.is_some();
        if has_backdrop
            && !matches!(props.material, Some(Material::Glass(_)))
            && let Some(blinc_core::Brush::Glass(glass)) = &mut props.background
        {
            if let Some(blur) = anim_props.backdrop_blur {
                glass.blur = blur;
            }
            if let Some(saturation) = anim_props.backdrop_saturation {
                glass.saturation = saturation;
            }
            if let Some(brightness) = anim_props.backdrop_brightness {
                glass.brightness = brightness;
            }
            props.layer = RenderLayer::Glass;
        } else if has_backdrop {
            let existing = match &props.material {
                Some(Material::Glass(g)) => g.clone(),
                _ => GlassMaterial {
                    blur: 0.0,
                    tint: blinc_core::Color::rgba(1.0, 1.0, 1.0, 0.1),
                    saturation: 1.0,
                    brightness: 1.0,
                    noise: 0.0,
                    border_thickness: 0.0,
                    shadow: None,
                    simple: true,
                    aberration: 0.0,
                    bevel: 1.0,
                },
            };
            let mut glass = existing;
            if let Some(b) = anim_props.backdrop_blur {
                glass.blur = b;
            }
            if let Some(s) = anim_props.backdrop_saturation {
                glass.saturation = s;
            }
            if let Some(br) = anim_props.backdrop_brightness {
                glass.brightness = br;
            }
            props.material = Some(Material::Glass(glass));
            props.layer = RenderLayer::Glass;
        }

        // The rim of liquid glass
        if anim_props.glass_aberration.is_some() || anim_props.glass_bevel.is_some() {
            tune_glass_rim(props, anim_props.glass_aberration, |bevel| {
                anim_props.glass_bevel.unwrap_or(bevel)
            });
        }

        // z-index (round from f32 to i32)
        if let Some(z) = anim_props.z_index {
            props.z_index = z.round() as i32;
        }

        // Transform origin
        if let Some(to) = anim_props.transform_origin {
            props.transform_origin = Some(to);
        }

        // Mask gradient: reconstruct MaskImage::Gradient from combined [f32; 8]
        if let Some(mg) = anim_props.mask_gradient {
            let mask_type = mg[0];
            let start_alpha = mg[1];
            let end_alpha = mg[2];
            let gradient = if mask_type < 1.5 {
                blinc_core::Gradient::Linear {
                    start: blinc_core::Point::new(mg[4], mg[5]),
                    end: blinc_core::Point::new(mg[6], mg[7]),
                    stops: vec![
                        blinc_core::GradientStop::new(
                            0.0,
                            blinc_core::Color::rgba(0.0, 0.0, 0.0, start_alpha),
                        ),
                        blinc_core::GradientStop::new(
                            1.0,
                            blinc_core::Color::rgba(0.0, 0.0, 0.0, end_alpha),
                        ),
                    ],
                    space: blinc_core::GradientSpace::ObjectBoundingBox,
                    spread: blinc_core::GradientSpread::Pad,
                }
            } else {
                blinc_core::Gradient::Radial {
                    center: blinc_core::Point::new(mg[4], mg[5]),
                    radius: mg[6],
                    focal: None,
                    stops: vec![
                        blinc_core::GradientStop::new(
                            0.0,
                            blinc_core::Color::rgba(0.0, 0.0, 0.0, start_alpha),
                        ),
                        blinc_core::GradientStop::new(
                            1.0,
                            blinc_core::Color::rgba(0.0, 0.0, 0.0, end_alpha),
                        ),
                    ],
                    space: blinc_core::GradientSpace::ObjectBoundingBox,
                    spread: blinc_core::GradientSpread::Pad,
                }
            };
            props.mask_image = Some(blinc_core::MaskImage::Gradient(gradient));
        }

        // SVG properties
        if let Some([r, g, b, a]) = anim_props.svg_fill {
            props.fill = Some([r, g, b, a]);
        }
        if let Some([r, g, b, a]) = anim_props.svg_stroke {
            props.stroke = Some([r, g, b, a]);
        }
        if let Some(sw) = anim_props.svg_stroke_width {
            props.stroke_width = Some(sw);
        }
        if let Some(offset) = anim_props.svg_stroke_dashoffset {
            props.stroke_dashoffset = Some(offset);
        }
        if let Some(ref path_data) = anim_props.svg_path_data {
            props.svg_path_data = Some(path_data.clone());
        }
    }

    /// Extract animatable properties from RenderProps into KeyframeProperties
    ///
    /// This is the reverse of `apply_keyframe_props_to_render()` — used to snapshot
    /// the current visual state before/after a state change for transition detection.
    pub(crate) fn render_props_to_keyframe_properties(
        props: &RenderProps,
    ) -> blinc_animation::KeyframeProperties {
        use blinc_animation::KeyframeProperties;

        let mut kp = KeyframeProperties {
            opacity: Some(props.opacity),
            ..Default::default()
        };

        // Extract transform components via QR decomposition
        // Decomposes the 2x2 portion [a,c; b,d] into scale, rotation, and skew.
        if let Some(blinc_core::Transform::Affine2D(affine)) = &props.transform {
            let [a, b, c, d, tx, ty] = affine.elements;
            kp.translate_x = Some(tx);
            kp.translate_y = Some(ty);

            // QR decomposition of the 2x2 matrix:
            // Step 1: scale_x = length of first column
            let scale_x = (a * a + b * b).sqrt().max(1e-6);
            // Step 2: rotation from normalized first column
            let rotation = b.atan2(a);
            kp.rotate = Some(rotation.to_degrees());
            // Step 3: XY shear = dot(normalized_col0, col1)
            let skew_xy = (a * c + b * d) / (scale_x * scale_x);
            // Step 4: scale_y = det / scale_x (preserves sign)
            let det = a * d - b * c;
            let scale_y = det / scale_x;

            kp.scale_x = Some(scale_x);
            kp.scale_y = Some(scale_y);

            // Only set skew if non-trivial
            if skew_xy.abs() > 0.0001 {
                kp.skew_x = Some(skew_xy.atan().to_degrees());
            }
        } else {
            kp.translate_x = Some(0.0);
            kp.translate_y = Some(0.0);
            kp.scale_x = Some(1.0);
            kp.scale_y = Some(1.0);
            kp.rotate = Some(0.0);
        }

        // 3D
        kp.rotate_x = props.rotate_x;
        kp.rotate_y = props.rotate_y;
        kp.perspective = props.perspective;
        kp.depth = props.depth;
        kp.translate_z = props.translate_z;
        kp.blend_3d = props.blend_3d;

        // Clip-path
        match &props.clip_path {
            Some(blinc_core::ClipPath::Inset {
                top,
                right,
                bottom,
                left,
                ..
            }) => {
                kp.clip_inset = Some([
                    Self::clip_length_to_percent(top),
                    Self::clip_length_to_percent(right),
                    Self::clip_length_to_percent(bottom),
                    Self::clip_length_to_percent(left),
                ]);
            }
            Some(blinc_core::ClipPath::Circle {
                radius: Some(r), ..
            }) => {
                kp.clip_circle_radius = Some(Self::clip_length_to_percent(r));
            }
            Some(blinc_core::ClipPath::Ellipse {
                rx: Some(rx),
                ry: Some(ry),
                ..
            }) => {
                kp.clip_ellipse_radii = Some([
                    Self::clip_length_to_percent(rx),
                    Self::clip_length_to_percent(ry),
                ]);
            }
            _ => {}
        }

        // Background color (solid or gradient)
        match &props.background {
            Some(blinc_core::Brush::Solid(c)) => {
                kp.background_color = Some([c.r, c.g, c.b, c.a]);
            }
            Some(blinc_core::Brush::Gradient(gradient)) => {
                let stops = gradient.stops();
                if let Some(first) = stops.first() {
                    kp.gradient_start_color =
                        Some([first.color.r, first.color.g, first.color.b, first.color.a]);
                }
                if let Some(last) = stops.last() {
                    kp.gradient_end_color =
                        Some([last.color.r, last.color.g, last.color.b, last.color.a]);
                }
                if let blinc_core::Gradient::Linear { start, end, .. } = gradient {
                    kp.gradient_angle =
                        Some(crate::css_parser::gradient_points_to_angle(*start, *end));
                }
            }
            _ => {}
        }

        // Text color
        if let Some(tc) = &props.text_color {
            kp.text_color = Some(*tc);
        }

        // Text shadow
        if let Some(ts) = &props.text_shadow {
            kp.text_shadow_params = Some([ts.offset_x, ts.offset_y, ts.blur, ts.spread]);
            kp.text_shadow_color = Some([ts.color.r, ts.color.g, ts.color.b, ts.color.a]);
        }

        // Font size
        kp.font_size = props.font_size;

        // Corner radius
        let cr = &props.border_radius;
        kp.corner_radius =
            Some([cr.top_left, cr.top_right, cr.bottom_right, cr.bottom_left].map(Some));

        // Corner shape (superellipse) — always snapshot for transitions
        kp.corner_shape = Some(props.corner_shape.to_array());

        // Overflow fade — always snapshot for transitions
        kp.overflow_fade = Some(props.overflow_fade.to_array());

        // Border
        kp.border_width = Some(props.border_width);
        if let Some(bc) = &props.border_color {
            kp.border_color = Some([bc.r, bc.g, bc.b, bc.a]);
        }

        // Outline
        kp.outline_width = Some(props.outline_width);
        if let Some(oc) = &props.outline_color {
            kp.outline_color = Some([oc.r, oc.g, oc.b, oc.a]);
        }
        kp.outline_offset = Some(props.outline_offset);

        // Shadow — snapshot the whole compound stack into
        // `shadow_stack` and mirror the first layer into the
        // single-layer fast-path fields (the composite-promoted
        // CssAnimPaintMeta only samples layer 0). Empty Vec is the
        // canonical "no shadow" marker, distinct from `None` (which
        // means "don't animate this property").
        if let Some(first) = props.shadow.first() {
            kp.shadow_params = Some([first.offset_x, first.offset_y, first.blur, first.spread]);
            kp.shadow_color = Some([first.color.r, first.color.g, first.color.b, first.color.a]);
        }
        kp.shadow_stack = Some(
            props
                .shadow
                .iter()
                .map(|s| {
                    [
                        s.offset_x, s.offset_y, s.blur, s.spread, s.color.r, s.color.g, s.color.b,
                        s.color.a,
                    ]
                })
                .collect(),
        );

        // 3D lighting
        kp.light_intensity = props.light_intensity;
        kp.ambient = props.ambient;
        kp.specular = props.specular;
        kp.light_direction = props.light_direction;

        // CSS filter properties
        if let Some(f) = &props.filter {
            kp.filter_grayscale = Some(f.grayscale);
            kp.filter_invert = Some(f.invert);
            kp.filter_sepia = Some(f.sepia);
            kp.filter_brightness = Some(f.brightness);
            kp.filter_contrast = Some(f.contrast);
            kp.filter_saturate = Some(f.saturate);
            kp.filter_hue_rotate = Some(f.hue_rotate);
            kp.filter_blur = Some(f.blur);
        }

        // Backdrop filter (glass material)
        if let Some(glass) = props.glass_style(0) {
            kp.backdrop_blur = Some(glass.blur);
            kp.backdrop_saturation = Some(glass.saturation);
            kp.backdrop_brightness = Some(glass.brightness);
            kp.glass_aberration = Some(glass.aberration);
            kp.glass_bevel = Some(glass.bevel);
        }

        // z-index (as f32 for smooth interpolation)
        if props.z_index != 0 {
            kp.z_index = Some(props.z_index as f32);
        }

        // Transform origin
        kp.transform_origin = props.transform_origin;

        // Mask gradient (combined [mask_type, start_alpha, end_alpha, 0, p0, p1, p2, p3])
        if let Some(blinc_core::MaskImage::Gradient(ref gradient)) = props.mask_image {
            let lum = matches!(props.mask_mode, Some(blinc_core::MaskMode::Luminance));
            kp.mask_gradient = Some(match gradient {
                blinc_core::Gradient::Linear {
                    start, end, stops, ..
                } => {
                    let (sa, ea) = Self::extract_mask_alphas(stops, lum);
                    [1.0, sa, ea, 0.0, start.x, start.y, end.x, end.y]
                }
                blinc_core::Gradient::Radial {
                    center,
                    radius,
                    stops,
                    ..
                } => {
                    let (sa, ea) = Self::extract_mask_alphas(stops, lum);
                    [2.0, sa, ea, 0.0, center.x, center.y, *radius, 0.0]
                }
                blinc_core::Gradient::Conic { center, stops, .. } => {
                    let (sa, ea) = Self::extract_mask_alphas(stops, lum);
                    [2.0, sa, ea, 0.0, center.x, center.y, 0.5, 0.0]
                }
            });
        }

        // SVG properties
        if let Some(fill) = &props.fill {
            kp.svg_fill = Some(*fill);
        }
        if let Some(stroke) = &props.stroke {
            kp.svg_stroke = Some(*stroke);
        }
        if let Some(sw) = props.stroke_width {
            kp.svg_stroke_width = Some(sw);
        }
        if let Some(offset) = props.stroke_dashoffset {
            kp.svg_stroke_dashoffset = Some(offset);
        }
        if let Some(ref path_data) = props.svg_path_data {
            kp.svg_path_data = Some(path_data.clone());
        }

        kp
    }
}

/// The properties of one change that share a duration, delay and easing.
struct TransitionGroup {
    timing_duration: u32,
    timing_delay: u32,
    timing: blinc_css::parser::AnimationTiming,
    from: blinc_animation::KeyframeProperties,
    to: blinc_animation::KeyframeProperties,
}

impl TransitionGroup {
    /// The group for the timing `spec` gives, made if there is none yet.
    fn of<'a>(groups: &'a mut Vec<Self>, spec: &crate::css_parser::CssTransition) -> &'a mut Self {
        let at = groups.iter().position(|g| {
            g.timing_duration == spec.duration_ms
                && g.timing_delay == spec.delay_ms
                && g.timing == spec.timing
        });
        let at = at.unwrap_or_else(|| {
            groups.push(Self {
                timing_duration: spec.duration_ms,
                timing_delay: spec.delay_ms,
                timing: spec.timing,
                from: Default::default(),
                to: Default::default(),
            });
            groups.len() - 1
        });
        &mut groups[at]
    }
}

/// The transform a node gets from the transform components of `props`, composed as
/// [`RenderTree::apply_keyframe_props_to_render`] writes it: translate, turn, then scale.
fn transition_affine(props: &blinc_animation::KeyframeProperties) -> blinc_core::Affine2D {
    use blinc_core::Affine2D;
    Affine2D::IDENTITY
        .then(&Affine2D::translation(
            props.translate_x.unwrap_or(0.0),
            props.translate_y.unwrap_or(0.0),
        ))
        .then(&Affine2D::rotation(
            props.rotate.unwrap_or(0.0).to_radians(),
        ))
        .then(&Affine2D::scale(
            props.scale_x.unwrap_or(1.0),
            props.scale_y.unwrap_or(1.0),
        ))
}

/// The inverse of an affine transform, or `None` when it has no inverse.
fn affine_inverse(m: &blinc_core::Affine2D) -> Option<blinc_core::Affine2D> {
    let [a, b, c, d, tx, ty] = m.elements;
    let det = a * d - b * c;
    if det.abs() < 1e-6 {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some(blinc_core::Affine2D {
        elements: [ia, ib, ic, id, -(ia * tx + ic * ty), -(ib * tx + id * ty)],
    })
}

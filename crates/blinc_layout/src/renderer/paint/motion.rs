//! Compose tree layers and collected content with optional entry/exit animation state.

use blinc_core::{
    BlendMode, Brush, ClipShape, Color, CornerRadius, DrawContext, Gradient, LayerConfig,
    LayerEffect, Point, Rect, Shadow, Size, Stroke, Transform,
};

use crate::canvas::CanvasBounds;
use crate::element::RenderLayer;
use crate::tree::LayoutNodeId;

use super::super::{BOX_ORDINAL, ElementType, RenderTree, VisualBinding};

/// Nodes recorded as painted only because their absolute bounds could
/// not be resolved — the conservative branch in the viewport gate.
/// Non-zero at idle means the visibility filter is failing open.
use std::sync::atomic::Ordering;

/// Nodes recorded as painted only because their absolute bounds could
pub static UNRESOLVED_BOUNDS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// On-screen Y of the last animating node recorded as painted, and the
/// scroll offset used to compute it. If a scrolled-away spinner reports
/// a Y inside the viewport, the scroll term never reached the gate.
pub static LAST_ANIMATING_ON_SCREEN_Y: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(i64::MIN);
pub static LAST_ANIMATING_SCROLL_Y: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(0);

/// Set on the id of the group of a node a motion binding moves, which no id a caller gives a layer
/// has.
const BOUND_GROUP_TAG: u64 = 1 << 63;

impl RenderTree {
    /// Render with motion animations from RenderState
    ///
    /// This method applies animated opacity, scale, and translation from motion
    /// animations stored in RenderState. Use this when you have elements wrapped
    /// in motion() containers.
    pub fn render_with_motion(
        &self,
        ctx: &mut dyn DrawContext,
        render_state: &crate::render_state::RenderState,
    ) {
        self.render_frame(ctx, Some(render_state));
    }

    /// Compose current tree properties without an entry/exit animation state.
    pub fn render_snapshot(&self, ctx: &mut dyn DrawContext) {
        self.render_frame(ctx, None);
    }

    fn render_frame(
        &self,
        ctx: &mut dyn DrawContext,
        render_state: Option<&crate::render_state::RenderState>,
    ) {
        let _tree_scope = self.layout_tree.enter_scope();
        // Reset the visible-animation flag for this frame. Set inside
        // `render_layer_with_motion` whenever a node that drives a
        // per-frame redraw (Canvas, motion bindings, active motion
        // state) is actually painted. Read by callers via
        // `visible_anim_active()` after this returns to gate the
        // end-of-frame redraw chain.
        self.plan_cross_stream_groups(
            super::super::DeferredContent {
                glass: false,
                background_glass: false,
                text: ctx.supports_deferred_text(),
                svg: ctx.supports_deferred_svg(),
                image: ctx.supports_deferred_image(),
            },
            ctx.supports_glass_layers(),
        );
        self.visible_anim_active.set(false);
        // Same lifecycle for the canvas-detection flag: cleared at the
        // top of every full paint, set by `render_layer_with_motion`
        // when a Canvas node intersects the viewport. The fast path
        // reads this between paints — a `true` value forces it to
        // bail back to the walker so the canvas's draw callback
        // actually runs.
        self.had_canvas_painted.set(false);
        self.had_retained_canvas_painted.set(false);
        self.retained_canvas_redraws.borrow_mut().clear();
        // Same lifecycle for the painted-node set: cleared here, grown
        // by the walk, queried via `painted_node_ids()` to filter
        // animating Statefuls down to those whose node is actually on
        // screen this frame.
        self.painted_node_ids.borrow_mut().clear();
        self.painted_changes.set(self.painted_changes.get() + 1);
        // Same lifecycle for composite-binding metadata: cleared at
        // the top of every full paint, repopulated by
        // `render_layer_with_motion` for any painted node whose
        // motion bindings are mid-flight. The Phase-4 fast path
        // reads this between full paints to patch the cached
        // primitive buffer in place.
        self.composite_bindings.borrow_mut().clear();
        self.note_visual_rows_painted();
        self.note_css_bindings_painted();
        self.binding_clip_bounds.borrow_mut().clear();
        self.binding_ordinals.borrow_mut().clear();
        self.clear_scroll_rows_record();
        self.clear_held_scrollbars();
        self.z_raises.set(0);
        self.bound_svg.set(false);
        self.painted_unpromoted_binding.set(false);
        // Phase 4b: per-CSS-animated-node paint metadata. Same
        // lifecycle as composite_bindings — cleared every full
        // paint, repopulated below for every node whose
        // `current_animation_status` is `Animating(Css)`.
        self.css_anim_paint_records.borrow_mut().clear();
        self.css_backgrounds.borrow_mut().clear();
        // Canvas paint records have the same lifecycle: the walker
        // rebuilds them on every full paint, the fast path consumes
        // them between full paints.
        self.canvas_paint_records.borrow_mut().clear();
        // Sibling pool for canvases nested inside `is_overlay_root`
        // subtrees — dispatched AFTER the popover's dyn-batch SDF
        // pass so caret canvases survive above their overlay's bg.
        self.overlay_canvas_paint_records.borrow_mut().clear();
        self.rows_canvas_paint_records.borrow_mut().clear();
        self.scroll_rows_depth.set(0);
        // Compositor v2 dynamic-region map — populated by the walker
        // (Phase 2: in parallel with the legacy records above; Phase 3:
        // becomes the sole source). Cleared at the top of every full
        // paint with the same lifecycle as the legacy maps.
        //
        // `current_animation_status` is expected to be populated by
        // the caller (`try_render_with_compositor` always runs
        // `compute_animation_status` before invoking the walker).
        // If we got here through some other path with no statuses,
        // the walker still functions — it just won't produce any
        // `DynamicRegion` entries this frame, and the legacy paths
        // continue to handle emission as before.
        self.dynamic_regions.borrow_mut().clear();

        if let Some(root) = self.root {
            // Bracket the entire walk against any inner-path transform
            // leak. The slow walker runs every frame under
            // continuous_redraw; even a one-push-per-frame leak
            // compounds into exponential scale growth (canvas zoom-
            // out flicker observed when an inline editor auto-focused
            // its input — see the 06-14 canvas_viewport_diag log
            // showing saved_affine going 2 → 4 → 8 → 16 per frame).
            // Snapshot the depth now and truncate back at the end so
            // any push that escapes its matching pop is forcibly
            // discarded, contained to the frame it happened on.
            let initial_depth = ctx.transform_stack_depth();
            // Apply DPI scale factor if set (for HiDPI display support)
            let has_scale = self.scale_factor != 1.0;
            if has_scale {
                ctx.push_transform(Transform::scale(self.scale_factor, self.scale_factor));
            }

            // Extra passes follow only branches containing their layer's content.
            let (has_glass, has_foreground) =
                self.with_node_scan(|scan| (scan.has_glass, scan.has_foreground));

            // Pass 1: Background (primitives go to background batch)
            ctx.set_foreground_layer(false);
            self.render_layer_with_motion(
                ctx,
                root,
                (0.0, 0.0),
                RenderLayer::Background,
                0,     // glass_depth
                false, // inside_foreground
                render_state,
                1.0, // Start with full opacity at root
                (0.0, 0.0),
            );

            // Pass 2: Glass (primitives go to glass batch)
            if has_glass {
                self.render_layer_with_motion(
                    ctx,
                    root,
                    (0.0, 0.0),
                    RenderLayer::Glass,
                    0,     // glass_depth
                    false, // inside_foreground
                    render_state,
                    1.0, // Start with full opacity at root
                    (0.0, 0.0),
                );
            }

            // Pass 3: Foreground (primitives go to foreground batch, rendered after glass)
            if has_foreground || has_glass {
                ctx.set_foreground_layer(true);
                self.render_layer_with_motion(
                    ctx,
                    root,
                    (0.0, 0.0),
                    RenderLayer::Foreground,
                    0,     // glass_depth
                    false, // inside_foreground
                    render_state,
                    1.0, // Start with full opacity at root
                    (0.0, 0.0),
                );
                ctx.set_foreground_layer(false);
            }

            // Pop the DPI scale transform
            if has_scale {
                ctx.pop_transform();
            }

            // Defensive: if any inner code path skipped a pop_transform
            // for any reason, truncate back to the depth at entry. See
            // the comment at `initial_depth` above for the failure mode
            // this contains (per-frame current_affine doubling).
            ctx.restore_transform_stack(initial_depth);
        }
    }

    /// Re-walk a single dynamic region's subtree onto `ctx`, replaying
    /// the saved ambient state captured during the last full paint.
    ///
    /// Used by the compositor's fast path on frames where the only
    /// thing that changed is a CSS animation / transition: instead of
    /// running the full walker against the whole tree (which is what
    /// `try_render_with_compositor` does today when `css_anim_active`
    /// flips the cache-invalidation gate), the compositor iterates
    /// `dynamic_regions` and calls this for each `CssAnimated` /
    /// `MotionSubtree` region. The static-cache texture is left
    /// untouched and only the dynamic batch is refreshed with fresh
    /// primitive values.
    ///
    /// The walker emits the region's primitives into `ctx`'s active
    /// batch — when caller pre-pushes `push_motion_subtree` the emit
    /// routes into `dynamic_batch`, exactly mirroring the main
    /// walker's behaviour at the same subtree root.
    ///
    /// Side-effect HashMaps on `RenderTree` (`composite_bindings`,
    /// `canvas_paint_records`, `painted_node_ids`, `dynamic_regions`)
    /// are re-written by the recursive walk. Each entry is idempotent
    /// — same key, same content modulo the freshened animation values
    /// — so re-invocation produces the same map state plus updated
    /// per-binding deltas. The compositor doesn't `clear()` these
    /// before re-walking; it relies on overwrite semantics.
    ///
    /// All three render layers (Background / Glass / Foreground) are
    /// walked in sequence; the caller's `ctx.set_foreground_layer`
    /// toggle is restored on return.
    #[allow(clippy::too_many_arguments)]
    pub fn render_dynamic_region(
        &self,
        ctx: &mut dyn DrawContext,
        region: &super::super::DynamicRegion,
        render_state: &crate::render_state::RenderState,
    ) {
        let ambient = &region.ambient;

        // Replay the ancestor clip stack BEFORE the affine — the same
        // ordering `collect_canvas_overlay` uses, so the clip rect
        // is kept in screen coords by pushing on the identity affine.
        let mut pushed_clip = false;
        if let Some([cx, cy, cw, ch]) = ambient.clip_aabb {
            if cw > 0.0 && ch > 0.0 {
                ctx.push_clip(blinc_core::layer::ClipShape::rect(blinc_core::Rect::new(
                    cx, cy, cw, ch,
                )));
                pushed_clip = true;
            } else {
                // Empty intersection — region is fully clipped out
                // this frame. Skip emission.
                return;
            }
        }

        // Same defensive bracket as render_with_motion — see that
        // function's comment for the failure mode (continuous_redraw
        // + walker leak = exponential canvas scale doubling).
        let initial_depth = ctx.transform_stack_depth();
        // Push the parent-environment affine that was active when the
        // walker reached the region's root last full paint.
        let parent_affine = blinc_core::layer::Affine2D {
            elements: ambient.affine,
        };
        ctx.push_transform(blinc_core::Transform::Affine2D(parent_affine));
        ctx.push_opacity(ambient.opacity);
        let saved_z = ctx.z_layer();
        ctx.set_z_layer(ambient.z_layer);

        // Background pass.
        ctx.set_foreground_layer(false);
        self.render_layer_with_motion(
            ctx,
            region.root,
            (0.0, 0.0),
            crate::element::RenderLayer::Background,
            0,
            false,
            Some(render_state),
            1.0,
            (0.0, 0.0),
        );
        // Glass pass.
        self.render_layer_with_motion(
            ctx,
            region.root,
            (0.0, 0.0),
            crate::element::RenderLayer::Glass,
            0,
            false,
            Some(render_state),
            1.0,
            (0.0, 0.0),
        );
        // Foreground pass.
        ctx.set_foreground_layer(true);
        self.render_layer_with_motion(
            ctx,
            region.root,
            (0.0, 0.0),
            crate::element::RenderLayer::Foreground,
            0,
            false,
            Some(render_state),
            1.0,
            (0.0, 0.0),
        );

        // Tear down: leave the foreground flag in the same state we
        // entered with (the foreground pass set it true on the last
        // call). z-layer, opacity, transform, optional clip restored
        // in reverse order so the caller's paint context returns to
        // its pre-call state.
        ctx.set_foreground_layer(false);
        ctx.set_z_layer(saved_z);
        ctx.pop_opacity();
        ctx.pop_transform();
        if pushed_clip {
            ctx.pop_clip();
        }
        // Defensive: truncate any inner-path transform leak. Same
        // rationale as render_with_motion's bracket.
        ctx.restore_transform_stack(initial_depth);
    }

    /// Render a layer with motion animation support
    ///
    /// The `inherited_opacity` parameter allows parent motion containers to pass
    /// their opacity down to children, ensuring the entire motion group fades together.
    ///
    /// The `inside_foreground` parameter tracks whether we're inside a foreground element,
    /// ensuring all descendants of foreground elements also render in the foreground pass.
    #[allow(clippy::too_many_arguments)]
    fn render_layer_with_motion(
        &self,
        ctx: &mut dyn DrawContext,
        node: LayoutNodeId,
        parent_offset: (f32, f32),
        target_layer: RenderLayer,
        glass_depth: u32,
        inside_foreground: bool,
        render_state: Option<&crate::render_state::RenderState>,
        inherited_opacity: f32,
        cumulative_scroll: (f32, f32),
    ) {
        // Keep ancestor state on the path to each layer; descendants inherit their owner's layer.
        if target_layer != RenderLayer::Background
            && glass_depth == 0
            && !inside_foreground
            && !self.with_node_scan(|scan| match target_layer {
                RenderLayer::Glass => scan.glass_branches.contains(&node),
                RenderLayer::Foreground => scan.foreground_branches.contains(&node),
                RenderLayer::Background => true,
            })
        {
            return;
        }

        // Use animated bounds if a layout animation is active, otherwise use layout bounds
        let Some(bounds) = self.get_render_bounds(node, parent_offset) else {
            return;
        };

        // Check if this node has an active layout animation (for clipping children)
        // Need to check both node ID based and stable key based animations
        let has_layout_animation = self.is_layout_animating(node);

        let Some(render_node) = self.render_nodes.get(&node) else {
            tracing::trace!(
                "render_layer_with_motion: no render_node for {:?}, skipping",
                node
            );
            // eprintln!("render_layer_with_motion: no render_node for {:?}", node);
            return;
        };

        // Check if this node should be skipped (motion removed)
        // For stable-keyed motions, check by key; for node-based, check by node_id
        let motion_removed = render_state.is_some_and(|state| {
            if let Some(ref stable_key) = render_node.props.motion_stable_id {
                state.is_stable_motion_removed(stable_key)
            } else {
                state.is_motion_removed(node)
            }
        });
        if motion_removed {
            return;
        }

        // CSS visibility: hidden — skip rendering but preserve layout space
        if !render_node.props.visible || self.layout_tree.is_display_none(node) {
            return;
        }

        // Past every cull/skip gate above — this node is being painted
        // this frame. Record it so the windowed app can intersect with
        // animating Statefuls / CSS animations and skip the redraw
        // chain when their node is off-screen.
        //
        // We additionally clip the recorded set against the window
        // viewport: scroll containers without `viewport_cull(true)`
        // still walk and paint their off-screen children (the GPU
        // clips them at draw time), but for redraw-gating purposes
        // those children are NOT visible. Without this filter the
        // styling_demo — which has ~25 `infinite` keyframes laid out
        // far below the fold — kept the redraw chain alive at idle
        // even though the user couldn't see any of them.
        //
        // We MUST use absolute bounds here (`get_absolute_bounds`),
        // not the `bounds` variable above. `bounds` comes from
        // `get_render_bounds(node, parent_offset)` which the recursion
        // calls with `parent_offset = (0, 0)` — the parent's actual
        // offset is captured in the draw context's transform stack,
        // not in the bounds value. Comparing parent-relative bounds
        // against the absolute window viewport produced false
        // negatives for nested elements (an `#anim-pulse` deep inside
        // a section was excluded even when visually on screen),
        // breaking every keyframe animation.
        //
        // If the viewport hasn't been initialised yet (rect is empty
        // — true on the very first frame, before
        // `RenderState::set_viewport_size` is called) we fall back to
        // recording every painted node. Otherwise the gate would
        // filter the entire tree out and the chain would never start.
        let viewport = render_state
            .map(|state| state.viewport())
            .unwrap_or_default();
        let viewport_known = viewport.width() > 0.0 && viewport.height() > 0.0;
        let intersects_viewport = !viewport_known
            || match self.layout_tree.get_absolute_bounds(node) {
                Some(abs) => {
                    let scroll = self.paint_scroll.get();
                    let on_screen_x = abs.x + scroll.0;
                    let on_screen_y = abs.y + scroll.1;
                    on_screen_x < viewport.x() + viewport.width()
                        && on_screen_x + abs.width > viewport.x()
                        && on_screen_y < viewport.y() + viewport.height()
                        && on_screen_y + abs.height > viewport.y()
                }
                // No absolute bounds resolved — conservatively include
                // the node rather than filtering it out. Same posture
                // as the `viewport_known == false` branch above.
                //
                // Counted: this fails OPEN, so a node whose bounds
                // never resolve is permanently "on screen" and any
                // animation on it pins the redraw chain regardless of
                // where the user has scrolled. If this count is
                // non-zero at idle, that is the culling bypass.
                None => {
                    UNRESOLVED_BOUNDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    true
                }
            };
        if intersects_viewport {
            if self.painted_node_ids.borrow_mut().insert(node) {
                self.painted_changes.set(self.painted_changes.get() + 1);
            }
            // Record the on-screen Y of any node whose motion bindings
            // are mid-flight. Bounds resolve for every DSL node
            // (measured), so if an animating node is being recorded as
            // painted while scrolled away, the scroll term is what is
            // wrong — this reports the value actually used.
            if self
                .motion_bindings
                .get(&node)
                .is_some_and(|b| b.is_any_animating())
                && let Some(abs) = self.layout_tree.get_absolute_bounds(node)
            {
                LAST_ANIMATING_ON_SCREEN_Y
                    .store((abs.y + cumulative_scroll.1) as i64, Ordering::Relaxed);
                LAST_ANIMATING_SCROLL_Y.store(cumulative_scroll.1 as i64, Ordering::Relaxed);
            }
        }

        // Get motion values from RenderState (for entry/exit animations)
        // For stable-keyed motions (overlays), look up by key; otherwise by node_id
        let motion_values = render_state.and_then(|state| {
            if let Some(ref stable_key) = render_node.props.motion_stable_id {
                state.get_stable_motion_values(stable_key)
            } else {
                state.get_motion_values(node)
            }
        });

        // Read binding transforms and opacity from one node lookup.
        let motion_bindings_ref = self.motion_bindings.get(&node);
        let binding_transform = motion_bindings_ref.and_then(|b| b.get_transform());
        let binding_opacity = motion_bindings_ref.and_then(|b| b.get_opacity());

        // Motion and portal scopes use dynamic paint unless an ordinary native
        // group retains them. CSS-only scopes keep their collected content anchor.
        let shared_motion_scope = self.shared_motion_scope(node);
        let inherited_dynamic = ctx.bg_batch_is_dynamic();
        let in_motion_subtree = motion_bindings_ref.is_some()
            || render_node.props.motion.is_some()
            || render_node.props.is_overlay_root
            || shared_motion_scope;
        // Glass that a binding moves leaves the cached paint, where the caller can move it.
        let moving_glass = motion_bindings_ref.is_some()
            && !inherited_dynamic
            && ctx.allows_moving_glass()
            && self.glass_may_move(node);
        if moving_glass {
            ctx.push_moving_glass_subtree();
        } else if in_motion_subtree {
            ctx.push_motion_subtree();
        }
        // A bound node's primitives carry its ordinal, until the node's walk ends.
        // A node walked again, for the foreground stream, keeps the ordinal it had.
        let previous_ordinal = motion_bindings_ref.map(|_| {
            let mut ordinals = self.binding_ordinals.borrow_mut();
            let next = ordinals.values().copied().max().unwrap_or(0) + 1;
            let ordinal = *ordinals.entry(node).or_insert(next);
            drop(ordinals);
            ctx.set_motion_node_ordinal(ordinal)
        });
        // A node whose height a row changes has its own box painted apart from what is under it.
        let visual_row = motion_bindings_ref.and_then(|_| self.visual_row(node));
        let box_ordinal = visual_row.filter(|row| row.resizes).and_then(|_| {
            let boxed = *self.binding_ordinals.borrow().get(&node)? | BOX_ORDINAL;
            ctx.set_motion_node_ordinal(boxed);
            Some(boxed)
        });
        // Nested dynamic groups keep their shared paint order. A new scope retains its static
        // anchor when later content overlaps it or an image needs a separate dispatch.
        let bound_image = motion_bindings_ref.is_some() && self.subtree_has_image(node);
        if motion_bindings_ref.is_some() && self.subtree_has_svg(node) {
            self.bound_svg.set(true);
        }
        let previous_groups = in_motion_subtree.then(|| {
            let was = ctx.set_moving_groups_dynamic(false);
            if was
                && (motion_bindings_ref.is_some() || shared_motion_scope)
                && !bound_image
                && (inherited_dynamic || !self.later_content_overlaps_any(node))
            {
                ctx.set_moving_groups_dynamic(true);
            }
            was
        });
        // Keep portals late while retaining inherited native group state.
        let in_overlay_subtree_node = render_node.props.is_overlay_root;
        if in_overlay_subtree_node {
            ctx.push_overlay_subtree();
        }
        // Phase 4b: bracket CSS-animated subtrees the same way
        // `composite_bg_start` brackets motion-bound subtrees, so
        // the post-walk recording at the bottom of this fn can
        // emit a `CssAnimPaintMeta { primitive_range: start..end,
        // ... }` for `apply_css_deltas` to patch. Gated on
        // `Animating(Css)` so settled CSS store entries (kept for
        // the same-target restart guard in
        // `detect_and_start_transitions`) don't get recorded.
        // Motion-bound nodes that also have a CSS animation are
        // handled by `composite_bindings` / `apply_binding_deltas`
        // (motion takes precedence in `compute_animation_status`)
        // and skip this CSS bookkeeping.
        let in_css_subtree = matches!(
            self.current_animation_status.borrow().get(&node).copied(),
            Some(super::super::AnimationStatus::Animating(
                super::super::AnimatedKind::Css
            ))
        );

        // Composite-layer promotion: if the node is CSS-animated AND
        // its current properties are composite-promotable (only
        // opacity / 2D transform), route its emit into a per-node
        // scratch batch. The compositor rasterizes the scratch
        // batch into a `LayerTexture` at end of paint and blits the
        // texture per frame with the active CSS animation transform
        // applied — no walker re-entry on animation ticks.
        //
        // The scope ends when this node finishes walking; we pop at
        // the bottom of the function alongside the other balanced
        // pushes. Nested promotions are routed to the outermost
        // (see `GpuPaintContext::push_composite_layer`).
        //
        // MUST run BEFORE the `css_anim_bg_start` snapshot below —
        // `bg_primitive_count` reads the ACTIVE batch (scratch when
        // composite_layer is pushed), so both `start` and `end` need
        // to come from the same batch.
        // Composite-layer push for promoted CSS-animated subtrees
        // (transform / opacity / scale animations whose
        // `is_composite_promotable()` predicate matched).
        // P4.3 Option B: capture the ancestor clip AABB BEFORE the
        // composite layer push so the bake can re-apply it at blit
        // time. The push strips ancestor clips from per-primitive
        // emit (so scale/translate animations don't drag a baked
        // ancestor clip along with them). The overlay reapplies the
        // captured AABB as a scissor.
        let cross_stream_content = self.cross_stream_groups.borrow().get(&node).copied();
        let cross_stream_group = cross_stream_content.is_some_and(|content| content.supports(ctx));
        let can_promote = ctx.can_promote_composite_layer() && !cross_stream_group;
        let css_anim_ancestor_clip =
            if can_promote && in_css_subtree && self.composite_promotion.borrow().contains(&node) {
                ctx.current_clip_rounded()
            } else {
                None
            };
        let pushed_for_css =
            if can_promote && in_css_subtree && self.composite_promotion.borrow().contains(&node) {
                // Use the slotmap key bits as the routing key — stable
                // for the duration of the paint (slotmap version doesn't
                // bump within a single paint pass). `Key::data().as_ffi()`
                // packs (index, version) into a single u64.
                use slotmap::Key as _;
                let key = node.data().as_ffi();
                ctx.push_composite_layer(key);
                true
            } else {
                false
            };
        // Phase 4.3 — composite-layer push for motion-bound subtrees
        // detected as texture-safe by `compute_subtree_texture_candidates`
        // (root has animating transform/opacity binding AND no descendant
        // carries an independent animation source). The walker emits the
        // subtree's primitives into a per-node scratch batch on the
        // first paint after detection; the end-of-paint hook
        // (`try_render_with_compositor`) rasterizes it into a
        // `LayerTexture` and the per-frame compositor blits the cached
        // pixels with the current motion-binding transform applied —
        // no walker re-entry, no re-emission.
        //
        // P4.3 walker gate (Option B clip-aware bake) — see
        // [paint.rs:composite_layer_nested_push_preserves_outer_clip_base]
        // for the clip-stack stack semantics this depends on.
        let ambient_clip_for_bake = if can_promote
            && !pushed_for_css
            && self.subtree_texture_candidates.borrow().contains(&node)
        {
            ctx.current_clip_rounded()
        } else {
            None
        };
        let pushed_for_motion_subtree = if can_promote
            && !pushed_for_css
            && self.subtree_texture_candidates.borrow().contains(&node)
        {
            use slotmap::Key as _;
            let key = node.data().as_ffi();
            ctx.push_composite_layer(key);
            true
        } else {
            false
        };
        let pushed_composite_layer = pushed_for_css || pushed_for_motion_subtree;
        // P4.3 sibling of `css_anim_bg_start`. We snapshot the scratch
        // batch index AFTER `push_composite_layer` so the AABB at the
        // insert site below covers exactly the primitives this subtree
        // emitted into its scratch batch.
        let motion_subtree_bg_start = pushed_for_motion_subtree.then(|| ctx.bg_primitive_count());

        // Compositor v2 ambient snapshot for motion-bound subtrees.
        // Captured BEFORE this node pushes any of its own transforms
        // so the saved affine represents the parent environment —
        // re-walking the subtree will re-push the node's own
        // position/motion/rotation/etc. transforms on top of this.
        //
        // Mirrors `composite_bg_start` above: we only snapshot when
        // motion bindings are present. Canvas nodes get their own
        // snapshot at the canvas paint site (with the post-transform
        // affine, because the canvas closure executes after the
        // node's transforms have all pushed).
        //
        // The actual `DynamicRegion` insert happens at the bottom of
        // this fn alongside the legacy `composite_bindings` insert,
        // gated on the node's `AnimationStatus` being `Animating`.
        let ambient_clip = ctx.current_row_clip_aabb();
        if motion_bindings_ref.is_some()
            && let Some(clip) = ctx.current_clip_aabb()
        {
            self.binding_clip_bounds.borrow_mut().insert(node, clip);
        }
        let ambient_path = if motion_bindings_ref.is_some() {
            ctx.current_path_clip()
        } else {
            0.0
        };
        let v2_motion_ambient = (in_motion_subtree && ctx.bg_batch_is_dynamic()).then(|| {
            (
                ctx.current_affine_elements(),
                ctx.current_opacity(),
                ctx.current_clip_aabb(),
                ctx.z_layer(),
            )
        });

        // We've passed all the cull / visibility / motion-removed
        // gates; this node is going to paint. Record whether it
        // drives a per-frame redraw — that flag is consulted at end
        // of frame to decide whether the animation-redraw signal
        // should keep the chain alive. Without this gate, an
        // off-screen spinner whose paint is culled still pinned the
        // chain at vsync because the scheduler's needs_redraw stays
        // true regardless of visibility.
        //
        // Gate on `intersects_viewport`: spinners / canvas / active
        // bindings that have scrolled out of the viewport should NOT
        // keep the chain alive. The walker still walks them (the GPU
        // clips them at draw time) but their motion has no visible
        // effect. Without this gate, cn_demo's 3 always-rotating
        // spinners pinned the chain at vsync forever even after
        // scrolling past them — 30 % CPU at idle.
        if intersects_viewport {
            let canvas_paints = matches!(render_node.element_type, ElementType::Canvas(_));
            // Static canvases (e.g. notch) don't need a per-frame
            // overlay re-paint — their bg primitives land in the
            // static cache once and stay valid until layout
            // changes invalidate the cache. Treat them as
            // not-painting so the compositor fast-path gate
            // (`!had_canvas_painted`) can still engage.
            let canvas_paints_dynamic = if canvas_paints {
                matches!(
                    &render_node.element_type,
                    ElementType::Canvas(canvas_data) if !canvas_data.is_static
                )
            } else {
                false
            };
            // Record canvas presence regardless of whether
            // `visible_anim_active` is already set — the fast path
            // needs to know about any in-viewport canvas, not just
            // the first one the walker sees.
            if canvas_paints_dynamic {
                self.had_canvas_painted.set(true);
            }
            if !self.visible_anim_active.get() {
                // Bindings only count as a redraw signal when the
                // underlying animated value is *actually* mid-flight.
                // A settled spring binding (e.g. `cn::progress_animated`
                // after it reached 75 %) leaves the binding in place but
                // the value is now constant — including it here pinned
                // the chain at vsync forever.
                let has_active_binding = motion_bindings_ref.is_some_and(|b| b.is_any_animating());
                let has_active_motion = render_state.is_some_and(|state| {
                    if let Some(ref stable_key) = render_node.props.motion_stable_id {
                        state.is_stable_motion_active(stable_key)
                    } else {
                        state.is_motion_active(node)
                    }
                });
                let canvas_wants_frames = canvas_paints_dynamic
                    && matches!(
                        &render_node.element_type,
                        ElementType::Canvas(canvas_data) if canvas_data.wants_frames()
                    );
                if canvas_wants_frames || has_active_binding || has_active_motion {
                    self.visible_anim_active.set(true);
                }
            }
        }

        // Calculate this node's motion opacity (combine motion values, bindings, and element opacity)
        //
        // Phase 4.3: bake mode skips the binding_opacity contribution
        // so the cached texture is invariant to opacity changes. The
        // per-frame blit (`composite_motion_layers_overlay`) reads
        // the current binding opacity and applies it at composite
        // time. Matches the binding-transform skip above.
        let binding_opacity_for_bake = if pushed_for_motion_subtree {
            None
        } else {
            binding_opacity
        };
        // Composite-promoted CSS subtree: the animation opacity is written
        // into `props.opacity` every frame (see css.rs) AND re-applied at
        // composite time (`composite_css_layers_overlay` reads it from the
        // store and applies it to the blit). Baking it in here double-applies
        // it and — because the fast paths never re-bake — freezes the texture
        // at the frame it was first baked (near-zero on a fade-in), so the
        // overlay sits frozen mid-fade until a mouse-move forces a slow-path
        // re-bake. Bake at base state, mirroring the motion path's
        // `binding_opacity_for_bake` strip above; the per-frame composite blit
        // drives the fade instead.
        let bake_opacity = if pushed_for_css {
            1.0
        } else {
            render_node.props.opacity
        };
        let node_motion_opacity = motion_values
            .and_then(|m| m.opacity)
            .unwrap_or_else(|| binding_opacity_for_bake.unwrap_or(1.0))
            * bake_opacity;

        // Combine with inherited opacity from parent motion containers
        // This ensures children fade together with their parent motion container
        let motion_opacity = inherited_opacity * node_motion_opacity;

        // Static transparent nodes can be culled; active motion and retained
        // owners keep their paint records.
        let has_pending_motion = motion_bindings_ref.is_some_and(|b| b.is_any_animating())
            || render_state.is_some_and(|state| {
                if let Some(ref stable_key) = render_node.props.motion_stable_id {
                    state.is_stable_motion_active(stable_key)
                } else {
                    state.is_motion_active(node)
                }
            });
        // Foreground bindings use a full repaint instead of background index
        // patching. Retain their zero-opacity group so later frames can recover.
        let retain_foreground_animation = target_layer == RenderLayer::Foreground
            && (inside_foreground
                || render_node.props.layer == RenderLayer::Foreground
                || glass_depth > 0)
            && (motion_bindings_ref.is_some_and(|bindings| bindings.opacity.is_some())
                || (in_css_subtree && !ctx.can_promote_composite_layer()));
        // Static-owned bindings also repaint instead of patching. Keep their
        // zero-opacity group and baseline for settled writes on later frames.
        let retain_static_binding = !ctx.can_promote_composite_layer()
            && motion_bindings_ref.is_some_and(|bindings| bindings.opacity.is_some());
        if motion_opacity <= 0.001
            && !has_pending_motion
            && !retain_foreground_animation
            && !retain_static_binding
            && !(cross_stream_group
                && (cross_stream_content.is_some_and(|content| content.any())
                    || motion_bindings_ref.is_some_and(|b| b.opacity.is_some())))
        {
            // Pop the motion-subtree push from above if we set it,
            // so the dynamic batch's emit gate stays balanced even
            // when this early-out fires.
            if in_overlay_subtree_node {
                ctx.pop_overlay_subtree();
            }
            if in_motion_subtree {
                ctx.pop_motion_subtree();
            }
            if let Some(previous) = previous_ordinal {
                ctx.set_motion_node_ordinal(previous);
            }
            if let Some(was) = previous_groups {
                ctx.set_moving_groups_dynamic(was);
            }
            // Same balancing for the composite-layer push.
            if pushed_composite_layer {
                ctx.pop_composite_layer();
            }
            return;
        }

        // Rows move this node and cut it at the clips above it, so the paint leaves their
        // bottom edges off. The rows round those cuts as the clips round their corners.
        let ambient_radius = visual_row
            .and_then(|_| ctx.current_clip_rounded())
            .map_or(0.0, |(_, radii)| radii[2].max(radii[3]));
        let uncut_began = visual_row.is_some() && ctx.begin_uncut_below();

        // Push position transform
        ctx.push_transform(Transform::translate(bounds.x, bounds.y));

        // Apply motion translation
        if let Some(motion) = motion_values {
            let (tx, ty) = motion.resolved_translate();
            if tx.abs() > 0.001 || ty.abs() > 0.001 {
                ctx.push_transform(Transform::translate(tx, ty));
            }
        }

        // Apply motion scale (centered)
        let has_motion_scale = motion_values
            .map(|m| {
                let (sx, sy) = m.resolved_scale();
                (sx - 1.0).abs() > 0.001 || (sy - 1.0).abs() > 0.001
            })
            .unwrap_or(false);

        if has_motion_scale {
            let (sx, sy) = motion_values.unwrap().resolved_scale();
            let center_x = bounds.width / 2.0;
            let center_y = bounds.height / 2.0;
            ctx.push_transform(Transform::translate(center_x, center_y));
            ctx.push_transform(Transform::scale(sx, sy));
            ctx.push_transform(Transform::translate(-center_x, -center_y));
        }

        // Apply motion binding transform if present (continuous AnimatedValue-driven animation)
        // Translation is NOT centered (moves element from its position)
        //
        // Phase 4.3: when this node was promoted to a baked texture
        // (`pushed_for_motion_subtree`), skip pushing the motion-binding
        // transforms — we want the scratch primitives at the subtree's
        // base position so the cached texture is invariant to binding
        // values. The per-frame `composite_motion_layers_overlay` reads
        // the current binding values and applies them at blit time.
        let bake_skip = pushed_for_motion_subtree;
        let has_binding_transform = binding_transform.is_some() && !bake_skip;
        if has_binding_transform && let Some(ref transform) = binding_transform {
            ctx.push_transform(transform.clone());
        }

        // The point of the node's box a binding scales and turns it about.
        let pivot = motion_bindings_ref.map_or((0.0, 0.0), |_| {
            self.binding_pivot(node, bounds.width, bounds.height)
        });

        // Apply motion binding scale if present, about the pivot.
        // Reuses the bindings reference fetched above — no extra HashMap lookup.
        let binding_scale = motion_bindings_ref.and_then(|b| b.get_scale());
        let has_binding_scale = binding_scale.is_some() && !bake_skip;
        if let Some((sx, sy)) = binding_scale
            && has_binding_scale
        {
            ctx.push_transform(Transform::translate(pivot.0, pivot.1));
            ctx.push_transform(Transform::scale(sx, sy));
            ctx.push_transform(Transform::translate(-pivot.0, -pivot.1));
        }

        // Apply motion binding rotation if present, about the pivot.
        // Reuses the bindings reference fetched above — no extra HashMap lookup.
        let binding_rotation = motion_bindings_ref.and_then(|b| b.get_rotation());
        let has_binding_rotation = binding_rotation.is_some() && !bake_skip;
        if let Some(deg) = binding_rotation
            && has_binding_rotation
        {
            ctx.push_transform(Transform::translate(pivot.0, pivot.1));
            ctx.push_transform(Transform::rotate(deg.to_radians()));
            ctx.push_transform(Transform::translate(-pivot.0, -pivot.1));
        }

        // The stack the binding's scale and turn pivot in: they were pushed above, before the
        // node's own transform, so the pivot is the point the binding leaves fixed, not where
        // the node's own transform moves it.
        let binding_pivot = ctx.current_transform();

        // Apply element-specific transform if present
        let has_element_transform = render_node.props.transform.is_some();
        if let Some(ref transform) = render_node.props.transform {
            // Use transform-origin if set, otherwise default to center
            let (origin_x, origin_y) =
                if let Some([ox_pct, oy_pct]) = render_node.props.transform_origin {
                    (
                        bounds.width * ox_pct / 100.0,
                        bounds.height * oy_pct / 100.0,
                    )
                } else {
                    (bounds.width / 2.0, bounds.height / 2.0)
                };
            ctx.push_transform(Transform::translate(origin_x, origin_y));
            ctx.push_transform(transform.clone());
            ctx.push_transform(Transform::translate(-origin_x, -origin_y));
        }

        // Determine if this node is a glass element
        let is_glass = render_node.props.is_glass();
        let glass_group = cross_stream_group && cross_stream_content.is_some_and(|c| c.glass);
        let grouped_glass =
            glass_group && cross_stream_content.is_some_and(|content| !content.background_glass);
        let children_glass_depth = if is_glass {
            glass_depth + 1
        } else {
            glass_depth
        };

        // Determine if this node is a foreground element
        let is_foreground = render_node.props.layer == RenderLayer::Foreground;
        let children_inside_foreground = inside_foreground || is_foreground || grouped_glass;

        // Increment z_layer for Stack children for proper interleaved rendering
        // This ensures primitives AND text in each Stack layer render together
        // An overlay root is a layer above what it covers: its subtree draws above static
        // foreground and above the motion content of the layers below. Unlike a stack layer, the
        // content after it keeps the layer it had.
        let z_before_overlay = render_node.props.is_overlay_root.then(|| ctx.z_layer());
        let is_stack_layer = render_node.props.is_stack_layer || render_node.props.is_overlay_root;
        // Content raised above this node's layer draws above its scrollbar, which a held
        // scrollbar would not: count the raises so the scrollbar site can tell.
        let z_raises_before = self.z_raises.get();
        if is_stack_layer || render_node.props.z_index > 0 {
            self.z_raises.set(z_raises_before + 1);
        }
        if is_stack_layer {
            let current_z = ctx.z_layer();
            ctx.set_z_layer(current_z + 1);
        }

        // Apply CSS z-index to z_layer for stacking order
        // Save current z_layer so we can restore it after this subtree
        let saved_z_layer = ctx.z_layer();
        let has_z_index = render_node.props.z_index > 0;
        if has_z_index {
            ctx.set_z_layer(render_node.props.z_index as u32);
        }

        // Glass children and supported glass scopes share the foreground stream.
        // Other glass materials retain their separate pass.
        let effective_layer =
            if grouped_glass || (glass_depth > 0 && !is_glass) || inside_foreground {
                RenderLayer::Foreground
            } else if is_glass {
                RenderLayer::Glass
            } else {
                render_node.props.layer
            };

        // Ordinary layers open on their matching pass; native shared layers pair both passes.
        let has_layer_effects = !render_node.props.layer_effects.is_empty();
        let node_blend_mode = render_node
            .props
            .mix_blend_mode
            .unwrap_or(BlendMode::Normal);
        let has_blend_mode = node_blend_mode != BlendMode::Normal;
        // Detect 3D CSS transform (rotate-x/rotate-y on a FLAT container, not a 3D SDF shape)
        let has_3d_css_transform =
            render_node.props.rotate_x.is_some() || render_node.props.rotate_y.is_some();
        let has_3d_shape =
            render_node.props.depth.unwrap_or(0.0) > 0.0 || render_node.props.shape_3d.is_some();
        let use_3d_layer = has_3d_css_transform && !has_3d_shape;
        // Child count does not bound overlapping draws, including canvas output.
        let has_motion_opacity_binding = motion_bindings_ref.is_some_and(|b| b.opacity.is_some());
        // A bound opacity on a node of one primitive is that primitive's alpha, which a row
        // carries, so no group is pushed.
        let fades_in_place = has_motion_opacity_binding
            && !cross_stream_group
            && glass_depth == 0
            && !inside_foreground
            && self.fades_without_group(node);
        // Keep the group at motion opacity endpoints. Background can patch its
        // command; foreground requests a full paint with its own command stream.
        let keep_motion_group = has_motion_opacity_binding
            && !fades_in_place
            && (ctx.bg_batch_is_dynamic() || !ctx.can_promote_composite_layer())
            && matches!(
                effective_layer,
                RenderLayer::Background | RenderLayer::Foreground
            );
        // Painted foreground content retains its group at opaque endpoints.
        let foreground_content_group = cross_stream_group
            && cross_stream_content.is_some_and(|content| content.any())
            && effective_layer == RenderLayer::Foreground
            && render_node.props.background.is_some();
        // Retain a moving native ancestor before any of its descendants change owners.
        let has_opacity_layer = glass_group
            || foreground_content_group
            || (cross_stream_group && in_motion_subtree)
            || keep_motion_group
            || (node_motion_opacity < 1.0 && !fades_in_place)
            || has_layer_effects
            || has_blend_mode
            || use_3d_layer;
        let mut should_push_layer = false;
        let mut group_config: Option<LayerConfig> = None;
        if has_opacity_layer
            && (effective_layer == target_layer
                || (cross_stream_group && target_layer == RenderLayer::Foreground))
        {
            // Scale layer effect radii by DPI factor (CSS px → physical px)
            let scaled_effects: Vec<LayerEffect> = render_node
                .props
                .layer_effects
                .iter()
                .map(|e| match e {
                    LayerEffect::Blur { radius, quality } => LayerEffect::Blur {
                        radius: radius * self.scale_factor,
                        quality: *quality,
                    },
                    LayerEffect::DropShadow {
                        offset_x,
                        offset_y,
                        blur,
                        spread,
                        color,
                    } => LayerEffect::DropShadow {
                        offset_x: offset_x * self.scale_factor,
                        offset_y: offset_y * self.scale_factor,
                        blur: blur * self.scale_factor,
                        spread: spread * self.scale_factor,
                        color: self.resolved_effect_color(node, *color),
                    },
                    other => other.clone(),
                })
                .collect();
            // Build 3D transform params for layer compositing
            let transform_3d = if use_3d_layer {
                let rx = render_node.props.rotate_x.unwrap_or(0.0).to_radians();
                let ry = render_node.props.rotate_y.unwrap_or(0.0).to_radians();
                let d = render_node.props.perspective.unwrap_or(800.0);
                Some(blinc_core::Transform3DParams {
                    sin_rx: rx.sin(),
                    cos_rx: rx.cos(),
                    sin_ry: ry.sin(),
                    cos_ry: ry.cos(),
                    perspective_d: d * self.scale_factor,
                })
            } else {
                None
            };
            let config = LayerConfig {
                // A bound node's group is found again by this, since its position and size are
                // local to its parent and equal cards have the same ones.
                id: motion_bindings_ref.map(|_| {
                    blinc_core::LayerId::new(slotmap::Key::data(&node).as_ffi() | BOUND_GROUP_TAG)
                }),
                position: Some(blinc_core::Point::new(bounds.x, bounds.y)),
                size: Some(blinc_core::Size::new(bounds.width, bounds.height)),
                blend_mode: node_blend_mode,
                opacity: motion_opacity,
                depth: false,
                effects: scaled_effects,
                transform_3d,
            };
            group_config = Some(config.clone());
            if cross_stream_group {
                use slotmap::Key as _;
                should_push_layer = if grouped_glass {
                    ctx.push_glass_layer(node.data().as_ffi(), config.clone())
                } else {
                    ctx.push_cross_stream_layer(node.data().as_ffi(), config.clone())
                };
            }
            if !should_push_layer && effective_layer == target_layer {
                ctx.push_layer(config);
                should_push_layer = true;
            }
        }
        // Phase 4b: capture the layer-command index of the push we
        // just made, so the CSS post-walk recording can drop it
        // into `CssAnimPaintMeta`. `apply_css_deltas` patches
        // `LayerConfig.opacity` at this index for opacity
        // animations that took the layered (non-flattened) path.
        // `bg_layer_command_count` returns the count AFTER the
        // push, so the push's own index is `count - 1`.
        let css_anim_layer_push_index = if in_css_subtree && should_push_layer {
            let n = ctx.bg_layer_command_count();
            if n > 0 { Some(n - 1) } else { None }
        } else {
            None
        };
        // Same index, captured for the motion-binding case so
        // `apply_binding_deltas` can patch `LayerConfig.opacity` at
        // the binding's owning node. With the Phase 4a flatten
        // disabled for motion bindings (above), opacity bindings
        // always take the layered path and need this index to
        // animate visibly.
        let motion_binding_layer_push_index = if motion_bindings_ref.is_some() && should_push_layer
        {
            let n = ctx.bg_layer_command_count();
            if n > 0 { Some(n - 1) } else { None }
        } else {
            None
        };
        // Native groups may change the owning batch. Both ends of each range use that owner.
        let composite_bg_start = in_motion_subtree.then(|| ctx.bg_primitive_count());
        let css_anim_bg_start = in_css_subtree.then(|| ctx.bg_primitive_count());

        // Corner shape setup (superellipse per-corner) — MUST be set before draw_shadow
        // so shadows use the same corner_shape as the fill+border SDF.
        //
        // Resolved through the active theme's ShapeTokens so Universal
        // HID variants auto-substitute squircle on rounded corners
        // that pass the threshold check; explicit per-element overrides
        // win, and themes that don't opt in (every existing platform
        // bundle + Catppuccin) keep circular corners via the trait's
        // default off-state.
        // Tolerate an uninitialised ThemeState (snapshot / GPU
        // integration tests render through this path without calling
        // `ThemeState::init_*` first). See basic.rs for the same
        // fall-back rationale.
        let (theme_shape_m, radius_full_m) = match blinc_theme::ThemeState::try_get() {
            Some(theme) => (theme.shape(), theme.radii().radius_full),
            None => (blinc_theme::ShapeTokens::default(), 9999.0),
        };
        let resolved_corner_shape_m = super::helpers::resolve_corner_shape(
            render_node.props.corner_shape,
            render_node.props.border_radius,
            (bounds.width, bounds.height),
            &theme_shape_m,
            radius_full_m,
            render_node.props.keeps_corner_shape(),
        );
        let has_corner_shape =
            !resolved_corner_shape_m.is_round() && render_node.props.notch.is_none();
        if has_corner_shape {
            ctx.set_corner_shape(resolved_corner_shape_m.to_array());
        }

        // Draw shadow BEFORE pushing clip (shadows extend beyond element bounds)
        // This must be done before the clip is applied so shadows aren't clipped
        let rect = Rect::new(0.0, 0.0, bounds.width, bounds.height);
        let radius = render_node.props.border_radius;
        if effective_layer == target_layer {
            // Glass elements have shadows handled by the GPU glass system
            // A notch draws its own, around its outline.
            if !render_node.props.is_glass() && render_node.props.notch.is_none() {
                // Iterate the shadow stack back-to-front so the ambient layer
                // paints first and the tight key-light layer lands on top.
                for shadow in self
                    .resolved_shadows(node, &render_node.props.shadow)
                    .iter()
                    .rev()
                {
                    // When using opacity layer, draw shadow at full opacity (layer handles it)
                    // Otherwise, apply motion opacity to shadow color for fallback
                    let layer = if !has_opacity_layer && motion_opacity < 1.0 {
                        Shadow {
                            color: Color::rgba(
                                shadow.color.r,
                                shadow.color.g,
                                shadow.color.b,
                                shadow.color.a * motion_opacity,
                            ),
                            ..*shadow
                        }
                    } else {
                        *shadow
                    };
                    ctx.draw_shadow(rect, radius, layer);
                }
            }
        }

        // Determine if this element clips its content (overflow:hidden, scroll, or layout animation).
        // The actual clip push is deferred to after border/outline drawing so that the
        // overflow clip doesn't double-AA with the border SDF at the same boundary.
        // Per CSS spec, overflow clips the element's *content* (children), not its decoration
        // (background/border), which are already SDF-constrained to the element bounds.
        let clips_content = render_node.props.clips_content || has_layout_animation;

        // Push clip-path if set on this element
        let has_clip_path = render_node.props.clip_path.is_some();
        if has_clip_path
            && let Some(cs) =
                Self::resolve_clip_path(render_node.props.clip_path.as_ref().unwrap(), &bounds)
        {
            ctx.push_clip(cs);
        }

        // Render if this node matches target layer
        // Debug: see what layers we're checking
        // let is_canvas = matches!(&render_node.element_type, ElementType::Canvas(_));
        // if is_canvas {
        //     let matches = effective_layer == target_layer;
        //     // eprintln!(
        //     //     "render_layer_with_motion: Canvas node {:?}, effective_layer={:?}, target_layer={:?}, matches={}",
        //     //     node, effective_layer, target_layer, matches
        //     // );
        //     // if matches {
        //     //     eprintln!("  >>> Canvas layer MATCHES - will invoke callback");
        //     // }
        // }
        // Set up 3D transform params on the paint context if this element has any.
        // When use_3d_layer is true, 3D CSS rotation is handled by layer compositing
        // (perspective distortion applied to the blit quad), NOT per-primitive.
        let has_3d = render_node.props.rotate_x.is_some()
            || render_node.props.rotate_y.is_some()
            || render_node.props.perspective.is_some()
            || render_node.props.depth.unwrap_or(0.0) > 0.0
            || render_node.props.translate_z.is_some()
            || render_node.props.shape_3d.is_some();

        if has_3d && !use_3d_layer {
            let rx = render_node.props.rotate_x.unwrap_or(0.0).to_radians();
            let ry = render_node.props.rotate_y.unwrap_or(0.0).to_radians();
            let d = render_node.props.perspective.unwrap_or(800.0);
            ctx.set_3d_transform(rx, ry, d);

            let is_3d_group = render_node.props.shape_3d == Some(6.0);
            if render_node.props.depth.unwrap_or(0.0) > 0.0 || is_3d_group {
                ctx.set_3d_shape(
                    render_node.props.shape_3d.unwrap_or(1.0),
                    render_node.props.depth.unwrap_or(0.0),
                    render_node.props.ambient.unwrap_or(0.3),
                    render_node.props.specular.unwrap_or(32.0),
                );
                ctx.set_3d_light(
                    render_node
                        .props
                        .light_direction
                        .unwrap_or([-0.5, -1.0, 0.5]),
                    render_node.props.light_intensity.unwrap_or(0.8),
                );
            }

            if let Some(tz) = render_node.props.translate_z {
                ctx.set_3d_translate_z(tz);
            }
        }

        // CSS filter setup
        let has_filter = render_node.props.filter.is_some();
        if let Some(f) = &render_node.props.filter
            && !f.is_identity()
        {
            ctx.set_css_filter(
                f.grayscale,
                f.invert,
                f.sepia,
                f.hue_rotate,
                f.brightness,
                f.contrast,
                f.saturate,
            );
        }

        // Mask gradient setup (gradient masks are per-primitive, URL masks use LayerEffect)
        let has_mask_gradient = matches!(
            render_node.props.mask_image,
            Some(blinc_core::MaskImage::Gradient(_))
        );
        if let Some(blinc_core::MaskImage::Gradient(ref gradient)) = render_node.props.mask_image {
            let mask_mode_luminance = matches!(
                render_node.props.mask_mode,
                Some(blinc_core::MaskMode::Luminance)
            );
            match gradient {
                blinc_core::Gradient::Linear {
                    start, end, stops, ..
                } => {
                    let (start_alpha, end_alpha) =
                        Self::extract_mask_alphas(stops, mask_mode_luminance);
                    ctx.set_mask_gradient(
                        [start.x, start.y, end.x, end.y],
                        [1.0, start_alpha, end_alpha, 0.0],
                    );
                }
                blinc_core::Gradient::Radial {
                    center,
                    radius,
                    stops,
                    ..
                } => {
                    let (start_alpha, end_alpha) =
                        Self::extract_mask_alphas(stops, mask_mode_luminance);
                    ctx.set_mask_gradient(
                        [center.x, center.y, *radius, 0.0],
                        [2.0, start_alpha, end_alpha, 0.0],
                    );
                }
                blinc_core::Gradient::Conic { center, stops, .. } => {
                    // Treat conic as radial for mask purposes
                    let (start_alpha, end_alpha) =
                        Self::extract_mask_alphas(stops, mask_mode_luminance);
                    ctx.set_mask_gradient(
                        [center.x, center.y, 0.5, 0.0],
                        [2.0, start_alpha, end_alpha, 0.0],
                    );
                }
            }
        }

        // (corner_shape already set above, before draw_shadow)

        // 3D Group composition: collect child shapes into compound SDF
        // MUST happen before fill_rect so the primitive gets the group shape descriptors.
        let is_3d_group = render_node.props.shape_3d == Some(6.0);
        let mut group_3d_children: Vec<LayoutNodeId> = Vec::new();

        if is_3d_group {
            let mut raw_descs: Vec<[f32; 16]> = Vec::new();
            let group_cx = bounds.x + bounds.width * 0.5;
            let group_cy = bounds.y + bounds.height * 0.5;

            for child_id in self.layout_tree.children(node) {
                if let Some(child_node) = self.render_nodes.get(&child_id)
                    && let Some(child_shape) = child_node.props.shape_3d
                    && child_shape > 0.0
                    && child_shape < 6.0
                {
                    group_3d_children.push(child_id);
                    let child_bounds = self.get_render_bounds(child_id, (0.0, 0.0));
                    if let Some(cb) = child_bounds {
                        let ox = cb.x + cb.width * 0.5 - group_cx;
                        let oy = cb.y + cb.height * 0.5 - group_cy;
                        let oz = child_node.props.translate_z.unwrap_or(0.0);
                        let cr = child_node
                            .props
                            .border_radius
                            .top_left
                            .min(child_node.props.depth.unwrap_or(20.0) * 0.5);
                        let child_depth = child_node.props.depth.unwrap_or(20.0);
                        let half_w = cb.width * 0.5;
                        let half_h = cb.height * 0.5;
                        let half_d = child_depth * 0.5;
                        let op_type = child_node.props.op_3d.unwrap_or(0.0);
                        let blend = child_node.props.blend_3d.unwrap_or(0.0);

                        // Get child color for per-shape coloring
                        let color = if let Some(blinc_core::Brush::Solid(c)) =
                            &child_node.props.background
                        {
                            [c.r, c.g, c.b, c.a]
                        } else {
                            [0.8, 0.8, 0.8, 1.0]
                        };

                        // Pack as [offset(4), params(4), half_ext(4), color(4)]
                        raw_descs.push([
                            ox,
                            oy,
                            oz,
                            cr,
                            child_shape,
                            child_depth,
                            op_type,
                            blend,
                            half_w,
                            half_h,
                            half_d,
                            0.0,
                            color[0],
                            color[1],
                            color[2],
                            color[3],
                        ]);
                    }
                }
            }

            if !raw_descs.is_empty() {
                ctx.set_3d_group_raw(&raw_descs);
            }
        }

        if effective_layer == target_layer {
            // Motion opacity is now handled via push_layer when has_opacity_layer=true
            // The opacity layer applies opacity to all content via GPU composition

            // Pre-resolve per-side border widths and color.
            // When all border colors are the same, we merge into a single SDF primitive
            // (fill_rect_with_per_side_border) to avoid AA fringe from overlapping
            // fill + border primitives at rounded/squircle corners.
            let has_per_side_border = render_node.props.border_sides.has_any();
            let per_side_data: Option<([f32; 4], Color, bool)> = if has_per_side_border {
                let sides = &render_node.props.border_sides;
                let uw = render_node.props.border_width;
                let uc = render_node.props.border_color.unwrap_or(Color::TRANSPARENT);
                let top = sides
                    .top
                    .as_ref()
                    .map(|b| (b.width, b.color))
                    .unwrap_or((uw, uc));
                let right = sides
                    .right
                    .as_ref()
                    .map(|b| (b.width, b.color))
                    .unwrap_or((uw, uc));
                let bottom = sides
                    .bottom
                    .as_ref()
                    .map(|b| (b.width, b.color))
                    .unwrap_or((uw, uc));
                let left = sides
                    .left
                    .as_ref()
                    .map(|b| (b.width, b.color))
                    .unwrap_or((uw, uc));
                let widths = [top.0, right.0, bottom.0, left.0];
                let all_same_color = top.1 == right.1 && right.1 == bottom.1 && bottom.1 == left.1;
                let dominant = top.1; // all same when mergeable, otherwise pick first
                Some((widths, dominant, all_same_color))
            } else {
                None
            };
            // Merge per-side borders into the fill SDF when all border colors match.
            // Glass elements need separate foreground borders for compositing.
            // For clips_content elements, children are already clipped to inside the border
            // (inset clip at padding box), so merging is safe — no child can render over it.
            let all_same_per_side = per_side_data.as_ref().map(|d| d.2).unwrap_or(false);
            let merge_per_side = has_per_side_border && all_same_per_side && !is_glass;

            if let Some(glass) = self.glass_of(node, &render_node.props, glass_depth) {
                ctx.fill_rect(rect, radius, Brush::Glass(glass));
            } else if let Some(shape) = &render_node.props.notch {
                let alpha = if !has_opacity_layer && motion_opacity < 1.0 {
                    motion_opacity
                } else {
                    1.0
                };
                let shadows =
                    ctx.bg_primitive_count() + render_node.props.shadow.len().saturating_sub(1);
                let cast = self.resolved_shadows(node, &render_node.props.shadow);
                shape.paint(ctx, rect, &render_node.props, &cast, alpha);
                if effective_layer == RenderLayer::Background
                    && render_node.props.background.is_some()
                {
                    // The fill is the last primitive; the others hold shadows alone.
                    let fill = shadows.min(ctx.bg_primitive_count());
                    self.record_css_background(ctx, node, fill, alpha);
                }
            } else {
                // Shadow already drawn before clip was pushed

                // Merge border into the fill primitive to avoid AA fringe at corners.
                // Only glass needs separate foreground borders (special compositing).
                // For clips_content: children are clipped to inside the border (inset clip),
                // so merging the border with the fill is safe.
                let has_uniform_border = !has_per_side_border
                    && render_node.props.border_width > 0.0
                    && render_node.props.border_color.is_some();
                let merge_border = (has_uniform_border && !is_glass) || merge_per_side;

                let captured_background = if matches!(render_node.element_type, ElementType::Div)
                    && matches!(render_node.props.background, Some(Brush::Image(_)))
                {
                    use slotmap::Key as _;
                    ctx.defer_image(node.data().as_ffi())
                } else {
                    false
                };
                if let Some(ref bg) = render_node.props.background {
                    let background_start = ctx.bg_primitive_count();
                    // When using opacity layer, draw at full opacity (layer handles it)
                    // Otherwise, apply motion opacity to brush for fallback
                    let brush = if captured_background {
                        Brush::Solid(Color::TRANSPARENT)
                    } else if !has_opacity_layer && motion_opacity < 1.0 {
                        super::helpers::apply_opacity_to_brush(bg, motion_opacity)
                    } else {
                        bg.clone()
                    };
                    if merge_per_side {
                        // Per-side border merged with fill for squircle/bevel/scoop support
                        let (widths, mut bc, _) = per_side_data.unwrap();
                        if !has_opacity_layer && motion_opacity < 1.0 {
                            bc.a *= motion_opacity;
                        }
                        ctx.fill_rect_with_per_side_border(rect, radius, brush, widths, bc);
                    } else if merge_border {
                        // Single primitive with fill + border — no AA overlap
                        let bw = render_node.props.border_width;
                        let mut bc = *render_node.props.border_color.as_ref().unwrap();
                        if !has_opacity_layer && motion_opacity < 1.0 {
                            bc.a *= motion_opacity;
                        }
                        ctx.fill_rect_with_per_side_border(
                            rect,
                            radius,
                            brush,
                            [bw, bw, bw, bw],
                            bc,
                        );
                    } else {
                        ctx.fill_rect(rect, radius, brush);
                    }
                    if effective_layer == RenderLayer::Background {
                        let alpha = if !has_opacity_layer && motion_opacity < 1.0 {
                            motion_opacity
                        } else {
                            1.0
                        };
                        self.record_css_background(ctx, node, background_start, alpha);
                    }
                } else if is_3d_group {
                    // 3D group elements need a primitive even without a background —
                    // the shader renders the compound SDF from child shape descriptors.
                    ctx.fill_rect(rect, radius, Brush::Solid(Color::TRANSPARENT));
                } else if merge_per_side {
                    // No background but per-side border with squircle — transparent fill
                    let (widths, mut bc, _) = per_side_data.unwrap();
                    if !has_opacity_layer && motion_opacity < 1.0 {
                        bc.a *= motion_opacity;
                    }
                    ctx.fill_rect_with_per_side_border(
                        rect,
                        radius,
                        Brush::Solid(Color::TRANSPARENT),
                        widths,
                        bc,
                    );
                } else if merge_border {
                    // No background but has uniform border — merge with transparent fill
                    let bw = render_node.props.border_width;
                    let mut bc = *render_node.props.border_color.as_ref().unwrap();
                    if !has_opacity_layer && motion_opacity < 1.0 {
                        bc.a *= motion_opacity;
                    }
                    ctx.fill_rect_with_per_side_border(
                        rect,
                        radius,
                        Brush::Solid(Color::TRANSPARENT),
                        [bw, bw, bw, bw],
                        bc,
                    );
                }
                let inset_alpha = if !has_opacity_layer && motion_opacity < 1.0 {
                    motion_opacity
                } else {
                    1.0
                };
                super::helpers::draw_inset_shadows(
                    ctx,
                    &render_node.props,
                    &self.resolved_shadows(node, &render_node.props.inner_shadow),
                    rect,
                    radius,
                    inset_alpha,
                );
            }

            // Only glass needs foreground borders (special compositing).
            // For clips_content: children are clipped to inside the border by the inset
            // clip pushed later (padding box), so the merged border is never covered.
            let border_in_foreground = is_glass;
            if border_in_foreground {
                ctx.set_foreground_layer(true);
            }

            // Draw borders that weren't merged with the fill.
            // This only runs for per-side borders with different colors (can't merge)
            // or glass foreground borders.
            if has_per_side_border && !merge_per_side {
                if all_same_per_side {
                    // Same color but not merged (glass) — single SDF border primitive
                    let (widths, mut bc, _) = per_side_data.unwrap();
                    if !has_opacity_layer && motion_opacity < 1.0 {
                        bc.a *= motion_opacity;
                    }
                    ctx.fill_rect_with_per_side_border(
                        rect,
                        radius,
                        Brush::Solid(Color::TRANSPARENT),
                        widths,
                        bc,
                    );
                } else {
                    // Different colors per side — group by color, one SDF primitive per group.
                    // Each fill_rect_with_per_side_border call gets proper corner radius
                    // from the shader instead of using rectangular strips with clip.
                    let sides = &render_node.props.border_sides;
                    let uniform_width = render_node.props.border_width;
                    let uniform_color =
                        render_node.props.border_color.unwrap_or(Color::TRANSPARENT);

                    let apply_motion = |color: Color| -> Color {
                        if !has_opacity_layer && motion_opacity < 1.0 {
                            Color::rgba(color.r, color.g, color.b, color.a * motion_opacity)
                        } else {
                            color
                        }
                    };

                    // Resolve each side: (width, color)
                    let side_data: [(f32, Color); 4] = [
                        sides
                            .top
                            .as_ref()
                            .map(|b| (b.width, b.color))
                            .unwrap_or((uniform_width, uniform_color)),
                        sides
                            .right
                            .as_ref()
                            .map(|b| (b.width, b.color))
                            .unwrap_or((uniform_width, uniform_color)),
                        sides
                            .bottom
                            .as_ref()
                            .map(|b| (b.width, b.color))
                            .unwrap_or((uniform_width, uniform_color)),
                        sides
                            .left
                            .as_ref()
                            .map(|b| (b.width, b.color))
                            .unwrap_or((uniform_width, uniform_color)),
                    ];

                    // Group sides by color: collect unique colors and their widths
                    let mut color_groups: Vec<(Color, [f32; 4])> = Vec::with_capacity(4);
                    for (i, &(w, c)) in side_data.iter().enumerate() {
                        if w <= 0.0 {
                            continue;
                        }
                        if let Some(group) = color_groups.iter_mut().find(|(gc, _)| *gc == c) {
                            group.1[i] = w;
                        } else {
                            let mut widths = [0.0f32; 4];
                            widths[i] = w;
                            color_groups.push((c, widths));
                        }
                    }

                    for (color, widths) in color_groups {
                        ctx.fill_rect_with_per_side_border(
                            rect,
                            radius,
                            Brush::Solid(Color::TRANSPARENT),
                            widths,
                            apply_motion(color),
                        );
                    }
                }
            } else if render_node.props.border_width > 0.0 && border_in_foreground {
                // Glass uniform border — rendered in foreground on top of glass compositing
                if let Some(ref border_color) = render_node.props.border_color {
                    let bw = render_node.props.border_width;
                    let mut bc = *border_color;
                    if !has_opacity_layer && motion_opacity < 1.0 {
                        bc.a *= motion_opacity;
                    }
                    ctx.fill_rect_with_per_side_border(
                        rect,
                        radius,
                        Brush::Solid(Color::TRANSPARENT),
                        [bw, bw, bw, bw],
                        bc,
                    );
                }
            }

            // Draw outline outside the border
            if render_node.props.outline_width > 0.0
                && let Some(ref outline_color) = render_node.props.outline_color
            {
                let ow = render_node.props.outline_width;
                let offset = render_node.props.outline_offset;
                let expand = offset + ow / 2.0;
                let outline_rect = Rect::new(
                    -expand,
                    -expand,
                    bounds.width + expand * 2.0,
                    bounds.height + expand * 2.0,
                );
                let outline_radius = CornerRadius {
                    top_left: (radius.top_left + expand).max(0.0),
                    top_right: (radius.top_right + expand).max(0.0),
                    bottom_right: (radius.bottom_right + expand).max(0.0),
                    bottom_left: (radius.bottom_left + expand).max(0.0),
                };
                let stroke = Stroke::new(ow);
                let brush = if !has_opacity_layer && motion_opacity < 1.0 {
                    let mut color = *outline_color;
                    color.a *= motion_opacity;
                    Brush::Solid(color)
                } else {
                    Brush::Solid(*outline_color)
                };
                ctx.stroke_rect(outline_rect, outline_radius, &stroke, brush);
            }

            // Restore foreground layer state after border/outline rendering
            if border_in_foreground {
                ctx.set_foreground_layer(target_layer == RenderLayer::Foreground);
            }

            // Handle canvas elements.
            //
            // Only push a clip if the element explicitly opts into
            // overflow clipping (via `overflow_clip`). Unconditionally
            // clipping to the element's bbox breaks elements like the
            // notch, whose custom render emits primitives whose vertex
            // bounds LEGITIMATELY extend past the layout box (concave
            // corner expansion for the flares, blur expansion for a
            // drop shadow, etc.). Parent clips (e.g. scroll containers)
            // still apply via the clip stack, so honouring the
            // element's own overflow setting is enough.
            if let ElementType::Canvas(canvas_data) = &render_node.element_type
                && let Some(render_fn) = &canvas_data.render_fn
            {
                let should_clip = render_node.props.clips_content;
                if should_clip {
                    let clip_rect = Rect::new(0.0, 0.0, bounds.width, bounds.height);
                    ctx.push_clip(ClipShape::rect(clip_rect));
                }

                // The current transform already positions the canvas origin.
                let canvas_bounds = crate::canvas::CanvasBounds {
                    x: 0.0,
                    y: 0.0,
                    width: bounds.width,
                    height: bounds.height,
                };

                // Independent replay restores this paint state, including
                // the canvas's own clip and its ancestor clips.
                let saved_affine = ctx.current_affine_elements();
                let saved_opacity = ctx.current_opacity();
                let saved_z_layer = ctx.z_layer();
                let saved_ancestor_clip = ctx.current_clip_aabb();
                let canvas_start = ctx.bg_primitive_count();
                let canvas_aux_start = ctx.bg_aux_len();
                let skip_drawing_flag = self.skip_canvas_drawing.get();

                // Retained callbacks paint with their owning group or batch.
                // Independent callbacks defer to overlay replay when requested.
                // A canvas something later in the tree is drawn over also paints with its
                // batch, in order: the independent replay comes after everything cached.
                // On rows, in a scroll container, under a bound node or in an overlay, the canvas
                // paints into the dynamic batch, and each frame replays it there at the pose it
                // was painted at, which the rows move. The replay goes where the canvas was
                // painted, so what the tree draws over it stays over it.
                let rows_canvas = !canvas_data.is_static
                    && self.scroll_rows.get()
                    && (ctx.motion_node_ordinal() != 0 || ctx.in_overlay_subtree())
                    && ctx.bg_batch_is_dynamic()
                    && !ctx.bg_batch_is_composite()
                    && !self.canvas_is_unsplicable(node);
                let retained_canvas = !canvas_data.is_static
                    && !rows_canvas
                    && (!ctx.can_promote_composite_layer()
                        || ctx.bg_batch_is_dynamic()
                        || ctx.bg_batch_is_composite()
                        || self.later_content_overlaps(node));
                if retained_canvas {
                    self.had_retained_canvas_painted.set(true);
                    self.retained_canvas_redraws
                        .borrow_mut()
                        .push(canvas_data.redraw_while.clone());
                }
                let skip_drawing =
                    skip_drawing_flag && !canvas_data.is_static && !retained_canvas && !rows_canvas;
                if !skip_drawing {
                    render_fn(ctx, canvas_bounds);
                }

                let canvas_end = ctx.bg_primitive_count();
                let canvas_aux_end = ctx.bg_aux_len();

                if should_clip {
                    ctx.pop_clip();
                }

                // Record independent callbacks only on their matching pass,
                // including image-only and empty draws that can change later.
                let layer_matches = effective_layer == target_layer;
                let is_static_canvas = canvas_data.is_static;
                if layer_matches && rows_canvas {
                    self.rows_canvas_paint_records.borrow_mut().insert(
                        node,
                        super::super::CanvasPaintRecord {
                            visit_seq: 0,
                            primitive_range: canvas_start..canvas_end,
                            aux_range: canvas_aux_start..canvas_aux_end,
                            affine: saved_affine,
                            bounds_wh: (bounds.width, bounds.height),
                            render_fn: render_fn.clone(),
                            clips_content: should_clip,
                            ancestor_clip_aabb: saved_ancestor_clip,
                            z_layer: saved_z_layer,
                            opacity: saved_opacity,
                            in_overlay_subtree: false,
                            redraw_while: canvas_data.redraw_while.clone(),
                        },
                    );
                } else if layer_matches && !is_static_canvas && !retained_canvas {
                    // Overlay callbacks follow their host's dynamic content.
                    let nested_overlay = ctx.in_overlay_subtree();
                    let visit_seq = self.canvas_paint_records.borrow().len()
                        + self.overlay_canvas_paint_records.borrow().len();
                    let record = super::super::CanvasPaintRecord {
                        visit_seq,
                        primitive_range: canvas_start..canvas_end,
                        aux_range: canvas_aux_start..canvas_aux_end,
                        affine: saved_affine,
                        bounds_wh: (bounds.width, bounds.height),
                        render_fn: render_fn.clone(),
                        clips_content: should_clip,
                        ancestor_clip_aabb: saved_ancestor_clip,
                        z_layer: saved_z_layer,
                        opacity: saved_opacity,
                        in_overlay_subtree: nested_overlay,
                        redraw_while: canvas_data.redraw_while.clone(),
                    };
                    if nested_overlay {
                        self.overlay_canvas_paint_records
                            .borrow_mut()
                            .insert(node, record);
                    } else {
                        self.canvas_paint_records.borrow_mut().insert(node, record);
                    }

                    // Keep the independent region and replay record aligned.
                    let region_screen_aabb = Self::affine_screen_aabb(
                        &saved_affine,
                        bounds.width,
                        bounds.height,
                        self.scale_factor,
                    );
                    let region_clip_aabb = saved_ancestor_clip;
                    let visit_seq = self.dynamic_regions.borrow().len() as u32;
                    self.record_dynamic_region(
                        node,
                        super::super::DynamicRegion {
                            root: node,
                            screen_aabb: region_screen_aabb,
                            ambient: super::super::AmbientPaintState {
                                affine: saved_affine,
                                opacity: saved_opacity,
                                clip_aabb: region_clip_aabb,
                                z_layer: saved_z_layer,
                                in_overlay_subtree: nested_overlay,
                            },
                            kind: super::super::DynamicKind::Canvas {
                                render_fn: render_fn.clone(),
                                clips_content: should_clip,
                                bounds_wh: (bounds.width, bounds.height),
                            },
                            visit_seq,
                        },
                    );
                }
            }
        }

        if effective_layer == target_layer
            && matches!(
                render_node.element_type,
                ElementType::Text(_) | ElementType::StyledText(_)
            )
        {
            use slotmap::Key as _;
            ctx.defer_text(node.data().as_ffi());
        }
        if effective_layer == target_layer
            && matches!(render_node.element_type, ElementType::Svg(_))
        {
            use slotmap::Key as _;
            ctx.defer_svg(node.data().as_ffi());
        }

        if effective_layer == target_layer
            && matches!(render_node.element_type, ElementType::Image(_))
        {
            use slotmap::Key as _;
            ctx.defer_image(node.data().as_ffi());
        }

        // Clear corner shape before rendering children — corner-shape is NOT inherited.
        // It only affects the current node's own fill_rect/stroke_rect primitives.
        // Without this, a parent's corner-shape (e.g. squircle on .chat-card) would
        // leak into all descendant nodes that don't set their own corner-shape.
        if has_corner_shape {
            ctx.clear_corner_shape();
        }

        // Determine if this element has a border (needed for clip decisions below).
        let has_border =
            render_node.props.border_width > 0.0 || render_node.props.border_sides.has_any();

        // The node's box is done: what follows is under it.
        if box_ordinal.is_some()
            && let Some(&ordinal) = self.binding_ordinals.borrow().get(&node)
        {
            ctx.set_motion_node_ordinal(ordinal);
        }

        // Below a node whose height rows change, nothing is cut here: the rows cut it.
        let uncut = self.visual_clip_extension(node);

        // Push overflow clip for children. This is deferred from before the render block
        // so that the border/outline SDF doesn't get double-AA'd by an overlapping clip.
        // Background and borders are SDF-constrained; only children need the overflow clip.
        //
        // When there IS a border, skip the outer rounded clip entirely: the inset clip
        // (padding box) already prevents children from overflowing, and a rounded clip
        // at the same boundary as the border SDF creates visible AA doubling at corners.
        let push_outer_clip = clips_content && !has_border;
        // The radius of the corners of the clip this node puts on its content.
        let mut clip_corner = 0.0;
        if push_outer_clip {
            // Set overflow fade before pushing clip — fade distances consumed by push_clip
            if !render_node.props.overflow_fade.is_none() {
                ctx.set_overflow_fade(render_node.props.overflow_fade.to_array());
            }
            let clip_rect = Rect::new(0.0, 0.0, bounds.width, bounds.height + uncut);
            let clip_shape = if radius.is_uniform() && radius.top_left > 0.0 {
                clip_corner = radius.top_left;
                ClipShape::rounded_rect(clip_rect, radius)
            } else {
                ClipShape::rect(clip_rect)
            };
            ctx.push_clip(clip_shape);
        }

        // Push inset clip for children if this element has borders.
        // This prevents children (including their shadows) from rendering
        // over the parent's border stroke.  The clip is at the padding box
        // (inside border, but padding area is still visible) per CSS spec.
        //
        // IMPORTANT: This clip must be pushed BEFORE the scroll transform so it
        // stays fixed in the element's viewport space.  If pushed after the
        // scroll transform the clip would drift with the scrolled content.
        let push_children_clip = clips_content && has_border;
        if push_children_clip {
            // Set overflow fade before pushing clip (when outer clip was skipped)
            if !push_outer_clip && !render_node.props.overflow_fade.is_none() {
                ctx.set_overflow_fade(render_node.props.overflow_fade.to_array());
            }
            // Calculate border insets from either uniform border or per-side borders
            let sides = &render_node.props.border_sides;
            let uniform_border = render_node.props.border_width;

            let border_left = sides
                .left
                .as_ref()
                .map(|b| b.width)
                .unwrap_or(uniform_border);
            let border_right = sides
                .right
                .as_ref()
                .map(|b| b.width)
                .unwrap_or(uniform_border);
            let border_top = sides
                .top
                .as_ref()
                .map(|b| b.width)
                .unwrap_or(uniform_border);
            let border_bottom = sides
                .bottom
                .as_ref()
                .map(|b| b.width)
                .unwrap_or(uniform_border);

            let clip_rect = Rect::new(
                border_left,
                border_top,
                (bounds.width - border_left - border_right).max(0.0),
                (bounds.height - border_top - border_bottom).max(0.0) + uncut,
            );

            // Adjust corner radius for border inset
            let radius = render_node.props.border_radius;
            let max_inset = border_left
                .max(border_right)
                .max(border_top)
                .max(border_bottom);
            let inset_radius = if radius.is_uniform() && radius.top_left > max_inset {
                CornerRadius::uniform((radius.top_left - max_inset).max(0.0))
            } else {
                CornerRadius::default()
            };

            clip_corner = inset_radius.top_left;
            let clip_shape = if inset_radius.top_left > 0.0 {
                // Use the resolved shape so the overflow:clip on a
                // squircle / scoop / bevel parent follows the same
                // curve as the parent's fill.
                ClipShape::rounded_rect_shaped(clip_rect, inset_radius, resolved_corner_shape_m)
            } else {
                ClipShape::rect(clip_rect)
            };
            ctx.push_clip(clip_shape);
        }

        // Where the clip of a node that changes height ends below, and the radius of its
        // corners there, in device pixels.
        let visual_edge = box_ordinal.and_then(|_| {
            let inset = if push_children_clip {
                let props = &render_node.props;
                props
                    .border_sides
                    .bottom
                    .as_ref()
                    .map_or(props.border_width, |side| side.width)
            } else {
                0.0
            };
            match ctx.current_transform() {
                Transform::Affine2D(a) => Some((
                    a.transform_point(Point::new(0.0, bounds.height - inset)).y,
                    clip_corner * a.elements[3].abs(),
                )),
                Transform::Mat4(_) => None,
            }
        });

        // Apply scroll offset (AFTER children inset clip so clip stays fixed)
        let scroll_offset = self.get_scroll_offset(node);
        let has_scroll = scroll_offset.0.abs() > 0.001 || scroll_offset.1.abs() > 0.001;
        let node_is_scroll = self.scroll_physics.contains_key(&node);
        if node_is_scroll {
            self.record_scroll_painted(node, scroll_offset);
        }
        // A container whose content is painted once into the dynamic batch, at the offset it has
        // now, and moved by a row as it scrolls. The viewport clip is already in force here and
        // stays: it is what a clip on the content equals.
        let scroll_rows = (node_is_scroll
            && self.scroll_rows.get()
            && motion_bindings_ref.is_none()
            && !ctx.bg_batch_is_dynamic()
            && !ctx.bg_batch_is_composite()
            && self.scroll_content_qualifies(node)
            && self.scroll_moved_recently(node)
            // Visual rows do not nest with scroll rows.
            && !self.nests_visual_animation(node))
        .then(|| {
            // The window of content painted reaches about as far past the viewport as the viewport
            // is long, further on the side the container is scrolling towards; a container that
            // does not cull paints all of it.
            let overscan = if self.viewport_cull_scrolls.contains(&node) {
                self.scroll_window(
                    node,
                    scroll_offset,
                    super::super::cull::CULL_OVERSCAN.max(bounds.width.max(bounds.height)),
                )
            } else {
                super::super::Reach::uniform(f32::INFINITY)
            };
            ctx.push_motion_subtree();
            let ordinal = {
                let mut ordinals = self.binding_ordinals.borrow_mut();
                let next = ordinals.values().copied().max().unwrap_or(0) + 1;
                *ordinals.entry(node).or_insert(next)
            };
            let previous_ordinal = ctx.set_motion_node_ordinal(ordinal);
            let start = ctx.bg_primitive_count();
            let ambient_clip = ctx.current_row_clip_aabb();
            let ambient_path = ctx.current_path_clip();
            // Clips the content pushes move with it while the viewport stays.
            let row_clips = ctx.begin_row_clips();
            let previous_overscan = self.set_cull_overscan(overscan);
            self.scroll_rows_depth.set(self.scroll_rows_depth.get() + 1);
            (
                start,
                previous_ordinal,
                (ambient_clip, ambient_path, row_clips),
                previous_overscan,
                overscan,
            )
        });
        if has_scroll {
            ctx.push_transform(Transform::translate(scroll_offset.0, scroll_offset.1));
        }

        // Only the matching pass represents this opacity with group commands.
        // Other passes retain the inherited fallback for independently drawn content.
        let child_inherited_opacity = if should_push_layer {
            1.0
        } else {
            motion_opacity
        };

        // Compute new cumulative scroll for children
        // Reset cumulative scroll when entering a scroll container.
        // Sticky/fixed positioning is relative to the nearest scroll ancestor, not all ancestors.
        let is_scroll_container = self.scroll_physics.contains_key(&node);
        let new_cumulative_scroll = if is_scroll_container {
            (scroll_offset.0, scroll_offset.1)
        } else {
            (
                cumulative_scroll.0 + scroll_offset.0,
                cumulative_scroll.1 + scroll_offset.1,
            )
        };

        // Viewport culling: when this node opted in (`scroll().viewport_cull(true)`),
        // the cull rect is where it sits on screen: its absolute layout
        // bounds moved by its ancestors' scroll. Each child is tested at its
        // absolute bounds moved by every scroll above it, this node's
        // included, so both sides are in screen space however the scrolls
        // nest.
        let prev_paint_scroll = self.paint_scroll.get();
        let child_paint_scroll = (
            prev_paint_scroll.0 + scroll_offset.0,
            prev_paint_scroll.1 + scroll_offset.1,
        );
        let prev_cull_viewport = self.cull_viewport.get();
        let entered_cull = self.viewport_cull_scrolls.contains(&node);
        if entered_cull && let Some(abs) = self.layout_tree.get_absolute_bounds(node) {
            self.cull_viewport.set(Some((
                abs.x + prev_paint_scroll.0,
                abs.y + prev_paint_scroll.1,
                abs.width,
                abs.height,
            )));
        }
        // Below a node that moves its content, layout bounds are not where things draw.
        let leaves_cull =
            !entered_cull && prev_cull_viewport.is_some() && self.moves_its_content(node);
        if leaves_cull {
            self.cull_viewport.set(None);
        }
        // A clip with no area shows nothing beneath it (a closed collapsible, say).
        let clip_is_empty = clips_content && (bounds.width <= 0.0 || bounds.height <= 0.0);
        // Viewport cull: only the children that, with everything under them, draw inside the
        // nearest culling scroll container's on-screen rect.
        let children = if clip_is_empty {
            Vec::new()
        } else if let Some((cx, cy, cw, ch)) = self.cull_viewport.get() {
            self.visible_children(node, child_paint_scroll, [cx, cy, cw, ch])
        } else {
            self.layout_tree.children(node)
        };

        for child_id in children {
            // Skip 3D children of a group node — they're composed into the group SDF
            if is_3d_group && group_3d_children.contains(&child_id) {
                continue;
            }

            let child_render = self.render_nodes.get(&child_id);
            let child_is_fixed = child_render.map(|n| n.props.is_fixed).unwrap_or(false);
            let child_is_sticky = child_render.map(|n| n.props.is_sticky).unwrap_or(false);

            // Fixed: push counter-scroll to cancel ALL accumulated scroll
            let has_fixed_counter = child_is_fixed
                && (new_cumulative_scroll.0.abs() > 0.001 || new_cumulative_scroll.1.abs() > 0.001);
            if has_fixed_counter {
                ctx.push_transform(Transform::translate(
                    -new_cumulative_scroll.0,
                    -new_cumulative_scroll.1,
                ));
            }

            // Sticky: compute corrective offset when element would scroll past threshold
            let mut has_sticky_correction = false;
            if child_is_sticky
                && let Some(threshold) = child_render.and_then(|n| n.props.sticky_top)
                && let Some(cb) = self.get_render_bounds(child_id, (0.0, 0.0))
            {
                // cb.y = element's layout y relative to parent
                // new_cumulative_scroll.1 = total scroll from ALL ancestors
                let visual_y = cb.y + new_cumulative_scroll.1;
                if visual_y < threshold {
                    let correction = threshold - visual_y;
                    ctx.push_transform(Transform::translate(0.0, correction));
                    has_sticky_correction = true;
                }
            }

            let child_cumulative = if child_is_fixed {
                (0.0, 0.0) // Fixed cancels all accumulated scroll
            } else {
                new_cumulative_scroll
            };
            self.paint_scroll.set(if child_is_fixed {
                (0.0, 0.0)
            } else {
                child_paint_scroll
            });

            self.render_layer_with_motion(
                ctx,
                child_id,
                (0.0, 0.0),
                target_layer,
                children_glass_depth,
                children_inside_foreground,
                render_state,
                child_inherited_opacity,
                child_cumulative,
            );

            // Pop sticky correction
            if has_sticky_correction {
                ctx.pop_transform();
            }
            // Pop fixed counter-scroll
            if has_fixed_counter {
                ctx.pop_transform();
            }
        }

        // Restore the parent scope's cull viewport and scroll now that
        // this subtree is fully rendered. Pairs with the `set`s above.
        self.paint_scroll.set(prev_paint_scroll);
        if entered_cull || leaves_cull {
            self.cull_viewport.set(prev_cull_viewport);
        }

        // Pop scroll transform (reverse of push order: scroll was pushed after children clip)
        if has_scroll {
            ctx.pop_transform();
        }

        // The content of a container on rows is painted: record it as a binding whose pose is
        // its scroll offset.
        let scroll_on_rows = scroll_rows.is_some();
        if let Some((
            start,
            previous_ordinal,
            (ambient_clip, ambient_path, row_clips),
            previous_overscan,
            overscan,
        )) = scroll_rows
        {
            ctx.end_row_clips(row_clips);
            let end = ctx.bg_primitive_count();
            if effective_layer == target_layer {
                let margin = self.record_scroll_row_node(node, scroll_offset, overscan);
                self.composite_bindings.borrow_mut().insert(
                    node,
                    super::super::CompositeBindingMeta {
                        dynamic_batch: true,
                        primitive_range: start..end,
                        last_translate: scroll_offset,
                        last_scale: (1.0, 1.0),
                        last_rotation_rad: 0.0,
                        last_opacity: 1.0,
                        layer_push_index: None,
                        layer_config: None,
                        centre: (0.0, 0.0),
                        ambient_clip,
                        ambient_path,
                        scroll_margin: Some(margin),
                        visual: None,
                        last_screen_aabb: None,
                    },
                );
            }
            ctx.pop_motion_subtree();
            ctx.set_motion_node_ordinal(previous_ordinal);
            self.set_cull_overscan(previous_overscan);
            self.scroll_rows_depth
                .set(self.scroll_rows_depth.get().saturating_sub(1));
        }

        // Render scrollbar overlay if this is a scroll container
        // Scrollbar is rendered after scroll transform is popped (in viewport space)
        // but before children inset clip is popped (clipped within content area).
        // The renderer draws the scrollbar of a container on rows, from its physics, each frame.
        if effective_layer == target_layer
            && !scroll_on_rows
            && let Some(physics) = self.scroll_physics.get(&node)
            && let Ok(p) = physics.try_lock()
        {
            let info = p.scrollbar_render_info();
            drop(p);
            let raised_inside = self.z_raises.get() != z_raises_before;
            if (raised_inside || !self.hold_scrollbar(&*ctx, node, (bounds.width, bounds.height)))
                && info.opacity > 0.01
            {
                self.render_scrollbar(ctx, bounds.width, bounds.height, &info);
            }
        }

        // Compositor-path metadata. If this node had an active motion
        // binding when we entered, capture the primitive range its
        // subtree contributed plus the motion values that landed in
        // those primitives. The Phase-4 fast path reads this map to
        // patch `bounds.xy` (translate), `local_affine` + bounds-around-
        // centre (scale / rotation), and `color.a` (opacity) without
        // re-walking the tree on every spring step.
        //
        // Values read here MUST match what got composed into the
        // emitted primitives:
        //  - `node_motion_translate` already combines RenderState +
        //    binding translate; that's exactly the (tx, ty) that
        //    `push_transform` shifted children by.
        //  - `node_motion_opacity` includes the binding's opacity and
        //    the element's own opacity, multiplied. The fast path
        //    delta-applies the *ratio* `new/last` so this captures the
        //    full multiplier.
        //  - Scale / rotation come from `motion_values.resolved_scale`
        //    and the binding's rotation getter. Captured even when 1.0
        //    / 0.0 so the fast path can transition out of an animation
        //    cleanly.
        //  - Centre is the absolute (post-parent-offset) midpoint of
        //    the element, in DPI-pre-scale logical pixels. The
        //    consumer scales by the renderer's DPI factor.
        // Only record on the pass that actually emits the node's
        // primitives — i.e. the pass whose `target_layer` matches
        // the node's `effective_layer`. The walker is invoked three
        // times per frame (Background / Glass / Foreground); on the
        // two non-matching passes the subtree walks but emits
        // nothing, so the captured `(start..end)` would be an empty
        // range. Without this guard, the BG pass's correct range
        // gets clobbered by Glass / Foreground's empty range when
        // `insert` overwrites — the fast path then iterates zero
        // primitives, patches nothing, and the bar appears frozen.
        if motion_bindings_ref.is_some()
            && effective_layer == target_layer
            && !ctx.bg_batch_is_composite()
        {
            self.painted_unpromoted_binding.set(true);
        }
        if let Some(start) = composite_bg_start.filter(|_| effective_layer == target_layer) {
            let end = ctx.bg_primitive_count();
            // Retained foreground bindings have no background range, but their
            // baseline still invalidates cached foreground content on updates.
            let retained_foreground = effective_layer == RenderLayer::Foreground
                && motion_bindings_ref.is_some()
                && !ctx.bg_batch_is_dynamic()
                && !ctx.bg_batch_is_composite();
            // A node that paints nothing of its own but moves text still needs a record when the
            // GPU node table moves it, which is when motion is not baked to textures.
            let moves_text_only = end == start
                && !self.motion_promotion.get()
                && motion_bindings_ref.is_some()
                && ctx.bg_batch_is_dynamic()
                && !ctx.bg_batch_is_composite();
            // A bound node painted into the static batch with nothing of its own in the range, a
            // group whose content is captured, still has to be seen to move, or nothing repaints
            // it while the rows move the other nodes.
            let static_bound = motion_bindings_ref.is_some()
                && !ctx.bg_batch_is_dynamic()
                && !ctx.bg_batch_is_composite();
            if end > start || retained_foreground || moves_text_only || static_bound {
                let (binding_tx, binding_ty) = motion_bindings_ref
                    .map(|b| {
                        let tx = b
                            .translate_x
                            .as_ref()
                            .and_then(|v| v.lock().ok().map(|g| g.get()))
                            .unwrap_or(0.0);
                        let ty = b
                            .translate_y
                            .as_ref()
                            .and_then(|v| v.lock().ok().map(|g| g.get()))
                            .unwrap_or(0.0);
                        (tx, ty)
                    })
                    .unwrap_or((0.0, 0.0));
                let (state_tx, state_ty) = motion_values
                    .map(|m| m.resolved_translate())
                    .unwrap_or((0.0, 0.0));
                let property_translate = self.property_row_translation(node).unwrap_or((0.0, 0.0));
                let last_translate = (
                    state_tx + binding_tx + property_translate.0,
                    state_ty + binding_ty + property_translate.1,
                );
                let (state_sx, state_sy) = motion_values
                    .map(|m| m.resolved_scale())
                    .unwrap_or((1.0, 1.0));
                let binding_scale_xy = motion_bindings_ref
                    .map(|b| {
                        let s = b
                            .scale
                            .as_ref()
                            .and_then(|v| v.lock().ok().map(|g| g.get()))
                            .unwrap_or(1.0);
                        let sx = b
                            .scale_x
                            .as_ref()
                            .and_then(|v| v.lock().ok().map(|g| g.get()))
                            .unwrap_or(1.0);
                        let sy = b
                            .scale_y
                            .as_ref()
                            .and_then(|v| v.lock().ok().map(|g| g.get()))
                            .unwrap_or(1.0);
                        (sx * s, sy * s)
                    })
                    .unwrap_or((1.0, 1.0));
                let last_scale = (state_sx * binding_scale_xy.0, state_sy * binding_scale_xy.1);
                // Use the same `get_rotation()` accessor the walker
                // and fast path both consume, so timeline-driven
                // rotations (spinners) get a non-zero baseline here
                // instead of falling back to 0 and producing a
                // spurious "180° jump" on the next fast-path frame.
                let last_rotation_rad = motion_bindings_ref
                    .and_then(|b| b.get_rotation())
                    .map(|deg| deg.to_radians())
                    .unwrap_or(0.0);
                let last_opacity = node_motion_opacity;
                // The pivot, `centre`, MUST be in absolute logical-pixel
                // coords (the consumer in `apply_binding_deltas` multiplies by DPI
                // to get a physical-pixel pivot for rotating primitive
                // centres). For a binding with no ancestor motion
                // bindings, `get_absolute_bounds(node).centre +
                // cumulative_scroll` is the right value. For a binding
                // whose subtree sits inside another motion binding's
                // translate (cn::slider's halo nested under the
                // thumb's `motion().translate_x`), the primitives are
                // baked at `layout + ancestor_translate`, but the
                // layout-bounds centre doesn't know about
                // `ancestor_translate`. Scaling around a centre that
                // lags the primitives by `ancestor_translate` produces
                // a positional error of `ancestor_translate ×
                // (new_scale - 1)`.
                //
                // Fix: apply the current transform stack — which
                // already includes every ancestor's position translate,
                // motion translate, motion binding translate, and any
                // scroll — to the pivot in the node's own box. The result
                // is the world-space pivot at bake time. Subsequent
                // ancestor-translate changes are handled by the
                // `inherited_shifts` pre-pass in `apply_binding_deltas`,
                // which advances `meta.centre` by the per-frame
                // ancestor delta to keep it tracking world space.
                //
                // The binding's own scale and rotation about the same
                // point leave it fixed (`T(c)*S*T(-c)` fixes `c`).
                // `meta.centre` is stored in LOGICAL pixels — the
                // patcher (`apply_binding_deltas`) multiplies by the
                // DPI scale factor when it needs physical-pixel pivot
                // for rotating / scaling primitive centres.
                //
                // `ctx.current_transform()` returns a composite that
                // includes the DPI scale push made at the top of
                // `render_layer_with_motion` (line ~98), so the raw
                // `transform_point` result is in PHYSICAL pixels. Divide
                // by `scale_factor` to recover logical-pixel world
                // coords. The DPI scale is uniform and only present at
                // the bottom of the stack, so this divides out cleanly
                // regardless of any rotation / scale / translate the
                // node or its ancestors have layered on top.
                //
                // For the no-ancestor-motion case this matches the
                // legacy `get_absolute_bounds + cumulative_scroll`
                // formula bit-for-bit (both compute logical world
                // centre of the node). For nested-motion subtrees —
                // cn::slider's halo under the thumb's outer translate
                // — it correctly includes the ancestor translate that
                // `get_absolute_bounds` doesn't know about.
                let centre = {
                    let scale_factor = self.scale_factor.max(f32::EPSILON);
                    match &binding_pivot {
                        Transform::Affine2D(a) => {
                            let p = a.transform_point(Point::new(pivot.0, pivot.1));
                            (p.x / scale_factor, p.y / scale_factor)
                        }
                        // 3D path — no current consumer hits this for
                        // a 2D-bound motion node; fall back to the
                        // legacy layout-bounds calculation so the
                        // existing 3D spinner / card flip workflows
                        // keep their previous (correct-for-them)
                        // behaviour.
                        Transform::Mat4(_) => self
                            .layout_tree
                            .get_absolute_bounds(node)
                            .map(|abs| {
                                (
                                    abs.x + abs.width / 2.0 + cumulative_scroll.0,
                                    abs.y + abs.height / 2.0 + cumulative_scroll.1,
                                )
                            })
                            .unwrap_or((
                                bounds.x + bounds.width / 2.0,
                                bounds.y + bounds.height / 2.0,
                            )),
                    }
                };
                let last_screen_aabb = ctx.bg_primitive_aabb(start, end);
                // CSS-only nodes (no `MotionBindings`) reach this block
                // because they pushed `motion_subtree` to route their
                // primitives into the dynamic batch, but they have no
                // motion state for `apply_binding_deltas` to patch.
                // Skip `composite_bindings` for them — the fast-path
                // delta patcher would read default translate/scale/
                // rotation/opacity and corrupt the cached primitives
                // on every frame. The Compositor v2 dynamic-regions
                // path below still records them so they're visible to
                // the per-region dispatch.
                //
                // Also skip for P4.3 motion-subtree candidates: their
                // primitives were routed to a per-node SCRATCH batch
                // (not `cached_dynamic_batch`), so the `start..end`
                // range above indexes into scratch — not the dynamic
                // batch that `apply_binding_deltas` patches. Without
                // this gate the fast-path patcher walks scratch-range
                // indices against `cached_dynamic_batch`, corrupting
                // unrelated motion-bound primitives at those indices.
                // The symptom (cn::switch Dark mode distortion when
                // Notifications is toggled): Notifications becomes a
                // P4.3 candidate, scratch indices `[0..1]` get
                // recorded as Notifications' `primitive_range`,
                // `apply_binding_deltas` patches `cached_dynamic_batch[0..1]`
                // every fast-paint frame with deltas computed from
                // Notifications' spring — and those indices happen to
                // be Dark mode's `on_layer` / thumb primitives in the
                // dynamic batch, so Dark mode visibly drifts. P4.3's
                // bake-and-blit overlay handles motion updates for
                // candidates instead.
                if motion_bindings_ref.is_some() && !ctx.bg_batch_is_composite() {
                    self.composite_bindings.borrow_mut().insert(
                        node,
                        super::super::CompositeBindingMeta {
                            dynamic_batch: ctx.bg_batch_is_dynamic(),
                            primitive_range: start..end,
                            last_translate,
                            last_scale,
                            last_rotation_rad,
                            last_opacity,
                            layer_push_index: motion_binding_layer_push_index,
                            layer_config: motion_binding_layer_push_index.and(group_config.clone()),
                            centre,
                            ambient_clip,
                            ambient_path,
                            scroll_margin: None,
                            visual: visual_row.map(|painted| VisualBinding {
                                painted,
                                edge: visual_edge.map(|(edge, _)| edge),
                                radius: visual_edge.map_or(0.0, |(_, radius)| radius),
                                ambient_radius,
                                box_ordinal,
                            }),
                            last_screen_aabb,
                        },
                    );
                }

                // Compositor v2 parallel-populate for motion-bound
                // subtrees. Gated on the node's status being
                // `Animating(Motion)` or `Animating(Css)` — settled
                // bindings (no recent oscillation) sit in the static
                // cache; only bindings that the status computation
                // flagged as in-flight (or in hysteresis cooldown)
                // get a region. The legacy `composite_bindings`
                // entry above stays in place either way because the
                // fast-path delta-patcher needs the primitive range
                // for any bound node (settled or not).
                let status = self.current_animation_status.borrow().get(&node).copied();
                let kind_match = match status {
                    Some(super::super::AnimationStatus::Animating(
                        super::super::AnimatedKind::Motion,
                    )) => Some(super::super::DynamicKind::MotionSubtree),
                    Some(super::super::AnimationStatus::Animating(
                        super::super::AnimatedKind::Css,
                    )) => Some(super::super::DynamicKind::CssAnimated {
                        // Sentinel — this code path only fires for
                        // nodes that ALSO have motion bindings
                        // (v2_motion_ambient is Some), and motion
                        // takes precedence over Css in
                        // `compute_animation_status`, so in practice
                        // this arm is unreachable. The composited-
                        // layer path populates real `natural_size`
                        // values from a separate insertion site in
                        // the CSS bracket below.
                        natural_size: (0, 0),
                        ambient_clip: None,
                    }),
                    _ => None,
                };
                if end > start
                    && let (Some(kind), Some((amb_affine, amb_opacity, amb_clip, amb_z))) =
                        (kind_match, v2_motion_ambient)
                {
                    let region_screen_aabb = Self::affine_screen_aabb(
                        &amb_affine,
                        // Bounds at this point are in parent-local
                        // coords; the parent's offset is baked into
                        // `amb_affine` already, so we transform
                        // (bounds.x, bounds.y, w, h) — NOT (0, 0,
                        // w, h) — through the parent affine.
                        // `affine_screen_aabb` takes the local-space
                        // box and the parent transform; pass bounds
                        // with origin (bounds.x, bounds.y) baked in
                        // by translating the affine first.
                        bounds.width,
                        bounds.height,
                        self.scale_factor,
                    );
                    // Shift the AABB by the node's parent-relative
                    // offset (bounds.x / bounds.y), scaled by DPI,
                    // so the captured region matches the node's
                    // actual on-screen position.
                    let dpi = self.scale_factor.max(1.0);
                    let offset_x = bounds.x * dpi;
                    let offset_y = bounds.y * dpi;
                    let shifted_aabb = [
                        region_screen_aabb[0] + offset_x,
                        region_screen_aabb[1] + offset_y,
                        region_screen_aabb[2] + offset_x,
                        region_screen_aabb[3] + offset_y,
                    ];
                    let visit_seq = self.dynamic_regions.borrow().len() as u32;
                    self.record_dynamic_region(
                        node,
                        super::super::DynamicRegion {
                            root: node,
                            screen_aabb: shifted_aabb,
                            ambient: super::super::AmbientPaintState {
                                affine: amb_affine,
                                opacity: amb_opacity,
                                clip_aabb: amb_clip,
                                z_layer: amb_z,
                                in_overlay_subtree: ctx.in_overlay_subtree(),
                            },
                            kind,
                            visit_seq,
                        },
                    );
                }
            }
        }

        // Phase 4b: CSS-animated paint record. Same `effective_layer
        // == target_layer` gate as the `composite_bindings` block
        // above — only the pass that actually emits this node's
        // primitives gets to record, otherwise the BG-pass entry
        // would be clobbered by Glass / Foreground's empty range.
        // `apply_css_deltas` reads this map to patch the cached
        // batch from current `css_anim_store` values.
        //
        // First cut populates the fields the walker has easy access
        // to here (opacity from `node_motion_opacity`, colours /
        // corner radius / border / shadow / filter / 3D rotations
        // from `render_node.props`). The transform-decomposition
        // fields (`last_translate` / `last_scale` /
        // `last_rotation_rad`) default to identity; Phase 4c can
        // extend the recording to populate them when patching 2D
        // transforms becomes a target case.
        if let Some(start) = css_anim_bg_start.filter(|_| effective_layer == target_layer) {
            let end = ctx.bg_primitive_count();
            let retained_foreground = effective_layer == RenderLayer::Foreground
                && !ctx.bg_batch_is_dynamic()
                && !ctx.bg_batch_is_composite();
            if (end > start || retained_foreground)
                && let Some(stable_id) = self.stable_id(node)
            {
                let centre = self
                    .layout_tree
                    .get_absolute_bounds(node)
                    .map(|abs| {
                        (
                            abs.x + abs.width / 2.0 + cumulative_scroll.0,
                            abs.y + abs.height / 2.0 + cumulative_scroll.1,
                        )
                    })
                    .unwrap_or((
                        bounds.x + bounds.width / 2.0,
                        bounds.y + bounds.height / 2.0,
                    ));
                let last_screen_aabb = ctx.bg_primitive_aabb(start, end);

                // Extract solid background colour if present
                // (gradient / image brushes return None — those
                // animate via gradient_start/end_color which
                // are out of first-cut scope).
                let last_background_color =
                    render_node.props.background.as_ref().and_then(|brush| {
                        if let Brush::Solid(c) = brush {
                            Some([c.r, c.g, c.b, c.a])
                        } else {
                            None
                        }
                    });
                let last_border_color =
                    render_node.props.border_color.map(|c| [c.r, c.g, c.b, c.a]);
                let cr = &render_node.props.border_radius;
                let last_corner_radius =
                    [cr.top_left, cr.top_right, cr.bottom_right, cr.bottom_left];
                let last_border_width = render_node.props.border_width;
                // CssAnimPaintMeta records the FIRST shadow layer only —
                // composite-layer fast-path animations interpolate one
                // shadow. Multi-layer animation needs a per-layer
                // CssAnimPaintMeta extension (follow-up).
                let (last_shadow_params, last_shadow_color) = match self
                    .resolved_shadows(node, &render_node.props.shadow)
                    .first()
                {
                    Some(s) => (
                        [s.offset_x, s.offset_y, s.blur, s.spread],
                        [s.color.r, s.color.g, s.color.b, s.color.a],
                    ),
                    None => ([0.0; 4], [0.0; 4]),
                };
                let (last_filter_a, last_filter_b) = match &render_node.props.filter {
                    Some(f) => (
                        [f.grayscale, f.invert, f.sepia, f.hue_rotate.to_radians()],
                        [f.brightness, f.contrast, f.saturate, 0.0],
                    ),
                    None => ([0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0, 0.0]),
                };
                let last_rotate_x_rad = render_node.props.rotate_x.unwrap_or(0.0).to_radians();
                let last_rotate_y_rad = render_node.props.rotate_y.unwrap_or(0.0).to_radians();

                // Skip `CssAnimPaintMeta` for composite-promoted
                // nodes — their primitives live in a per-node
                // scratch batch (now rasterized into a
                // `LayerTexture`), NOT in `cached_bg_batch`.
                // Inserting the record would point
                // `primitive_range` at scratch indices; the next
                // frame's `apply_css_deltas` would treat those
                // as indices into `cached_bg_batch` and mutate
                // unrelated primitives there (corruption). The
                // composite-layer path handles all animation
                // updates for promoted nodes via per-frame
                // `blit_tight_texture_to_target` instead.
                if !pushed_composite_layer {
                    self.css_anim_paint_records.borrow_mut().insert(
                        node,
                        super::super::CssAnimPaintMeta {
                            foreground_batch: retained_foreground,
                            dynamic_batch: ctx.bg_batch_is_dynamic(),
                            composite_batch: ctx.bg_batch_is_composite(),
                            stable_id,
                            primitive_range: start..end,
                            layer_push_index: css_anim_layer_push_index,
                            last_opacity: node_motion_opacity,
                            last_translate: (0.0, 0.0),
                            last_scale: (1.0, 1.0),
                            last_rotation_rad: 0.0,
                            last_rotate_x_rad,
                            last_rotate_y_rad,
                            last_background_color,
                            last_border_color,
                            last_corner_radius,
                            last_border_width,
                            last_shadow_params,
                            last_shadow_color,
                            last_filter_a,
                            last_filter_b,
                            centre,
                            last_screen_aabb,
                        },
                    );
                }

                // Composite-layer DynamicRegion. Only emit for
                // CSS-animated nodes that the promotion predicate
                // selected — the walker routed their emit into
                // a per-node scratch batch (see the
                // `pushed_composite_layer` branch earlier in
                // this fn). `natural_size` is the screen-pixel
                // dimensions of the emitted primitives' AABB
                // (physical pixels — `last_screen_aabb` is post-
                // DPI). The compositor reads this region's
                // scratch batch via
                // `GpuPaintContext::take_composite_layer_batches`,
                // rasterizes it into a `LayerTexture` of size
                // `natural_size`, and blits it per frame with
                // the active animation transform applied.
                //
                // Captured at the CSS bracket (not the motion
                // bracket above) so we don't need
                // `v2_motion_ambient` to be Some — pure-CSS
                // animated nodes have no motion bindings.
                if pushed_for_css {
                    let aabb = ctx
                        .composite_layer_bounds()
                        .or(last_screen_aabb)
                        .unwrap_or([0.0, 0.0, 0.0, 0.0]);
                    let natural_w = aabb[2].max(1.0).ceil() as u32;
                    let natural_h = aabb[3].max(1.0).ceil() as u32;
                    let ambient = super::super::AmbientPaintState {
                        affine: ctx.current_affine_elements(),
                        opacity: ctx.current_opacity(),
                        clip_aabb: ctx.current_clip_aabb(),
                        z_layer: ctx.z_layer(),
                        in_overlay_subtree: ctx.in_overlay_subtree(),
                    };
                    let visit_seq = self.dynamic_regions.borrow().len() as u32;
                    self.record_dynamic_region(
                        node,
                        super::super::DynamicRegion {
                            root: node,
                            screen_aabb: aabb,
                            ambient,
                            kind: super::super::DynamicKind::CssAnimated {
                                natural_size: (natural_w, natural_h),
                                ambient_clip: css_anim_ancestor_clip,
                            },
                            visit_seq,
                        },
                    );
                }
            }
        }
        // Phase 4.3 sibling of the CssAnimated record above. For
        // motion-bound texture candidates the in_css_subtree gate
        // doesn't fire, so we record outside that block. The bake
        // hook in `try_render_with_compositor` looks up `screen_aabb`
        // + `natural_size` here exactly like it does for the CSS
        // path.
        if pushed_for_motion_subtree {
            let start = motion_subtree_bg_start.unwrap_or(0);
            let end = ctx.bg_primitive_count();
            let aabb = ctx
                .composite_layer_bounds()
                .or_else(|| ctx.bg_primitive_aabb(start, end))
                .unwrap_or([0.0, 0.0, 0.0, 0.0]);
            let natural_w = aabb[2].max(1.0).ceil() as u32;
            let natural_h = aabb[3].max(1.0).ceil() as u32;
            let ambient = super::super::AmbientPaintState {
                affine: ctx.current_affine_elements(),
                opacity: ctx.current_opacity(),
                clip_aabb: ctx.current_clip_aabb(),
                z_layer: ctx.z_layer(),
                in_overlay_subtree: ctx.in_overlay_subtree(),
            };
            let visit_seq = self.dynamic_regions.borrow().len() as u32;
            self.record_dynamic_region(
                node,
                super::super::DynamicRegion {
                    root: node,
                    screen_aabb: aabb,
                    ambient,
                    kind: super::super::DynamicKind::MotionSubtreeTexture {
                        natural_size: (natural_w, natural_h),
                        ambient_clip: ambient_clip_for_bake,
                    },
                    visit_seq,
                },
            );
        }

        // Pop children inset clip (pushed before scroll, so popped after)
        if push_children_clip {
            ctx.pop_clip();
        }

        // Pop outer overflow clip (only pushed for non-bordered elements)
        if push_outer_clip {
            ctx.pop_clip();
        }

        // Pop clip-path
        if has_clip_path {
            ctx.pop_clip();
        }

        // Pop opacity layer (must be after clips, before transforms)
        if should_push_layer {
            ctx.pop_layer();
        }

        // Pop element transforms
        if has_element_transform {
            ctx.pop_transform();
            ctx.pop_transform();
            ctx.pop_transform();
        }

        // Pop motion binding rotation (3 transforms for centering)
        if has_binding_rotation {
            ctx.pop_transform();
            ctx.pop_transform();
            ctx.pop_transform();
        }

        // Pop motion binding scale (3 transforms for centering)
        if has_binding_scale {
            ctx.pop_transform();
            ctx.pop_transform();
            ctx.pop_transform();
        }

        // Pop motion binding translation (1 transform)
        if has_binding_transform {
            ctx.pop_transform();
        }

        // Pop motion scale transforms (from RenderState motion)
        if has_motion_scale {
            ctx.pop_transform();
            ctx.pop_transform();
            ctx.pop_transform();
        }

        // Pop motion translation
        if motion_values
            .map(|m| {
                let (tx, ty) = m.resolved_translate();
                tx.abs() > 0.001 || ty.abs() > 0.001
            })
            .unwrap_or(false)
        {
            ctx.pop_transform();
        }

        // Clear 3D transient state
        if has_3d {
            ctx.clear_3d();
        }

        // Clear CSS filter transient state
        if has_filter {
            ctx.clear_css_filter();
        }

        // Clear mask gradient transient state
        if has_mask_gradient {
            ctx.clear_mask_gradient();
        }

        // (corner_shape already cleared before children — see above)

        // Restore z_layer after this subtree
        if has_z_index {
            ctx.set_z_layer(saved_z_layer);
        }
        if let Some(z) = z_before_overlay {
            ctx.set_z_layer(z);
        }

        // Pop position transform
        ctx.pop_transform();
        ctx.end_uncut_below(uncut_began);

        // Balance the motion-subtree push from earlier so the
        // dynamic-batch emit gate returns to depth-0 at this node's
        // exit. Earlier early-return paths handle their own pop.
        if in_overlay_subtree_node {
            ctx.pop_overlay_subtree();
        }
        if in_motion_subtree {
            ctx.pop_motion_subtree();
        }
        if let Some(previous) = previous_ordinal {
            ctx.set_motion_node_ordinal(previous);
        }
        if let Some(was) = previous_groups {
            ctx.set_moving_groups_dynamic(was);
        }
        // Balance the composite-layer push (same reasoning — the
        // walker emits this node's primitives into the per-node
        // scratch batch; once we exit, route emits back to the
        // surrounding scope).
        if pushed_composite_layer {
            ctx.pop_composite_layer();
        }
    }
}

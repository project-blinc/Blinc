//! RenderTree bridge connecting layout to rendering
//!
//! This module provides the bridge between Taffy layout computation
//! and the DrawContext rendering API.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use blinc_animation::AnimationScheduler;
use indexmap::IndexMap;

use blinc_core::{
    BlendMode, BlurQuality, Brush, ClipShape, Color, CornerRadius, DrawContext, GlassStyle,
    LayerConfig, LayerEffect, Point, Rect, Shadow, Stroke, Transform, Vec2,
};
use taffy::Overflow;
use taffy::prelude::*;

use crate::canvas::CanvasData;
use crate::css_parser::{
    Combinator, ComplexSelector, CompoundSelector, ElementState, SelectorPart, StructuralPseudo,
    Stylesheet,
};
use crate::diff::{ChangeCategory, DivHash, render_props_eq};
use crate::div::{ElementBuilder, ElementTypeId};
use crate::element::{ElementBounds, GlassMaterial, Material, RenderLayer, RenderProps};
use crate::layout_animation::{LayoutAnimationConfig, LayoutAnimationState};
use crate::selector::{ElementRegistry, ScrollRef};
use crate::tree::{LayoutNodeId, LayoutTree, StableNodeId};
use crate::tree::{NodeMap, NodeSet};
use crate::visual_animation::{AnimatedRenderBounds, VisualAnimation, VisualAnimationConfig};
use stylesheet::layout_scope::Restyle;

// ─────────────────────────────────────────────────────────────────────────────
// Submodules
// ─────────────────────────────────────────────────────────────────────────────
//
// `RenderTree` is split across the modules below. Each submodule
// contributes one or more `impl RenderTree` blocks for the methods
// in its area; the struct definition itself, all fields, the
// `Default`/`new` constructors, and accessors stay here. The split is
// purely organisational — no public API changes — so external callers
// are unaffected.

mod accessibility;
mod animation;
mod ime;
pub use animation::css::css_animation_playing;
mod backdrop_placeholders;
mod build;
mod child_index;
mod css_backgrounds;
mod cull;
pub use cull::Reach;
pub(crate) mod current_color;
mod cursor;
mod events;
mod held_scrollbars;
mod keyboard_nav;
mod owners;
mod paint;
pub(crate) use paint::helpers::apply_opacity_to_brush;
mod property_rows;
mod queries;
mod registries;
mod scroll;
mod scroll_gesture;
mod scroll_rows;
mod stable_ids;
mod structure;
mod subtree_cache;
mod tracked;
pub use scroll_gesture::ScrollGesturePhase;
pub(crate) mod stylesheet;
mod transfers;
mod types;
mod visual_rows;
pub use visual_rows::{BOX_ORDINAL, UNCUT, VisualBinding, VisualRow};

// Re-export the type surface so existing `crate::renderer::TextData`
// / `::ElementType` / `::RenderNode` paths keep resolving without
// any change to the rest of the crate or external callers.
#[allow(deprecated)]
pub use types::GlassPanel;
pub use types::{
    ElementType, ImageData, LayoutBoundsCallback, LayoutBoundsEntry, LayoutBoundsStorage,
    LayoutRenderer, NodeStateStorage, OnReadyCallback, OnReadyEntry, RenderNode,
    RenderTreeDebugStats, StyledTextData, StyledTextSpan, SvgData, TextData,
};

// Compositor-path metadata recorded for one motion-bound node during
// paint. Lets a follow-up "animation-only" frame patch the cached
// `GpuPrimitive` buffer in place — without re-walking the tree —
// by knowing which primitives the binding's subtree owns and what
// motion values were baked into them at last paint.
// =============================================================
// Compositor v2 — DynamicRegion / AnimationStatus
// =============================================================
//
// Per-node `AnimationStatus` partitions the render tree into a
// **static set** (cacheable in the static-layer texture) and a
// **dynamic set** (re-emitted every frame). The static-layer cache
// is the one source of truth for static pixels; transitions in the
// dynamic set invalidate ONLY their own screen-AABB region of the
// cache, not the whole texture.
//
// See `/Users/amaterasu/.claude/plans/purring-juggling-tulip.md`
// for the full architecture brief. These types are added in Phase 1
// alongside the legacy `CanvasPaintRecord` / `CompositeBindingMeta`
// / `MotionSubtreeRecord` structures; Phase 3 replaces them.

/// Per-node animation classification, recomputed at the start of
/// every compositor frame from the union of motion bindings,
/// canvas presence, and the CSS-animation store.
///
/// Hysteresis: once a node is `Animating`, it stays animating until
/// the `settled_streak` counter on `RenderTree` reaches
/// `SETTLED_STREAK_THRESHOLD` frames of stability. This avoids
/// thrashing on sub-pixel spring oscillation around a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationStatus {
    /// Node's pixels are stable; safe to bake into the static-layer
    /// cache. Walker emits primitives normally.
    Static,
    /// Node has at least one mid-flight motion binding,
    /// always-playing rotation timeline, canvas closure, or active
    /// CSS keyframe / transition. Walker skips primitive emission
    /// and the compositor re-walks the subtree (or invokes the
    /// canvas closure) into the per-frame overlay batch.
    Animating(AnimatedKind),
}

/// What's driving a node's animation. Precedence when multiple
/// sources apply: `Canvas` > `Motion` > `Css` — the deepest
/// per-frame work wins. Stored as the `kind` field of the resulting
/// `DynamicRegion` for dispatch routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatedKind {
    /// `ElementType::Canvas` with a `render_fn` — closure is
    /// invoked into a scratch context each frame.
    Canvas,
    /// `MotionBindings` whose `is_any_animating` returns true (a
    /// mid-flight spring, opacity tween, or always-playing
    /// `rotation_timeline`) — subtree is re-walked each frame with
    /// the current binding values pushed onto the paint context.
    Motion,
    /// Node has a CSS keyframe or transition currently advancing.
    /// Same dispatch path as `Motion` but driven by the CSS-anim
    /// store rather than `MotionBindings`.
    Css,
}

/// The number of consecutive frames a node must be classified as
/// `Static` (no binding mid-flight, no CSS anim active, etc.)
/// before it can leave the dynamic set. Prevents flapping on
/// under-damped springs that oscillate at sub-pixel amplitude near
/// their target for many seconds before formally settling.
pub const SETTLED_STREAK_THRESHOLD: u32 = 30;

/// Ambient paint-context state captured at the moment the walker
/// reached a dynamic region's root, for the overlay pass to replay
/// when re-emitting the subtree's primitives next frame.
#[derive(Clone, Copy, Debug)]
pub struct AmbientPaintState {
    /// Composed affine `[a, b, c, d, tx, ty]` on the paint stack.
    pub affine: [f32; 6],
    /// Combined opacity multiplier from ancestor opacity stack.
    pub opacity: f32,
    /// Intersected screen-coord AABB of the ancestor clip stack.
    /// Used as the scissor for the overlay dispatch so a canvas
    /// scrolled out of its parent scroll container stays hidden.
    /// `None` when no ancestor clip is active.
    pub clip_aabb: Option<[f32; 4]>,
    /// Z-layer in effect at paint time.
    pub z_layer: u32,
    /// Whether the region sits inside an `is_overlay_root` subtree (popover, dialog, toast).
    /// Promoted layers of the main tree composite below the overlay's content and those of an
    /// overlay subtree above it.
    pub in_overlay_subtree: bool,
}

/// Routing payload identifying what dynamic-region kind a record
/// represents and how the compositor should re-emit it each frame.
pub enum DynamicKind {
    /// Canvas region — clone the `render_fn` to re-invoke per frame.
    Canvas {
        render_fn: crate::canvas::CanvasRenderFn,
        /// Whether the canvas's own bounds should be pushed as a
        /// clip before invoking `render_fn` (mirrors the walker's
        /// `clips_content` handling).
        clips_content: bool,
        /// Local-coord bounds passed to `render_fn`.
        bounds_wh: (f32, f32),
    },
    /// Motion-bound subtree — re-walk the subtree with the current
    /// binding values pushed by the walker's normal binding-
    /// transform logic.
    MotionSubtree,
    /// Motion-bound subtree that's been promoted to a baked GPU
    /// texture (Phase 4.3 of the unified property channel,
    /// [[project-reactive-architecture-v2]]). The compositor bakes
    /// the subtree's primitives into a `LayerTexture` once at
    /// motion-start and blits the cached pixels each frame with the
    /// current motion-binding transform / opacity applied at
    /// composite time — no walker re-entry, no re-emission.
    ///
    /// `natural_size` is the physical-pixel bounds the subtree was
    /// rasterized at (no motion transform applied). The GPU side
    /// holds the actual `LayerTexture` in a separate map keyed by
    /// `root` (parallel to `css_composited_textures`).
    ///
    /// `ambient_clip` carries the intersected AABB of ancestor clips
    /// that were stripped from per-primitive clip rects during bake
    /// (P4.3 Option B clip-aware bake). The per-frame motion overlay
    /// re-applies this clip via the blit shader's scissor — so the
    /// translate/scale/rotation the overlay layers onto the texture
    /// SWEEPS across the ancestor clip rather than dragging it
    /// along. `None` when the subtree had no ancestor clips active
    /// at promotion time (whole-screen blit is fine).
    MotionSubtreeTexture {
        natural_size: (u32, u32),
        /// `(aabb_xywh, corner_radius_tl_tr_br_bl)`. Radius is
        /// `[0; 4]` when the ancestor chain has no rounded-rect clip
        /// (the blit shader treats that as a plain AABB scissor).
        ambient_clip: Option<([f32; 4], [f32; 4])>,
    },
    /// CSS-animated node, distinguished so the compositor can route
    /// it through the composited-layer path when its
    /// `KeyframeProperties::is_composite_promotable()` predicate
    /// matched at paint time.
    ///
    /// `natural_size` is the physical-pixel bounds the subtree was
    /// rasterized at (scale=1, no animation transform applied). The
    /// GPU side holds the actual `LayerTexture` in a separate map
    /// keyed by `root` — `blinc_layout` doesn't depend on
    /// `blinc_gpu`, so the texture handle stays out of this enum.
    /// `(0, 0)` is a sentinel meaning "not composited" — the walker
    /// emits a region with this value when it records a CSS-animated
    /// node that didn't make it through promotion (kept for forwards
    /// compatibility with the non-composited PR #47 path).
    ///
    /// `ambient_clip` carries the ancestor clip AABB the bake stripped
    /// off — same role as on [`Self::MotionSubtreeTexture`]. The CSS
    /// overlay re-applies it via the blit shader's scissor so the
    /// animation transform sweeps across (not through) the ancestor
    /// clip.
    CssAnimated {
        natural_size: (u32, u32),
        /// `(aabb_xywh, corner_radius_tl_tr_br_bl)`. Radius is
        /// `[0; 4]` when the ancestor chain has no rounded-rect clip
        /// (the blit shader treats that as a plain AABB scissor).
        ambient_clip: Option<([f32; 4], [f32; 4])>,
    },
}

impl Clone for DynamicKind {
    fn clone(&self) -> Self {
        match self {
            DynamicKind::Canvas {
                render_fn,
                clips_content,
                bounds_wh,
            } => DynamicKind::Canvas {
                render_fn: render_fn.clone(),
                clips_content: *clips_content,
                bounds_wh: *bounds_wh,
            },
            DynamicKind::MotionSubtree => DynamicKind::MotionSubtree,
            DynamicKind::MotionSubtreeTexture {
                natural_size,
                ambient_clip,
            } => DynamicKind::MotionSubtreeTexture {
                natural_size: *natural_size,
                ambient_clip: *ambient_clip,
            },
            DynamicKind::CssAnimated {
                natural_size,
                ambient_clip,
            } => DynamicKind::CssAnimated {
                natural_size: *natural_size,
                ambient_clip: *ambient_clip,
            },
        }
    }
}

impl std::fmt::Debug for DynamicKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DynamicKind::Canvas {
                clips_content,
                bounds_wh,
                ..
            } => f
                .debug_struct("Canvas")
                .field("clips_content", clips_content)
                .field("bounds_wh", bounds_wh)
                .finish(),
            DynamicKind::MotionSubtree => write!(f, "MotionSubtree"),
            DynamicKind::MotionSubtreeTexture {
                natural_size,
                ambient_clip,
            } => f
                .debug_struct("MotionSubtreeTexture")
                .field("natural_size", natural_size)
                .field("ambient_clip", ambient_clip)
                .finish(),
            DynamicKind::CssAnimated {
                natural_size,
                ambient_clip,
            } => f
                .debug_struct("CssAnimated")
                .field("natural_size", natural_size)
                .field("ambient_clip", ambient_clip)
                .finish(),
        }
    }
}

/// One animated region in the tree. Replaces the separate
/// `CanvasPaintRecord` and `MotionSubtreeRecord` records under the
/// Compositor v2 model: every node whose `AnimationStatus` is
/// `Animating` gets exactly one of these on each full paint.
///
/// The compositor reads the dynamic-region set every frame and:
/// 1. Blits the static-layer texture onto the surface.
/// 2. For each region: re-walks (or re-invokes the canvas closure)
///    with the saved ambient state, dispatches the resulting
///    primitives with `scissor = region.screen_aabb` and
///    `LoadOp::Load`.
/// 3. Presents.
///
/// The `screen_aabb` is the pixel bounds the region's primitives
/// occupy *after* applying the saved affine. Used both for the
/// dispatch scissor and (when the region's animation status flips)
/// for the damage-rect static-cache rebuild.
#[derive(Clone, Debug)]
pub struct DynamicRegion {
    /// Layout node id of the subtree's root.
    pub root: LayoutNodeId,
    /// Screen-coord AABB of the region's primitives (or canvas
    /// bounds), measured in physical pixels. Used as the dispatch
    /// scissor every frame and as the damage rect on transitions.
    pub screen_aabb: [f32; 4],
    /// Paint-context state at the moment the walker reached the
    /// region's root.
    pub ambient: AmbientPaintState,
    /// What kind of dynamic content this region holds + the data
    /// needed to re-emit it.
    pub kind: DynamicKind,
    /// Walker-visit sequence number. `dynamic_regions` is a HashMap
    /// — iteration order is non-deterministic, so the per-frame
    /// motion / CSS overlays sort their jobs by this counter to
    /// preserve tree paint order (back-to-front sibling stacking).
    /// Sibling motion subtrees often share the same `z_layer`
    /// (children of a flex container don't create new stacking
    /// contexts), so z_layer alone is insufficient as a tiebreaker.
    /// Symptom this fixes: cn::switch's on_layer (earlier child) and
    /// thumb (later child) both promote; without the seq sort the
    /// HashMap may blit on_layer AFTER the thumb, covering it as the
    /// on_layer's opacity ramps in — the thumb visibly "fades off"
    /// as Notifications animates OFF→ON. The walker writes this
    /// monotonically from a per-paint counter so the order matches
    /// tree-walk order.
    pub visit_seq: u32,
}

///
/// Mirrors the browser compositor's per-layer cached transform: the
/// Per-canvas state captured by the paint walker so the compositor
/// fast path can re-invoke the `render_fn` next frame without
/// re-walking the tree. The walker records this on every
/// `ElementType::Canvas` node that intersects the viewport; the
/// fast path reads it back to splice fresh canvas primitives into
/// the cached batch in place.
///
/// The `render_fn` is reference-counted so cloning the record is
/// cheap (just bumps an Rc). `affine` is the composed transform
/// stack at paint time — pushing it onto a scratch
/// `GpuPaintContext` reproduces the same coordinate frame the
/// walker had when it last invoked the closure.
#[derive(Clone)]
#[non_exhaustive]
pub struct CanvasPaintRecord {
    /// Walker visit order, including callbacks that emit no SDF primitives.
    pub visit_seq: usize,
    /// Inclusive-exclusive range into the cached primitive batch
    /// covering every primitive the `render_fn` emitted on the last
    /// full paint. The fast path splices new primitives into this
    /// range; if the new count differs from `len(range)`, it must
    /// either rebuild adjacent ranges or fall back to a full paint.
    pub primitive_range: std::ops::Range<usize>,
    /// The auxiliary rows the callback's primitives reference, in the same batch. A replay that
    /// makes the same number of rows overwrites them in place.
    pub aux_range: std::ops::Range<usize>,
    /// Composed affine `[a, b, c, d, tx, ty]` on the paint stack
    /// when the walker reached the canvas. Pre-multiplies the
    /// transform-rect math inside `render_fn`'s `DrawContext::fill_*`
    /// calls.
    pub affine: [f32; 6],
    /// Local-coord bounds (origin always `(0, 0)` — the affine
    /// carries the absolute position) passed to the `render_fn`.
    pub bounds_wh: (f32, f32),
    /// Closure the canvas wants invoked. Cloned `Rc` — fast.
    pub render_fn: crate::canvas::CanvasRenderFn,
    /// Whether the walker pushed an own-bounds clip before invoking
    /// `render_fn`. The replay must mirror this — otherwise spillover
    /// from a draw callback that intentionally over-draws would
    /// leak past the canvas's box.
    pub clips_content: bool,
    /// Intersected AABB of all ancestor clips that were active when
    /// the walker reached this canvas, in screen coordinates. Used
    /// by the compositor overlay pass as a scissor rect so canvas
    /// content scrolled out of its parent viewport stays hidden —
    /// without this, the cached static texture has the right
    /// (empty) region but the per-frame overlay draws on top
    /// unconditionally, producing "spinner floats above the scroll
    /// region" artifacts. `None` means no ancestor clip was active
    /// (root-level canvas).
    pub ancestor_clip_aabb: Option<[f32; 4]>,
    /// Z-layer the walker assigned when emitting the canvas. The
    /// scratch context replays at the same layer so the splice
    /// preserves the cached batch's draw order.
    pub z_layer: u32,
    /// Combined opacity multiplier (from ancestor opacity stack)
    /// at paint time. Replayed onto the scratch context so colours
    /// inside the canvas closure pick up the same opacity.
    pub opacity: f32,
    /// True when the walker emitted this canvas inside an
    /// `is_overlay_root` subtree (portal / popover / dropdown /
    /// dialog / toast). Canvases with this flag bucket into the
    /// overlay-canvas pool and dispatch AFTER
    /// `dispatch_dynamic_batch_overlay`, so caret canvases nested
    /// inside a focused cn::input stay visible above the popover
    /// bg/border their host paints into the dyn batch.
    pub in_overlay_subtree: bool,
    /// See [`crate::canvas::Canvas::redraw_while`].
    pub redraw_while: Option<crate::canvas::CanvasRedrawFn>,
}

impl CanvasPaintRecord {
    /// Whether this canvas asks for another frame.
    pub fn wants_frames(&self) -> bool {
        self.redraw_while.as_ref().is_none_or(|wants| wants())
    }
}

impl std::fmt::Debug for CanvasPaintRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasPaintRecord")
            .field("primitive_range", &self.primitive_range)
            .field("affine", &self.affine)
            .field("bounds_wh", &self.bounds_wh)
            .field("clips_content", &self.clips_content)
            .field("ancestor_clip_aabb", &self.ancestor_clip_aabb)
            .field("z_layer", &self.z_layer)
            .field("opacity", &self.opacity)
            .finish()
    }
}

/// Per-CSS-animated-node paint state captured during full paint
/// so the Phase 4 fast path can patch the affected primitives /
/// layer-command configs from current `css_anim_store` values
/// without re-walking the tree.
///
/// Same lifecycle as [`CompositeBindingMeta`]:
/// 1. Walker clears the map at the top of every full paint.
/// 2. Walker inserts an entry for each node whose
///    `current_animation_status` is `Animating(AnimatedKind::Css)`,
///    capturing the values baked into the emitted primitives.
/// 3. The fast path's `apply_css_deltas` reads current animation
///    values out of the `css_anim_store`, compares against the
///    `last_*` snapshots here, and patches every primitive in
///    `primitive_range` (and the `LayerConfig` at `layer_push_index`
///    when present) in place.
///
/// Stale entries are ignored after a cache invalidation — the next
/// full paint clears and repopulates.
#[derive(Clone, Debug)]
pub struct CssAnimPaintMeta {
    /// Foreground-owned ranges cannot be patched through the background cache.
    pub foreground_batch: bool,
    /// The recorded ranges belong to the motion batch rather than the static cache.
    pub dynamic_batch: bool,
    /// The recorded ranges belong to composite scratch instead of the static cache.
    pub composite_batch: bool,
    /// Stable id of the animated node. The fast path looks up
    /// `css_anim_store.animations[stable_id]` /
    /// `transitions[stable_id]` to read current animated values.
    /// `LayoutNodeId` is rebuild-fragile; stable id survives.
    pub stable_id: crate::tree::StableNodeId,
    /// Inclusive-exclusive range into the cached primitive buffer
    /// covering every primitive this node's subtree emitted.
    pub primitive_range: std::ops::Range<usize>,
    /// Index of this node's `LayerCommand::Push` in the cached
    /// batch's `layer_commands`, if the walker pushed one. Phase 4a
    /// flattens simple opacity layers — for the un-flattened case
    /// `apply_css_deltas` patches `config.opacity` directly here so
    /// the composite blit picks up the new value.
    pub layer_push_index: Option<usize>,
    /// Opacity baked into either the layer config (when
    /// `layer_push_index.is_some()`) or every primitive's
    /// `color.a` / `border_color.a` / `shadow_color.a` (when
    /// flattened) at last paint. Fast path uses `new / last` ratio.
    pub last_opacity: f32,
    /// Translate baked into primitive `bounds.xy` (logical pixels,
    /// pre-DPI). Fast path shifts by `new - last` × scale.
    pub last_translate: (f32, f32),
    /// Scale baked into primitive `local_affine` + `bounds`-around-
    /// centre at last paint. Identity = `(1.0, 1.0)`.
    pub last_scale: (f32, f32),
    /// Z-rotation in radians baked at last paint.
    pub last_rotation_rad: f32,
    /// X-axis rotation (3D tilt) in radians.
    pub last_rotate_x_rad: f32,
    /// Y-axis rotation (3D turn) in radians.
    pub last_rotate_y_rad: f32,
    /// Background colour baked into primitives' `color` channel.
    /// `None` when the node uses a non-solid brush (gradient,
    /// image) — those animate via gradient_start/end_color which
    /// are out of first-cut scope.
    pub last_background_color: Option<[f32; 4]>,
    /// Border colour baked into primitives' `border_color`.
    pub last_border_color: Option<[f32; 4]>,
    /// Corner radius (top_left, top_right, bottom_right, bottom_left).
    pub last_corner_radius: [f32; 4],
    /// Border width in pixels.
    pub last_border_width: f32,
    /// Shadow params: (offset_x, offset_y, blur, spread).
    pub last_shadow_params: [f32; 4],
    /// Shadow colour RGBA.
    pub last_shadow_color: [f32; 4],
    /// CSS filter packed A: (grayscale, invert, sepia, hue_rotate_rad).
    pub last_filter_a: [f32; 4],
    /// CSS filter packed B: (brightness, contrast, saturate, 0).
    pub last_filter_b: [f32; 4],
    /// Centre point (logical pixels, absolute) used for scale /
    /// rotation math. Same convention as `CompositeBindingMeta`.
    pub centre: (f32, f32),
    /// Union AABB of `primitive_range` at last paint (screen
    /// pixels, post-DPI). Used by the damage-rect cache rebuild
    /// (Phase 4d) to scope the re-render to just the regions whose
    /// pixels changed.
    pub last_screen_aabb: Option<[f32; 4]>,
}

/// expensive paint pass runs once, and per-vsync we just delta the
/// transform/opacity on the affected primitives.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CompositeBindingMeta {
    /// False when an ancestor group retains this binding's geometry in the
    /// static batch. Its ranges require repaint instead of dynamic patching.
    pub dynamic_batch: bool,
    /// Inclusive-exclusive range into the cached primitive buffer
    /// covering every primitive emitted while this binding's
    /// transform stack was active (the binding's owning node plus
    /// every descendant). Empty range means the subtree emitted no
    /// SDF primitives (text-only subtrees, glass overlay, etc.) and
    /// the fast path can skip the entry.
    pub primitive_range: std::ops::Range<usize>,
    /// Motion translate baked into the primitive bounds at last paint
    /// (logical pixels, pre-DPI). The fast path computes
    /// `new_translate - last_translate` and shifts each primitive's
    /// `bounds.xy` by that delta.
    pub last_translate: (f32, f32),
    /// Motion uniform scale baked at last paint. Identity = `(1.0, 1.0)`.
    /// Scale changes require both bounds and `local_affine` updates,
    /// computed around the binding's centre point — captured below.
    pub last_scale: (f32, f32),
    /// Motion rotation in radians baked at last paint.
    pub last_rotation_rad: f32,
    /// Motion opacity baked at last paint. When
    /// `layer_push_index.is_some()` this matches the
    /// `LayerConfig.opacity` the walker pushed; otherwise it's the
    /// alpha multiplier the walker baked into every primitive in
    /// `primitive_range`. The fast path scales by
    /// `new_opacity / last_opacity` and routes the patch to the
    /// correct location.
    pub last_opacity: f32,
    /// Index of the `LayerCommand::Push` for this motion-bound
    /// subtree in the cached batch's `layer_commands`, if any. The
    /// walker pushes a layer whenever
    /// `motion_bindings.opacity.is_some()` (the no-flatten branch
    /// added with Phase 4a so the off → 0 → on case doesn't skip
    /// children at the transparency guard). The fast path patches
    /// `config.opacity` at this index so the layer composite picks
    /// up the new spring value each frame.
    pub layer_push_index: Option<usize>,
    /// The configuration of that layer as it was pushed, which finds its command again after the
    /// batch has been reordered and `layer_push_index` no longer points at it.
    pub layer_config: Option<blinc_core::LayerConfig>,
    /// Centre point (logical pixels, absolute) used for scale and
    /// rotation. Same coordinate frame as `last_translate`.
    pub centre: (f32, f32),
    /// The clip (x, y, width, height, in screen pixels) in force when the node began painting,
    /// before any clip of its own: the one a clip on its primitives that is not its own equals.
    pub ambient_clip: Option<[f32; 4]>,
    /// The path clip pointer in force when the node began painting, zero for none: the one a path
    /// clip on its primitives that is not its own carries.
    pub ambient_path: f32,
    /// For a scroll container painted as a node moved by rows: how far its scroll offset may move
    /// from the one it was painted at, in logical pixels, in each direction, before it is painted
    /// again. `None` for every other binding.
    pub scroll_margin: Option<Reach>,
    /// For a node whose visual animation rows carry, how it was painted.
    pub visual: Option<visual_rows::VisualBinding>,
    /// Union AABB of every primitive in `primitive_range` at last
    /// paint, in screen pixels (post-DPI). `None` if the range was
    /// empty or the context didn't track primitive bounds.
    ///
    /// Used by the compositor v2 damage-rect path: the fast path
    /// reads this on each motion-binding tick, computes the new AABB
    /// (translate / scale / rotation deltas applied), and re-renders
    /// `union(last_screen_aabb, new_aabb)` of the static cache instead
    /// of invalidating the whole layer. Lets motion-bound elements
    /// move without forcing a full slow-path re-paint every frame.
    pub last_screen_aabb: Option<[f32; 4]>,
}

impl CompositeBindingMeta {
    /// A binding over `primitive_range` that has not moved: no translate, no rotation, scale and
    /// opacity of one, a centre at the origin, and no layer, clip, margin or visual binding.
    pub fn new(dynamic_batch: bool, primitive_range: std::ops::Range<usize>) -> Self {
        Self {
            dynamic_batch,
            primitive_range,
            last_translate: (0.0, 0.0),
            last_scale: (1.0, 1.0),
            last_rotation_rad: 0.0,
            last_opacity: 1.0,
            layer_push_index: None,
            layer_config: None,
            centre: (0.0, 0.0),
            ambient_clip: None,
            ambient_path: 0.0,
            scroll_margin: None,
            visual: None,
            last_screen_aabb: None,
        }
    }
}

/// The font properties a text node is measured and drawn at.
#[derive(Clone, PartialEq)]
pub(crate) struct TextLook {
    font_size: f32,
    line_height: f32,
    weight: crate::div::FontWeight,
    italic: bool,
    letter_spacing: f32,
    word_spacing: f32,
    family: crate::div::FontFamily,
}

/// Font properties a text node takes from its nearest ancestors that set
/// them, as CSS inherits them.
#[derive(Default)]
struct InheritedFont {
    font_size: Option<f32>,
    line_height: Option<f32>,
    weight: Option<crate::div::FontWeight>,
    letter_spacing: Option<f32>,
    word_spacing: Option<f32>,
    family: Option<crate::div::FontFamily>,
}

impl TextLook {
    /// What a text node was last measured at.
    fn of(text: &crate::renderer::TextData) -> Self {
        Self {
            font_size: text.font_size,
            line_height: text.line_height,
            weight: text.weight,
            italic: text.italic,
            letter_spacing: text.letter_spacing,
            word_spacing: text.word_spacing,
            family: text.font_family.clone(),
        }
    }

    /// What it should be measured at: the overrides in `props`, over what it
    /// was built with.
    fn wanted(
        text: &crate::renderer::TextData,
        props: &RenderProps,
        inherited: &InheritedFont,
    ) -> Self {
        use crate::div::font_field as field;
        // What it was built with, not what it was last measured at: a value
        // inherited from a rule that no longer applies falls back to it.
        let built = text.built.clone().unwrap_or_else(|| Self::of(text));
        // The node's own rule beats the builder's call, which beats what a
        // container passes down.
        let inherit = |bit: u8| text.explicit_font & bit == 0;
        Self {
            font_size: props
                .font_size
                .or(inherit(field::SIZE)
                    .then_some(inherited.font_size)
                    .flatten())
                .unwrap_or(built.font_size),
            line_height: props
                .line_height
                .or(inherit(field::LINE_HEIGHT)
                    .then_some(inherited.line_height)
                    .flatten())
                .unwrap_or(built.line_height),
            weight: props
                .font_weight
                .or(inherit(field::WEIGHT).then_some(inherited.weight).flatten())
                .unwrap_or(built.weight),
            italic: props
                .font_style
                .map_or(built.italic, |style| style.is_italic()),
            letter_spacing: props
                .letter_spacing
                .or(inherit(field::LETTER_SPACING)
                    .then_some(inherited.letter_spacing)
                    .flatten())
                .unwrap_or(built.letter_spacing),
            word_spacing: props
                .word_spacing
                .or(inherit(field::WORD_SPACING)
                    .then_some(inherited.word_spacing)
                    .flatten())
                .unwrap_or(built.word_spacing),
            family: props
                .font_family
                .clone()
                .or(inherit(field::FAMILY)
                    .then(|| inherited.family.clone())
                    .flatten())
                .unwrap_or(built.family),
        }
    }
}

/// Layer branches and content kinds at a render revision and layout epoch.
struct NodeScan {
    revision: u64,
    layout_epoch: u64,
    has_glass: bool,
    has_foreground: bool,
    glass_branches: rustc_hash::FxHashSet<LayoutNodeId>,
    foreground_branches: rustc_hash::FxHashSet<LayoutNodeId>,
    canvases: Vec<LayoutNodeId>,
    /// The nodes the selector registry types as `svg`.
    svgs: Vec<LayoutNodeId>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct DeferredContent {
    text: bool,
    svg: bool,
    image: bool,
    glass: bool,
    background_glass: bool,
}

impl DeferredContent {
    fn supports(self, ctx: &dyn blinc_core::DrawContext) -> bool {
        (!self.text || ctx.supports_deferred_text())
            && (!self.svg || ctx.supports_deferred_svg())
            && (!self.image || ctx.supports_deferred_image())
            && (!self.glass || ctx.supports_glass_layers())
    }
    fn any(self) -> bool {
        self.text || self.svg || self.image
    }
}

/// The properties a running batch of property updates has written, and those written by batches
/// applied from inside it.
#[derive(Default)]
struct PropertyWriteLog {
    own: HashSet<(LayoutNodeId, crate::property::PropertyId)>,
    deeper: HashSet<(LayoutNodeId, crate::property::PropertyId)>,
}

/// RenderTree - bridges layout computation and rendering
pub struct RenderTree {
    /// The underlying layout tree
    pub layout_tree: LayoutTree,
    /// Render data for each node (ordered by insertion/tree order)
    render_nodes: tracked::Tracked<
        IndexMap<LayoutNodeId, RenderNode, rustc_hash::FxBuildHasher>,
        LayoutNodeId,
    >,
    ime_bindings: NodeMap<crate::ime::ImeBinding>,
    accessibility_bindings: NodeMap<crate::accessibility::AccessibilityBinding>,
    accessibility_semantics: NodeMap<Arc<crate::accessibility::AccessibilitySemantics>>,
    /// Root node ID
    root: Option<LayoutNodeId>,
    /// Event handlers registry for dispatching events
    handler_registry: crate::event_handler::HandlerRegistry,
    /// What the batches of `apply_partial_property_updates` that are running, outermost first,
    /// have written: a batch applied from inside another (a region's reconcile applying what a
    /// leaving row's start queued) holds newer values than the rest of the outer batch.
    property_write_logs: Vec<PropertyWriteLog>,
    property_paint_revision: u64,
    /// Where property and region updates changed what CSS layout rules may match, since the
    /// layout pass last ran on them.
    layout_restyle: Vec<stylesheet::layout_scope::Restyle>,
    /// Dirty tracker for incremental rebuilds
    dirty_tracker: crate::interactive::DirtyTracker,
    /// Per-node state storage (survives across rebuilds if tree is reused)
    node_states: NodeMap<NodeStateStorage>,
    /// Scroll offsets for scroll containers (node_id -> (offset_x, offset_y))
    scroll_offsets: NodeMap<(f32, f32)>,
    /// Scroll physics for scroll containers (keyed by node_id)
    scroll_physics: NodeMap<crate::scroll::SharedScrollPhysics>,
    /// Scroll containers that opted in to viewport culling. The paint
    /// walker skips any descendant whose post-scroll bounds don't
    /// intersect the viewport (plus a small overscan buffer). Layout
    /// is still computed for every child — only paint is culled.
    viewport_cull_scrolls: NodeSet,
    /// What rebuilding each node's subtree created, held while it is in place.
    subtree_owners: owners::SubtreeOwners,
    /// Active cull rect, in screen space, for the current paint walk. Set
    /// when a viewport-cull scroll is entered, restored on exit. Read by
    /// the child recursion in `render_layer_with_motion` to skip subtrees
    /// whose bounds, moved by every scroll above them, don't intersect.
    /// `Cell` not `RefCell` because the value is `Copy` — read/write
    /// is one atomic load/store, no borrow tracking needed.
    cull_viewport: Cell<Option<(f32, f32, f32, f32)>>,
    /// Every ancestor's scroll offset on the current paint walk, nested
    /// scroll containers included: how far the walk's children are moved
    /// on screen. The cull test and the painted-on-screen record read it.
    /// The cumulative scroll passed down the walk restarts at each scroll
    /// container, for sticky and fixed positioning, so it cannot place a
    /// nested scroll's children.
    paint_scroll: Cell<(f32, f32)>,
    /// Whether a scroll container may be painted as a node moved by rows: its content once, and
    /// the scroll as a row. Set by the renderer when bound nodes are moved by rows.
    scroll_rows: Cell<bool>,
    /// The scroll containers the last paint put on rows, each with how far past its viewport its
    /// content was painted and how far its offset may move from the one it was painted at before
    /// the content has to be painted again.
    scroll_row_nodes: RefCell<NodeMap<(Reach, Reach)>>,
    /// The offset each scroll container on rows had when last looked at, and which way it last
    /// moved on each axis: the sign of the change, zero until it has moved.
    scroll_headings: RefCell<NodeMap<((f32, f32), (f32, f32))>>,
    /// The scroll containers whose scrollbar the last paint left out of the batch, to be drawn
    /// each frame; see `held_scrollbars`.
    held_scrollbars: RefCell<NodeMap<held_scrollbars::HeldScrollbar>>,
    /// How many nodes the walk in progress has raised above the layer they were in (a z-index,
    /// a stack layer, an overlay root).
    z_raises: Cell<u64>,
    /// Indexes over the children of containers with very many; see `child_index`.
    child_indexes: RefCell<child_index::ChildIndexes>,
    /// Answers about subtrees kept while the tree's revisions stay; see `subtree_cache`.
    subtree_cache: RefCell<subtree_cache::SubtreeCache>,
    /// What a scan of the render nodes found, and the revision of the nodes it was made at: the
    /// layers that have nodes on them, and the canvases.
    node_scan: RefCell<Option<NodeScan>>,
    /// The revision of the render nodes at which every text node was last brought to the font its
    /// properties ask for; see `sync_text_measure_contexts`.
    text_synced_revision: Cell<Option<u64>>,
    /// The offset of every scroll container at the last paint.
    scroll_painted: RefCell<NodeMap<(f32, f32)>>,
    /// The offsets the rows were last written for.
    scroll_applied: RefCell<NodeMap<(f32, f32)>>,
    /// The layout epoch when the containers on rows were last painted: the content they hold is
    /// whatever was mounted then.
    scroll_painted_epoch: Cell<Option<u64>>,
    /// The time the scroll physics last ticked, in milliseconds; `None` before it ticks.
    scroll_clock_ms: Cell<Option<u64>>,
    /// The nodes with a motion config, as of a `render_nodes` revision.
    motion_nodes: RefCell<(Option<u64>, Vec<LayoutNodeId>)>,
    /// Each scroll container's offset as last seen, and the clock time it last changed.
    scroll_seen: RefCell<NodeMap<((f32, f32), u64)>>,
    /// Whether, at the last tick, a scroll container that is not on rows was moving.
    scroll_off_rows_animating: Cell<bool>,
    /// How far past a cull rect content is drawn, for the walk in progress.
    cull_overscan: Cell<Reach>,
    /// Whether the current paint pass touched any node that drives a
    /// per-frame redraw — a `Canvas` element, a node with motion
    /// bindings, or a node with an active motion state. Reset to
    /// `false` at the start of `render_with_motion`, set to `true`
    /// from inside `render_layer_with_motion` whenever such a node
    /// is actually painted (i.e. not skipped by viewport culling).
    /// Read at the end of the frame to decide whether the redraw
    /// chain should fire: if the only active animations are tied to
    /// off-screen nodes, the chain stops until something brings them
    /// back into view.
    visible_anim_active: Cell<bool>,
    /// True if the paint walker painted at least one in-viewport
    /// `ElementType::Canvas` node this frame. Canvases re-run their
    /// draw callback every frame off the scheduler's timelines /
    /// continuous values, so the cached primitive batch goes stale
    /// instantly. The compositor fast path checks this flag and
    /// bails to a full paint whenever it's set — without that bail
    /// the walker never runs, the canvas draw callback never fires,
    /// and the animation freezes until the user moves the mouse.
    /// Reset to `false` at the top of `render_with_motion`; set to
    /// `true` from `render_layer_with_motion` when a Canvas node
    /// intersects the viewport.
    had_canvas_painted: Cell<bool>,
    /// Dynamic canvas output retained by its owning group or batch. Its callback
    /// requires a full walk so content and commands keep one owner.
    had_retained_canvas_painted: Cell<bool>,
    /// Frame predicates of the retained canvases; `None` always wants one.
    retained_canvas_redraws: RefCell<Vec<Option<crate::canvas::CanvasRedrawFn>>>,
    /// Capture candidates and their deferred-content requirements.
    cross_stream_groups: RefCell<NodeMap<DeferredContent>>,
    /// What `cross_stream_groups` was planned from: a plan is made again only when it changes.
    cross_stream_plan_key: RefCell<Option<paint::cross_stream::PlanKey>>,
    /// Images whose glass or blur placeholder shows, planned as glass until they load.
    pending_backdrop_images: RefCell<NodeSet>,
    /// The images that have such a placeholder.
    backdrop_placeholders: RefCell<backdrop_placeholders::Found>,
    /// When `true`, the paint walker skips invoking each
    /// `Canvas` node's `render_fn` while still recording the
    /// `CanvasPaintRecord` for later replay. Used by the layer
    /// compositor: the static-layer cache pass paints everything
    /// EXCEPT canvas content (so the cache has transparent regions
    /// where the canvases live), and each frame the renderer
    /// overlays fresh canvas content on top. Reset to `false` at
    /// the start of every full paint; set via
    /// [`Self::set_skip_canvas_drawing`].
    skip_canvas_drawing: Cell<bool>,
    /// Set of node ids that the paint walker actually rendered in the
    /// current frame (after viewport culling, motion-skip, and
    /// occlusion gates). Read by the windowed app at the end of the
    /// frame to decide which animating Statefuls are visible — an
    /// off-screen spinner whose node didn't make it into this set
    /// stops keeping the redraw chain alive.
    ///
    /// `RefCell` rather than `Cell` because `HashSet` isn't `Copy`;
    /// the paint walker is single-threaded so the borrow contract is
    /// trivially upheld. Cleared at the top of each `render_with_motion`
    /// pass and grown back during the recursive walk.
    painted_node_ids: RefCell<NodeSet>,
    /// Counts changes to `painted_node_ids`, so a projection of it can tell it is current.
    painted_changes: Cell<u64>,
    /// `painted_node_ids` as stable ids, and the painted change and render-node revision it was
    /// made at.
    painted_stable: RefCell<(u64, u64, Arc<crate::tree::StableSet>)>,
    /// Motion bindings for continuous animations (keyed by node_id)
    motion_bindings: tracked::Tracked<NodeMap<crate::motion::MotionBindings>>,
    /// Reactive translations routed through the binding painter without animation handles.
    property_translation_nodes: NodeSet,
    binding_clip_bounds: RefCell<NodeMap<[f32; 4]>>,
    /// Compositor-path metadata captured during paint for nodes whose
    /// transform / opacity is driven by motion bindings. Records the
    /// range of primitives the paint walker emitted for the binding's
    /// subtree plus the motion values that were baked into them, so a
    /// follow-up "animation-only" frame can patch the cached
    /// `GpuPrimitive` buffer in place — delta-applying the change to
    /// just those primitives — instead of re-running the walker and
    /// re-uploading the whole batch. Mirrors the browser compositor
    /// path: paint runs once, composition just shuffles cached layers
    /// per vsync.
    ///
    /// Cleared at the top of every full paint and grown back during
    /// the recursive walk. The downstream consumer (Phase-4 fast
    /// path) reads from this AND from the primitive cache the
    /// renderer keeps after upload. When the cache is invalidated
    /// (rebuild, layout change, structural state change) this map
    /// stays alive but its entries are ignored — the next full paint
    /// clears and repopulates.
    composite_bindings: RefCell<NodeMap<CompositeBindingMeta>>,
    /// Set when the last full paint drew a motion-bound node outside a
    /// promoted composite layer. Such a node's output lives in the cached
    /// batches; a promoted layer's is blitted at its current transform.
    painted_unpromoted_binding: Cell<bool>,
    /// Per-CSS-animated-node paint state. Populated by the walker
    /// for every node whose `current_animation_status` is
    /// `Animating(AnimatedKind::Css)`; consumed by Phase 4's
    /// `apply_css_deltas` to patch primitives + layer configs from
    /// current `css_anim_store` values without re-walking.
    css_anim_paint_records: RefCell<NodeMap<CssAnimPaintMeta>>,
    css_backgrounds: RefCell<NodeMap<css_backgrounds::Painted>>,
    /// Per-canvas paint state captured during full paint so the
    /// fast path can re-invoke each canvas's `render_fn` next frame
    /// without re-walking the rest of the tree. Same lifecycle as
    /// `composite_bindings` — cleared at the top of every full
    /// paint, populated by `render_layer_with_motion`, drained by
    /// the fast path's canvas-splice step. Stale entries are
    /// ignored after a cache invalidation; the next full paint
    /// repopulates from scratch.
    canvas_paint_records: RefCell<NodeMap<CanvasPaintRecord>>,
    /// Sibling pool for canvases whose walker traversal was inside an
    /// `is_overlay_root` subtree. Same shape and lifecycle as
    /// `canvas_paint_records`, but iterated by a SEPARATE collect /
    /// dispatch pair that fires AFTER `dispatch_dynamic_batch_overlay`
    /// — so a caret canvas nested inside a focused cn::input stays
    /// painted above the popover bg/border the overlay's dyn-batch
    /// SDF pass paints.
    overlay_canvas_paint_records: RefCell<NodeMap<CanvasPaintRecord>>,
    /// Canvases painted inside a scroll container on rows, with ranges into the dynamic batch:
    /// replayed there at their painted pose, so the rows move what they draw.
    rows_canvas_paint_records: RefCell<NodeMap<CanvasPaintRecord>>,
    /// Canvases whose callback drew something a splice cannot hold, which paint with their batch.
    unsplicable_canvases: RefCell<NodeSet>,
    /// How many scroll containers on rows the walk in progress is inside.
    scroll_rows_depth: Cell<u32>,
    // --- Compositor v2 storage (Phase 1; populated by Phase 2) ---
    /// Unified per-region map: every node classified as
    /// `AnimationStatus::Animating` produces one entry here. The
    /// compositor's per-frame dispatch iterates this map, re-emits
    /// each region's primitives, and uses `screen_aabb` as the
    /// scissor rect. Cleared at the top of every full paint;
    /// repopulated by `render_layer_with_motion`.
    dynamic_regions: RefCell<NodeMap<DynamicRegion>>,
    /// While set, the walker emits primitives but records no regions.
    ///
    /// The per-frame overlay re-walks each region into a scratch
    /// context with the DPI scale pushed, on top of an ambient affine
    /// that already carries DPI. Re-recording from there compounds it:
    /// 2 -> 4 -> 8 every frame, and the region blits at that scale,
    /// somewhere else. The regions from the main walk are the correct
    /// ones; the re-walk only needs to draw.
    suppress_region_capture: std::cell::Cell<bool>,
    /// Previous frame's animation classification per node. Used to
    /// detect transitions (Static ↔ Animating) for the
    /// damage-rect cache-rebuild path. Persists across full paints
    /// — Phase 1 only writes this from
    /// `compute_animation_status`; Phase 4 consumes it.
    previous_animation_status: RefCell<NodeMap<AnimationStatus>>,
    /// Current frame's animation classification per node — the live
    /// map the walker reads from while emitting primitives. Written
    /// once at the top of every full paint by
    /// `compute_animation_status` (which also returns a `Vec` for
    /// the compositor's transition-detection path). Cleared and
    /// repopulated each frame, never persists.
    ///
    /// Stored as a `HashMap` rather than the `Vec` produced by
    /// `compute_animation_status` because the walker does point
    /// lookups: `current_animation_status.get(&node)` once per
    /// painted node, ~thousands of times per frame.
    current_animation_status: RefCell<NodeMap<AnimationStatus>>,
    /// CSS-animated nodes whose current animated properties are
    /// composite-promotable (only `opacity` / `translate` / `scale` /
    /// 2D `rotate`). Populated alongside `current_animation_status`
    /// by [`Self::compute_animation_status`]. The walker reads this
    /// to decide whether to skip emitting a CSS-animated subtree
    /// into the bg batch (the composited-layer path rasterizes it
    /// into a `LayerTexture` instead).
    composite_promotion: RefCell<NodeSet>,
    /// CSS animations sampled while playing, including baked sources. Their final
    /// values are written once when they stop, then the node leaves the set.
    css_anim_written: crate::tree::StableSet,
    /// The same for CSS transitions.
    css_trans_written: crate::tree::StableSet,
    /// Sources whose layout values were written last frame, so one that
    /// stops has its final value written once.
    css_layout_written: crate::tree::StableSet,
    /// Subtree-as-texture candidates — Phase 4.1 of the unified property
    /// channel ([[project-reactive-architecture-v2]]).
    ///
    /// A node `R` ends up here when (a) `R` itself has an active motion
    /// binding (transform / opacity — the only properties `MotionBindings`
    /// can drive), and (b) no descendant of `R` has an independent
    /// animation source: own motion binding, CSS keyframe / transition
    /// playing, or a `Canvas` element (which is unconditionally dynamic).
    ///
    /// Foundation only. The set is populated as a side-effect of
    /// [`Self::compute_animation_status`] but no consumer reads it yet —
    /// Phase 4.2 (texture-baking infrastructure) and Phase 4.3
    /// (bake-at-motion-start) are the first consumers. Until then the
    /// detection is observable only via [`Self::subtree_texture_candidates`]
    /// for tracing / testing.
    subtree_texture_candidates: RefCell<NodeSet>,
    /// Whether motion-bound subtrees may be baked to a texture and blitted. Off, they are
    /// painted as vectors into the dynamic batch, which is how the GPU node table moves them.
    motion_promotion: Cell<bool>,
    /// The ordinal each motion-bound node was given in the last paint, in walk order from one.
    /// The painter stamps a node's primitives with it, so they can be told apart whatever the
    /// batch does to them afterwards.
    binding_ordinals: RefCell<NodeMap<u32>>,
    /// Whether the last paint found an SVG inside a motion-bound node, content that is drawn
    /// apart from the batch and stays where it was painted when the batch is moved.
    bound_svg: Cell<bool>,
    /// Motion-subtree texture bake registry — Phase 4.2 of the
    /// unified property channel ([[project-reactive-architecture-v2]]).
    ///
    /// Tracks which P4.1 candidates have actually been baked into a
    /// GPU `LayerTexture` (the texture itself lives on the
    /// platform-specific `WindowedContext`-equivalent under a parallel
    /// key map). State machine: Pending → Baked → Invalidated → re-Pending.
    /// Demoted by [`Self::compute_subtree_texture_candidates`] when a
    /// node leaves the candidate set; the returned demotion list lets
    /// the GPU side release the corresponding pooled texture.
    ///
    /// P4.2 ships the bookkeeping with no callers — P4.3 plugs the
    /// bake call, P4.4 plugs invalidation triggers.
    motion_subtree_bake_registry: RefCell<crate::motion_texture_cache::MotionSubtreeBakeRegistry>,
    /// Hysteresis counter — frames spent classified as `Static`
    /// since the node last appeared `Animating`. Once the count
    /// reaches `SETTLED_STREAK_THRESHOLD`, the node is allowed to
    /// move back to the static set; below the threshold the node
    /// stays in the dynamic set even though no current
    /// animation source is mid-flight. Avoids flapping on
    /// under-damped spring oscillation around a target.
    settled_streak: RefCell<NodeMap<u32>>,
    /// Last tick time for scroll physics, in MICROSECONDS — millisecond
    /// resolution quantises the momentum-coast `dt` into a visible jitter.
    last_scroll_tick_us: Option<u64>,
    /// DPI scale factor (physical / logical pixels)
    ///
    /// When set, all layout positions and sizes are multiplied by this factor
    /// before rendering. This allows users to specify sizes in logical pixels
    /// while rendering happens at physical pixel resolution.
    scale_factor: f32,
    /// Animation scheduler for scroll bounce springs
    animations: Weak<Mutex<AnimationScheduler>>,
    /// Hash of the element tree used to build this RenderTree
    /// Used for quick equality checks to skip unnecessary rebuilds
    tree_hash: Option<DivHash>,
    /// Topology hash paired with `tree_hash` so identity-only changes
    /// (for example, reordering same-shaped `.id()` children) cannot
    /// incorrectly take the no-change fast path.
    tree_topology_hash: Option<DivHash>,
    /// Per-node hashes for incremental change detection
    /// Maps node_id to (own_hash, tree_hash, topology_hash).
    node_hashes: NodeMap<(DivHash, DivHash, DivHash)>,
    /// The own part of each node's topology hash: what a node is, apart from its children. An
    /// update keeps a node whose own part is unchanged and replaces one whose part changed.
    node_own_topology: NodeMap<DivHash>,
    /// Whether the update in progress, or the last one, built nodes from the element it merged.
    children_rebuilt: bool,
    /// The nodes whose children the update in progress, or the last one, rebuilt or removed.
    children_changed: Vec<LayoutNodeId>,
    /// The roots of the subtrees the update built and gave the stylesheet's rules.
    subtrees_rebuilt: Vec<LayoutNodeId>,
    /// The hashes of the element tree an update is merging, by element, so the diff reads each
    /// once instead of hashing every subtree at every node. Empty outside an update.
    incoming_hashes: HashMap<usize, (DivHash, DivHash, DivHash)>,
    /// Layout bounds storages to update after layout computation
    /// Maps node_id to entry with shared storage and optional change callback
    layout_bounds_storages: NodeMap<LayoutBoundsEntry>,
    /// Element registry for O(1) lookups by string ID
    element_registry: Arc<ElementRegistry>,
    /// Bound ScrollRefs for programmatic scroll control
    /// Note: NOT cleared on rebuild - ScrollRef inner state persists and node_id is updated
    scroll_refs: NodeMap<ScrollRef>,
    /// Active scroll refs (persists across rebuilds, keyed by inner pointer address)
    /// Maps inner pointer -> ScrollRef for persistence across rebuilds
    active_scroll_refs: Vec<ScrollRef>,
    /// Node most recently targeted by a scroll event, plus the wall-clock
    /// millis at which it received that event. When the next scroll arrives
    /// within a short window, we keep routing to this node even if its
    /// physics report it "can't consume" — this is the desktop-browser
    /// behaviour that prevents inner-scrolls from suddenly handing off to
    /// the parent mid-gesture as soon as the inner reaches an edge, which
    /// looks like the scroll "jumps" across the container boundary.
    last_scroll_target: Option<(LayoutNodeId, f64)>,
    /// The scroll gesture under way: its number, whether it is momentum, and
    /// the handler it belongs to.
    scroll_gesture: scroll_gesture::SharedScrollGesture,
    /// On-ready callbacks for elements (fires once after first layout)
    /// Maps string_id to callback entry for stable tracking across rebuilds.
    on_ready_callbacks: HashMap<String, OnReadyEntry>,
    /// Optional stylesheet for automatic state modifier application
    /// When set, elements with IDs will automatically get :hover, :active, :focus, :disabled styles
    stylesheet: Option<Arc<Stylesheet>>,
    /// The stylesheet as it was set. `stylesheet` is this sheet with the `@media` blocks that
    /// match `viewport` put in, or this same sheet when none does.
    authored_stylesheet: Option<Arc<Stylesheet>>,
    /// The size the stylesheet is resolved for, in logical pixels, and what the device reports.
    viewport: Option<crate::css_parser::Viewport>,
    /// What the device reports, for the media features beyond the size. A size that is set later
    /// is paired with it.
    media_environment: crate::css_parser::MediaEnvironment,
    /// For each `@media` block of `authored_stylesheet`, whether it matched at `viewport`.
    media_matches: Vec<bool>,
    /// Pre-resolved CSS state-style cascade table — Phase 5 of the
    /// unified property channel ([[project-reactive-architecture-v2]]).
    ///
    /// Consulted by [`Self::apply_state_styles`] /
    /// [`Self::apply_stylesheet_state_styles`] in preference to the
    /// stylesheet rule walk when [`StateStyleTable::is_populated`] is
    /// true AND the table's `build_generation` matches the current
    /// tree generation. Empty / stale → callers fall back to
    /// `stylesheet.get` / `stylesheet.get_with_state` and the existing
    /// rule-walk path runs.
    ///
    /// Phase 5.2 wires the consumer path with the table held in an
    /// empty default state (so every lookup hits the fallback —
    /// behaviour preserved). Phase 5.3 wires the build trigger on
    /// stylesheet-bind and the win lands.
    state_style_table: RefCell<crate::state_style_table::StateStyleTable>,
    /// Base styles for elements (before state modifiers)
    /// Used to restore original styles when state changes
    base_styles: NodeMap<RenderProps>,
    /// Nodes whose props the last incremental update replaced with the new
    /// element's props, in tree order. They carry no stylesheet until
    /// `restyle_replaced_nodes` runs.
    props_replaced: Vec<LayoutNodeId>,
    /// The stylesheet state rules (`:hover`, `:active`, `:focus`) currently
    /// applied over each node's properties, in the order applied. A bound
    /// write made while one holds is put back under it, so the rule keeps
    /// winning and the written value is what the node returns to.
    state_layers: NodeMap<Vec<crate::element_style::ElementStyle>>,
    /// Classes that follow a signal, and the rules applied for them.
    dynamic_classes: NodeMap<stylesheet::classes::DynamicClasses>,
    /// Base taffy layout styles for elements (before state modifiers)
    /// Used to restore original layout when state changes affect layout properties
    base_taffy_styles: NodeMap<taffy::Style>,
    /// Layout animation configs for nodes (from element builders)
    /// Maps node_id to the LayoutAnimationConfig specifying which properties to animate
    layout_animation_configs: NodeMap<LayoutAnimationConfig>,
    /// Active layout animations (running or recently completed)
    /// Maps node_id to the active animation state with spring-driven values
    layout_animations: NodeMap<LayoutAnimationState>,
    /// Previous bounds for layout animation comparison
    /// Stores the last known layout bounds to detect changes
    previous_bounds: NodeMap<ElementBounds>,
    /// Stable key to node ID mapping for layout animations
    /// Used to transfer animation state when nodes are rebuilt with same stable key
    layout_animation_key_to_node: HashMap<String, LayoutNodeId>,
    /// Stable key based animations - state tracked by key not node ID
    /// These animations persist across Stateful rebuilds
    layout_animations_by_key: HashMap<String, LayoutAnimationState>,
    /// Previous bounds tracked by stable key
    previous_bounds_by_key: HashMap<String, ElementBounds>,

    // ========================================================================
    // Visual Animation System (FLIP-style, read-only layout)
    // ========================================================================
    /// Visual animation configs for nodes (from element builders)
    /// Maps stable_key to config specifying which properties to animate
    visual_animation_configs: HashMap<String, VisualAnimationConfig>,
    /// Stable key to node ID mapping for visual animations
    /// Updated each frame when nodes register; key→node ensures we always have current node
    visual_animation_key_to_node: HashMap<String, LayoutNodeId>,
    /// The node each shared key's bounds were last read from, to tell a key
    /// that moved to another element from one whose element moved.
    visual_animation_last_node: HashMap<String, LayoutNodeId>,
    /// Active visual animations (by stable key)
    /// These track visual offsets from layout, never modify taffy
    visual_animations: HashMap<String, VisualAnimation>,
    /// Previous visual bounds by stable key (what was rendered last frame)
    /// Used to detect bounds changes and initiate FLIP animations
    previous_visual_bounds: HashMap<String, ElementBounds>,

    // ========================================================================
    // CSS Animation/Transition System (shared with AnimationScheduler thread)
    // ========================================================================
    /// Shared CSS animation/transition store
    ///
    /// Wrapped in `Arc<Mutex<>>` so the AnimationScheduler's background thread
    /// can tick animations at 120fps while the main thread reads/writes.
    css_anim_store: Arc<Mutex<crate::render_state::CssAnimationStore>>,
    /// Nodes that currently have hover-triggered CSS animations
    hover_css_animations: NodeSet,

    /// Nodes that were affected by complex selector state rules (e.g. .class:hover)
    /// Used to reset render props when the state rule no longer matches
    complex_state_affected: NodeSet,

    // ========================================================================
    // FLIP Animation Support (CSS transitions on layout position changes)
    // ========================================================================
    /// Persistent element bounds by string ID, updated after every compute_layout().
    /// Used by apply_flip_transitions() to detect position changes on subtree rebuild.
    flip_previous_bounds: HashMap<String, ElementBounds>,
    /// Active FLIP animations keyed by element string ID (stable across subtree rebuilds).
    /// Unlike css_anim_store.transitions (keyed by LayoutNodeId), these survive node recreation
    /// because they resolve string IDs → LayoutNodeIds at apply time via element_registry.
    flip_animations: HashMap<String, crate::render_state::ActiveCssAnimation>,
    /// The nodes a FLIP animation moves through a motion binding of its own, with the element id
    /// of the animation: the node is painted where layout put it and the binding carries the
    /// offset, so a frame of the slide changes a value and not what is painted.
    flip_bound: NodeMap<String>,
    /// Nodes whose visual animation rows carry, with what the next paint draws them with.
    visual_rows: NodeMap<visual_rows::VisualRow>,
    /// Set when the renderer could not move what was painted, until the animations end.
    visual_rows_refused: Cell<bool>,
    /// Set when rows let a node go and the cached paint has not been made again.
    visual_rows_stale: Cell<bool>,
    /// What rows carry along with the visual animations, kept while it stays the same.
    visual_carried: Option<visual_rows::Carried>,
    /// The nodes a CSS animation moves through a motion binding of its own, with the stable id of
    /// the animation's node: the node is painted at its base and the binding carries the
    /// animation, so a frame of it changes a value and not what is painted.
    css_bound: NodeMap<crate::tree::StableNodeId>,
    /// The nodes of `css_bound` whose binding carries a CSS transition rather than an animation.
    css_trans_bound: NodeSet,
    /// The playback each node of `css_bound` carried when the last full paint drew it.
    css_painted: RefCell<NodeMap<u64>>,

    /// Cached "does the pointer pipeline need to run on a bare mouse-move?"
    /// predicate. Equivalent to:
    ///
    ///   handler_registry.has_any_pointer_handler()
    ///     || stylesheet.is_some_and(|s| s.has_pointer_state_rules())
    ///     || has_any_cursor_style()
    ///
    /// Encoded as `i8`: `0` = stale (recompute on next read), `1` = no
    /// pipeline needed, `2` = pipeline needed. The windowed app's
    /// pre-Event::Input prelude reads this once per mouse-move; on a
    /// static UI like `hello_blinc` with no handlers / no `:hover` /
    /// no `cursor:` styles, the read returns `1` and the entire
    /// `Event::Input` branch (including its `Box<dyn FnMut>` callback
    /// allocation) is skipped. Mouse drags over the window stay at
    /// near-zero CPU on Linux high-rate mice that fire 1 kHz cursor
    /// events.
    ///
    /// Invalidated by every tree mutation that could affect any of
    /// the three predicate inputs — see
    /// `invalidate_mouse_move_pipeline_cache`.
    mouse_move_pipeline_cache: std::sync::atomic::AtomicI8,

    // ========================================================================
    // Stable node identities resolve within this tree's namespace.
    // ========================================================================
    /// Stable identity to the current live layout key.
    stable_to_layout: crate::tree::StableMap<LayoutNodeId>,
    /// Reverse: `LayoutNodeId` → `StableNodeId`. Used during the
    /// post-build sweep to evict stable entries whose backing layout
    /// node was removed.
    layout_to_stable: NodeMap<crate::tree::StableNodeId>,
    /// Monotonic build counter, bumped each time the tree is rebuilt
    /// from scratch (`from_element*`). Stable subsystems stamp the
    /// generation they last touched their entries with so a post-build
    /// sweep can evict anything that didn't get touched this pass —
    /// the replacement for today's blanket `remove_subtree_nodes`
    /// wipe. Saturates harmlessly after 2⁶⁴ builds.
    build_generation: u64,
    accessibility_focus: Option<StableNodeId>,
    accessibility_viewport: (f32, f32),
    /// Process-global build epoch this tree's `LayoutNodeId`s were
    /// minted in. Queued subtree rebuilds carry the epoch they were
    /// queued in, and an older one names a node in a tree that no
    /// longer exists. See `crate::stateful::begin_build_epoch`.
    build_epoch: u64,
}

/// Result of an incremental update attempt
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateResult {
    /// No changes detected, tree unchanged
    NoChanges,
    /// Only visual properties changed (no layout needed)
    VisualOnly,
    /// Layout properties changed (layout needs recomputation)
    LayoutChanged,
    /// Children changed - subtree rebuilds queued, needs layout recomputation
    ChildrenChanged,
}

impl Default for RenderTree {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderTree {
    /// Create a new empty render tree
    pub fn new() -> Self {
        Self {
            layout_tree: LayoutTree::new(),
            render_nodes: tracked::Tracked::default(),
            ime_bindings: HashMap::default(),
            accessibility_bindings: HashMap::default(),
            accessibility_semantics: HashMap::default(),
            root: None,
            handler_registry: crate::event_handler::HandlerRegistry::new(),
            property_write_logs: Vec::new(),
            property_paint_revision: 0,
            layout_restyle: Vec::new(),
            dirty_tracker: crate::interactive::DirtyTracker::new(),
            node_states: HashMap::default(),
            scroll_offsets: HashMap::default(),
            scroll_physics: HashMap::default(),
            viewport_cull_scrolls: std::collections::HashSet::default(),
            subtree_owners: owners::SubtreeOwners::default(),
            cull_viewport: Cell::new(None),
            paint_scroll: Cell::new((0.0, 0.0)),
            scroll_rows: Cell::new(false),
            scroll_row_nodes: RefCell::new(HashMap::default()),
            scroll_headings: RefCell::new(HashMap::default()),
            held_scrollbars: RefCell::new(HashMap::default()),
            z_raises: Cell::new(0),
            child_indexes: RefCell::new(HashMap::default()),
            subtree_cache: RefCell::new(subtree_cache::SubtreeCache::default()),
            node_scan: RefCell::new(None),
            text_synced_revision: Cell::new(None),
            scroll_painted: RefCell::new(HashMap::default()),
            scroll_applied: RefCell::new(HashMap::default()),
            scroll_painted_epoch: Cell::new(None),
            scroll_clock_ms: Cell::new(None),
            motion_nodes: RefCell::new((None, Vec::new())),
            scroll_seen: RefCell::new(HashMap::default()),
            scroll_off_rows_animating: Cell::new(false),
            cull_overscan: Cell::new(Reach::uniform(cull::CULL_OVERSCAN)),
            visible_anim_active: Cell::new(false),
            had_canvas_painted: Cell::new(false),
            had_retained_canvas_painted: Cell::new(false),
            retained_canvas_redraws: RefCell::new(Vec::new()),
            cross_stream_groups: RefCell::new(HashMap::default()),
            cross_stream_plan_key: RefCell::new(None),
            pending_backdrop_images: RefCell::new(NodeSet::default()),
            backdrop_placeholders: RefCell::new(None),
            skip_canvas_drawing: Cell::new(false),
            painted_node_ids: RefCell::new(HashSet::default()),
            painted_changes: Cell::new(0),
            painted_stable: RefCell::new((u64::MAX, u64::MAX, Arc::default())),
            motion_bindings: tracked::Tracked::default(),
            property_translation_nodes: HashSet::default(),
            binding_clip_bounds: RefCell::new(HashMap::default()),
            composite_bindings: RefCell::new(HashMap::default()),
            painted_unpromoted_binding: Cell::new(false),
            css_anim_paint_records: RefCell::new(HashMap::default()),
            css_backgrounds: RefCell::new(HashMap::default()),
            canvas_paint_records: RefCell::new(HashMap::default()),
            overlay_canvas_paint_records: RefCell::new(HashMap::default()),
            rows_canvas_paint_records: RefCell::new(HashMap::default()),
            unsplicable_canvases: RefCell::new(HashSet::default()),
            scroll_rows_depth: Cell::new(0),
            dynamic_regions: RefCell::new(HashMap::default()),
            suppress_region_capture: std::cell::Cell::new(false),
            previous_animation_status: RefCell::new(HashMap::default()),
            current_animation_status: RefCell::new(HashMap::default()),
            composite_promotion: RefCell::new(std::collections::HashSet::default()),
            css_anim_written: HashSet::default(),
            css_trans_written: HashSet::default(),
            css_layout_written: HashSet::default(),
            subtree_texture_candidates: RefCell::new(std::collections::HashSet::default()),
            motion_promotion: Cell::new(false),
            binding_ordinals: RefCell::new(HashMap::default()),
            bound_svg: Cell::new(false),
            motion_subtree_bake_registry: RefCell::new(
                crate::motion_texture_cache::MotionSubtreeBakeRegistry::empty(),
            ),
            settled_streak: RefCell::new(HashMap::default()),
            last_scroll_tick_us: None,
            scale_factor: 1.0,
            animations: Weak::new(),
            tree_hash: None,
            tree_topology_hash: None,
            node_hashes: HashMap::default(),
            node_own_topology: HashMap::default(),
            children_rebuilt: false,
            children_changed: Vec::new(),
            subtrees_rebuilt: Vec::new(),
            incoming_hashes: HashMap::default(),
            layout_bounds_storages: HashMap::default(),
            element_registry: Arc::new(ElementRegistry::new()),
            scroll_refs: HashMap::default(),
            active_scroll_refs: Vec::new(),
            last_scroll_target: None,
            scroll_gesture: Default::default(),
            on_ready_callbacks: HashMap::new(),
            stylesheet: None,
            authored_stylesheet: None,
            viewport: None,
            media_environment: Default::default(),
            media_matches: Vec::new(),
            state_style_table: RefCell::new(crate::state_style_table::StateStyleTable::empty()),
            base_styles: HashMap::default(),
            props_replaced: Vec::new(),
            state_layers: HashMap::default(),
            dynamic_classes: HashMap::default(),
            base_taffy_styles: HashMap::default(),
            layout_animation_configs: HashMap::default(),
            layout_animations: HashMap::default(),
            previous_bounds: HashMap::default(),
            layout_animation_key_to_node: HashMap::new(),
            layout_animations_by_key: HashMap::new(),
            previous_bounds_by_key: HashMap::new(),
            // Visual animation system (FLIP-style)
            visual_animation_configs: HashMap::new(),
            visual_animation_key_to_node: HashMap::new(),
            visual_animation_last_node: HashMap::new(),
            visual_animations: HashMap::new(),
            previous_visual_bounds: HashMap::new(),
            // CSS animation/transition system (shared with scheduler thread)
            css_anim_store: Arc::new(Mutex::new(crate::render_state::CssAnimationStore::new())),
            hover_css_animations: HashSet::default(),
            complex_state_affected: HashSet::default(),
            flip_previous_bounds: HashMap::new(),
            flip_animations: HashMap::new(),
            flip_bound: HashMap::default(),
            visual_rows: HashMap::default(),
            visual_rows_refused: Cell::new(false),
            visual_rows_stale: Cell::new(false),
            visual_carried: None,
            css_bound: HashMap::default(),
            css_trans_bound: HashSet::default(),
            css_painted: RefCell::new(HashMap::default()),
            mouse_move_pipeline_cache: std::sync::atomic::AtomicI8::new(0),
            // Phase 1 stable-id foundation — see `project_stable_node_id_design`.
            stable_to_layout: HashMap::default(),
            layout_to_stable: HashMap::default(),
            build_generation: 0,
            accessibility_focus: None,
            accessibility_viewport: (0.0, 0.0),
            build_epoch: 0,
        }
    }

    /// Invalidate the cached `mouse_move_pipeline_needed` predicate.
    /// Call from any mutation site that could change handler
    /// registration, stylesheet pointer-state rules, or per-node
    /// `cursor:` props. Cheap (one relaxed atomic store).
    pub fn invalidate_mouse_move_pipeline_cache(&self) {
        self.mouse_move_pipeline_cache
            .store(0, std::sync::atomic::Ordering::Relaxed);
    }

    /// Returns `true` when a bare mouse-move event needs the full
    /// pointer pipeline (hit_test, hover diff, drag delta, cursor
    /// resolve). Returns `false` for static UIs with no handlers,
    /// no `:hover`/`:active`/`:focus` rules, and no `cursor:` styles
    /// — those can skip the entire `Event::Input` branch on every
    /// move.
    ///
    /// Lazily computed on first read after invalidation; subsequent
    /// reads are a single relaxed atomic load. The recompute walks
    /// the handler registry once and the render-node map once, so
    /// even invalidating per frame is cheap.
    pub fn mouse_move_pipeline_needed(&self) -> bool {
        use std::sync::atomic::Ordering;
        let cached = self.mouse_move_pipeline_cache.load(Ordering::Relaxed);
        if cached != 0 {
            return cached == 2;
        }
        let needed = self.handler_registry.has_any_pointer_handler()
            || self
                .stylesheet
                .as_ref()
                .is_some_and(|s| s.has_pointer_state_rules())
            || self.has_any_cursor_style();
        self.mouse_move_pipeline_cache
            .store(if needed { 2 } else { 1 }, Ordering::Relaxed);
        needed
    }

    /// Set the animation scheduler for scroll bounce animations
    pub fn set_animations(&mut self, scheduler: &Arc<Mutex<AnimationScheduler>>) {
        self.animations = Arc::downgrade(scheduler);
        // Update any existing scroll physics with the scheduler
        for physics in self.scroll_physics.values() {
            if let Some(scheduler_arc) = self.animations.upgrade() {
                physics.lock().unwrap().set_scheduler(&scheduler_arc);
            }
        }
    }

    /// Get the shared CSS animation store
    ///
    /// Used to register a tick callback on the AnimationScheduler so the
    /// background thread can tick CSS animations/transitions at 120fps.
    pub fn css_anim_store(&self) -> Arc<Mutex<crate::render_state::CssAnimationStore>> {
        Arc::clone(&self.css_anim_store)
    }

    /// Set the shared CSS animation store (to reuse across tree rebuilds)
    ///
    /// Call this after tree creation to share the store with the scheduler's
    /// tick callback. The store persists across tree rebuilds.
    pub fn set_css_anim_store(
        &mut self,
        store: Arc<Mutex<crate::render_state::CssAnimationStore>>,
    ) {
        self.css_anim_store = store;
    }

    /// Set a shared external element registry
    ///
    /// This allows the WindowedContext to share the same registry for query operations.
    /// The registry is automatically populated during tree building.
    pub fn set_element_registry(&mut self, registry: Arc<ElementRegistry>) {
        self.element_registry = registry;
    }

    /// Set the DPI scale factor for this render tree
    ///
    /// This scales all layout positions and sizes by the given factor
    /// before rendering. Use this for HiDPI/Retina display support.
    ///
    /// # Arguments
    /// * `scale_factor` - The scale factor (1.0 = no scaling, 2.0 = 2x DPI)
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        self.scale_factor = scale_factor;
    }

    /// Get the current scale factor
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    // `debug_stats` moved to `renderer/queries.rs`.

    /// Get the root node ID
    pub fn root(&self) -> Option<LayoutNodeId> {
        self.root
    }

    /// The text colour a node ended up with, after the stylesheet and
    /// its inheritance pass.
    ///
    /// `None` means nothing set one, so the node paints in whatever
    /// default its element type carries. Exposed because "the label is
    /// the wrong colour" is otherwise only observable on screen.
    pub fn resolved_text_color(&self, id: LayoutNodeId) -> Option<[f32; 4]> {
        // Resolved by descending, the same rule the paint walk applies:
        // what a node set for itself, else what its nearest ancestor set.
        // `props.text_color` alone is only the node's OWN value now, so
        // reading it would miss everything inherited.
        //
        // The layout tree exposes children but no parent, so this walks
        // down from the root rather than up from `id`. It is a diagnostic
        // accessor, not a per-frame path.
        fn descend(
            tree: &RenderTree,
            node: LayoutNodeId,
            inherited: Option<[f32; 4]>,
            want: LayoutNodeId,
        ) -> Option<Option<[f32; 4]>> {
            let effective = tree
                .render_nodes
                .get(&node)
                .and_then(|n| n.props.text_color)
                .or(inherited);
            if node == want {
                return Some(effective);
            }
            for child in tree.layout_tree.children(node) {
                if let Some(found) = descend(tree, child, effective, want) {
                    return Some(found);
                }
            }
            None
        }

        let root = self.root?;
        descend(self, root, None, id).flatten()
    }

    // ========================================================================
    // Stable Node Identity (read API)
    // ========================================================================

    /// Resolve a `StableNodeId` to the current frame's `LayoutNodeId`.
    ///
    /// Returns `None` if the stable id was minted in a previous frame
    /// but its layout node no longer exists in the tree (its build
    /// generation didn't survive the most recent sweep).
    pub fn layout_id(&self, stable: crate::tree::StableNodeId) -> Option<LayoutNodeId> {
        self.stable_to_layout.get(&stable).copied()
    }

    /// Look up the `StableNodeId` minted for a given live `LayoutNodeId`.
    ///
    /// Returns `None` for layout nodes created outside the standard
    /// build walk (shouldn't happen — every node minted by
    /// `mint_stable_ids_walk` is registered here).
    pub fn stable_id(&self, layout: LayoutNodeId) -> Option<crate::tree::StableNodeId> {
        self.layout_to_stable.get(&layout).copied()
    }

    /// Resolve a `LayoutNodeId` to its `StableNodeId`, falling back
    /// to `StableNodeId::ROOT` with a `tracing::warn!` if no mapping
    /// is registered.
    ///
    /// Used by **registration** sites — collect_render_props inserting
    /// into handler_registry / css_anim_store / etc. — where every
    /// live node should have a minted stable id (mint runs before
    /// collect). A missing mapping there is a real bug worth
    /// surfacing.
    ///
    /// Event **dispatch** sites should NOT use this — they routinely
    /// see node ids that have just been removed by a rebuild
    /// (stale hit-test result, pending queued event). Those should
    /// use [`Self::stable_id`] (`Option`) and skip silently when
    /// the node is gone.
    pub(crate) fn stable_id_or_warn(&self, layout: LayoutNodeId) -> crate::tree::StableNodeId {
        match self.layout_to_stable.get(&layout).copied() {
            Some(stable) => stable,
            None => {
                tracing::warn!(
                    "stable_id_or_warn: layout node {:?} has no stable id mapping \
                     (mint_stable_ids_walk hasn't covered it) — falling back to ROOT",
                    layout,
                );
                crate::tree::StableNodeId::ROOT
            }
        }
    }

    /// Rebuild the scan when node structure or layout ancestry changes.
    fn with_node_scan<R>(&self, read: impl FnOnce(&NodeScan) -> R) -> R {
        let revision = self.render_nodes.revision();
        let layout_epoch = self.layout_tree.epoch();
        let mut scan = self.node_scan.borrow_mut();
        if scan
            .as_ref()
            .is_none_or(|s| s.revision != revision || s.layout_epoch != layout_epoch)
        {
            let mut found = NodeScan {
                revision,
                layout_epoch,
                has_glass: false,
                has_foreground: false,
                glass_branches: rustc_hash::FxHashSet::default(),
                foreground_branches: rustc_hash::FxHashSet::default(),
                canvases: Vec::new(),
                svgs: Vec::new(),
            };
            for (id, node) in self.render_nodes.iter() {
                let glass = node.props.is_glass();
                let foreground = node.props.layer == RenderLayer::Foreground;
                found.has_glass |= glass;
                found.has_foreground |= foreground;
                let glass_branch = glass || node.props.layer == RenderLayer::Glass;
                if glass_branch || foreground {
                    let ancestors = self.layout_tree.ancestors(*id);
                    if glass_branch {
                        found.glass_branches.insert(*id);
                        found.glass_branches.extend(ancestors.iter().copied());
                    }
                    // Ordinary children of glass paint in the foreground pass.
                    found.foreground_branches.insert(*id);
                    found.foreground_branches.extend(ancestors);
                }
                if matches!(node.element_type, ElementType::Canvas(_)) {
                    found.canvases.push(*id);
                }
                if self.element_registry.get_element_type(*id) == Some("svg") {
                    found.svgs.push(*id);
                }
            }
            *scan = Some(found);
        }
        read(scan.as_ref().expect("scan was just made"))
    }

    /// Current build generation. Bumped each full rebuild. Subsystems
    /// that key on `StableNodeId` stamp this on their entries so a
    /// post-build sweep can evict anything that didn't survive the
    /// most recent build pass.
    pub fn build_generation(&self) -> u64 {
        self.build_generation
    }

    /// Drop handler-registry entries whose stable id no longer
    /// maps to a live layout node. Called at the end of every
    /// build pass so subtrees that disappeared in this rebuild
    /// don't leak closures.
    ///
    /// Replaces today's destructive wipe-and-re-register pattern:
    /// handlers for nodes whose stable id survives the build pass
    /// stay resident in the registry, getting their closure entry
    /// overwritten in-place by the new build's
    /// `handler_registry.register(stable, fresh_handlers)`. Only
    /// genuinely-removed nodes lose their entry.
    pub(crate) fn sweep_stale_handlers(&mut self) {
        // A node that did not survive the build is unmounted: its `on_unmount` handlers run,
        // after the registry no longer holds it. They get its stable id and no live node.
        let live = &self.stable_to_layout;
        let unmounted = self
            .handler_registry
            .take_unmounted(|stable| live.contains_key(&stable));
        for (stable, handlers) in unmounted {
            let mut ctx = crate::event_handler::EventContext::new(
                blinc_core::events::event_types::UNMOUNT,
                crate::tree::LayoutNodeId::default(),
            );
            ctx.stable_id = stable;
            handlers.dispatch(&ctx);
        }
    }

    /// Drop CSS animation and transition entries whose stable id no
    /// longer has a live mapping in `stable_to_layout`. Called after
    /// `mint_stable_ids_walk` in every rebuild path so survivors of a
    /// subtree rebuild (same stable id re-minted on a fresh
    /// LayoutNodeId) keep their `ActiveCssAnimation` intact while
    /// genuinely-removed entries are evicted. Replaces the eager
    /// per-node drain that used to live in `remove_subtree_nodes` —
    /// see the comment there for why eager drain caused the
    /// cn-context-menu submenu-hover opacity flicker.
    pub(crate) fn sweep_stale_css_animations(&mut self) {
        let live = &self.stable_to_layout;
        if let Ok(mut store) = self.css_anim_store.lock() {
            store
                .animations
                .retain(|stable, _| live.contains_key(stable));
            store
                .transitions
                .retain(|stable, _| live.contains_key(stable));
        }
    }

    /// Fill in `stable_key` on `LayoutAnimationConfig` entries that
    /// don't already have one, using the freshly-minted
    /// `StableNodeId` for each node. Run right after
    /// `mint_stable_ids_walk` so the existing keyed-survival path
    /// (`previous_bounds_by_key` + `layout_animations_by_key`)
    /// becomes the only path — animations whose user-supplied config
    /// didn't bother with `stable_key` survive rebuilds for free
    /// because the auto-key is deterministic across builds.
    ///
    /// Visual animations (`VisualAnimationConfig::key`) already
    /// require a non-empty key, so no companion pass is needed
    /// there.
    pub(crate) fn auto_fill_animation_stable_keys(&mut self) {
        let layout_to_stable = &self.layout_to_stable;
        for (node_id, config) in self.layout_animation_configs.iter_mut() {
            if config.stable_key.is_some() {
                continue;
            }
            if let Some(stable) = layout_to_stable.get(node_id) {
                config.stable_key = Some(format!("auto:{}", stable.to_raw()));
            }
        }
    }

    /// Insert into both mapping directions. Pulled out so the walk
    /// reads as a flat recursion without map-bookkeeping noise.
    fn register_stable(&mut self, stable: crate::tree::StableNodeId, layout: LayoutNodeId) {
        // Collision check: two different layout nodes hashing to the
        // same stable id would corrupt the map (a `child_a` lookup
        // would return `child_b`'s layout id). Log and skip the second
        // insert — caller's tree shape is degenerate.
        if let Some(prev) = self.stable_to_layout.get(&stable)
            && *prev != layout
        {
            tracing::warn!(
                "StableNodeId collision: {:?} maps to {:?} and {:?}; \
                     second registration dropped (rebuild stability for the \
                     second node may suffer)",
                stable,
                prev,
                layout,
            );
            return;
        }
        self.stable_to_layout.insert(stable, layout);
        self.layout_to_stable.insert(layout, stable);
    }

    /// Whether the most recently completed paint pass touched any
    /// node that drives a per-frame redraw — Canvas elements,
    /// motion-bound elements, or elements with an active motion
    /// state. Reset to `false` at the start of `render_with_motion`
    /// and set during the paint walk for any non-culled node that
    /// matches the criteria above. Callers (typically the event
    /// loop's end-of-frame redraw decision) use this to gate the
    /// animation-redraw signal: if all active animations are tied
    /// to off-screen (viewport-culled) subtrees, the chain stops
    /// until input or scroll brings them back into view.
    pub fn visible_anim_active(&self) -> bool {
        self.visible_anim_active.get()
    }

    /// Manually mark the visible-animation flag. Called by the
    /// compositor fast path when `apply_binding_deltas` detects a
    /// motion binding that actually moved this frame — without it,
    /// Phase 5's redraw chain dies because the walker (which is the
    /// other writer of this flag) didn't run.
    ///
    /// The flag is reset to `false` at the start of every full paint
    /// (`render_with_motion`), so a stale `true` from a previous
    /// fast-path frame can't keep the chain alive forever — the
    /// next full paint will clear it and the walker / fast path
    /// will set it again only if there's still active work.
    pub fn set_visible_anim_active(&self, value: bool) {
        self.visible_anim_active.set(value);
    }

    /// Whether the paint walker painted at least one in-viewport
    /// canvas in the most recent full paint. Read by the windowed
    /// app's fast-path gate to bail to a full paint when any canvas
    /// is on screen — canvases re-run their draw callback every
    /// frame and the cached primitives go stale instantly. See
    /// `had_canvas_painted` field doc for more.
    pub fn had_canvas_painted(&self) -> bool {
        self.had_canvas_painted.get()
    }

    /// The canvases painted on rows (in a scroll container or under a bound node) on the last
    /// full paint, with ranges into the dynamic batch.
    pub fn rows_canvas_paint_records(&self) -> std::cell::Ref<'_, NodeMap<CanvasPaintRecord>> {
        self.rows_canvas_paint_records.borrow()
    }

    /// Record that the callback of the canvas at `node` drew something a replay cannot splice into
    /// the dynamic batch: layers, ordered draws, meshes, GPU passes or foreground content. Later
    /// paints keep it with its batch, as a canvas rows cannot move is kept.
    pub fn mark_canvas_unsplicable(&self, node: LayoutNodeId) {
        self.unsplicable_canvases.borrow_mut().insert(node);
    }

    /// Whether a replay found the canvas at `node` to draw what a splice cannot hold.
    pub(crate) fn canvas_is_unsplicable(&self, node: LayoutNodeId) -> bool {
        self.unsplicable_canvases.borrow().contains(&node)
    }

    /// Whether the last full paint retained a dynamic canvas in its owning batch.
    /// Such callbacks must repaint with their owning commands each frame.
    pub fn had_retained_canvas_painted(&self) -> bool {
        self.had_retained_canvas_painted.get()
    }

    /// Whether a canvas painted on rows asks for another frame.
    pub fn rows_canvas_wants_frames(&self) -> bool {
        self.rows_canvas_paint_records
            .borrow()
            .values()
            .any(CanvasPaintRecord::wants_frames)
    }

    /// Whether a canvas painted on the last full paint asks for another
    /// frame. Overlay-subtree canvases are not counted.
    pub fn canvas_wants_frames(&self) -> bool {
        self.canvas_paint_records
            .borrow()
            .values()
            .chain(self.rows_canvas_paint_records.borrow().values())
            .any(CanvasPaintRecord::wants_frames)
            || self
                .retained_canvas_redraws
                .borrow()
                .iter()
                .any(|wants| wants.as_ref().is_none_or(|wants| wants()))
    }

    /// Setter for `had_canvas_painted`. Called by the paint walker
    /// (reset to `false` at the top of `render_with_motion`, set to
    /// `true` whenever a Canvas node intersects the viewport).
    pub fn set_had_canvas_painted(&self, value: bool) {
        self.had_canvas_painted.set(value);
    }

    /// Whether the walker should skip invoking canvas `render_fn`s
    /// on the next full paint while still recording each canvas's
    /// paint state. The layer compositor sets this to `true` before
    /// the static-cache paint so canvas regions in the cached
    /// texture stay transparent — fresh canvas content is then
    /// overlaid on top each frame.
    pub fn skip_canvas_drawing(&self) -> bool {
        self.skip_canvas_drawing.get()
    }

    /// Setter for [`Self::skip_canvas_drawing`].
    pub fn set_skip_canvas_drawing(&self, value: bool) {
        self.skip_canvas_drawing.set(value);
    }

    /// Borrow the set of node ids that the paint walker rendered in
    /// the most recent frame.
    ///
    /// Use the returned guard to filter `STATEFUL_ANIMATIONS` registry
    /// entries down to those whose node is on screen — see
    /// `stateful::has_visible_animating_statefuls`. The set is rebuilt
    /// fresh by every `render_with_motion` call, so callers should
    /// read it after the paint pass and before the next frame begins.
    pub fn painted_node_ids(&self) -> std::cell::Ref<'_, NodeSet> {
        self.painted_node_ids.borrow()
    }

    /// Borrow the map of motion-bound nodes → composite-path metadata
    /// captured during the most recent paint. The Phase-4 fast path
    /// reads from this to delta-apply translate / scale / rotate /
    /// opacity to the cached `GpuPrimitive` buffer without re-walking
    /// the tree. Populated by `render_layer_with_motion` whenever a
    /// node with `motion_bindings.is_any_animating()` is painted;
    /// stale entries (for nodes that didn't paint this frame) are
    /// cleared at the top of every full paint.
    pub fn composite_bindings(&self) -> std::cell::Ref<'_, NodeMap<CompositeBindingMeta>> {
        self.composite_bindings.borrow()
    }

    /// The ordinal each motion-bound node was given in the last paint, which its primitives and
    /// its text carry.
    pub fn binding_ordinals(&self) -> std::cell::Ref<'_, NodeMap<u32>> {
        self.binding_ordinals.borrow()
    }

    /// Whether the last paint found an SVG inside a motion-bound node.
    pub fn bound_subtree_has_svg(&self) -> bool {
        self.bound_svg.get()
    }

    /// Allow or forbid baking motion-bound subtrees to textures. A tree starts with it forbidden
    /// and a renderer sets it for each frame. Set before the animation status is computed.
    pub fn set_motion_promotion(&self, enabled: bool) {
        self.motion_promotion.set(enabled);
    }

    /// Whether the last full paint drew every motion-bound node into a
    /// promoted composite layer and recorded no composite binding. Moving
    /// bindings then leave the cached batches unchanged: each layer is
    /// blitted at its current transform.
    pub fn motion_output_promoted(&self) -> bool {
        !self.motion_bindings.is_empty()
            && !self.painted_unpromoted_binding.get()
            && self.composite_bindings.borrow().is_empty()
    }

    /// Mutable accessor for the composite-bindings map. Used by the
    /// paint walker to insert/update entries during the walk, and by
    /// the Phase-4 fast path to update `last_*` values after a
    /// delta-apply succeeds (so the next frame's delta is computed
    /// against the value just written to the GPU, not the original
    /// paint-time value — otherwise the second fast-path frame would
    /// double-apply).
    pub fn composite_bindings_mut(&self) -> std::cell::RefMut<'_, NodeMap<CompositeBindingMeta>> {
        self.composite_bindings.borrow_mut()
    }

    /// Borrow the map of CSS-animated nodes the walker recorded on
    /// the most recent full paint. Phase 4's `apply_css_deltas`
    /// iterates this to patch primitives + layer configs from
    /// current `css_anim_store` values without re-walking.
    pub fn css_anim_paint_records(&self) -> std::cell::Ref<'_, NodeMap<CssAnimPaintMeta>> {
        self.css_anim_paint_records.borrow()
    }

    /// Mutable accessor for the same map. Used by the walker during
    /// the paint walk to insert entries, and by `apply_css_deltas`
    /// to write `last_*` values back after a successful patch so
    /// the next frame's delta is computed against what's actually
    /// in the GPU batch.
    pub fn css_anim_paint_records_mut(&self) -> std::cell::RefMut<'_, NodeMap<CssAnimPaintMeta>> {
        self.css_anim_paint_records.borrow_mut()
    }

    /// Borrow the map of canvases the walker captured on the most
    /// recent full paint. The compositor fast path iterates this to
    /// re-invoke each canvas's `render_fn` and splice the resulting
    /// primitives back into the cached batch in place.
    pub fn canvas_paint_records(&self) -> std::cell::Ref<'_, NodeMap<CanvasPaintRecord>> {
        self.canvas_paint_records.borrow()
    }

    /// Mutable variant of [`Self::canvas_paint_records`] for the
    /// fast path to update `primitive_range` if a re-paint emits
    /// a different number of primitives than the cached entry
    /// recorded.
    pub fn canvas_paint_records_mut(&self) -> std::cell::RefMut<'_, NodeMap<CanvasPaintRecord>> {
        self.canvas_paint_records.borrow_mut()
    }

    /// Borrow the overlay-subtree canvas pool. Same lifecycle as
    /// `canvas_paint_records`; entries here belong to canvases
    /// emitted inside an `is_overlay_root` ancestor, dispatched
    /// AFTER the popover's dyn-batch overlay pass.
    pub fn overlay_canvas_paint_records(&self) -> std::cell::Ref<'_, NodeMap<CanvasPaintRecord>> {
        self.overlay_canvas_paint_records.borrow()
    }

    /// Mutable variant of [`Self::overlay_canvas_paint_records`].
    pub fn overlay_canvas_paint_records_mut(
        &self,
    ) -> std::cell::RefMut<'_, NodeMap<CanvasPaintRecord>> {
        self.overlay_canvas_paint_records.borrow_mut()
    }

    /// Borrow the Compositor v2 dynamic-region map. Populated by the
    /// walker for every node classified as
    /// [`AnimationStatus::Animating`]; consumed each frame by the
    /// compositor's per-region dispatch path.
    pub fn dynamic_regions(&self) -> std::cell::Ref<'_, NodeMap<DynamicRegion>> {
        self.dynamic_regions.borrow()
    }

    /// Stop the walker recording regions for the duration of a re-walk.
    ///
    /// While set, `record_dynamic_region` drops everything handed to it.
    pub fn set_region_capture_suppressed(&self, suppressed: bool) {
        self.suppress_region_capture.set(suppressed);
    }

    /// Record a region unless capture is suppressed.
    pub(crate) fn record_dynamic_region(&self, node: LayoutNodeId, region: DynamicRegion) {
        if self.suppress_region_capture.get() {
            return;
        }
        self.dynamic_regions.borrow_mut().insert(node, region);
    }

    /// Mutable variant of [`Self::dynamic_regions`].
    pub fn dynamic_regions_mut(&self) -> std::cell::RefMut<'_, NodeMap<DynamicRegion>> {
        self.dynamic_regions.borrow_mut()
    }

    /// Compute the animation status for every node that has any
    /// known animation source.
    ///
    /// Inputs consulted:
    /// - `motion_bindings` (`is_any_animating` on each)
    /// - `render_nodes` for `ElementType::Canvas` presence
    /// - [`Self::css_anim_store`] for active CSS keyframes /
    ///   transitions, looked up by `StableNodeId`
    ///
    /// Applies hysteresis via the internal `settled_streak` map:
    /// once a node is `Animating`, it must spend
    /// [`SETTLED_STREAK_THRESHOLD`] consecutive frames classified
    /// as `Static` before it's allowed to leave the dynamic set.
    /// This is what prevents under-damped springs from flapping a
    /// node in and out of the dynamic set as the value oscillates
    /// sub-pixel around the target.
    ///
    /// Returned vector is keyed by `LayoutNodeId`; only nodes with
    /// at least one possible animation source appear (nodes with
    /// none are implicitly `Static`).
    ///
    /// Cost: linear in `motion_bindings.len()` + canvas-node count
    /// + css animation/transition count. No tree traversal.
    pub fn compute_animation_status(&self) -> Vec<(LayoutNodeId, AnimationStatus)> {
        use std::collections::HashSet;

        // Step 1: collect candidate nodes from each source. A node
        // can appear in more than one; precedence resolves below.
        let mut candidates: NodeSet = HashSet::default();
        let mut canvas_nodes: NodeSet = HashSet::default();
        let mut motion_animating: NodeSet = HashSet::default();
        let mut css_animating: NodeSet = HashSet::default();

        // Motion bindings: every node with a `MotionBindings` entry
        // is a candidate; the entry's `is_any_animating` decides
        // whether it's currently Animating-ish.
        for (node, bindings) in self.motion_bindings.iter() {
            candidates.insert(*node);
            if bindings.is_any_animating() {
                motion_animating.insert(*node);
            }
        }

        // Canvases: every `ElementType::Canvas` is always animating
        // (the closure can produce different output every frame).
        self.with_node_scan(|scan| {
            for node in &scan.canvases {
                candidates.insert(*node);
                canvas_nodes.insert(*node);
            }
        });

        // CSS animations / transitions: keyed by StableNodeId. Map
        // back to LayoutNodeId via `stable_to_layout`. Filter on
        // `is_playing` — `CssAnimationStore` deliberately keeps
        // settled / completed transitions in the map so the
        // same-target guard in `detect_and_start_transitions` can
        // match against them. Counting those settled entries as
        // `Animating(Css)` would mark every cn_demo button that
        // EVER hovered as perpetually dynamic, forcing the walker
        // to push them through `dynamic_batch` on every slow paint
        // forever and bloating the per-region re-walk set on the
        // CSS-only fast path. The active-animation check (`is_playing`)
        // matches `has_active_animations` / `has_active_transitions`
        // for the same reason.
        // Composite-promotion set: every CSS-animated node whose
        // current_properties pass `is_composite_promotable()`. Built
        // alongside `css_animating` so the walker can pick up both
        // signals on the same `current_animation_status.borrow()`
        // dance.
        let mut composite_promotion: NodeSet = HashSet::default();
        if let Ok(store) = self.css_anim_store.lock() {
            for (stable, anim) in store.animations.iter() {
                if !anim.is_playing {
                    continue;
                }
                if let Some(layout) = self.stable_to_layout.get(stable).copied() {
                    candidates.insert(layout);
                    css_animating.insert(layout);
                    if self.css_layer_bakeable(layout, &anim.current_properties) {
                        composite_promotion.insert(layout);
                    }
                }
            }
            for (stable, trans) in store.transitions.iter() {
                if !trans.is_playing {
                    continue;
                }
                if let Some(layout) = self.stable_to_layout.get(stable).copied() {
                    candidates.insert(layout);
                    css_animating.insert(layout);
                    if self.css_transition_bakeable(layout, &trans.current_properties) {
                        composite_promotion.insert(layout);
                    }
                }
            }
        }

        // Step 2: classify each candidate. Precedence:
        // Canvas > Motion > Css. Hysteresis pushes a node toward
        // `Animating` if it was animating recently.
        let mut result: Vec<(LayoutNodeId, AnimationStatus)> = Vec::with_capacity(candidates.len());
        let mut streak_writer = self.settled_streak.borrow_mut();
        // A node with no animation source is static without a cooldown; one that comes back
        // starts a new streak.
        streak_writer.retain(|node, _| candidates.contains(node));
        for node in candidates {
            let raw_status = if canvas_nodes.contains(&node) {
                // Canvases are unconditionally animating — no
                // hysteresis concept (no target to settle against).
                AnimationStatus::Animating(AnimatedKind::Canvas)
            } else if motion_animating.contains(&node) {
                AnimationStatus::Animating(AnimatedKind::Motion)
            } else if css_animating.contains(&node) {
                AnimationStatus::Animating(AnimatedKind::Css)
            } else {
                AnimationStatus::Static
            };

            let final_status = match raw_status {
                AnimationStatus::Animating(_) => {
                    // Reset the settled-streak counter; we're moving
                    // again.
                    streak_writer.insert(node, 0);
                    raw_status
                }
                AnimationStatus::Static => {
                    // Possibly inside the hysteresis window. Bump
                    // the counter and decide whether we've waited
                    // long enough to move back to the static set.
                    let entry = streak_writer.entry(node).or_insert(0);
                    *entry = entry.saturating_add(1);
                    if *entry >= SETTLED_STREAK_THRESHOLD {
                        streak_writer.remove(&node);
                        AnimationStatus::Static
                    } else {
                        // Still in the cooldown window — keep the
                        // node in the dynamic set under whatever
                        // kind it was animating last. Defaults to
                        // `Motion` if we never saw a prior
                        // classification (e.g. first frame after a
                        // structural rebuild).
                        let prev = self
                            .previous_animation_status
                            .borrow()
                            .get(&node)
                            .copied()
                            .unwrap_or(AnimationStatus::Animating(AnimatedKind::Motion));
                        match prev {
                            AnimationStatus::Animating(_) => prev,
                            AnimationStatus::Static => {
                                AnimationStatus::Animating(AnimatedKind::Motion)
                            }
                        }
                    }
                }
            };

            result.push((node, final_status));
        }
        drop(streak_writer);

        // Mirror the result into the live map the walker reads from
        // each frame. Keeping the side-effect inside the compute
        // function means there's no way to forget to repopulate it
        // before the walker runs; callers stay pure consumers of the
        // returned `Vec` (used for transition detection, tracing,
        // etc.).
        {
            let mut current = self.current_animation_status.borrow_mut();
            current.clear();
            current.reserve(result.len());
            for (node, status) in &result {
                current.insert(*node, *status);
            }
        }
        // Mirror the composite-promotion set into its live map for
        // the walker's CSS bracket. We intersect with the actually-
        // animating CSS set (post-hysteresis) so settled nodes still
        // in their cooldown window don't get promoted on a frame
        // where their `current_properties` happens to be empty.
        {
            let mut promo = self.composite_promotion.borrow_mut();
            promo.clear();
            for node in &composite_promotion {
                if matches!(
                    result.iter().find(|(n, _)| n == node).map(|(_, s)| *s),
                    Some(AnimationStatus::Animating(AnimatedKind::Css))
                ) {
                    promo.insert(*node);
                }
            }
        }

        // Phase 4.1: subtree-as-texture detection runs alongside the
        // animation-status classification so every caller picks up
        // both maps off the same compute pass. Cheap — bounded by
        // the actively-animating motion-binding count, not the tree
        // size.
        self.compute_subtree_texture_candidates();

        result
    }

    /// Phase 4.1 — Detect subtree roots that are safe to bake into a
    /// GPU texture and animate as a single primitive.
    ///
    /// A node `R` is a *texture-safe* candidate when:
    ///
    /// 1. `R` has motion bindings currently mid-flight. `MotionBindings`
    ///    only exposes transform / opacity properties, so the
    ///    "transform-or-opacity-only motion" predicate of the v2 design
    ///    is satisfied by definition for any animating root.
    /// 2. Every descendant of `R` (excluding `R` itself) has *no*
    ///    independent dynamic source:
    ///    - no own motion binding mid-flight,
    ///    - no `ElementType::Canvas` (unconditionally dynamic),
    ///    - no CSS keyframe animation playing,
    ///    - no CSS transition playing.
    ///
    /// When `R` qualifies, its rendered output is stable across frames
    /// modulo the parent transform/opacity — exactly the case where
    /// re-rasterizing the subtree every frame is wasted work and
    /// blitting a cached texture suffices.
    ///
    /// Phase 4.1 is foundation only: the resulting set is observable
    /// via [`Self::subtree_texture_candidates`] / [`Self::is_subtree_texture_candidate`]
    /// but no consumer reads it yet. Phase 4.2 (texture-baking
    /// infrastructure) and Phase 4.3 (bake-at-motion-start hook) are
    /// the first consumers.
    ///
    /// Cost: O(animating_roots × avg_subtree_size). For typical UIs
    /// (toast / drawer / dialog enter, switch thumb translate) the
    /// animating root count is 1-3 and the subtree size is dozens of
    /// nodes — sub-microsecond at the scale that matters. Called once
    /// per frame as a side-effect of [`Self::compute_animation_status`].
    pub fn compute_subtree_texture_candidates(&self) {
        if !self.motion_promotion.get() {
            self.subtree_texture_candidates.borrow_mut().clear();
            let _demoted = self.demote_lapsed_motion_bake_records();
            return;
        }
        let mut candidates = NodeSet::default();

        // Step 1: gather actively-animating motion-binding roots. The
        // disqualifier walk below short-circuits on the first bad
        // descendant, so this filter keeps the walk count tight.
        let animating_roots: Vec<LayoutNodeId> = self
            .motion_bindings
            .iter()
            .filter_map(|(node, bindings)| {
                if bindings.is_any_animating() {
                    Some(*node)
                } else {
                    None
                }
            })
            .collect();

        if animating_roots.is_empty() {
            // Common case (truly static UI). Skip the lock + alloc and
            // just clear the live map. Fall through to the demote
            // pass so any lingering P4.2 bake records get cleaned up
            // (e.g. motion ended last frame, the candidate set is now
            // empty, but the registry still carries a Baked entry).
            self.subtree_texture_candidates.borrow_mut().clear();
            let _demoted = self.demote_lapsed_motion_bake_records();
            return;
        }

        // Step 2: snapshot the CSS animation store once for the whole
        // pass. Locking per-descendant would serialise the walk against
        // the scheduler's tick thread; one lock per pass is the right
        // granularity.
        let css_store = self.css_anim_store.lock().ok();
        let css_animations_playing: crate::tree::StableSet = css_store
            .as_ref()
            .map(|s| {
                s.animations
                    .iter()
                    .filter_map(|(stable, anim)| anim.is_playing.then_some(*stable))
                    .chain(
                        s.transitions
                            .iter()
                            .filter_map(|(stable, t)| t.is_playing.then_some(*stable)),
                    )
                    .collect()
            })
            .unwrap_or_default();
        drop(css_store);

        // Step 3: for each animating root, walk its layout-tree
        // descendants and disqualify on any independent source.
        for root in animating_roots {
            if self.subtree_has_no_independent_animation(root, &css_animations_playing) {
                candidates.insert(root);
            }
        }

        let mut writer = self.subtree_texture_candidates.borrow_mut();
        *writer = candidates;
        drop(writer);

        // Phase 4.2 — prune motion-subtree bake records whose node is
        // no longer a candidate. Demoted ids are intentionally
        // dropped here (P4.3 wires the GPU-release callback). Until
        // then, the bookkeeping cleans itself up cleanly even though
        // no GPU textures actually exist yet.
        let _demoted = self.demote_lapsed_motion_bake_records();
    }

    /// Return true when no descendant of `root` (excluding `root`
    /// itself) carries an independent dynamic source.
    ///
    /// "Independent" means a source that would invalidate the texture
    /// every frame even though the root's motion binding is the only
    /// thing the caller expected to change. Triple disqualifier: own
    /// motion binding mid-flight, Canvas element type, or active CSS
    /// keyframe / transition (looked up via the supplied stable-id
    /// set so a single store-lock covers the whole pass).
    fn subtree_has_no_independent_animation(
        &self,
        root: LayoutNodeId,
        css_animations_playing: &crate::tree::StableSet,
    ) -> bool {
        // Iterative DFS over the layout tree. Reusable Vec keeps the
        // hot per-frame call from re-allocating on small subtrees.
        let mut stack: Vec<LayoutNodeId> = self.layout_tree.children(root);
        while let Some(node) = stack.pop() {
            // Disqualifier 1: own motion binding mid-flight.
            if let Some(bindings) = self.motion_bindings.get(&node)
                && bindings.is_any_animating()
            {
                return false;
            }
            // Disqualifier 2: Canvas — content changes every frame
            // regardless of motion-binding state, so a cached texture
            // would go stale immediately.
            if let Some(render_node) = self.render_nodes.get(&node)
                && matches!(render_node.element_type, ElementType::Canvas(_))
            {
                return false;
            }
            // Disqualifier 3: CSS keyframe / transition playing on
            // this node. Looked up via the pre-built stable-id set so
            // we don't relock the store per descendant.
            if let Some(stable) = self.layout_to_stable.get(&node).copied()
                && css_animations_playing.contains(&stable)
            {
                return false;
            }
            // Continue walking down.
            stack.extend(self.layout_tree.children(node));
        }
        true
    }

    /// Borrow the current frame's subtree-as-texture candidate set —
    /// populated as a side-effect of [`Self::compute_animation_status`]
    /// via [`Self::compute_subtree_texture_candidates`]. Phase 4.1 is
    /// foundation only; no in-tree consumer reads this yet.
    pub fn subtree_texture_candidates(&self) -> std::cell::Ref<'_, NodeSet> {
        self.subtree_texture_candidates.borrow()
    }

    /// Phase 4.1 helper — true when `node` is the root of a
    /// transform/opacity-only motion-bound subtree with no descendant
    /// dynamism. See [`Self::compute_subtree_texture_candidates`].
    pub fn is_subtree_texture_candidate(&self, node: LayoutNodeId) -> bool {
        self.subtree_texture_candidates.borrow().contains(&node)
    }

    /// Phase 4.2 — insert (or refresh) a `Pending` bake record for
    /// `node`. The walker treats Pending nodes the same as
    /// non-candidates: emits primitives normally. The end-of-paint
    /// hook (P4.3) rasterizes those primitives and flips the record
    /// to [`MotionBakeState::Baked`](crate::motion_texture_cache::MotionBakeState::Baked).
    ///
    /// Idempotent on already-Pending records — refreshes bounds /
    /// generation but doesn't reset state. Use
    /// [`Self::invalidate_motion_subtree_bake`] to force a re-bake.
    pub fn prepare_motion_subtree_bake(
        &self,
        node: LayoutNodeId,
        bounds: crate::element::ElementBounds,
    ) -> bool {
        self.motion_subtree_bake_registry
            .borrow_mut()
            .prepare(node, bounds, self.build_generation)
    }

    /// Phase 4.2 — flip a bake record to `Baked` after the GPU
    /// rasterization succeeds. P4.3 plugs the call site once the
    /// offscreen render pass + `LayerTextureCache.acquire` wiring
    /// lands. No-op when no record exists for `node` (caller's bake
    /// fired on a stale candidate).
    pub fn mark_motion_subtree_baked(&self, node: LayoutNodeId) -> bool {
        self.motion_subtree_bake_registry
            .borrow_mut()
            .mark_baked(node)
    }

    /// Phase 4.2 — flip a bake record to `Invalidated`. P4.4
    /// invalidation triggers (descendant structural rebuild,
    /// non-transform binding fire, descendant CSS animation toggle,
    /// bounds change, etc.) call this; the walker reverts to normal
    /// emission on the next paint. If the node is still a candidate
    /// on the next frame, the bake hook re-rasterizes and flips back
    /// to `Baked`.
    pub fn invalidate_motion_subtree_bake(&self, node: LayoutNodeId) -> bool {
        self.motion_subtree_bake_registry
            .borrow_mut()
            .invalidate(node)
    }

    /// Phase 4.2 — read a bake record. Returns `None` when no record
    /// exists (the walker should emit primitives normally) or `Some`
    /// with the current state.
    pub fn motion_subtree_bake_record(
        &self,
        node: LayoutNodeId,
    ) -> Option<crate::motion_texture_cache::MotionSubtreeBakeRecord> {
        self.motion_subtree_bake_registry.borrow().get(node)
    }

    /// Phase 4.2 — number of tracked bake records. Diagnostics +
    /// P4.5 LRU pressure heuristics.
    pub fn motion_subtree_bake_count(&self) -> usize {
        self.motion_subtree_bake_registry.borrow().len()
    }

    /// Phase 4.2 — drop every bake record whose node is no longer in
    /// the live `subtree_texture_candidates` set. Called once per
    /// frame as the tail of
    /// [`Self::compute_subtree_texture_candidates`]; returns the
    /// demoted node ids so the GPU-side caller can release the
    /// corresponding pooled textures back to the
    /// [`LayerTextureCache`](https://docs.rs/wgpu).
    ///
    /// Borrows the candidate set and the registry separately, so the
    /// detection pass's `RefCell` guards don't overlap with this
    /// borrow.
    pub fn demote_lapsed_motion_bake_records(&self) -> Vec<LayoutNodeId> {
        // Clone the candidate ids out of the RefCell guard first so
        // the borrow ends before we take the registry's `borrow_mut`.
        // The clone is bounded by the count of actively-animating
        // motion-bound roots — typically 0-3 in cn_demo scenarios.
        let active: NodeSet = self
            .subtree_texture_candidates
            .borrow()
            .iter()
            .copied()
            .collect();
        self.motion_subtree_bake_registry
            .borrow_mut()
            .demote_lapsed(&active)
    }

    /// Borrow the previous frame's animation status map. Used by
    /// the compositor to detect transitions (Static ↔ Animating)
    /// for damage-rect cache invalidation.
    pub fn previous_animation_status(&self) -> std::cell::Ref<'_, NodeMap<AnimationStatus>> {
        self.previous_animation_status.borrow()
    }

    /// Borrow the current frame's animation-status map. Populated as
    /// a side-effect of [`Self::compute_animation_status`] and
    /// consumed by the walker on the same frame to decide which
    /// nodes are dynamic.
    pub fn current_animation_status(&self) -> std::cell::Ref<'_, NodeMap<AnimationStatus>> {
        self.current_animation_status.borrow()
    }

    /// Borrow the composite-promotion set for the current frame —
    /// CSS-animated nodes whose active properties are
    /// composite-promotable per
    /// [`blinc_animation::KeyframeProperties::is_composite_promotable`].
    /// Populated alongside `current_animation_status` so the walker
    /// reads both off the same compute pass.
    pub fn composite_promotion(&self) -> std::cell::Ref<'_, NodeSet> {
        self.composite_promotion.borrow()
    }

    /// Replace the stored previous-status map with the supplied
    /// current-frame statuses. Call after a frame's compositor
    /// pass finishes, before the next frame's
    /// `compute_animation_status`.
    pub fn commit_animation_status(&self, statuses: &[(LayoutNodeId, AnimationStatus)]) {
        let mut prev = self.previous_animation_status.borrow_mut();
        prev.clear();
        prev.reserve(statuses.len());
        for (node, status) in statuses {
            prev.insert(*node, *status);
        }
    }

    /// `painted_node_ids()` projected through `layout_to_stable`, for subsystems keyed by
    /// `StableNodeId` such as the CSS animation store.
    ///
    /// The set is shared and made again only after a paint walk changes the painted nodes or
    /// the render nodes change, so frames that do not walk the tree reuse it. The caller can hold
    /// it across mutating renderer calls.
    pub fn painted_stable_ids(&self) -> Arc<crate::tree::StableSet> {
        let key = (self.painted_changes.get(), self.render_nodes.revision());
        let mut cache = self.painted_stable.borrow_mut();
        if (cache.0, cache.1) != key {
            let painted = self.painted_node_ids.borrow();
            let set = painted
                .iter()
                .filter_map(|n| self.layout_to_stable.get(n).copied())
                .collect();
            *cache = (key.0, key.1, Arc::new(set));
        }
        Arc::clone(&cache.2)
    }

    /// Update root node dimensions for window resize.
    ///
    /// Fast path that avoids full tree rebuild — only updates the root layout
    /// node's width/height so taffy recomputes flex/block metrics with new dims.
    pub fn resize_root(&mut self, width: f32, height: f32) {
        if let Some(root_id) = self.root
            && let Some(mut style) = self.layout_tree.get_style(root_id)
        {
            style.size.width = Dimension::length(width);
            style.size.height = Dimension::length(height);
            self.layout_tree.set_style(root_id, style);
        }
    }

    /// The font properties of the nearest ancestors that set them.
    fn inherited_font(&self, id: LayoutNodeId) -> InheritedFont {
        let mut found = InheritedFont::default();
        let mut current = self.element_registry.get_parent(id);
        while let Some(ancestor) = current {
            if let Some(node) = self.render_nodes.get(&ancestor) {
                let p = &node.props;
                found.font_size = found.font_size.or(p.font_size);
                found.line_height = found.line_height.or(p.line_height);
                found.weight = found.weight.or(p.font_weight);
                found.letter_spacing = found.letter_spacing.or(p.letter_spacing);
                found.word_spacing = found.word_spacing.or(p.word_spacing);
                if found.family.is_none() {
                    found.family = p.font_family.clone();
                }
            }
            current = self.element_registry.get_parent(ancestor);
        }
        found
    }

    /// Bring each text node's measured state in line with the overrides on
    /// its `RenderProps`.
    ///
    /// The stylesheet pass and bound text properties write font size, weight,
    /// style, line height and letter spacing into `RenderProps` after
    /// `build()`, and paint draws with them. Everything measured at build
    /// still describes the built text: the measure context, the fixed size of
    /// non-wrapping text, the baseline the builder reported, and the node's
    /// own measured width and ascender. Left alone, the box is sized for one
    /// text and the glyphs drawn from another.
    ///
    /// A node is compared with its own text data, which holds what it was
    /// last measured at, and written only on a change: updating a context
    /// marks the node dirty, and doing it every frame would measure every text
    /// node every frame.
    fn sync_text_measure_contexts(&mut self) {
        let pending: Vec<(LayoutNodeId, TextLook)> = self
            .render_nodes
            .iter()
            .filter_map(|(&id, render_node)| self.text_look_due(id, render_node))
            .collect();

        for (id, look) in pending {
            self.apply_text_look(id, look);
        }
    }

    /// `sync_text_measure_contexts` for the nodes a change log names: each, and what takes its
    /// font from it where its own font inputs changed.
    fn sync_text_measure_contexts_for(&mut self, changes: &[(LayoutNodeId, bool)]) {
        let mut check: NodeSet = HashSet::default();
        for &(id, font_changed) in changes {
            check.insert(id);
            if font_changed {
                check.extend(self.element_registry.get_descendants(id));
            }
        }
        let pending: Vec<(LayoutNodeId, TextLook)> = check
            .into_iter()
            .filter_map(|id| {
                let render_node = self.render_nodes.get(&id)?;
                self.text_look_due(id, render_node)
            })
            .collect();

        for (id, look) in pending {
            self.apply_text_look(id, look);
        }
    }

    /// The look a text node should be measured at, when it is not the one it was.
    fn text_look_due(
        &self,
        id: LayoutNodeId,
        render_node: &RenderNode,
    ) -> Option<(LayoutNodeId, TextLook)> {
        let ElementType::Text(text) = &render_node.element_type else {
            return None;
        };
        let inherited = self.inherited_font(id);
        let wanted = TextLook::wanted(text, &render_node.props, &inherited);
        (wanted != TextLook::of(text)).then_some((id, wanted))
    }

    /// Measure a text node at `look` and bring everything that depends on it
    /// to match: its text data, its measure context or fixed size, and its
    /// baseline.
    fn apply_text_look(&mut self, id: LayoutNodeId, look: TextLook) {
        let Some(mut render_node) = self.render_nodes.get_mut(&id) else {
            return;
        };
        let ElementType::Text(text) = &mut render_node.element_type else {
            return;
        };
        if text.built.is_none() {
            text.built = Some(TextLook::of(text));
        }

        let mut options = crate::text_measure::TextLayoutOptions::new();
        options.font_name = look.family.name.clone();
        options.generic_font = look.family.generic;
        options.font_weight = look.weight.weight();
        options.italic = look.italic;
        options.line_height = look.line_height;
        options.letter_spacing = look.letter_spacing;
        options.word_spacing = look.word_spacing;
        let metrics =
            crate::text_measure::measure_text_with_options(&text.content, look.font_size, &options);

        text.font_size = look.font_size;
        text.line_height = look.line_height;
        text.weight = look.weight;
        text.italic = look.italic;
        text.letter_spacing = look.letter_spacing;
        text.word_spacing = look.word_spacing;
        text.font_family = look.family.clone();
        text.measured_width = metrics.width;
        text.ascender = metrics.ascender;
        text.half_leading = crate::tree::half_leading(&metrics);
        let baseline = text.half_leading + text.ascender;

        let measured_by_taffy = self.layout_tree.update_text(id, |context| {
            context.font_size = look.font_size;
            context.line_height = look.line_height;
            context.font_weight = look.weight.weight();
            context.italic = look.italic;
            context.letter_spacing = look.letter_spacing;
            context.word_spacing = look.word_spacing;
            context.font_name = look.family.name.clone();
            context.generic_font = look.family.generic;
        });
        if !measured_by_taffy {
            // Non-wrapping text has no context: it is a fixed-size box.
            if let Some(mut style) = self.layout_tree.get_style(id) {
                style.size.width = Dimension::length(metrics.width);
                style.size.height = Dimension::length(look.font_size * look.line_height);
                self.layout_tree.set_style(id, style);
            }
        }
        self.layout_tree.refresh_text_baseline(id, baseline);
    }

    /// Whether a layout is due since the layout tree was at `epoch`: a style or the tree changed,
    /// or a text node's font did. A pass that restyles nodes asks this to know whether to lay
    /// out, rather than laying out for any style it applied.
    pub fn layout_due_since(&self, epoch: u64) -> bool {
        self.layout_tree.epoch() != epoch
            || self.text_synced_revision.get() != Some(self.render_nodes.revision())
            // A layout or visual animation is stepped by the layouts that are run while it plays.
            || self.has_active_layout_animations()
            || self.has_active_visual_animations()
            || self.has_flip_animations_off_rows()
    }

    /// Compute layout for the given viewport size
    pub fn compute_layout(&mut self, width: f32, height: f32) {
        self.accessibility_viewport = (width, height);
        // A large subtree that left (a tab, a page) leaves its room in the map.
        self.render_nodes.shrink_if_sparse();
        // Before measuring: CSS text properties that affect measurement
        // reach the contexts here, not at build time. A text node's font is part of what the
        // revision of the nodes counts, so with none changed there is nothing to bring up to date.
        if self.text_synced_revision.get() != Some(self.render_nodes.revision()) {
            // What changed since the last sync, when the log can say: the nodes inserted and
            // those whose font inputs changed, with what takes its font from them.
            match self.render_nodes.take_changes() {
                Some(changes) => self.sync_text_measure_contexts_for(&changes),
                None => self.sync_text_measure_contexts(),
            }
            self.text_synced_revision
                .set(Some(self.render_nodes.revision()));
        }

        if let Some(root) = self.root {
            // Step 1: Check for existing collapsing animations and apply their constraints
            // This ensures children are laid out at the larger (animated) size during collapse
            let style_overrides = self.apply_collapsing_animation_constraints();
            let had_collapsing = !style_overrides.is_empty();

            // Step 2: Run taffy layout with potentially overridden styles
            self.layout_tree.compute_layout(
                root,
                Size {
                    width: AvailableSpace::Definite(width),
                    height: AvailableSpace::Definite(height),
                },
            );

            // Step 3: Restore original styles (cleanup for next frame)
            self.restore_style_overrides(style_overrides);

            // Update scroll physics with computed content dimensions
            self.update_scroll_content_dimensions();

            // Update registered layout bounds storages
            self.update_layout_bounds_storages();

            // Trigger layout animations for elements with changed bounds
            self.update_layout_animations();

            // Step 4: If new collapsing animations were created, re-layout with constraints
            // This handles the first frame of a collapse animation where children need
            // to be laid out at the larger (start) size, not the smaller (target) size.
            if !had_collapsing {
                let new_overrides = self.apply_collapsing_animation_constraints();
                if !new_overrides.is_empty() {
                    tracing::debug!(
                        "Re-running layout for {} new collapsing animations",
                        new_overrides.len()
                    );
                    self.layout_tree.compute_layout(
                        root,
                        Size {
                            width: AvailableSpace::Definite(width),
                            height: AvailableSpace::Definite(height),
                        },
                    );
                    self.restore_style_overrides(new_overrides);

                    // Re-update bounds storages after second layout pass
                    self.update_layout_bounds_storages();
                }
            }

            // Cache element bounds for ElementHandle.bounds() queries
            self.cache_element_bounds();

            // Process on_ready callbacks for newly laid out elements
            self.process_on_ready_callbacks();

            // =========================================================
            // Visual Animation System (FLIP-style, read-only layout)
            // =========================================================
            // This runs AFTER layout is complete and does NOT modify taffy.
            // It detects bounds changes and creates FLIP-style animations.
            self.update_visual_animations();
        }
    }

    /// Apply style overrides for nodes with active collapsing animations
    ///
    /// During collapse, we want children to be laid out at the larger (animated) size
    /// so there's content to clip as the animation progresses.
    ///
    /// Returns a vec of (node_id, original_style) pairs for restoration.
    fn apply_collapsing_animation_constraints(&mut self) -> Vec<(LayoutNodeId, Style)> {
        let mut overrides = Vec::new();

        tracing::trace!(
            "apply_collapsing_animation_constraints: checking {} stable-key animations",
            self.layout_animations_by_key.len()
        );

        // Check stable-key based animations
        for (stable_key, anim_state) in &self.layout_animations_by_key {
            let is_collapsing = anim_state.is_collapsing();
            tracing::trace!(
                "  key='{}': is_collapsing={}, current_height={:.1}, target_height={:.1}",
                stable_key,
                is_collapsing,
                anim_state.current_height(),
                anim_state.end_bounds.height
            );
            if !is_collapsing {
                continue;
            }

            // Find the node ID for this stable key
            let Some(&node_id) = self.layout_animation_key_to_node.get(stable_key) else {
                continue;
            };

            // Get current style
            let Some(mut style) = self.layout_tree.get_style(node_id) else {
                continue;
            };

            // Save original style for restoration
            overrides.push((node_id, style.clone()));

            // Get the constraint bounds (larger of animated or target)
            let constraint_bounds = anim_state.layout_constraint_bounds();

            // Override size to animated bounds (the larger size during collapse)
            if anim_state.is_width_collapsing() {
                style.size.width = Dimension::length(constraint_bounds.width);
            }
            if anim_state.is_height_collapsing() {
                style.size.height = Dimension::length(constraint_bounds.height);
            }

            // Apply overridden style
            self.layout_tree.set_style(node_id, style);

            tracing::trace!(
                "Applied collapsing constraint for key='{}': width={}, height={}",
                stable_key,
                constraint_bounds.width,
                constraint_bounds.height
            );
        }

        // Also check node-ID based animations
        for (&node_id, anim_state) in &self.layout_animations {
            if !anim_state.is_collapsing() {
                continue;
            }

            let Some(mut style) = self.layout_tree.get_style(node_id) else {
                continue;
            };

            overrides.push((node_id, style.clone()));

            let constraint_bounds = anim_state.layout_constraint_bounds();

            if anim_state.is_width_collapsing() {
                style.size.width = Dimension::length(constraint_bounds.width);
            }
            if anim_state.is_height_collapsing() {
                style.size.height = Dimension::length(constraint_bounds.height);
            }

            self.layout_tree.set_style(node_id, style);
        }

        overrides
    }

    /// Restore original styles after layout computation
    fn restore_style_overrides(&mut self, overrides: Vec<(LayoutNodeId, Style)>) {
        for (node_id, original_style) in overrides {
            self.layout_tree.set_style(node_id, original_style);
        }
    }

    /// Cache element bounds for all elements with string IDs
    ///
    /// This populates the ElementRegistry's bounds cache so that
    /// `ElementHandle.bounds()` can return computed bounds. They are in window
    /// coordinates, scrolled as drawn, as pointer events report positions.
    fn cache_element_bounds(&self) {
        // Clear the previous cache
        self.element_registry.clear_bounds();

        // Cache bounds for the elements with string IDs: the registered ids, not every node.
        for string_id in self.element_registry.all_ids() {
            if let Some(node_id) = self.element_registry.get(&string_id)
                && self.render_nodes.contains_key(&node_id)
                && let Some(bounds) = self.get_absolute_bounds(node_id)
            {
                self.element_registry.update_bounds(
                    &string_id,
                    blinc_core::Bounds::new(bounds.x, bounds.y, bounds.width, bounds.height),
                );
            }
        }
    }

    // Layout-bounds-storage methods (`register_layout_bounds_storage*`,
    // `unregister_*`, `register_element_bounds_storage`,
    // `update_layout_bounds_storages`) moved to `renderer/registries.rs`.

    /// Update layout animations for nodes with changed bounds
    ///
    /// This compares the new layout bounds with the previous bounds and triggers
    /// spring animations for any changes. Called after layout computation.
    ///
    /// Supports two tracking modes:
    /// 1. **Node ID tracking** (default): Animation tracked by LayoutNodeId
    /// 2. **Stable key tracking**: Animation tracked by stable key string
    ///
    /// Stable key tracking is essential for Stateful components where nodes
    /// are rebuilt on state change. The stable key allows recognizing that
    /// a new node represents the same logical element.
    fn update_layout_animations(&mut self) {
        // Early exit if no layout animation configs are registered
        if self.layout_animation_configs.is_empty() {
            return;
        }

        tracing::debug!(
            "update_layout_animations: {} configs registered, {} animations active",
            self.layout_animation_configs.len(),
            self.layout_animations_by_key.len()
        );

        // Get animation scheduler handle
        let scheduler_handle = if let Some(arc) = self.animations.upgrade() {
            arc.lock().unwrap().handle()
        } else if let Some(handle) = crate::render_state::get_global_scheduler() {
            handle
        } else {
            tracing::trace!("update_layout_animations: no scheduler available");
            return;
        };

        // Collect updates to avoid borrowing issues
        // Tuple: (node_id, new_bounds, config, stable_key_option)
        let mut updates: Vec<(LayoutNodeId, ElementBounds, LayoutAnimationConfig)> = Vec::new();

        // Track which stable keys are still in use this frame
        let mut active_stable_keys: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        for (&node_id, config) in &self.layout_animation_configs {
            let Some(new_bounds) = self.layout_tree.get_bounds(node_id, (0.0, 0.0)) else {
                continue;
            };

            // Track stable key if present
            if let Some(ref key) = config.stable_key {
                active_stable_keys.insert(key.clone());
                // Update key->node mapping
                self.layout_animation_key_to_node
                    .insert(key.clone(), node_id);
            }

            updates.push((node_id, new_bounds, config.clone()));
        }

        // Process updates
        for (node_id, new_bounds, config) in updates {
            if let Some(ref stable_key) = config.stable_key {
                // ===== STABLE KEY TRACKING =====
                // Use key-based storage instead of node ID
                let old_bounds = self.previous_bounds_by_key.get(stable_key).cloned();
                let is_first_layout = old_bounds.is_none();

                // Store new bounds by key
                self.previous_bounds_by_key
                    .insert(stable_key.clone(), new_bounds);

                if is_first_layout {
                    tracing::debug!(
                        "Layout animation (keyed): first layout for key='{}', bounds={:?}",
                        stable_key,
                        new_bounds
                    );
                    continue;
                }

                let old = old_bounds.unwrap();

                // Check if there's an existing animation for this key
                if let Some(existing_anim) = self.layout_animations_by_key.get_mut(stable_key) {
                    // Update existing animation's target
                    let old_target = existing_anim.end_bounds.height;
                    existing_anim.update_target(new_bounds, &config);
                    tracing::info!(
                        "Layout animation (keyed): updating target for key='{}': old_target={:.1} -> new_target={:.1}, is_collapsing={}",
                        stable_key,
                        old_target,
                        new_bounds.height,
                        existing_anim.is_collapsing()
                    );
                } else {
                    // Try to create new animation
                    if let Some(anim_state) = LayoutAnimationState::from_bounds_change(
                        old,
                        new_bounds,
                        &config,
                        scheduler_handle.clone(),
                    ) {
                        tracing::info!(
                            "Layout animation (keyed): triggered for key='{}': {:?} -> {:?}",
                            stable_key,
                            old,
                            new_bounds
                        );
                        self.layout_animations_by_key
                            .insert(stable_key.clone(), anim_state);
                    } else {
                        tracing::debug!(
                            "Layout animation (keyed): no change for key='{}': old={:?}, new={:?}",
                            stable_key,
                            old,
                            new_bounds
                        );
                    }
                }
            } else {
                // ===== NODE ID TRACKING (original behavior) =====
                let old_bounds = self.previous_bounds.get(&node_id).cloned();
                let is_first_layout = old_bounds.is_none();

                self.previous_bounds.insert(node_id, new_bounds);

                if is_first_layout {
                    self.layout_animations.remove(&node_id);
                    continue;
                }

                let old = old_bounds.unwrap();

                if let Some(anim_state) = LayoutAnimationState::from_bounds_change(
                    old,
                    new_bounds,
                    &config,
                    scheduler_handle.clone(),
                ) {
                    tracing::trace!(
                        "Layout animation triggered for {:?}: {:?} -> {:?}",
                        node_id,
                        old,
                        new_bounds
                    );
                    self.layout_animations.insert(node_id, anim_state);
                } else if let Some(existing) = self.layout_animations.get(&node_id)
                    && !existing.is_animating()
                {
                    self.layout_animations.remove(&node_id);
                }
            }
        }

        // Clean up completed animations (node ID based)
        // Clean up completed animations (node ID based)
        self.layout_animations
            .retain(|_, state| state.is_animating());

        // Clean up completed animations (stable key based)
        self.layout_animations_by_key.retain(|key, state| {
            let is_anim = state.is_animating();
            if !is_anim {
                tracing::debug!(
                    "Layout animation (keyed): cleaning up settled animation for key='{}'",
                    key
                );
            }
            is_anim
        });
    }

    // =========================================================================
    // On-Ready Callbacks
    // =========================================================================

    /// Process all pending on_ready callbacks
    ///
    /// This is called after layout computation. Each callback is invoked with
    /// the element's computed bounds, then marked as triggered so it won't
    /// fire again on subsequent layouts.
    ///
    /// Callbacks registered via the query API (ElementHandle.on_ready()) are
    /// tracked by string ID for stability across tree rebuilds.
    ///
    /// Callbacks are invoked after a short delay (200ms) to allow the window
    /// to finish resizing/animating on platforms like macOS where fullscreen
    /// transitions cause rapid resize events.
    fn process_on_ready_callbacks(&mut self) {
        // Pick up any pending callbacks from the registry (via query API)
        // These are already keyed by string ID for stable tracking
        let pending_from_registry = self.element_registry.take_pending_on_ready();
        for (string_id, callback) in pending_from_registry {
            // Only add if not already registered (avoid duplicates)
            self.on_ready_callbacks
                .entry(string_id)
                .or_insert(OnReadyEntry {
                    callback,
                    triggered: false,
                });
        }

        // Collect callbacks that need invocation
        // Look up node_id from string_id via registry for bounds lookup
        let registry = self.element_registry.clone();
        let to_trigger: Vec<(String, OnReadyCallback, ElementBounds)> = self
            .on_ready_callbacks
            .iter()
            .filter(|(_, entry)| !entry.triggered)
            .filter_map(|(string_id, entry)| {
                // Look up node_id from string_id
                let node_id = registry.get(string_id)?;

                self.layout_tree
                    .get_bounds(node_id, (0.0, 0.0))
                    .map(|bounds| (string_id.clone(), entry.callback.clone(), bounds))
            })
            .collect();

        // Mark as triggered before invoking (in case callback triggers rebuild)
        // Also mark in the registry for cross-rebuild deduplication
        for (string_id, _, _) in &to_trigger {
            if let Some(entry) = self.on_ready_callbacks.get_mut(string_id) {
                entry.triggered = true;
            }
            self.element_registry.mark_on_ready_triggered(string_id);
        }

        // Invoke callbacks with bounds after a short delay so any
        // window-resize / fullscreen animation has settled and the
        // bounds are stable when the user's animation kicks off.
        //
        // wasm32 has no `std::thread::spawn` (the stdlib path
        // panics with `operation not supported on this platform`),
        // so on the web target we just fire the callbacks
        // synchronously inline. The 200ms delay was a stability
        // workaround for desktop window-manager redraw races that
        // doesn't apply in the browser — there's no separate
        // window-resize animation; the rAF tick that mutated the
        // tree IS the resize completion.
        if !to_trigger.is_empty() {
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(move || {
                // Magic delay to let the window settle
                std::thread::sleep(std::time::Duration::from_millis(200));

                for (string_id, callback, bounds) in to_trigger {
                    tracing::trace!("on_ready callback invoked for '{}'", string_id);
                    callback(bounds);
                }
            });

            #[cfg(target_arch = "wasm32")]
            for (string_id, callback, bounds) in to_trigger {
                tracing::trace!("on_ready callback invoked for '{}'", string_id);
                callback(bounds);
            }
        }
    }

    /// Get the layout tree for inspection
    pub fn layout(&self) -> &LayoutTree {
        &self.layout_tree
    }

    /// Get the event handler registry
    pub fn handler_registry(&self) -> &crate::event_handler::HandlerRegistry {
        &self.handler_registry
    }

    /// Get the event handler registry mutably
    pub fn handler_registry_mut(&mut self) -> &mut crate::event_handler::HandlerRegistry {
        &mut self.handler_registry
    }

    /// Get the element registry for ID-based lookups
    pub fn element_registry(&self) -> &Arc<ElementRegistry> {
        &self.element_registry
    }

    // `query_by_id` moved to `renderer/queries.rs`.
    //
    // Event-dispatch surface (`dispatch_event*`,
    // `dispatch_text_input_event*`, `dispatch_key_event*`,
    // `broadcast_text_input_event`, `broadcast_key_event`,
    // `dispatch_scroll_event`) moved to `renderer/events.rs`.
    //
    // Scroll machinery (offset management, chain dispatch,
    // pinch chain, physics ticking, scrollbar overlay,
    // `ScrollRef` plumbing) moved to `renderer/scroll.rs`.

    // =========================================================================
    // Motion Animation Initialization
    // =========================================================================

    /// Initialize motion animations for nodes with motion config
    ///
    /// Call this after building/rebuilding the tree to start enter animations
    /// for any nodes wrapped in motion() containers.
    ///
    /// For nodes with a `motion_stable_id`, the animation state is tracked by
    /// stable key instead of node_id. This allows animations to persist across
    /// tree rebuilds (essential for overlays which are rebuilt every frame).
    pub fn initialize_motion_animations(
        &self,
        render_state: &mut crate::render_state::RenderState,
    ) {
        // Called every frame; the nodes with a motion config change only with the tree.
        let revision = self.render_nodes.revision();
        let mut cached = self.motion_nodes.borrow_mut();
        if cached.0 != Some(revision) {
            cached.1.clear();
            cached.1.extend(
                self.render_nodes
                    .iter()
                    .filter(|(_, node)| node.props.motion.is_some())
                    .map(|(&id, _)| id),
            );
            cached.0 = Some(revision);
        }
        for &node_id in &cached.1 {
            let Some(render_node) = self.render_nodes.get(&node_id) else {
                continue;
            };
            if let Some(ref motion_config) = render_node.props.motion {
                // Use stable key if available (for overlays), otherwise use node_id
                if let Some(ref stable_key) = render_node.props.motion_stable_id {
                    // Check if this motion should start suspended
                    if render_node.props.motion_is_suspended {
                        // Start in suspended state - waits for explicit start()
                        // Returns true if the motion was newly created or reset from Visible
                        let needs_on_ready = render_state
                            .start_stable_motion_suspended(stable_key, motion_config.clone());

                        // Register on_ready callback if provided and motion was created/reset
                        // This will fire once the element is laid out, allowing
                        // the callback to trigger the suspended animation start
                        if needs_on_ready
                            && let Some(ref callback) = render_node.props.motion_on_ready_callback
                        {
                            // Clear any previous triggered state so the callback can fire again
                            self.element_registry.clear_on_ready_triggered(stable_key);
                            // Register the stable_key with the node_id so that
                            // process_on_ready_callbacks can look up bounds
                            self.element_registry.register(stable_key, node_id);
                            self.element_registry
                                .register_on_ready_for_id(stable_key, callback.clone());
                        }
                    } else {
                        // Start or replay stable motion based on replay flag
                        // Motion exit is now triggered explicitly via MotionHandle.exit()
                        render_state.start_stable_motion(
                            stable_key,
                            motion_config.clone(),
                            render_node.props.motion_should_replay,
                        );
                    }
                } else {
                    render_state.start_enter_motion(node_id, motion_config.clone());
                }
            }
        }
    }

    /// Get nodes with motion config (for external initialization)
    pub fn nodes_with_motion(&self) -> Vec<(LayoutNodeId, crate::element::MotionAnimation)> {
        self.render_nodes
            .iter()
            .filter_map(|(&node_id, render_node)| {
                render_node.props.motion.clone().map(|m| (node_id, m))
            })
            .collect()
    }

    /// Get the motion translation for a node (if it has motion bindings)
    ///
    /// Returns the current translation transform from any bound AnimatedValue(s).
    /// This is sampled every frame, enabling continuous smooth animations.
    pub fn get_motion_transform(&self, node_id: LayoutNodeId) -> Option<Transform> {
        self.motion_bindings
            .get(&node_id)
            .and_then(|b| b.get_transform())
    }

    /// Get the motion scale for a node (if it has motion bindings)
    ///
    /// Returns (scale_x, scale_y) if scale bindings are present.
    pub fn get_motion_scale(&self, node_id: LayoutNodeId) -> Option<(f32, f32)> {
        self.motion_bindings
            .get(&node_id)
            .and_then(|b| b.get_scale())
    }

    /// Get the motion rotation for a node (if it has motion bindings)
    ///
    /// Returns rotation in degrees if rotation binding is present.
    pub fn get_motion_rotation(&self, node_id: LayoutNodeId) -> Option<f32> {
        self.motion_bindings
            .get(&node_id)
            .and_then(|b| b.get_rotation())
    }

    /// Get the motion opacity for a node (if it has motion bindings)
    pub fn get_motion_opacity(&self, node_id: LayoutNodeId) -> Option<f32> {
        self.motion_bindings
            .get(&node_id)
            .and_then(|b| b.get_opacity())
    }

    /// Check if a node has motion bindings
    pub fn has_motion_bindings(&self, node_id: LayoutNodeId) -> bool {
        self.motion_bindings.contains_key(&node_id)
    }

    /// The transform `node` is painted with: its own transform with its motion binding applied
    /// over it, about the node's centre, as the painter composes them. A node that a binding
    /// carries (a CSS transition or animation that rows move) holds its end pose in its props
    /// while it plays, so the props alone are not what is on screen.
    pub fn painted_transform(&self, node_id: LayoutNodeId) -> Option<blinc_core::Transform> {
        use blinc_core::{Affine2D, Transform};
        let own = self
            .render_nodes
            .get(&node_id)
            .and_then(|n| n.props.transform.clone());
        let Some(bindings) = self.motion_bindings.get(&node_id) else {
            return own;
        };
        let mut composed = Affine2D::IDENTITY;
        let mut moved = false;
        if let Some(Transform::Affine2D(a)) = bindings.get_transform() {
            composed = composed.then(&a);
            moved = true;
        }
        if let Some((sx, sy)) = bindings.get_scale() {
            composed = composed.then(&Affine2D::scale(sx, sy));
            moved = true;
        }
        if let Some(degrees) = bindings.get_rotation() {
            composed = composed.then(&Affine2D::rotation(degrees.to_radians()));
            moved = true;
        }
        match own {
            Some(Transform::Affine2D(a)) => Some(Transform::Affine2D(composed.then(&a))),
            Some(other) => Some(other),
            None if moved => Some(Transform::Affine2D(composed)),
            None => None,
        }
    }

    /// Borrow the full motion-bindings map. Used by the
    /// compositor-path fast-paint helper to sample the current
    /// spring values for every bound node without going through
    /// the per-node lookup helpers (which fetch one property at a
    /// time and would lock each `SharedAnimatedValue` 4 times per
    /// node).
    pub fn motion_bindings_map(&self) -> &NodeMap<crate::motion::MotionBindings> {
        &self.motion_bindings
    }

    /// Whether the only thing the motion bindings are still doing is the last small oscillations
    /// of a spring: one is ticking, and none is far enough from its target to be seen.
    pub fn bindings_in_tail(&self) -> bool {
        let bindings = &self.motion_bindings;
        bindings.values().any(|b| b.is_any_animating())
            && !bindings.values().any(|b| b.is_visibly_moving())
    }
    /// Check if the tree has any dirty nodes (needs rebuild)
    pub fn needs_rebuild(&self) -> bool {
        self.dirty_tracker.has_dirty()
    }

    /// Clear dirty tracking state
    ///
    /// Call this after rebuilding the UI.
    pub fn clear_dirty(&mut self) {
        self.dirty_tracker.clear_all();
    }

    /// Get the dirty tracker for more granular control
    pub fn dirty_tracker(&self) -> &crate::interactive::DirtyTracker {
        &self.dirty_tracker
    }

    /// Get the dirty tracker mutably
    pub fn dirty_tracker_mut(&mut self) -> &mut crate::interactive::DirtyTracker {
        &mut self.dirty_tracker
    }

    // =========================================================================
    // Node State Storage (for Stateful elements)
    // =========================================================================

    /// Get or create state for a node
    ///
    /// If state doesn't exist for this node, creates it with the provided initial value.
    /// Returns a clone of the Arc handle to the state.
    pub fn get_or_create_state<S: Send + 'static>(
        &mut self,
        node_id: LayoutNodeId,
        initial: S,
    ) -> Arc<Mutex<S>> {
        // Check if state already exists
        if let Some(existing) = self.node_states.get(&node_id) {
            // Try to downcast to the expected type
            let guard = existing.lock().unwrap();
            if guard.downcast_ref::<S>().is_some() {
                drop(guard);
                // Clone and downcast the Arc
                let cloned = Arc::clone(existing);
                // SAFETY: We just verified the type matches
                return unsafe { Arc::from_raw(Arc::into_raw(cloned) as *const Mutex<S>) };
            }
        }

        // Create new state
        let state: Arc<Mutex<S>> = Arc::new(Mutex::new(initial));
        let erased: NodeStateStorage = state.clone();
        self.node_states.insert(node_id, erased);
        state
    }

    /// Get existing state for a node (if any)
    pub fn get_state<S: Send + 'static>(&self, node_id: LayoutNodeId) -> Option<Arc<Mutex<S>>> {
        self.node_states.get(&node_id).and_then(|existing| {
            let guard = existing.lock().unwrap();
            if guard.downcast_ref::<S>().is_some() {
                drop(guard);
                let cloned = Arc::clone(existing);
                // SAFETY: We just verified the type matches
                Some(unsafe { Arc::from_raw(Arc::into_raw(cloned) as *const Mutex<S>) })
            } else {
                None
            }
        })
    }

    /// Update render props for a node
    ///
    /// This allows event handlers to modify visual properties without
    /// triggering a full tree rebuild.
    pub fn update_render_props<F>(&mut self, node_id: LayoutNodeId, f: F)
    where
        F: FnOnce(&mut RenderProps),
    {
        if let Some(mut render_node) = self.render_nodes.get_mut(&node_id) {
            f(&mut render_node.props);
        }
    }

    /// Identity of this layout-tree instance, within which stable node IDs are resolved.
    pub fn tree_scope_id(&self) -> u64 {
        self.layout_tree.scope_id()
    }

    /// Take this tree's pending property writes, leaving other trees' work queued.
    pub fn take_pending_property_updates(&self) -> Vec<crate::stateful::PartialPropertyUpdate> {
        crate::stateful::take_properties_for(self.layout_tree.scope_id())
    }

    /// Run callbacks that queue property writes in this tree's namespace.
    pub fn with_property_updates<R>(&self, update: impl FnOnce() -> R) -> R {
        let _scope = self.layout_tree.enter_scope();
        update()
    }

    /// Apply queued property updates and return their combined side
    /// effects.
    ///
    /// The one place the property channel is drained. A visual write goes
    /// into the node's `RenderProps`; a layout write is read, changed and
    /// put back through the live taffy `Style`, because taffy keeps styles
    /// in its own arena and offers only a setter. The caller decides from
    /// the returned effects whether layout has to run.
    pub fn apply_partial_property_updates(
        &mut self,
        updates: Vec<crate::stateful::PartialPropertyUpdate>,
    ) -> crate::property::SideEffects {
        let _tree_scope = self.layout_tree.enter_scope();
        let mut effects = crate::property::SideEffects::default();
        self.property_write_logs.push(PropertyWriteLog::default());
        let level = self.property_write_logs.len() - 1;
        // A region is brought up to date once per batch, however many times
        // it was queued.
        let mut regions_seen: HashSet<(LayoutNodeId, u64)> = HashSet::new();
        let mut foreign = Vec::new();
        for update in updates {
            if update.tree_scope != 0 && update.tree_scope != self.layout_tree.scope_id() {
                if crate::tree::scope::is_live(update.tree_scope) {
                    foreign.push(update);
                }
                continue;
            }
            let region_only = update.property == crate::property::PropertyId::Region
                && update.region_update.is_some()
                && update.render_write.is_none()
                && update.beneath_write.is_none()
                && update.layout_write.is_none()
                && update.text_content.is_none()
                && update.class_toggle.is_none();
            if !region_only {
                effects = effects.or(update.effects);
            }
            // A batch applied from inside this one has already written this property, and
            // its value is the newer.
            let key = (update.node_id, update.property);
            let overtaken = self.property_write_logs[level].deeper.contains(&key);
            let translation_write = update.property == crate::property::PropertyId::Transform
                && update.effects == crate::property::SideEffects::VISUAL
                && update.render_write.is_some()
                && update.layout_write.is_none()
                && update.class_toggle.is_none()
                && update.text_content.is_none()
                && update.region_update.is_none();

            if !translation_write && !region_only {
                self.property_paint_revision = self.property_paint_revision.wrapping_add(1);
            }
            if !overtaken {
                if let Some(write) = update.render_write {
                    self.update_render_props(update.node_id, |p| write(p));
                }
                if let Some(write) = update.layout_write {
                    self.eased_layout_write(update.node_id, write);
                }
                if let Some(beneath) = update.beneath_write {
                    self.write_beneath_state_layers(update.node_id, beneath);
                }
                if translation_write && !self.retain_property_translation(update.node_id) {
                    self.property_paint_revision = self.property_paint_revision.wrapping_add(1);
                }
                self.property_write_logs[level].own.insert(key);
            }
            if let Some((class, on)) = update.class_toggle {
                self.set_dynamic_class(update.node_id, class, on);
                // Descendant and sibling selectors read the class from the parent down.
                let parent = self.layout_tree.ancestors(update.node_id).first().copied();
                self.note_layout_restyle(match parent {
                    Some(parent) => Restyle::Subtree(parent),
                    None => Restyle::Subtree(update.node_id),
                });
            } else if update.effects.needs_layout && !region_only {
                self.note_layout_restyle(Restyle::Node(update.node_id));
            }
            if let Some(content) = update.text_content {
                self.set_text_content(update.node_id, content);
            }
            if let Some(region) = update.region_update
                && regions_seen.insert((update.node_id, region))
            {
                effects = effects.or(self.reconcile_region(update.node_id, region));
                self.note_layout_restyle(Restyle::Rows(update.node_id));
            }
        }
        crate::stateful::requeue_partial_updates(foreign);
        if let Some(done) = self.property_write_logs.pop()
            && let Some(outer) = self.property_write_logs.last_mut()
        {
            outer.deeper.extend(done.own);
            outer.deeper.extend(done.deeper);
        }
        effects
    }

    /// Replace the text a text node shows, in place.
    ///
    /// The layout node's measure context takes the new content so it is
    /// measured again, and the node's own text and measured width follow, so
    /// the paint path wraps and decorates what is now there. False when the
    /// node is not a text node or the content is unchanged.
    pub fn set_text_content(&mut self, node_id: LayoutNodeId, content: String) -> bool {
        let Some(mut render_node) = self.render_nodes.get_mut(&node_id) else {
            return false;
        };
        let ElementType::Text(text) = &mut render_node.element_type else {
            return false;
        };
        if text.content == content {
            return false;
        }
        text.measured_width = crate::text::measured_content_width(
            &content,
            text.font_size,
            &text.font_family,
            text.weight,
            text.italic,
            (text.letter_spacing, text.word_spacing),
        );
        text.content = content.clone();
        self.layout_tree
            .update_text(node_id, |context| context.content = content);
        true
    }

    // =========================================================================
    // Stylesheet Integration
    // =========================================================================

    /// Set the stylesheet for automatic state modifier application
    ///
    /// When a stylesheet is set, elements with IDs will automatically get
    /// `:hover`, `:active`, `:focus`, `:disabled` styles applied based on
    /// their current interaction state.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let css = r#"
    ///     #button { background: blue; }
    ///     #button:hover { opacity: 0.9; }
    ///     #button:active { transform: scale(0.98); }
    /// "#;
    /// let stylesheet = Stylesheet::parse_with_errors(css).stylesheet;
    /// tree.set_stylesheet(stylesheet);
    /// ```
    pub fn set_stylesheet(&mut self, stylesheet: Stylesheet) {
        // Phase 5.3 — populate the state-style table so subsequent
        // `apply_state_styles` calls consult the pre-resolved cascade
        // instead of walking the stylesheet's rule list per lookup.
        // `set_stylesheet` always allocates a fresh Arc, so we
        // unconditionally rebuild; installing the sheet does that.
        self.install_stylesheet(Arc::new(stylesheet));
    }

    /// Set a shared stylesheet reference.
    ///
    /// Skips the Phase 5.3 state-style table rebuild when the
    /// supplied Arc points to the SAME stylesheet that's already
    /// bound. This guard matters because the windowed runner re-calls
    /// `set_stylesheet_arc` every incremental-update frame with the
    /// cached stylesheet pointer — without the guard the entire
    /// cascade rebuilds per frame, turning the supposed P5.3 win into
    /// a hot-path regression. The guard is correct because the only
    /// way to *change* the stylesheet is to allocate a new Arc
    /// (`set_stylesheet(...)` does that; the parser path produces a
    /// fresh `Arc<Stylesheet>` on rebuild).
    pub fn set_stylesheet_arc(&mut self, stylesheet: Arc<Stylesheet>) {
        let same = self
            .authored_stylesheet
            .as_ref()
            .is_some_and(|cur| Arc::ptr_eq(cur, &stylesheet));
        if same {
            self.invalidate_mouse_move_pipeline_cache();
        } else {
            self.install_stylesheet(stylesheet);
        }
        // Also update the global stylesheet for form widget CSS override resolution
        if let Some(resolved) = &self.stylesheet {
            crate::css_parser::set_active_stylesheet(Arc::clone(resolved));
        }
    }

    /// Phase 5.3 — (re)build the pre-resolved state-style cascade
    /// table ([[project-reactive-architecture-v2]]).
    ///
    /// Iterates every element registered in `element_registry`,
    /// resolves each to its `StableNodeId`, and pre-computes the
    /// base + 5 `ElementState` styles via the existing rule walk.
    /// Stamps the table's `build_generation` with the tree's
    /// current generation so consumers can detect staleness; today
    /// `apply_state_styles` accepts any populated table per the
    /// stable-id correctness contract (see `resolve_base_style` in
    /// `renderer/stylesheet/state.rs`).
    ///
    /// Called automatically by [`Self::set_stylesheet`] /
    /// [`Self::set_stylesheet_arc`]. When no stylesheet is bound the
    /// table is cleared so the fallback rule walk continues to run.
    pub fn rebuild_state_style_table(&mut self) {
        let Some(stylesheet) = self.stylesheet.clone() else {
            // No stylesheet bound → empty table, fallback path runs.
            self.state_style_table.borrow_mut().clear();
            return;
        };
        let elements: Vec<(String, crate::tree::StableNodeId)> = self
            .element_registry
            .all_ids()
            .into_iter()
            .filter_map(|id| {
                let layout = self.element_registry.get(&id)?;
                let stable = self.layout_to_stable.get(&layout).copied()?;
                Some((id, stable))
            })
            .collect();
        let table = crate::state_style_table::StateStyleTable::build(
            &stylesheet,
            elements,
            self.build_generation,
        );
        *self.state_style_table.borrow_mut() = table;
    }

    /// Get the current stylesheet, if any
    pub fn stylesheet(&self) -> Option<&Stylesheet> {
        self.stylesheet.as_ref().map(|s| s.as_ref())
    }

    /// Whether the given node has any `:hover` styling — either its
    /// own `#id:hover` / `.class:hover` rule, or appears in a complex
    /// selector that contains `:hover` on that compound.
    ///
    /// Used by the windowed runner to gate cache invalidation on
    /// POINTER_ENTER / POINTER_LEAVE: hovering over an element with
    /// no `:hover` styling produces no visible change, so wiping the
    /// static cache for it just forces a needless slow-path repaint.
    pub fn node_participates_in_hover(&self, node_id: LayoutNodeId) -> bool {
        let Some(stylesheet) = self.stylesheet() else {
            return false;
        };
        if let Some(id) = self.element_registry.get_id(node_id)
            && stylesheet.participates_in_hover(&id)
        {
            return true;
        }
        if let Some(classes) = self.element_registry.get_classes(node_id) {
            for class in classes {
                if stylesheet.participates_in_hover(&class) {
                    return true;
                }
            }
        }
        false
    }

    // ========================================================================
    // FLIP Animation for Subtree Rebuilds
    // ========================================================================

    // FLIP animation methods (`update_flip_bounds`, `apply_flip_transitions`,
    // `tick_flip_animations`, `apply_flip_animation_props`,
    // `has_active_flip_animations`, `has_active_visible_flip_animations`)
    // moved to `renderer/animation/flip.rs`.

    // `transfer_states_from` moved to `renderer/transfers.rs`.

    // `node_states` moved to `renderer/queries.rs`.

    // `get_bounds`, `get_absolute_bounds`, `get_render_node`,
    // `get_node_padding`, `iter_nodes` moved to `renderer/queries.rs`.
    // `get_cursor`, `has_any_cursor_style`, `get_cursor_at` moved to
    // `renderer/cursor.rs`.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css_parser::Stylesheet;
    use crate::div::{Div, div};
    use blinc_core::{Brush, Color};

    #[test]
    fn test_render_tree_from_element() {
        let ui = div().w(100.0).h(100.0).child(div().w(50.0).h(50.0));

        let tree = RenderTree::from_element(&ui);
        assert!(tree.root().is_some());
    }

    #[test]
    fn test_compute_layout() {
        let ui = div()
            .w(200.0)
            .h(200.0)
            .flex_col()
            .child(div().h(50.0).w_full())
            .child(div().flex_grow().w_full());

        let mut tree = RenderTree::from_element(&ui);
        tree.compute_layout(200.0, 200.0);

        let root = tree.root().unwrap();
        let bounds = tree.get_bounds(root).unwrap();

        assert_eq!(bounds.width, 200.0);
        assert_eq!(bounds.height, 200.0);
    }

    /// CSS letter-spacing reaches RenderProps during the stylesheet
    /// pass, which runs after the measure context was built, so
    /// `compute_layout` has to push it in. Without that the measurer
    /// sizes the box to unspaced text.
    #[test]
    fn css_letter_spacing_reaches_the_measure_context() {
        let ui = div()
            .w(400.0)
            .h(200.0)
            .child(crate::text::text("abcdefghij"));
        let mut tree = RenderTree::from_element(&ui);

        // The one node carrying a measure context is the text.
        let text_node = tree
            .render_nodes
            .keys()
            .copied()
            .find(|&id| tree.layout_tree.text_context(id).is_some())
            .expect("a text node with a measure context");

        tree.compute_layout(400.0, 200.0);
        let unspaced = tree.get_bounds(text_node).unwrap().width;
        assert_eq!(
            tree.layout_tree
                .text_context(text_node)
                .unwrap()
                .letter_spacing,
            0.0
        );

        // What the stylesheet pass does for `letter-spacing: 4px`.
        tree.render_nodes
            .get_mut(&text_node)
            .unwrap()
            .props
            .letter_spacing = Some(4.0);

        tree.compute_layout(400.0, 200.0);

        assert_eq!(
            tree.layout_tree
                .text_context(text_node)
                .unwrap()
                .letter_spacing,
            4.0,
            "compute_layout did not sync the context"
        );
        let spaced = tree.get_bounds(text_node).unwrap().width;
        assert!(spaced > unspaced, "{unspaced} -> {spaced}");
    }

    /// Syncing is idempotent: a node whose context already agrees with
    /// its props is left alone, so a steady frame does not re-measure
    /// every text node.
    #[test]
    fn syncing_an_unchanged_context_is_a_no_op() {
        let ui = div()
            .w(400.0)
            .h(200.0)
            .child(crate::text::text("abcdefghij"));
        let mut tree = RenderTree::from_element(&ui);
        let text_node = tree
            .render_nodes
            .keys()
            .copied()
            .find(|&id| tree.layout_tree.text_context(id).is_some())
            .expect("a text node");

        tree.render_nodes
            .get_mut(&text_node)
            .unwrap()
            .props
            .letter_spacing = Some(4.0);
        tree.compute_layout(400.0, 200.0);
        let first = tree.get_bounds(text_node).unwrap().width;

        tree.sync_text_measure_contexts();
        tree.compute_layout(400.0, 200.0);

        assert_eq!(tree.get_bounds(text_node).unwrap().width, first);
    }

    /// A font set on a container reaches the text under it, however deep, by the log of what
    /// changed: the layout is brought up to date with the nodes that changed and what takes its
    /// font from them, not by looking at every text node.
    #[test]
    fn a_font_set_on_a_container_reaches_the_text_under_it() {
        let ui = div()
            .w(400.0)
            .h(200.0)
            .child(div().child(div().child(crate::text::text("abcdefghij"))));
        let mut tree = RenderTree::from_element(&ui);
        let text_node = tree
            .render_nodes
            .keys()
            .copied()
            .find(|&id| tree.layout_tree.text_context(id).is_some())
            .expect("a text node with a measure context");
        let container = tree.root().unwrap();

        tree.compute_layout(400.0, 200.0);
        let small = tree.get_bounds(text_node).unwrap().width;

        // A change that is not a font does not move the text.
        tree.update_render_props(container, |p| p.opacity = 0.5);
        tree.compute_layout(400.0, 200.0);
        assert_eq!(tree.get_bounds(text_node).unwrap().width, small);

        // The container's font size does, two levels down.
        tree.update_render_props(container, |p| p.font_size = Some(40.0));
        tree.compute_layout(400.0, 200.0);
        let large = tree.get_bounds(text_node).unwrap().width;
        assert!(large > small * 1.5, "{small} then {large}");

        // And back.
        tree.update_render_props(container, |p| p.font_size = None);
        tree.compute_layout(400.0, 200.0);
        assert_eq!(tree.get_bounds(text_node).unwrap().width, small);
    }

    /// A rebuild queued against a tree that has since been replaced
    /// must not be applied to the tree that replaced it.
    ///
    /// The layout slotmap starts over on a full build, so the entry's
    /// `LayoutNodeId` names a live node and `node_exists` waves it
    /// through. Under `.blinc` hot reload that showed up as a reloaded
    /// literal reverting to its old text one frame after it appeared,
    /// in the box the new text had sized.
    #[test]
    fn a_rebuild_queued_against_a_replaced_tree_is_dropped() {
        let _guard = crate::stateful::PENDING_QUEUE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = crate::stateful::take_pending_subtree_rebuilds();

        let old_tree = RenderTree::from_element(&div().child(crate::text::text("old")));
        let old_root = old_tree.root().unwrap();
        crate::stateful::queue_subtree_rebuild(
            old_root,
            div().child(crate::text::text("from the old tree")),
        );

        // The reload: same element shape, one changed literal.
        let mut tree = RenderTree::from_element(&div().child(crate::text::text("new")));
        assert_eq!(
            tree.root(),
            Some(old_root),
            "the ids have to collide for this test to mean anything"
        );
        tree.process_pending_subtree_rebuilds();

        let child = tree.layout_tree.children(tree.root().unwrap())[0];
        let content = match &tree.render_nodes.get(&child).unwrap().element_type {
            ElementType::Text(t) => t.content.clone(),
            _ => panic!("expected a text node"),
        };
        assert_eq!(content, "new", "the stale rebuild must not have applied");
    }

    #[test]
    fn incremental_update_reconciles_same_length_keyed_reorder() {
        let initial = div().child(div().id("alice")).child(div().id("bob"));
        let mut tree = RenderTree::from_element(&initial);

        let root = tree.root().unwrap();
        let initial_children = tree.layout_tree.children(root);
        let alice_stable = tree.stable_id(initial_children[0]).unwrap();
        let bob_stable = tree.stable_id(initial_children[1]).unwrap();
        let mut router = crate::event_router::EventRouter::new();
        router.set_focus(Some(initial_children[1]));
        assert_eq!(tree.query_by_id("alice"), Some(initial_children[0]));
        assert_eq!(tree.query_by_id("bob"), Some(initial_children[1]));

        let reordered = div().child(div().id("bob")).child(div().id("alice"));

        assert_ne!(
            DivHash::compute_topology_tree(&initial),
            DivHash::compute_topology_tree(&reordered),
            "reordering explicitly identified children must change topology"
        );

        assert_eq!(
            tree.incremental_update(&reordered),
            UpdateResult::ChildrenChanged
        );

        let reordered_children = tree.layout_tree.children(root);
        assert_eq!(tree.query_by_id("bob"), Some(reordered_children[0]));
        assert_eq!(tree.query_by_id("alice"), Some(reordered_children[1]));
        assert_eq!(reordered_children[0], initial_children[1]);
        assert_eq!(reordered_children[1], initial_children[0]);
        assert_eq!(tree.stable_id(reordered_children[0]), Some(bob_stable));
        assert_eq!(tree.stable_id(reordered_children[1]), Some(alice_stable));
        assert_eq!(router.focused(), Some(reordered_children[0]));
    }

    #[test]
    fn incremental_update_preserves_keyed_survivors_across_insert_and_remove() {
        let initial = div().child(div().id("alice")).child(div().id("bob"));
        let mut tree = RenderTree::from_element(&initial);
        let root = tree.root().unwrap();
        let initial_children = tree.layout_tree.children(root);
        let alice = initial_children[0];
        let bob = initial_children[1];
        let alice_stable = tree.stable_id(alice).unwrap();
        let bob_stable = tree.stable_id(bob).unwrap();

        let inserted = div()
            .child(div().id("carol"))
            .child(div().id("alice"))
            .child(div().id("bob"));
        assert_eq!(
            tree.incremental_update(&inserted),
            UpdateResult::ChildrenChanged
        );

        let after_insert = tree.layout_tree.children(root);
        assert_eq!(after_insert[1], alice);
        assert_eq!(after_insert[2], bob);
        assert_eq!(tree.stable_id(alice), Some(alice_stable));
        assert_eq!(tree.stable_id(bob), Some(bob_stable));

        let removed = div().child(div().id("bob"));
        assert_eq!(
            tree.incremental_update(&removed),
            UpdateResult::ChildrenChanged
        );

        let after_remove = tree.layout_tree.children(root);
        assert_eq!(after_remove, vec![bob]);
        assert_eq!(tree.query_by_id("bob"), Some(bob));
        assert_eq!(tree.stable_id(bob), Some(bob_stable));
        assert!(!tree.layout_tree.node_exists(alice));
    }

    #[test]
    fn incremental_update_refreshes_classes_on_reused_keyed_survivor() {
        let initial = div()
            .child(div().id("alice").class("row"))
            .child(div().id("bob").class("row"));
        let mut tree = RenderTree::from_element(&initial);
        let root = tree.root().unwrap();
        let bob = tree.layout_tree.children(root)[1];

        let updated = div()
            .child(div().id("carol").class("row"))
            .child(div().id("alice").class("row"))
            .child(div().id("bob").class("row").class("row--active"));
        assert_eq!(
            tree.incremental_update(&updated),
            UpdateResult::ChildrenChanged
        );

        assert_eq!(tree.layout_tree.children(root)[2], bob);
        let index = tree.element_registry.class_to_nodes_index();
        assert_eq!(index.get("row--active"), Some(&vec![bob]));
    }

    #[test]
    fn incremental_update_sees_a_class_only_change() {
        let initial = div().child(div().id("alice").class("row"));
        let mut tree = RenderTree::from_element(&initial);
        let alice = tree.layout_tree.children(tree.root().unwrap())[0];
        assert_eq!(
            tree.element_registry
                .class_to_nodes_index()
                .get("row--active"),
            None
        );

        // A class selects rules that may change layout, so the change is not a visual-only one.
        let updated = div().child(div().id("alice").class("row").class("row--active"));
        assert_ne!(
            tree.incremental_update(&updated),
            UpdateResult::NoChanges,
            "a class-only change is a change"
        );
        let index = tree.element_registry.class_to_nodes_index();
        assert_eq!(index.get("row--active"), Some(&vec![alice]));

        // Removing it is seen the same way.
        let removed = div().child(div().id("alice").class("row"));
        assert_ne!(tree.incremental_update(&removed), UpdateResult::NoChanges);
        assert_eq!(
            tree.element_registry
                .class_to_nodes_index()
                .get("row--active"),
            None
        );
    }

    fn red_panel_ui(button_color: Color, button_width: f32) -> Div {
        div()
            .w(400.0)
            .h(200.0)
            .child(div().id("panel").class("panel").w(200.0).h(100.0))
            .child(div().id("button").bg(button_color).w(button_width).h(30.0))
    }

    fn red_panel_tree() -> RenderTree {
        let mut tree = RenderTree::from_element(&red_panel_ui(Color::BLUE, 80.0));
        tree.set_stylesheet(Stylesheet::parse(".panel { background: #ff0000; }").expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(400.0, 200.0);
        tree
    }

    fn node_is_red(tree: &RenderTree, id: &str) -> bool {
        let node = tree.query_by_id(id).expect("node");
        let node = tree.get_render_node(node).expect("render node");
        matches!(node.props.background, Some(Brush::Solid(c)) if c == Color::RED)
    }

    /// An unchanged node keeps its styled props, and the node that changed is restyled.
    #[test]
    fn restyle_follows_the_replaced_nodes_only() {
        let mut tree = red_panel_tree();
        let panel = tree.query_by_id("panel").unwrap();
        let button = tree.query_by_id("button").unwrap();

        assert_eq!(
            tree.incremental_update(&red_panel_ui(Color::GREEN, 80.0)),
            UpdateResult::VisualOnly
        );
        assert!(
            node_is_red(&tree, "panel"),
            "unchanged node keeps its class style"
        );
        assert!(!tree.props_replaced.contains(&panel));
        assert!(tree.props_replaced.contains(&button));
        tree.restyle_replaced_nodes(None);
        assert!(tree.props_replaced.is_empty());
        assert!(node_is_red(&tree, "panel"));
    }

    /// A CSS layout rule keeps applying through a visual-only update followed by a relayout, as
    /// a hover or press does.
    #[test]
    fn css_layout_survives_a_visual_only_update_and_a_relayout() {
        let ui = |c: Color| {
            div()
                .w(400.0)
                .h(200.0)
                .child(div().id("wide").class("wide").h(30.0))
                .child(div().id("button").bg(c).w(80.0).h(30.0))
        };
        let mut tree = RenderTree::from_element(&ui(Color::BLUE));
        tree.set_stylesheet(Stylesheet::parse(".wide { width: 123px; }").expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(400.0, 200.0);
        let wide = tree.query_by_id("wide").unwrap();
        let width = |tree: &RenderTree| tree.get_bounds(wide).unwrap().width;
        assert_eq!(width(&tree), 123.0);

        assert_eq!(
            tree.incremental_update(&ui(Color::GREEN)),
            UpdateResult::VisualOnly
        );
        tree.restyle_replaced_nodes(None);
        tree.compute_layout(400.0, 200.0);
        assert_eq!(width(&tree), 123.0);
    }

    fn two_nodes(a: Color, z: i32) -> Div {
        use crate::element::CursorStyle;
        div()
            .w(400.0)
            .h(200.0)
            .child(div().id("a").bg(a).w(80.0).h(30.0))
            .child(
                div()
                    .id("b")
                    .w(80.0)
                    .h(30.0)
                    .z_index(z)
                    .cursor(CursorStyle::Pointer),
            )
    }

    fn z_index_of(tree: &RenderTree, id: &str) -> i32 {
        let node = tree.query_by_id(id).expect("node");
        tree.get_render_node(node)
            .expect("render node")
            .props
            .z_index
    }

    /// A property the own hash once left out changes on one node while another node's colour
    /// changes: the first node takes its new value instead of keeping the old one.
    #[test]
    fn a_prop_the_hash_missed_is_applied_beside_a_visual_change() {
        let mut tree = RenderTree::from_element(&two_nodes(Color::BLUE, 0));
        tree.compute_layout(400.0, 200.0);
        assert_eq!(z_index_of(&tree, "b"), 0);

        let result = tree.incremental_update(&two_nodes(Color::GREEN, 7));
        assert_ne!(result, UpdateResult::NoChanges);
        tree.restyle_replaced_nodes(None);
        assert_eq!(z_index_of(&tree, "b"), 7);
    }

    /// The same property changing alone is an update, not a no-op.
    #[test]
    fn a_prop_the_hash_missed_is_an_update_on_its_own() {
        let mut tree = RenderTree::from_element(&two_nodes(Color::BLUE, 0));
        tree.compute_layout(400.0, 200.0);

        let result = tree.incremental_update(&two_nodes(Color::BLUE, 7));
        assert_ne!(result, UpdateResult::NoChanges);
        tree.restyle_replaced_nodes(None);
        assert_eq!(z_index_of(&tree, "b"), 7);
    }

    /// A node that changes while carrying a class gets the class style back.
    #[test]
    fn a_replaced_node_takes_its_class_style_again() {
        let ui = |w: f32| {
            div()
                .w(400.0)
                .h(200.0)
                .child(div().id("panel").class("panel").w(w).h(50.0))
        };
        let mut tree = RenderTree::from_element(&ui(100.0));
        tree.set_stylesheet(Stylesheet::parse(".panel { background: #ff0000; }").expect("css"));
        tree.apply_all_stylesheet_styles();
        tree.compute_layout(400.0, 200.0);
        assert!(node_is_red(&tree, "panel"));

        assert_ne!(tree.incremental_update(&ui(120.0)), UpdateResult::NoChanges);
        assert!(
            !node_is_red(&tree, "panel"),
            "the update drops the class style"
        );
        tree.restyle_replaced_nodes(None);
        assert!(node_is_red(&tree, "panel"));
    }

    #[test]
    fn a_removed_node_runs_its_unmount_handler_and_a_survivor_does_not() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let alice_gone = Arc::new(AtomicUsize::new(0));
        let bob_gone = Arc::new(AtomicUsize::new(0));
        let nested_gone = Arc::new(AtomicUsize::new(0));
        let counter = |n: &Arc<AtomicUsize>| {
            let n = Arc::clone(n);
            move |_: &crate::event_handler::EventContext| {
                n.fetch_add(1, Ordering::SeqCst);
            }
        };
        let build = |with_alice: bool| {
            let mut host = div();
            if with_alice {
                host = host.child(
                    div()
                        .id("alice")
                        .on_unmount(counter(&alice_gone))
                        .child(div().id("nested").on_unmount(counter(&nested_gone))),
                );
            }
            host.child(div().id("bob").on_unmount(counter(&bob_gone)))
        };

        let mut tree = RenderTree::from_element(&build(true));
        tree.incremental_update(&build(true));
        assert_eq!(alice_gone.load(Ordering::SeqCst), 0, "nothing was removed");

        tree.incremental_update(&build(false));
        assert_eq!(alice_gone.load(Ordering::SeqCst), 1, "the removed node");
        assert_eq!(nested_gone.load(Ordering::SeqCst), 1, "and its descendant");
        assert_eq!(
            bob_gone.load(Ordering::SeqCst),
            0,
            "the survivor stays mounted"
        );

        // Once, not on every later update.
        tree.incremental_update(&build(false));
        assert_eq!(alice_gone.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_subtree_rebuilds_are_dropped_after_parent_rebuild() {
        // Serialize against other tests that touch the global
        // PENDING_SUBTREE_REBUILDS queue. Without this, slotmap
        // `LayoutNodeId` collisions across parallel test trees let
        // `structural_rebuilds_by_node` collapse unrelated rebuilds,
        // and `process_pending_subtree_rebuilds` returns false when
        // the test expects true. See PENDING_QUEUE_TEST_LOCK docs.
        let _guard = crate::stateful::PENDING_QUEUE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = crate::stateful::take_pending_subtree_rebuilds();

        let ui = div().child(div().child(div()));
        let mut tree = RenderTree::from_element(&ui);
        let root = tree.root().unwrap();
        let parent = tree.layout_tree.children(root)[0];
        let stale_child = tree.layout_tree.children(parent)[0];

        crate::stateful::queue_subtree_rebuild(parent, div().child(div()));
        crate::stateful::queue_subtree_rebuild(stale_child, div());

        assert!(crate::stateful::has_pending_subtree_rebuilds());
        assert!(tree.process_pending_subtree_rebuilds());
        assert!(!crate::stateful::has_pending_subtree_rebuilds());

        let _ = crate::stateful::take_pending_subtree_rebuilds();
    }

    #[test]
    fn descendant_subtree_rebuilds_are_dropped_before_parent_rebuild() {
        // See `PENDING_QUEUE_TEST_LOCK` docs for the race this
        // serializes against.
        let _guard = crate::stateful::PENDING_QUEUE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = crate::stateful::take_pending_subtree_rebuilds();

        let ui = div().child(div().child(div()));
        let mut tree = RenderTree::from_element(&ui);
        let root = tree.root().unwrap();
        let parent = tree.layout_tree.children(root)[0];
        let stale_child = tree.layout_tree.children(parent)[0];

        crate::stateful::queue_subtree_rebuild(stale_child, div().child(div()));
        crate::stateful::queue_subtree_rebuild(parent, div().child(div()));

        assert!(crate::stateful::has_pending_subtree_rebuilds());
        assert!(tree.process_pending_subtree_rebuilds());
        assert!(!crate::stateful::has_pending_subtree_rebuilds());
        assert!(tree.layout_tree.node_exists(parent));
        assert!(!tree.layout_tree.node_exists(stale_child));

        let _ = crate::stateful::take_pending_subtree_rebuilds();
    }

    // =====================================================================
    // Phase 4.1 — subtree-as-texture detection ([[project-reactive-architecture-v2]])
    // =====================================================================

    use crate::motion::{MotionBindings, SharedAnimatedValue};

    /// Build an `AnimatedValue` with an active spring so
    /// `is_any_animating()` returns true. Returns the scheduler too —
    /// the test MUST keep it alive, because `SchedulerHandle` holds a
    /// `Weak<...>` and the spring storage disappears the moment the
    /// scheduler drops (`is_spring_settled` then returns true and the
    /// binding looks settled to the detection pass).
    fn animating_shared() -> (SharedAnimatedValue, AnimationScheduler) {
        let scheduler = AnimationScheduler::new();
        let handle = scheduler.handle();
        let mut av = blinc_animation::AnimatedValue::with_default(handle, 0.0);
        av.set_target(100.0);
        (std::sync::Arc::new(std::sync::Mutex::new(av)), scheduler)
    }

    /// Build an `AnimatedValue` whose spring has never been pushed —
    /// `is_animating()` returns false because the spring was never
    /// registered (`set_target` would create it on first divergence).
    fn settled_shared() -> (SharedAnimatedValue, AnimationScheduler) {
        let scheduler = AnimationScheduler::new();
        let handle = scheduler.handle();
        let av = blinc_animation::AnimatedValue::with_default(handle, 0.0);
        (std::sync::Arc::new(std::sync::Mutex::new(av)), scheduler)
    }

    /// Build a one-keyframe `MultiKeyframeAnimation` and wrap it in
    /// `ActiveCssAnimation::new` so `is_playing` is true.
    fn playing_css_animation() -> crate::render_state::ActiveCssAnimation {
        let anim = blinc_animation::MultiKeyframeAnimation::new(1000);
        crate::render_state::ActiveCssAnimation::new(anim)
    }

    #[test]
    fn subtree_texture_no_motion_no_candidates() {
        let ui = div().child(div()).child(div());
        let tree = RenderTree::from_element(&ui);
        tree.compute_subtree_texture_candidates();
        assert!(tree.subtree_texture_candidates().is_empty());
    }

    #[test]
    fn subtree_texture_settled_binding_is_not_candidate() {
        let ui = div().child(div()).child(div());
        let mut tree = RenderTree::from_element(&ui);
        let root = tree.root().unwrap();
        let (sv, _scheduler) = settled_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(sv),
                ..Default::default()
            },
        );
        tree.compute_subtree_texture_candidates();
        assert!(
            !tree.is_subtree_texture_candidate(root),
            "settled spring (not mid-flight) must not promote a root"
        );
    }

    #[test]
    fn subtree_texture_animating_root_clean_subtree_is_candidate() {
        let ui = div().child(div()).child(div().child(div()));
        let mut tree = RenderTree::from_element(&ui);
        // These exercise baked motion subtrees.
        tree.set_motion_promotion(true);
        let root = tree.root().unwrap();
        let (sv, _scheduler) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(sv),
                ..Default::default()
            },
        );
        tree.compute_subtree_texture_candidates();
        assert!(
            tree.is_subtree_texture_candidate(root),
            "root with active transform binding + plain descendants must promote"
        );
    }

    #[test]
    fn subtree_texture_opacity_only_animating_root_is_candidate() {
        let ui = div().child(div());
        let mut tree = RenderTree::from_element(&ui);
        // These exercise baked motion subtrees.
        tree.set_motion_promotion(true);
        let root = tree.root().unwrap();
        let (sv, _scheduler) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                opacity: Some(sv),
                ..Default::default()
            },
        );
        tree.compute_subtree_texture_candidates();
        assert!(
            tree.is_subtree_texture_candidate(root),
            "opacity-only motion must qualify too — MotionBindings can only carry transform/opacity"
        );
    }

    #[test]
    fn subtree_texture_descendant_motion_disqualifies_root() {
        let ui = div().child(div().child(div()));
        let mut tree = RenderTree::from_element(&ui);
        // These exercise baked motion subtrees.
        tree.set_motion_promotion(true);
        let root = tree.root().unwrap();
        let child = tree.layout_tree.children(root)[0];

        let (root_sv, _root_sched) = animating_shared();
        let (child_sv, _child_sched) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(root_sv),
                ..Default::default()
            },
        );
        tree.motion_bindings.insert(
            child,
            MotionBindings {
                scale: Some(child_sv),
                ..Default::default()
            },
        );

        tree.compute_subtree_texture_candidates();

        assert!(
            !tree.is_subtree_texture_candidate(root),
            "root disqualified because descendant carries its own animating binding"
        );
        assert!(
            tree.is_subtree_texture_candidate(child),
            "descendant qualifies on its own (it's the only animation in its own subtree)"
        );
    }

    #[test]
    fn subtree_texture_descendant_css_animation_disqualifies_root() {
        let ui = div().child(div());
        let mut tree = RenderTree::from_element(&ui);
        let root = tree.root().unwrap();
        let child = tree.layout_tree.children(root)[0];
        let child_stable = tree
            .stable_id(child)
            .expect("child should have a stable id after from_element");

        let (sv, _scheduler) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(sv),
                ..Default::default()
            },
        );
        tree.css_anim_store
            .lock()
            .unwrap()
            .animations
            .insert(child_stable, playing_css_animation());

        tree.compute_subtree_texture_candidates();

        assert!(
            !tree.is_subtree_texture_candidate(root),
            "active CSS keyframe on descendant disqualifies the root"
        );
    }

    #[test]
    fn subtree_texture_descendant_css_transition_disqualifies_root() {
        let ui = div().child(div());
        let mut tree = RenderTree::from_element(&ui);
        let root = tree.root().unwrap();
        let child = tree.layout_tree.children(root)[0];
        let child_stable = tree
            .stable_id(child)
            .expect("child should have a stable id after from_element");

        let (sv, _scheduler) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(sv),
                ..Default::default()
            },
        );
        tree.css_anim_store
            .lock()
            .unwrap()
            .transitions
            .insert(child_stable, playing_css_animation());

        tree.compute_subtree_texture_candidates();

        assert!(
            !tree.is_subtree_texture_candidate(root),
            "active CSS transition on descendant disqualifies the root"
        );
    }

    #[test]
    fn subtree_texture_compute_animation_status_populates_candidates() {
        let ui = div().child(div());
        let mut tree = RenderTree::from_element(&ui);
        // These exercise baked motion subtrees.
        tree.set_motion_promotion(true);
        let root = tree.root().unwrap();
        let (sv, _scheduler) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(sv),
                ..Default::default()
            },
        );

        // Call compute_animation_status — the detection pass must
        // piggyback so callers (try_render_with_compositor) pick up
        // both maps from one pass without explicit wiring.
        let _ = tree.compute_animation_status();
        assert!(
            tree.is_subtree_texture_candidate(root),
            "compute_animation_status must populate texture candidates as a side-effect"
        );
    }

    // =====================================================================
    // Phase 4.2 — motion-subtree bake registry integration with RenderTree
    // =====================================================================

    use crate::element::ElementBounds;
    use crate::motion_texture_cache::MotionBakeState;

    fn fake_bounds() -> ElementBounds {
        ElementBounds {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 50.0,
        }
    }

    #[test]
    fn motion_bake_registry_starts_empty() {
        let tree = RenderTree::from_element(&div());
        assert_eq!(tree.motion_subtree_bake_count(), 0);
    }

    #[test]
    fn prepare_bake_inserts_pending_record_with_tree_generation() {
        let tree = RenderTree::from_element(&div().child(div()));
        let root = tree.root().unwrap();
        let tree_generation = tree.build_generation();
        assert!(tree.prepare_motion_subtree_bake(root, fake_bounds()));
        let record = tree.motion_subtree_bake_record(root).unwrap();
        assert_eq!(record.state, MotionBakeState::Pending);
        assert_eq!(record.build_generation, tree_generation);
        assert_eq!(tree.motion_subtree_bake_count(), 1);
    }

    #[test]
    fn mark_bake_then_invalidate_state_transitions() {
        let tree = RenderTree::from_element(&div());
        let root = tree.root().unwrap();
        tree.prepare_motion_subtree_bake(root, fake_bounds());

        assert!(tree.mark_motion_subtree_baked(root));
        assert_eq!(
            tree.motion_subtree_bake_record(root).unwrap().state,
            MotionBakeState::Baked
        );

        assert!(tree.invalidate_motion_subtree_bake(root));
        assert_eq!(
            tree.motion_subtree_bake_record(root).unwrap().state,
            MotionBakeState::Invalidated
        );
    }

    #[test]
    fn demote_lapsed_runs_inside_compute_subtree_texture_candidates() {
        // Prepare a bake record for a node that has NO motion binding
        // (so the detection pass will produce an empty candidate set
        // and the demote step must drop the record).
        let tree = RenderTree::from_element(&div().child(div()));
        let root = tree.root().unwrap();
        tree.prepare_motion_subtree_bake(root, fake_bounds());
        assert_eq!(tree.motion_subtree_bake_count(), 1);

        // No motion bindings installed → no candidates → record drops.
        tree.compute_subtree_texture_candidates();
        assert_eq!(
            tree.motion_subtree_bake_count(),
            0,
            "compute_subtree_texture_candidates must auto-demote lapsed bake records"
        );
    }

    #[test]
    fn demote_lapsed_keeps_records_for_active_candidates() {
        let mut tree = RenderTree::from_element(&div().child(div()));
        // These exercise baked motion subtrees.
        tree.set_motion_promotion(true);
        let root = tree.root().unwrap();
        let (sv, _scheduler) = animating_shared();
        tree.motion_bindings.insert(
            root,
            MotionBindings {
                translate_x: Some(sv),
                ..Default::default()
            },
        );
        tree.prepare_motion_subtree_bake(root, fake_bounds());
        tree.mark_motion_subtree_baked(root);

        // root is animating → still a candidate → record preserved.
        tree.compute_subtree_texture_candidates();
        assert!(tree.is_subtree_texture_candidate(root));
        assert_eq!(tree.motion_subtree_bake_count(), 1);
        assert_eq!(
            tree.motion_subtree_bake_record(root).unwrap().state,
            MotionBakeState::Baked,
            "Baked state must survive the demote pass when the node stays a candidate"
        );
    }
}

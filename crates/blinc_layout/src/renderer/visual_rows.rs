//! Visual (`animate_bounds`) animations drawn by moving the painted batch with rows.
//!
//! A node that moves is painted once and given a row for its offset. A node that changes height
//! is painted once at the largest height the animation shows; its own box is resized by a row and
//! what is under it is cut at its moving edge. Content painted after them that they draw over is
//! carried along at rest, to stay above them. Anything the rows cannot draw keeps the whole
//! animation painted in full each frame.

use super::RenderTree;
use crate::element::{ElementBounds, RenderLayer};
use crate::tree::{LayoutNodeId, NodeMap};
use crate::visual_animation::{ClipBehavior, VisualAnimation};
use blinc_core::{Brush, Transform};

/// What a node carried by rows is painted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisualRow {
    /// Vertical offset from where layout put the node.
    pub offset: f32,
    /// Height beyond the layout's: the largest the animation shows.
    pub grow: f32,
    /// Whether the node changes height.
    pub resizes: bool,
    /// Whether the node does not move itself: it is drawn over what does.
    pub still: bool,
}

/// How a paint left a node carried by rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisualBinding {
    /// What the node was painted with.
    pub painted: VisualRow,
    /// Where the node's own clip ended below, in device pixels, for a node that changes height.
    pub edge: Option<f32>,
    /// The radius of the bottom corners of that clip, in device pixels.
    pub radius: f32,
    /// The radius of the bottom corners of the clip in force above the node, in device pixels.
    pub ambient_radius: f32,
    /// The ordinal of the node's own box, painted apart from what is under it so that it alone
    /// is resized.
    pub box_ordinal: Option<u32>,
}

/// The layout epoch and moving nodes that what rows carry along was found for, and that content.
pub(super) type Carried = ((u64, Vec<LayoutNodeId>), Vec<LayoutNodeId>);

/// A walk in paint order for the content drawn over moving nodes.
struct Overlap {
    /// Where each moving node draws.
    reaches: NodeMap<ElementBounds>,
    /// Where the content moved so far in the walk draws.
    over: Vec<ElementBounds>,
    carried: Vec<LayoutNodeId>,
}

/// Set in the ordinal of a node's own box, above any ordinal a node is given.
pub const BOX_ORDINAL: u32 = 1 << 20;

/// How far below its edge, in logical pixels, the clip of a node whose height rows change is
/// painted. The rows cut its content at the edge as it moves, so the paint must not cut it first.
pub const UNCUT: f32 = 65536.0;

/// Offsets and sizes closer than this to nothing do not move a pixel.
const EPS: f32 = 0.01;

impl RenderTree {
    /// Choose which visual animations rows carry in the next paint. Call each frame after layout
    /// and before painting. All that are playing are carried, or none: a frame that has to paint
    /// one of them in full draws the others too.
    pub fn apply_visual_rows(&mut self) {
        let playing: Vec<(LayoutNodeId, &VisualAnimation)> = self
            .visual_animations
            .iter()
            .filter(|(_, anim)| anim.is_animating())
            .filter_map(|(key, anim)| {
                let node = *self.visual_animation_key_to_node.get(key)?;
                Some((node, anim))
            })
            .collect();
        let mut moving: Vec<LayoutNodeId> = playing.iter().map(|(node, _)| *node).collect();
        moving.sort_unstable();
        if moving.is_empty() || self.visual_rows_refused.get() {
            if moving.is_empty() {
                self.visual_rows_refused.set(false);
                self.release_visual_rows(|_| true);
                self.visual_carried = None;
            }
            return;
        }
        let rows: Option<Vec<(LayoutNodeId, VisualRow)>> = playing
            .iter()
            .map(|(node, anim)| Some((*node, self.visual_row_for(*node, anim)?)))
            .collect();
        // What has to move with them to keep the paint order changes with the layout and with
        // which nodes move, not from frame to frame.
        let basis = (self.layout_tree.epoch(), moving);
        let carried = match &self.visual_carried {
            Some((known, carried)) if *known == basis => Some(carried.clone()),
            _ => rows.as_ref().and_then(|rows| self.content_drawn_over(rows)),
        };
        let (Some(rows), Some(carried)) = (rows, carried) else {
            self.release_visual_rows(|_| true);
            self.visual_carried = None;
            return;
        };
        self.release_visual_rows(|node| {
            basis.1.binary_search(&node).is_err() && !carried.contains(&node)
        });
        let still = VisualRow {
            offset: 0.0,
            grow: 0.0,
            resizes: false,
            still: true,
        };
        let all = rows
            .into_iter()
            .chain(carried.iter().map(|node| (*node, still)));
        for (node, row) in all {
            // An empty binding gives the painter an owner and ordinal. A node new to the rows
            // is not yet painted as theirs.
            self.motion_bindings.entry(node).or_default();
            if self.visual_rows.insert(node, row).is_none() {
                self.visual_rows_stale.set(true);
            }
        }
        self.visual_carried = Some((basis, carried));
    }

    /// Stop carrying the nodes `gone` picks. The cached paint holds them at a pose the rows no
    /// longer change, so the next frame is painted in full.
    fn release_visual_rows(&mut self, gone: impl Fn(LayoutNodeId) -> bool) {
        let released: Vec<LayoutNodeId> = self
            .visual_rows
            .keys()
            .copied()
            .filter(|node| gone(*node))
            .collect();
        for node in released {
            self.visual_rows.remove(&node);
            if self
                .motion_bindings
                .get(&node)
                .is_some_and(|b| b.is_empty())
            {
                self.motion_bindings.remove(&node);
            }
            self.visual_rows_stale.set(true);
        }
    }

    /// Whether nothing at or above `node` scales or turns it, so rows, which translate in window
    /// axes, can move it.
    fn moves_straight(&self, node: LayoutNodeId) -> bool {
        std::iter::once(node)
            .chain(self.layout_tree.ancestors(node))
            .all(|n| {
                let Some(render) = self.render_nodes.get(&n) else {
                    return false;
                };
                let props = &render.props;
                let straight = match &props.transform {
                    None => true,
                    Some(Transform::Affine2D(m)) => {
                        let [a, b, c, d, ..] = m.elements;
                        a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0
                    }
                    Some(Transform::Mat4(_)) => false,
                };
                straight
                    && props.motion.is_none()
                    && props.rotate_x.is_none()
                    && props.rotate_y.is_none()
                    && props.perspective.is_none()
                    && props.translate_z.is_none()
                    && !self.motion_bindings.get(&n).is_some_and(|b| {
                        b.scale.is_some()
                            || b.scale_x.is_some()
                            || b.scale_y.is_some()
                            || b.rotation.is_some()
                            || b.rotation_timeline.is_some()
                    })
            })
    }

    /// Whether a CSS animation or transition plays on `node`. `None` when it cannot be read.
    fn css_plays_on(&self, node: LayoutNodeId) -> Option<bool> {
        let Some(stable) = self.stable_id(node) else {
            return Some(false);
        };
        let store = self.css_anim_store.lock().ok()?;
        Some(
            store.animations.get(&stable).is_some_and(|a| a.is_playing)
                || store.transitions.get(&stable).is_some_and(|t| t.is_playing),
        )
    }

    /// What rows would paint `node` with while `anim` plays, `None` when they cannot draw it.
    fn visual_row_for(&self, node: LayoutNodeId, anim: &VisualAnimation) -> Option<VisualRow> {
        if self.motion_promotion.get() {
            return None;
        }
        let bound_elsewhere =
            !self.visual_rows.contains_key(&node) && self.motion_bindings.contains_key(&node);
        // Rows move along one axis and change one length, on a curve that does not overshoot
        // what was painted.
        if bound_elsewhere
            || !anim.is_timed()
            || anim.offset.get_x().abs() > EPS
            || anim.size_delta.get_width().abs() > EPS
            || !self.moves_straight(node)
            || self.css_plays_on(node)?
        {
            return None;
        }
        let resizes = anim.size_delta.height.is_some();
        if resizes && !self.box_resizes(node, anim) {
            return None;
        }
        // The tallest the node is while the animation plays: where it came from, where it is, or
        // where layout put it.
        let grow = if resizes {
            (anim.from_bounds.height - anim.to_bounds.height)
                .max(anim.size_delta.get_height())
                .max(0.0)
        } else {
            0.0
        };
        Some(VisualRow {
            offset: anim.offset.get_y(),
            grow,
            resizes,
            still: false,
        })
    }

    /// Whether a change of height of `node` is a change to the rect of its own boxes and to the
    /// edge its content is cut at, and to nothing else.
    fn box_resizes(&self, node: LayoutNodeId, anim: &VisualAnimation) -> bool {
        let Some(render) = self.render_nodes.get(&node) else {
            return false;
        };
        let clips_to_animated = self
            .visual_animation_configs
            .get(&anim.key)
            .is_some_and(|c| matches!(c.clip_behavior, ClipBehavior::ClipToAnimated));
        let props = &render.props;
        matches!(render.element_type, super::ElementType::Div)
            && props.clips_content
            && clips_to_animated
            && matches!(props.background, None | Some(Brush::Solid(_)))
            && !props.is_glass()
            && props.notch.is_none()
            && props.clip_path.is_none()
            && props.mask_image.is_none()
            && props.filter.is_none()
            && props.shape_3d.is_none()
            && props.opacity >= 1.0
            && props.layer_effects.is_empty()
            // A fade runs from the clip's edge, which the paint leaves far below.
            && props.overflow_fade.is_none()
    }

    /// The content that is painted after a moving node and reaches under it, as a card below a
    /// closing section does. Left in the cached layer it would end up behind what moves, so rows
    /// carry it too, at rest. `None` when some of it cannot be.
    fn content_drawn_over(
        &self,
        moving: &[(LayoutNodeId, VisualRow)],
    ) -> Option<Vec<LayoutNodeId>> {
        // Everywhere each moving node draws as it plays, from where it is to where it ends.
        let mut reaches = NodeMap::default();
        for (node, row) in moving {
            let layout = self.get_absolute_bounds(*node)?;
            let swept = ElementBounds {
                y: layout.y + row.offset.min(0.0),
                height: layout.height + row.grow + row.offset.abs(),
                ..layout
            };
            reaches.insert(*node, self.drawn_rect(*node, swept));
        }
        let root = self.root?;
        let mut walk = Overlap {
            reaches,
            over: Vec::new(),
            carried: Vec::new(),
        };
        self.walk_drawn_over(root, self.get_absolute_bounds(root), &mut walk)?;
        Some(walk.carried)
    }

    /// Visit `node` and what is under it in paint order.
    fn walk_drawn_over(
        &self,
        node: LayoutNodeId,
        bounds: Option<ElementBounds>,
        walk: &mut Overlap,
    ) -> Option<()> {
        if let Some(reach) = walk.reaches.get(&node) {
            walk.over.push(*reach);
            return Some(());
        }
        let Some(render) = self.render_nodes.get(&node) else {
            return Some(());
        };
        let props = &render.props;
        // Overlays and the layers above the background are drawn later whatever moves.
        if props.is_overlay_root || !props.visible || props.layer != RenderLayer::Background {
            return Some(());
        }
        let paints = !matches!(render.element_type, super::ElementType::Div)
            || props.background.is_some()
            || !props.shadow.is_empty()
            || !props.inner_shadow.is_empty()
            || props.border_sides.has_any()
            || (props.border_width > 0.0 && props.border_color.is_some());
        let under = bounds.map(|b| self.drawn_rect(node, b)).filter(|b| {
            paints
                && b.width > 0.0
                && b.height > 0.0
                && walk.over.iter().any(|o| {
                    b.x < o.x + o.width
                        && b.x + b.width > o.x
                        && b.y < o.y + o.height
                        && b.y + b.height > o.y
                })
        });
        if let Some(under) = under {
            let moves_already =
                !self.visual_rows.contains_key(&node) && self.motion_bindings.contains_key(&node);
            if !moves_already {
                if !self.moves_straight(node) || self.css_plays_on(node)? || !self.can_follow(node)
                {
                    return None;
                }
                walk.carried.push(node);
            }
            walk.over.push(under);
            return Some(());
        }
        for child in self.layout_tree.children_iter(node) {
            let child_bounds = self.child_absolute_bounds(node, bounds, child);
            self.walk_drawn_over(child, child_bounds, walk)?;
        }
        Some(())
    }

    /// The rect `node` paints at `bounds`: its box, its shadows and its outline.
    fn drawn_rect(&self, node: LayoutNodeId, bounds: ElementBounds) -> ElementBounds {
        let Some(render) = self.render_nodes.get(&node) else {
            return bounds;
        };
        let props = &render.props;
        let outline = if props.outline_width > 0.0 {
            (props.outline_offset + props.outline_width).max(0.0)
        } else {
            0.0
        };
        let [mut left, mut top, mut right, mut bottom] = [outline; 4];
        for shadow in self.resolved_shadows(node, &props.shadow).iter() {
            // A blur fades out over three times its radius.
            let reach = shadow.blur * 3.0 + shadow.spread;
            left = left.max(reach - shadow.offset_x);
            right = right.max(reach + shadow.offset_x);
            top = top.max(reach - shadow.offset_y);
            bottom = bottom.max(reach + shadow.offset_y);
        }
        ElementBounds {
            x: bounds.x - left,
            y: bounds.y - top,
            width: bounds.width + left + right,
            height: bounds.height + top + bottom,
        }
    }

    /// Whether everything at and under `node` is content the moving pass draws as the cached
    /// layer would.
    fn can_follow(&self, node: LayoutNodeId) -> bool {
        let own = self.render_nodes.get(&node).is_none_or(|render| {
            !matches!(render.element_type, super::ElementType::Canvas(_))
                && !render.props.is_glass()
                && render.props.shape_3d.is_none()
        });
        own && self
            .layout_tree
            .children_iter(node)
            .all(|child| self.can_follow(child))
    }

    /// Whether `node` holds a node with a visual animation playing, or is inside one.
    pub(super) fn nests_visual_animation(&self, node: LayoutNodeId) -> bool {
        let above = self.layout_tree.ancestors(node);
        self.visual_animations
            .iter()
            .filter(|(_, anim)| anim.is_animating())
            .filter_map(|(key, _)| self.visual_animation_key_to_node.get(key))
            .any(|playing| {
                *playing == node
                    || above.contains(playing)
                    || self.layout_tree.ancestors(*playing).contains(&node)
            })
    }

    /// How much further down than its box the clip of `node` is painted.
    pub fn visual_clip_extension(&self, node: LayoutNodeId) -> f32 {
        match self.visual_row(node) {
            Some(row) if row.resizes => UNCUT,
            _ => 0.0,
        }
    }

    /// What the painter draws `node` with, when rows carry its visual animation.
    pub fn visual_row(&self, node: LayoutNodeId) -> Option<VisualRow> {
        if self.visual_rows_refused.get() {
            return None;
        }
        self.visual_rows.get(&node).copied()
    }

    /// Whether any visual animation is carried by rows.
    pub fn has_visual_rows(&self) -> bool {
        !self.visual_rows_refused.get() && !self.visual_rows.is_empty()
    }

    /// The offset and height change, from layout, that the visual animation of a node carried by
    /// rows has now: none for one carried at rest.
    pub fn visual_row_pose(&self, node: LayoutNodeId) -> Option<(f32, f32)> {
        if self.visual_row(node)?.still {
            return Some((0.0, 0.0));
        }
        let (key, _) = self
            .visual_animation_key_to_node
            .iter()
            .find(|(_, n)| **n == node)?;
        let anim = self.visual_animations.get(key)?;
        Some((anim.offset.get_y(), anim.size_delta.get_height()))
    }

    /// Whether a visual animation needs the frame painted in full: one that rows do not carry is
    /// playing, or the cached paint holds one that rows have let go.
    pub fn has_visual_animations_off_rows(&self) -> bool {
        self.visual_rows_stale.get()
            || self.visual_animations.iter().any(|(key, anim)| {
                anim.is_animating()
                    && self
                        .visual_animation_key_to_node
                        .get(key)
                        .is_some_and(|node| self.visual_row(*node).is_none())
            })
    }

    /// Paint visual animations in full until they have all ended: the renderer could not move
    /// what the painter gave it. Paint the frame again after this.
    pub fn refuse_visual_rows(&self) {
        self.visual_rows_refused.set(true);
    }

    /// A full paint holds no pose rows have let go.
    pub(crate) fn note_visual_rows_painted(&self) {
        self.visual_rows_stale.set(false);
    }
}

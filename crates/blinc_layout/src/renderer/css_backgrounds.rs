//! Retain the owning fill of a CSS animation or transition that changes a background, alone or
//! with a move that a motion binding carries, so that frames write its colour into the cached paint.

use super::RenderTree;
use crate::{element::RenderLayer, tree::LayoutNodeId};
use blinc_animation::KeyframeProperties;
use blinc_core::{Brush, DrawContext};

pub(super) struct Painted {
    owner: u32,
    alpha: f32,
    dynamic: bool,
}

fn background_only(props: &KeyframeProperties) -> bool {
    props.background_color.is_some()
        && KeyframeProperties {
            background_color: None,
            ..props.clone()
        } == KeyframeProperties::default()
}

/// A background that changes along with a move, a scale or a turn, and nothing else.
fn background_and_pose(props: &KeyframeProperties) -> bool {
    background_only(&KeyframeProperties {
        translate_x: None,
        translate_y: None,
        scale_x: None,
        scale_y: None,
        rotate: None,
        skew_x: None,
        skew_y: None,
        ..props.clone()
    })
}

impl RenderTree {
    /// Whether a new colour for the fill of `node` can be written into its cached paint: a solid
    /// fill in the background layer, whose alpha no binding changes.
    pub(super) fn fill_retainable(&self, node: LayoutNodeId) -> bool {
        !self.motion_promotion.get()
            && self.render_nodes.get(&node).is_some_and(|render| {
                render.props.layer == RenderLayer::Background
                    && !render.props.is_glass()
                    && matches!(render.props.background, Some(Brush::Solid(_)))
            })
            && !self
                .motion_bindings
                .get(&node)
                .is_some_and(|b| b.opacity.is_some())
    }

    /// Whether a retained fill and, for a move, the node's binding carry all that a playing source
    /// with `props` changes.
    fn fill_and_binding_carry(&self, node: LayoutNodeId, props: &KeyframeProperties) -> bool {
        background_only(props) || (background_and_pose(props) && self.css_bound.contains_key(&node))
    }

    /// Whether the last paint tagged the fill of `node` for retention.
    pub(super) fn has_retained_fill(&self, node: LayoutNodeId) -> bool {
        self.css_backgrounds.borrow().contains_key(&node)
    }

    pub(super) fn retains_css_background(
        &self,
        node: LayoutNodeId,
        props: &KeyframeProperties,
    ) -> bool {
        background_only(props) && self.css_backgrounds.borrow().contains_key(&node)
    }

    pub(super) fn record_css_background(
        &self,
        ctx: &mut dyn DrawContext,
        node: LayoutNodeId,
        start: usize,
        alpha: f32,
    ) {
        let owner = node.to_raw() as u32;
        if owner == 0
            || owner > 0x00ff_ffff
            || ctx.bg_batch_is_composite()
            || !self.fill_retainable(node)
        {
            return;
        }
        let Some(stable) = self.stable_id(node) else {
            return;
        };
        let source = {
            let store = self.css_anim_store.lock().unwrap();
            let mut active = store
                .animations
                .get(&stable)
                .into_iter()
                .chain(store.transitions.get(&stable))
                .filter(|a| a.is_playing)
                .peekable();
            active.peek().is_some()
                && active.all(|a| self.fill_and_binding_carry(node, &a.current_properties))
        };
        if source
            && let Some(baked_alpha) =
                ctx.tag_background_color(start, ctx.bg_primitive_count(), owner)
        {
            self.css_backgrounds.borrow_mut().insert(
                node,
                Painted {
                    owner,
                    alpha: alpha * baked_alpha,
                    dynamic: ctx.bg_batch_is_dynamic(),
                },
            );
        }
    }

    /// Current fill colours and their cached owners. Tags survive native group rebasing.
    /// Returns `None` when a source now requires a full paint.
    pub fn retained_background_colors(&self) -> Option<Vec<(u32, [f32; 4], bool)>> {
        let painted = self.css_backgrounds.borrow();
        let store = self.css_anim_store.lock().unwrap();
        let mut colors = Vec::with_capacity(painted.len());
        for (node, record) in painted.iter() {
            if self
                .motion_bindings
                .get(node)
                .is_some_and(|b| b.opacity.is_some())
            {
                return None;
            }
            let Some(stable) = self.stable_id(*node) else {
                continue;
            };
            if store
                .animations
                .get(&stable)
                .into_iter()
                .chain(store.transitions.get(&stable))
                .any(|a| a.is_playing && !self.fill_and_binding_carry(*node, &a.current_properties))
            {
                return None;
            }
            let Some(render) = self.render_nodes.get(node) else {
                continue;
            };
            let Some(Brush::Solid(color)) = &render.props.background else {
                return None;
            };
            colors.push((
                record.owner,
                [color.r, color.g, color.b, color.a * record.alpha],
                record.dynamic,
            ));
        }
        Some(colors)
    }
}

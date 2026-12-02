//! Whether glass that a binding moves can be painted apart from the cached page.

use crate::element::{ElementBounds, Material, RenderLayer, RenderProps};
use crate::renderer::{ElementType, RenderNode, RenderTree};
use crate::tree::LayoutNodeId;
use blinc_core::{BlendMode, LayerEffect, Transform};

/// An area as `[left, top, right, bottom]` in window coordinates.
type Area = [f32; 4];

/// What a walk looks for: the glass, its ancestors and the area it is clipped to.
struct Walk {
    glass: LayoutNodeId,
    around: Vec<LayoutNodeId>,
    area: Area,
}

/// What the walk over the tree carries from a node to its children.
#[derive(Clone, Copy)]
struct Carried {
    /// The bounds of the parent, its scroll applied.
    bounds: Option<ElementBounds>,
    /// How far the translations above move what is painted.
    offset: (f32, f32),
    /// How far past its bounds a scaled or turned ancestor may take a node.
    reach: f32,
    /// Whether what is here may be painted outside the cached page, or over the glass.
    apart: bool,
}

impl RenderTree {
    /// Whether the glass of `node` can be painted apart from the cached page, moved over it and
    /// sample it. That holds when the node is bare glass that its binding only translates, and
    /// when, within the clips around it, the cached page is all there is under it: nothing paints
    /// there after it, and nothing before it is drawn apart from the page.
    pub(super) fn glass_may_move(&self, node: LayoutNodeId) -> bool {
        let Some(render) = self.render_nodes.get(&node) else {
            return false;
        };
        let grouped = self
            .cross_stream_groups
            .borrow()
            .get(&node)
            .is_some_and(|content| content.glass && !content.background_glass);
        if !grouped
            || !render.props.is_glass()
            || self.layout_tree.children_iter(node).next().is_some()
            || !flat(&render.props)
            || self.css_bound.contains_key(&node)
            || self.visual_row(node).is_some()
            || self.motion_bindings.get(&node).is_some_and(|b| {
                b.opacity.is_some()
                    || b.scale.is_some()
                    || b.scale_x.is_some()
                    || b.scale_y.is_some()
                    || b.rotation.is_some()
                    || b.rotation_timeline.is_some()
            })
        {
            return false;
        }
        let Some(root) = self.root else {
            return false;
        };
        let Some(area) = self.clip_around(root, node) else {
            return false;
        };
        let carried = Carried {
            bounds: self.get_absolute_bounds(root),
            offset: (0.0, 0.0),
            reach: 0.0,
            apart: false,
        };
        let walk = Walk {
            glass: node,
            around: self.layout_tree.ancestors(node),
            area,
        };
        let mut painted = false;
        !self.paints_across(root, carried, &walk, &mut painted)
    }

    /// The area the ancestors of `node` clip it to, when each of them leaves what is painted in
    /// it as it is: no group, no effect, nothing that moves it but a translation.
    fn clip_around(&self, root: LayoutNodeId, node: LayoutNodeId) -> Option<Area> {
        let bounds = self.get_absolute_bounds(root)?;
        let mut area = [
            bounds.x,
            bounds.y,
            bounds.x + bounds.width,
            bounds.y + bounds.height,
        ];
        let mut offset = (0.0, 0.0);
        for ancestor in self.layout_tree.ancestors(node).into_iter().rev() {
            let props = &self.render_nodes.get(&ancestor)?.props;
            let (x, y) = translation(props.transform.as_ref())?;
            // A scrollbar painted into the page would end up under the glass.
            let scrollbar_in_page =
                self.scroll_physics.contains_key(&ancestor) && !self.may_hold_scrollbar(ancestor);
            if !flat(props)
                || props.is_glass()
                || props.layer != RenderLayer::Background
                || self.motion_bindings.contains_key(&ancestor)
                || self.css_bound.contains_key(&ancestor)
                || scrollbar_in_page
            {
                return None;
            }
            offset = (offset.0 + x, offset.1 + y);
            if props.clips_content {
                let b = self.get_absolute_bounds(ancestor)?;
                area = [
                    area[0].max(b.x + offset.0),
                    area[1].max(b.y + offset.1),
                    area[2].min(b.x + b.width + offset.0),
                    area[3].min(b.y + b.height + offset.1),
                ];
            }
        }
        Some(area)
    }

    /// Whether anything below `parent` other than the glass paints in its area where it would be
    /// out of order with glass drawn over the cached page. `painted` turns true once the walk,
    /// which is in paint order, has passed the glass.
    fn paints_across(
        &self,
        parent: LayoutNodeId,
        carried: Carried,
        walk: &Walk,
        painted: &mut bool,
    ) -> bool {
        for child in self.layout_tree.children_iter(parent) {
            if child == walk.glass {
                *painted = true;
                continue;
            }
            let Some(render) = self.render_nodes.get(&child) else {
                continue;
            };
            let props = &render.props;
            if !props.visible || self.layout_tree.is_display_none(child) {
                continue;
            }
            // Where these end up is not known from the layout.
            if props.is_fixed || props.is_sticky {
                return true;
            }
            let bounds = self.child_absolute_bounds(parent, carried.bounds, child);
            let Some(b) = bounds else {
                return true;
            };
            let bindings = self.motion_bindings.get(&child);
            let read = |value: Option<&crate::motion::SharedAnimatedValue>| {
                value
                    .and_then(|v| v.lock().ok().map(|v| v.get()))
                    .unwrap_or(0.0)
            };
            let bound_x = read(bindings.and_then(|b| b.translate_x.as_ref()));
            let bound_y = read(bindings.and_then(|b| b.translate_y.as_ref()));
            let own = translation(props.transform.as_ref());
            let (x, y) = own.unwrap_or((0.0, 0.0));
            let offset = (
                carried.offset.0 + x + bound_x,
                carried.offset.1 + y + bound_y,
            );
            let turned = own.is_none()
                || !flat_geometry(props)
                || bindings.is_some_and(|b| {
                    b.scale.is_some()
                        || b.scale_x.is_some()
                        || b.scale_y.is_some()
                        || b.rotation.is_some()
                        || b.rotation_timeline.is_some()
                });
            let reach = carried.reach + if turned { b.width.max(b.height) } else { 0.0 };
            // Whether the bounds, grown by `margin`, meet the area.
            let meets = |margin: f32| {
                b.width > 0.0
                    && b.height > 0.0
                    && b.x + offset.0 - margin < walk.area[2]
                    && b.x + offset.0 + b.width + margin > walk.area[0]
                    && b.y + offset.1 - margin < walk.area[3]
                    && b.y + offset.1 + b.height + margin > walk.area[1]
            };
            let apart = carried.apart
                || bindings.is_some()
                || self.css_bound.contains_key(&child)
                || props.motion.is_some()
                || props.is_overlay_root
                || props.is_glass()
                || props.layer != RenderLayer::Background
                || props.z_index > 0;
            let own_canvas = matches!(
                &render.element_type,
                ElementType::Canvas(canvas) if !canvas.is_static
            );
            // The ancestors of the glass paint before it, under it.
            let around = walk.around.contains(&child);
            if !around
                && paints(render)
                && (*painted || apart || own_canvas)
                && meets(reach + spill(props))
            {
                return true;
            }
            // What a node that clips does not contain cannot reach the area.
            if props.clips_content && !meets(reach) {
                continue;
            }
            let carried = Carried {
                bounds,
                offset,
                reach,
                apart,
            };
            if self.paints_across(child, carried, walk, painted) {
                return true;
            }
        }
        false
    }
}

/// The offset of a transform that only moves.
fn translation(transform: Option<&Transform>) -> Option<(f32, f32)> {
    match transform {
        None => Some((0.0, 0.0)),
        Some(Transform::Affine2D(matrix)) => {
            let [a, b, c, d, x, y] = matrix.elements;
            (a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 && x.is_finite() && y.is_finite())
                .then_some((x, y))
        }
        Some(Transform::Mat4(_)) => None,
    }
}

/// Whether `props` keep a node in the plane of the page.
fn flat_geometry(props: &RenderProps) -> bool {
    props.rotate_x.is_none()
        && props.rotate_y.is_none()
        && props.perspective.is_none()
        && props.translate_z.is_none()
        && props.depth.unwrap_or(0.0) == 0.0
        && props.shape_3d.is_none()
}

/// Whether `props` paint a node straight into what is around it.
fn flat(props: &RenderProps) -> bool {
    flat_geometry(props)
        && translation(props.transform.as_ref()).is_some()
        && props.opacity == 1.0
        && props.layer_effects.is_empty()
        && props
            .mix_blend_mode
            .is_none_or(|mode| mode == BlendMode::Normal)
        && props.motion.is_none()
        && !props.is_overlay_root
        && !props.is_fixed
        && !props.is_sticky
}

/// How far past its bounds what a node paints may reach: shadows, outline and effects.
fn spill(props: &RenderProps) -> f32 {
    // A shadow or effect that is offset by `(x, y)` and spreads over `extent`.
    let cast = |x: f32, y: f32, extent: f32| x.abs().max(y.abs()) + extent.max(0.0);
    let shadows = props.shadow.iter().map(|s| {
        // A CSS shadow ends its blur radius past its offset and spread.
        cast(s.offset_x, s.offset_y, s.blur + s.spread.max(0.0))
    });
    let material = match &props.material {
        Some(Material::Glass(glass)) => glass.shadow.as_ref(),
        _ => None,
    };
    let material = material.map(|s| cast(s.offset.0, s.offset.1, s.blur));
    // The radius of a filter is a standard deviation, which reaches three times as far.
    let effects = props.layer_effects.iter().map(|effect| match effect {
        LayerEffect::Blur { radius, .. } => cast(0.0, 0.0, radius * 3.0),
        LayerEffect::DropShadow {
            offset_x,
            offset_y,
            blur,
            spread,
            ..
        } => cast(*offset_x, *offset_y, blur * 3.0 + spread.max(0.0)),
        LayerEffect::Glow { blur, range, .. } => cast(0.0, 0.0, blur + range),
        _ => 0.0,
    });
    let outline = (props.outline_width + props.outline_offset).max(0.0);
    shadows
        .chain(material)
        .chain(effects)
        .fold(outline, f32::max)
}

/// Whether a node paints anything of its own.
fn paints(render: &RenderNode) -> bool {
    if !matches!(render.element_type, ElementType::Div) {
        return true;
    }
    let props = &render.props;
    props.is_glass()
        || props.background.is_some()
        || props.notch.is_some()
        || !props.shadow.is_empty()
        || !props.inner_shadow.is_empty()
        || props.border_width > 0.0
        || props.border_sides.has_any()
        || props.outline_width > 0.0
}

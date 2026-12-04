//! Culling: whether a subtree can draw anything inside a visible rect.

use super::RenderTree;
use super::subtree_cache::Extent;
use crate::tree::LayoutNodeId;
use blinc_core::Transform;

/// How far past a cull rect content is still drawn, for shadows and edges entering on scroll.
pub const CULL_OVERSCAN: f32 = 200.0;

/// A rect as `[x, y, width, height]`.
pub type CullRect = [f32; 4];

/// How far past each side of a cull rect content is still drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Reach {
    /// `distance` on every side.
    pub const fn uniform(distance: f32) -> Self {
        Self {
            left: distance,
            top: distance,
            right: distance,
            bottom: distance,
        }
    }

    /// `base` on every side, moved on an axis that has a heading by `lean` of it from the side it
    /// is leaving to the side it is heading for: the window of a container scrolling that way
    /// reaches further where the content is coming from. A heading of zero on an axis, a
    /// container that has not moved on it, leaves both sides at `base`. `heading` is the sign of
    /// the last change of the scroll offset, which is negative when the content moves up or
    /// left, towards the bottom or right.
    pub fn leaning(base: f32, heading: (f32, f32), lean: f32) -> Self {
        let sides = |h: f32| {
            if h < 0.0 {
                (base * (1.0 - lean), base * (1.0 + lean))
            } else if h > 0.0 {
                (base * (1.0 + lean), base * (1.0 - lean))
            } else {
                (base, base)
            }
        };
        let (left, right) = sides(heading.0);
        let (top, bottom) = sides(heading.1);
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Each side less by `distance`, to no less than nothing.
    pub fn shrunk(self, distance: f32) -> Self {
        let less = |side: f32| (side - distance).max(0.0);
        Self {
            left: less(self.left),
            top: less(self.top),
            right: less(self.right),
            bottom: less(self.bottom),
        }
    }
}

impl From<f32> for Reach {
    fn from(distance: f32) -> Self {
        Self::uniform(distance)
    }
}

fn intersects(b: CullRect, view: CullRect, reach: Reach) -> bool {
    let (x0, y0) = (view[0] - reach.left, view[1] - reach.top);
    let (x1, y1) = (
        view[0] + view[2] + reach.right,
        view[1] + view[3] + reach.bottom,
    );
    b[0] + b[2] > x0 && b[0] < x1 && b[1] + b[3] > y0 && b[1] < y1
}

/// Whether the transform is one that moves what is drawn.
pub(super) fn moves_by_transform(t: &Option<Transform>) -> bool {
    !is_identity(t)
}

fn is_identity(t: &Option<Transform>) -> bool {
    match t {
        None => true,
        Some(Transform::Affine2D(a)) => {
            let [a, b, c, d, tx, ty] = a.elements;
            (a - 1.0).abs() < 1e-4
                && b.abs() < 1e-4
                && c.abs() < 1e-4
                && (d - 1.0).abs() < 1e-4
                && tx.abs() < 1e-4
                && ty.abs() < 1e-4
        }
        Some(_) => false,
    }
}

impl RenderTree {
    /// Whether this node moves its content away from where layout put it: a transform, a
    /// motion or bound transform, or a layout animation. Culling does not see past such a node.
    pub fn moves_its_content(&self, node: LayoutNodeId) -> bool {
        let Some(n) = self.render_nodes.get(&node) else {
            return false;
        };
        !is_identity(&n.props.transform)
            || n.props.motion.is_some()
            || n.props.is_fixed
            || n.props.is_sticky
            || self.motion_bindings.contains_key(&node)
            || self.is_layout_animating(node)
    }

    /// Whether `node` and everything under it draws outside `view` (plus `CULL_OVERSCAN`), with
    /// its absolute layout bounds moved by `shift` into `view`'s space. Conservative: a subtree
    /// with anything that moves its content is never outside. A descendant that clips its
    /// content stands for its whole subtree, since nothing beneath it draws past it.
    pub fn draws_outside(&self, node: LayoutNodeId, shift: (f32, f32), view: CullRect) -> bool {
        if self.index_key().is_none() {
            return self.draws_outside_at(node, shift, view, None);
        }
        let extent = self.subtree_extent(node, None);
        let Some([x0, y0, x1, y1]) = extent.rect else {
            return false;
        };
        !intersects(
            [x0 + shift.0, y0 + shift.1, x1 - x0, y1 - y0],
            view,
            self.cull_overscan(),
        )
    }

    /// The extent of `node`'s subtree. `parent` is the parent's absolute origin when the caller
    /// knows it.
    fn subtree_extent(&self, node: LayoutNodeId, parent: Option<(f32, f32)>) -> Extent {
        self.memo(
            |c| &mut c.extents,
            node,
            || self.measure_extent(node, parent),
        )
    }

    fn measure_extent(&self, node: LayoutNodeId, parent: Option<(f32, f32)>) -> Extent {
        const NEVER: Extent = Extent { rect: None };
        if self.moves_its_content(node) {
            return NEVER;
        }
        let bounds = match parent {
            Some(origin) => self.layout_tree.get_bounds(node, origin),
            None => self.layout_tree.get_absolute_bounds(node),
        };
        let Some(b) = bounds else {
            return NEVER;
        };
        let mut rect = [b.x, b.y, b.x + b.width, b.y + b.height];
        let clips = self
            .render_nodes
            .get(&node)
            .is_some_and(|n| n.props.clips_content);
        if !clips {
            for child in self.layout_tree.children_iter(node) {
                let Some(r) = self.subtree_extent(child, Some((b.x, b.y))).rect else {
                    return NEVER;
                };
                rect = [
                    rect[0].min(r[0]),
                    rect[1].min(r[1]),
                    rect[2].max(r[2]),
                    rect[3].max(r[3]),
                ];
            }
        }
        Extent { rect: Some(rect) }
    }

    /// `draws_outside` without the cache, for while a layout animation moves content by the
    /// clock, which no revision records.
    fn draws_outside_at(
        &self,
        node: LayoutNodeId,
        shift: (f32, f32),
        view: CullRect,
        parent_offset: Option<(f32, f32)>,
    ) -> bool {
        if self.moves_its_content(node) {
            return false;
        }
        let bounds = match parent_offset {
            Some(offset) => self.layout_tree.get_bounds(node, offset),
            None => self.layout_tree.get_absolute_bounds(node),
        };
        let Some(b) = bounds else {
            return false;
        };
        let reach = self.cull_overscan();
        if intersects(
            [b.x + shift.0, b.y + shift.1, b.width, b.height],
            view,
            reach,
        ) {
            return false;
        }
        let clips = self
            .render_nodes
            .get(&node)
            .is_some_and(|n| n.props.clips_content);
        if clips {
            return true;
        }
        self.layout_tree
            .children_iter(node)
            .all(|child| self.draws_outside_at(child, shift, view, Some((b.x, b.y))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_reaches_further_where_the_content_is_coming_from() {
        // Scrolling down moves the offset up, towards negative: the bottom is ahead.
        let down = Reach::leaning(100.0, (0.0, -1.0), 0.5);
        assert_eq!((down.top, down.bottom), (50.0, 150.0));
        assert_eq!((down.left, down.right), (100.0, 100.0));
        let left = Reach::leaning(100.0, (1.0, 0.0), 0.5);
        assert_eq!((left.left, left.right), (150.0, 50.0));
        assert_eq!(
            Reach::leaning(100.0, (0.0, 0.0), 0.5),
            Reach::uniform(100.0)
        );
        // The same amount is painted whichever way it leans.
        assert_eq!(down.top + down.bottom, 200.0);
        assert_eq!(
            Reach::leaning(f32::INFINITY, (0.0, -1.0), 0.5).top,
            f32::INFINITY
        );
    }

    #[test]
    fn a_margin_is_the_reach_less_what_is_spared_and_never_below_nothing() {
        let margin = Reach::leaning(100.0, (0.0, -1.0), 0.5).shrunk(80.0);
        assert_eq!((margin.top, margin.bottom), (0.0, 70.0));
    }

    #[test]
    fn overscan_keeps_near_edges() {
        let view = [0.0, 0.0, 100.0, 100.0];
        assert!(intersects(
            [0.0, 250.0, 10.0, 10.0],
            view,
            Reach::uniform(CULL_OVERSCAN)
        ));
        assert!(!intersects(
            [0.0, 350.0, 10.0, 10.0],
            view,
            Reach::uniform(CULL_OVERSCAN)
        ));
        assert!(intersects(
            [0.0, 550.0, 10.0, 10.0],
            view,
            Reach::uniform(500.0)
        ));
    }
}

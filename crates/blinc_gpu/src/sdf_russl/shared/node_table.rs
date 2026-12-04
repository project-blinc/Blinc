//! The animated node table: a row for each node that moves, holding the delta the GPU applies to
//! the primitives that follow it, so the primitives stay at their settled pose and an animation
//! changes a row, not the batch.
//!
//! A primitive names its node in `node_slot` (`slot + 1`, zero for none). A row's `link` names its
//! parent the same way, and a primitive takes its node's delta and then each parent's, up to four.
//!
//! A node that changes height has its own box resized by `link.w`, and what is under it is cut
//! at the bottom edge `link.z` of the first row in a primitive's chain, which keeps the bottom
//! corners of a clip painted open below where `link.y` has 4 added to it.
//!
//! The delta is the CSS composition about a pivot: scale, then rotate, then translate. It changes
//! the bounds, the corner radius, the border widths, the shadow's offset, blur and spread, the
//! rotation and the local affine, and the alpha of the fill, the gradient end, the border, the
//! shadow and the side colours. Lengths scale by the geometric mean of the two axes. The geometry
//! of a rect or circle gradient keeps its place in the box, which is scaled and moved. The clip
//! stays as it was, except that a clip a primitive says follows the rows (`node_slot.y`) is
//! scaled and moved with them.

russl::russl! {
    use super::primitive::Primitive;

    pub struct NodeRow {
        // translate x, translate y (device px), scale x, scale y
        pub motion: Vec4,
        // pivot x, pivot y (device px), rotation (radians), opacity
        pub pivot: Vec4,
        // parent slot + 1; snap text to pixels (1, or 2 to round a half up), plus 4 where the
        // cut keeps an open clip's bottom corners; bottom edge to cut at (0 for none); height
        // change of the node's own box
        pub link: Vec4,
    }

    // How text under `node` snaps to pixels, from the `link.y` it shares with the cut.
    pub fn snap_of(node: NodeRow) -> f32 {
        if node.link.y > 3.5 {
            return node.link.y - 4.0;
        }
        return node.link.y;
    }

    // Whether the delta of `node` scales what it moves by at least half a hundredth, the step a
    // glyph's raster size is rounded to.
    pub fn scales_node(node: NodeRow) -> bool {
        return abs(node.motion.z - 1.0) >= 0.005 || abs(node.motion.w - 1.0) >= 0.005;
    }

    // A glyph under a scaling row is put on a whole device pixel, the corner of its quad (which is
    // drawn scaled about its centre by its own affine), so a bitmap drawn at its own size is
    // sampled texel for texel as static text is. A glyph that is turned is left as it is.
    // An origin within `bias` of a half is rounded down.
    pub fn snap_glyph(p_in: Primitive, bias: f32) -> Primitive {
        let mut p = p_in;
        if p.type_info.x == 7u32 && abs(p.rotation.x) < 0.0001 && abs(p.local_affine.y) < 0.0001 && abs(p.local_affine.z) < 0.0001 {
            let w = p.bounds.z;
            let h = p.bounds.w;
            let left = p.bounds.x + w * 0.5 - w * p.local_affine.x * 0.5;
            let top = p.bounds.y + h * 0.5 - h * p.local_affine.w * 0.5;
            let dx = floor(left - bias + 0.5) - left;
            let dy = floor(top - bias + 0.5) - top;
            p.bounds = Vec4::new(p.bounds.x + dx, p.bounds.y + dy, w, h);
        }
        return p;
    }

    // `p_in` with nothing of it below `bottom`. A clip left with no height is put where it holds
    // no pixel, since an empty rect still covers the edge it lies on. A cut rect clip keeps its
    // bottom corners only where it was painted open below and `rounded` says the edge is within
    // reach of the rounded one those radii are of.
    pub fn cut_at(p_in: Primitive, bottom: f32, rounded: bool) -> Primitive {
        let mut p = p_in;
        let end = p.clip_bounds.y + p.clip_bounds.w;
        if bottom < end && p.type_info.z == 1u32 && !(rounded && end >= 32768.0) {
            p.clip_radius.z = 0.0;
            p.clip_radius.w = 0.0;
        }
        let height = min(end, bottom) - p.clip_bounds.y;
        if height > 0.0 {
            p.clip_bounds.w = height;
        } else {
            p.clip_bounds = Vec4::new(10000000.0, 10000000.0, 0.0, 0.0);
        }
        return p;
    }

    // `point` as it is drawn under the delta of `node`: scaled about the pivot, turned, moved.
    pub fn node_point(point: Vec2, node: NodeRow) -> Vec2 {
        let rx = (point.x - node.pivot.x) * node.motion.z;
        let ry = (point.y - node.pivot.y) * node.motion.w;
        let sin_d = sin(node.pivot.z);
        let cos_d = cos(node.pivot.z);
        return Vec2::new(
            node.pivot.x + rx * cos_d - ry * sin_d + node.motion.x,
            node.pivot.y + rx * sin_d + ry * cos_d + node.motion.y
        );
    }

    // `p_in` as it is drawn under the delta of `node`.
    // `depth` is the row's place in the primitive's chain, zero for the node's own.
    pub fn apply_node(p_in: Primitive, node: NodeRow, depth: u32) -> Primitive {
        let mut p = p_in;
        let sx = node.motion.z;
        let sy = node.motion.w;
        let px = node.pivot.x;
        let py = node.pivot.y;
        let sin_d = sin(node.pivot.z);
        let cos_d = cos(node.pivot.z);
        let opacity = node.pivot.w;
        let left = p.bounds.x;
        let top = p.bounds.y;

        // A node that changes height resizes the boxes of its own row.
        if depth == 0u32 {
            p.bounds.w = p.bounds.w + node.link.w;
        }

        let w = p.bounds.z;
        let h = p.bounds.w;
        let cx = p.bounds.x + w * 0.5;
        let cy = p.bounds.y + h * 0.5;
        // The centre scaled about the pivot, turned about it, then moved.
        let rx = (cx - px) * sx;
        let ry = (cy - py) * sy;
        let ncx = px + rx * cos_d - ry * sin_d + node.motion.x;
        let ncy = py + rx * sin_d + ry * cos_d + node.motion.y;
        let nw = w * sx;
        let nh = h * sy;
        p.bounds = Vec4::new(ncx - nw * 0.5, ncy - nh * 0.5, nw, nh);
        let k = sqrt(abs(sx * sy));
        // The gradient of a rect or circle is in the frame of its own box, which the turn leaves
        // alone: it keeps its place in the box, and the box is scaled and moved.
        if p.type_info.x <= 2u32 && p.type_info.y != 0u32 {
            let gx = p.bounds.x;
            let gy = p.bounds.y;
            let g0 = Vec2::new(gx + (p.gradient_params.x - left) * sx, gy + (p.gradient_params.y - top) * sy);
            if p.type_info.y == 1u32 {
                let g1 = Vec2::new(gx + (p.gradient_params.z - left) * sx, gy + (p.gradient_params.w - top) * sy);
                p.gradient_params = Vec4::new(g0.x, g0.y, g1.x, g1.y);
            } else if p.type_info.y == 2u32 {
                p.gradient_params = Vec4::new(g0.x, g0.y, p.gradient_params.z * k, p.gradient_params.w);
            } else {
                p.gradient_params = Vec4::new(g0.x, g0.y, p.gradient_params.z, p.gradient_params.w);
            }
        }
        // A mesh triangle's corner radius is the silhouette flags of its three edges.
        if p.type_info.x != 9u32 {
            p.corner_radius = p.corner_radius * k;
        }
        // A clip of the node's own, or of an ancestor that moves, is moved by the rows from its
        // depth up: scaled and moved like the bounds, without the turn.
        if p.node_slot.y > 0.5 && depth + 1u32 >= (p.node_slot.y as u32) {
            let cw = p.clip_bounds.z;
            let ch = p.clip_bounds.w;
            let ccx = p.clip_bounds.x + cw * 0.5;
            let ccy = p.clip_bounds.y + ch * 0.5;
            let ncx2 = px + (ccx - px) * sx + node.motion.x;
            let ncy2 = py + (ccy - py) * sy + node.motion.y;
            p.clip_bounds = Vec4::new(ncx2 - cw * sx * 0.5, ncy2 - ch * sy * 0.5, cw * sx, ch * sy);
            p.clip_radius = p.clip_radius * k;
        }
        // A mesh triangle keeps an offset in its border and has no shadow.
        if p.type_info.x != 9u32 {
            p.border = p.border * k;
            p.shadow = p.shadow * k;
        }

        // The turn composes onto the rotation, working in (sin, cos) to avoid an atan2, and onto
        // the affine by multiplying on the right.
        let sin_a = p.rotation.x;
        let cos_a = p.rotation.y;
        p.rotation.x = sin_a * cos_d + cos_a * sin_d;
        p.rotation.y = cos_a * cos_d - sin_a * sin_d;
        let a = p.local_affine.x;
        let b = p.local_affine.y;
        let c = p.local_affine.z;
        let d = p.local_affine.w;
        p.local_affine = Vec4::new(
            a * cos_d + c * sin_d,
            b * cos_d + d * sin_d,
            -a * sin_d + c * cos_d,
            -b * sin_d + d * cos_d
        );

        // A mesh triangle's corners are moved by the vertex stage, with the whole chain, so its
        // turn is not left in the rotation and the affine, which would take a fragment's position
        // back through it. The geometry of its gradient moves the same way, a row at a time.
        if p.type_info.x == 9u32 {
            if p.type_info.y == 1u32 {
                let g0 = node_point(Vec2::new(p.gradient_params.x, p.gradient_params.y), node);
                let g1 = node_point(Vec2::new(p.gradient_params.z, p.gradient_params.w), node);
                p.gradient_params = Vec4::new(g0.x, g0.y, g1.x, g1.y);
            } else if p.type_info.y == 2u32 {
                let g = node_point(Vec2::new(p.gradient_params.x, p.gradient_params.y), node);
                p.gradient_params = Vec4::new(g.x, g.y, p.gradient_params.z * k, p.gradient_params.w);
            }
            p.rotation.x = 0.0;
            p.rotation.y = 1.0;
            p.local_affine = Vec4::new(1.0, 0.0, 0.0, 1.0);
        }

        p.color.w = p.color.w * opacity;
        p.color2.w = p.color2.w * opacity;
        p.border_color.w = p.border_color.w * opacity;
        p.shadow_color.w = p.shadow_color.w * opacity;
        p.side_color_top.w = p.side_color_top.w * opacity;
        p.side_color_right.w = p.side_color_right.w * opacity;
        p.side_color_bottom.w = p.side_color_bottom.w * opacity;
        p.side_color_left.w = p.side_color_left.w * opacity;
        return p;
    }
}

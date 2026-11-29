//! The animated node table: one row for each node that moves, which the SDF shaders apply to the
//! primitives that name it (see `sdf_russl::shared::node_table` for the maths).
//!
//! A primitive follows a node through [`GpuPrimitive::set_node_slot`](crate::primitives::GpuPrimitive::set_node_slot);
//! a row's `link` names its parent the same way. The table is a storage buffer and exists only on
//! devices whose vertex stage can read one.

use crate::primitives::{ClipType, GpuPrimitive, PrimitiveType};

/// Rows the table holds. A frame needing more leaves the table unused.
pub const NODE_TABLE_CAPACITY: usize = 1024;

/// The longest parent chain the shaders follow.
pub const NODE_CHAIN_DEPTH: usize = 4;

/// A clip ending below this, in device pixels, was painted open below for rows to cut.
pub const OPEN_BELOW: f32 = 32768.0;

/// Added to a row's text snap where the edge it cuts at is within reach of a rounded one.
const ROUNDED_CUT: f32 = 4.0;

/// A node's row as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct NodeRow {
    /// Translate x and y (device px), scale x and y.
    pub motion: [f32; 4],
    /// Pivot x and y (device px), rotation (radians), opacity.
    pub pivot: [f32; 4],
    /// Parent slot + 1; how text snaps to pixels (1, or 2 to round a half up as still text
    /// does), plus 4 where the cut keeps the bottom corners an open clip was painted with; the
    /// bottom edge content under the node is cut at (device px, zero for none); and the height
    /// change of the node's own box (device px).
    pub link: [f32; 4],
}

impl NodeRow {
    /// The row that changes nothing.
    pub const REST: NodeRow = NodeRow {
        motion: [0.0, 0.0, 1.0, 1.0],
        pivot: [0.0, 0.0, 0.0, 1.0],
        link: [0.0; 4],
    };

    /// A row applying `translate`, `scale` and `rotation` about `pivot`, and `opacity`, under
    /// the node in slot `parent`.
    pub fn new(
        translate: [f32; 2],
        scale: [f32; 2],
        pivot: [f32; 2],
        rotation: f32,
        opacity: f32,
        parent: Option<u32>,
    ) -> Self {
        NodeRow {
            motion: [translate[0], translate[1], scale[0], scale[1]],
            pivot: [pivot[0], pivot[1], rotation, opacity],
            link: [parent.map_or(0.0, |slot| (slot + 1) as f32), 0.0, 0.0, 0.0],
        }
    }

    /// This row cutting what is under it at `bottom`, and changing the height of the boxes
    /// that name it directly by `grow`. Both in device pixels. `rounded` says the edge is
    /// within reach of a rounded one, whose corners the cut then keeps.
    pub fn with_extent(mut self, bottom: Option<f32>, rounded: bool, grow: f32) -> Self {
        // Zero means no edge, so an edge at the very top is kept just off it.
        self.link[2] = bottom.map_or(0.0, |y| if y == 0.0 { f32::MIN_POSITIVE } else { y });
        self.link[1] = self.text_snap() + if rounded { ROUNDED_CUT } else { 0.0 };
        self.link[3] = grow;
        self
    }

    /// How text under the row snaps to pixels: not at all (0), 1 or 2.
    fn text_snap(&self) -> f32 {
        self.link[1] % ROUNDED_CUT
    }

    /// Whether the row's cut keeps the bottom corners of a clip painted open below.
    fn keeps_corners(&self) -> bool {
        self.link[1] >= ROUNDED_CUT
    }

    /// Whether the row scales what it moves by at least half a hundredth, the step a glyph's raster
    /// size is rounded to.
    pub fn scales(&self) -> bool {
        (self.motion[2] - 1.0).abs() >= 0.005 || (self.motion[3] - 1.0).abs() >= 0.005
    }

    /// The slot of the parent node, if there is one.
    pub fn parent(&self) -> Option<u32> {
        let link = self.link[0] as u32;
        link.checked_sub(1)
    }
}

impl NodeRow {
    /// Where the rect `b` (x, y, width, height) is drawn under this row: scaled about the pivot,
    /// turned, moved. A turned rect is widened to the square that holds it at any angle, so the
    /// result always covers what the shader draws.
    pub fn apply_to_rect(&self, b: [f32; 4]) -> [f32; 4] {
        let [w, h] = [b[2], b[3]];
        let (cx, cy) = (b[0] + w * 0.5, b[1] + h * 0.5);
        let [tx, ty, sx, sy] = self.motion;
        let [px, py, turn, _] = self.pivot;
        let (rx, ry) = ((cx - px) * sx, (cy - py) * sy);
        let (sin, cos) = turn.sin_cos();
        let ncx = px + rx * cos - ry * sin + tx;
        let ncy = py + rx * sin + ry * cos + ty;
        let (nw, nh) = (w * sx.abs(), h * sy.abs());
        let (hw, hh) = if turn == 0.0 {
            (nw * 0.5, nh * 0.5)
        } else {
            let half_diagonal = (nw * nw + nh * nh).sqrt() * 0.5;
            (half_diagonal, half_diagonal)
        };
        [ncx - hw, ncy - hh, hw * 2.0, hh * 2.0]
    }
}

/// An affine on device pixel positions, `[a, b, c, d, tx, ty]`: `x' = a x + c y + tx` and
/// `y' = b x + d y + ty`.
pub type Affine = [f32; 6];

/// `first` and then `second`.
pub fn then(first: Affine, second: Affine) -> Affine {
    let [a1, b1, c1, d1, tx1, ty1] = first;
    let [a2, b2, c2, d2, tx2, ty2] = second;
    [
        a2 * a1 + c2 * b1,
        b2 * a1 + d2 * b1,
        a2 * c1 + c2 * d1,
        b2 * c1 + d2 * d1,
        a2 * tx1 + c2 * ty1 + tx2,
        b2 * tx1 + d2 * ty1 + ty2,
    ]
}

/// What the chain of rows from a slot amounts to for something that is not a primitive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chain {
    /// Where the chain puts a point of the painted pose.
    pub affine: Affine,
    /// The one scale lengths (a border, a corner radius) grow by.
    pub scale: f32,
    /// The opacity the rows multiply in.
    pub opacity: f32,
}

impl NodeRow {
    /// This row as an affine on device pixels: scale about the pivot, turn, move.
    pub fn affine(&self) -> Affine {
        let [tx, ty, sx, sy] = self.motion;
        let [px, py, turn, _] = self.pivot;
        let (sin, cos) = turn.sin_cos();
        let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
        [
            a,
            b,
            c,
            d,
            px + tx - (a * px + c * py),
            py + ty - (b * px + d * py),
        ]
    }
}

/// The chain of rows from `slot`, each row and then its parent's, as the shaders follow it.
/// The identity when a row is missing.
pub fn chain(rows: &[NodeRow], slot: u32) -> Chain {
    let mut out = Chain {
        affine: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        scale: 1.0,
        opacity: 1.0,
    };
    let mut next = Some(slot);
    for _ in 0..NODE_CHAIN_DEPTH {
        let Some(row) = next.and_then(|s| rows.get(s as usize)) else {
            break;
        };
        out.affine = then(out.affine, row.affine());
        out.scale *= (row.motion[2] * row.motion[3]).abs().sqrt();
        out.opacity *= row.pivot[3];
        next = row.parent();
    }
    out
}

impl NodeRow {
    /// `p` as it is drawn under this row: the CPU twin of the shaders' `apply_node`, for the
    /// passes that move primitives into another frame of reference before they draw them.
    pub fn apply_to_primitive(&self, mut p: GpuPrimitive, depth: u32) -> GpuPrimitive {
        let [tx, ty, sx, sy] = self.motion;
        let [px, py, turn, opacity] = self.pivot;
        let (sin_d, cos_d) = turn.sin_cos();
        // A node that changes height resizes the boxes of its own row.
        if depth == 0 {
            p.bounds[3] += self.link[3];
        }
        let (w, h) = (p.bounds[2], p.bounds[3]);
        let (cx, cy) = (p.bounds[0] + w * 0.5, p.bounds[1] + h * 0.5);
        let (rx, ry) = ((cx - px) * sx, (cy - py) * sy);
        let ncx = px + rx * cos_d - ry * sin_d + tx;
        let ncy = py + rx * sin_d + ry * cos_d + ty;
        let (nw, nh) = (w * sx, h * sy);
        p.bounds = [ncx - nw * 0.5, ncy - nh * 0.5, nw, nh];
        let k = (sx * sy).abs().sqrt();
        for length in &mut p.corner_radius {
            *length *= k;
        }
        if p.node_clip_from().is_some_and(|from| depth >= from) {
            let [cx, cy, cw, ch] = p.clip_bounds;
            let (ccx, ccy) = (cx + cw * 0.5, cy + ch * 0.5);
            let (ncx, ncy) = (px + (ccx - px) * sx + tx, py + (ccy - py) * sy + ty);
            p.clip_bounds = [ncx - cw * sx * 0.5, ncy - ch * sy * 0.5, cw * sx, ch * sy];
            for length in &mut p.clip_radius {
                *length *= k;
            }
        }
        // A mesh triangle keeps a triangle count and an offset in its border and has no shadow.
        if p.type_info[0] != 9 {
            for length in p.border.iter_mut().chain(&mut p.shadow) {
                *length *= k;
            }
        }
        let (sin_a, cos_a) = (p.rotation[0], p.rotation[1]);
        p.rotation[0] = sin_a * cos_d + cos_a * sin_d;
        p.rotation[1] = cos_a * cos_d - sin_a * sin_d;
        let [a, b, c, d] = p.local_affine;
        p.local_affine = [
            a * cos_d + c * sin_d,
            b * cos_d + d * sin_d,
            -a * sin_d + c * cos_d,
            -b * sin_d + d * cos_d,
        ];
        for colour in [
            &mut p.color,
            &mut p.color2,
            &mut p.border_color,
            &mut p.shadow_color,
            &mut p.side_color_top,
            &mut p.side_color_right,
            &mut p.side_color_bottom,
            &mut p.side_color_left,
        ] {
            colour[3] *= opacity;
        }
        p
    }
}

/// `p` as it is drawn under its node's row and then each parent's, with the slot cleared so
/// nothing applies it again. `p` as it is when it names no row or the row is missing.
pub fn resolve_primitive(rows: &[NodeRow], p: &GpuPrimitive) -> GpuPrimitive {
    let mut out = *p;
    let mut next = p.node_slot();
    let mut snap = next
        .and_then(|s| rows.get(s as usize))
        .is_some_and(|r| r.text_snap() > 0.5);
    for depth in 0..NODE_CHAIN_DEPTH as u32 {
        let Some(row) = next.and_then(|s| rows.get(s as usize)) else {
            break;
        };
        snap |= row.scales();
        out = row.apply_to_primitive(out, depth);
        next = row.parent();
    }
    if let Some(first) = p.node_slot().and_then(|s| rows.get(s as usize))
        && first.link[2] != 0.0
    {
        // The radii at the bottom of an open clip are those of the rounded edge over it, and
        // belong to the cut only where it reaches that edge.
        let end = out.clip_bounds[1] + out.clip_bounds[3];
        if first.link[2] < end
            && out.type_info[2] == ClipType::Rect as u32
            && !(first.keeps_corners() && end >= OPEN_BELOW)
        {
            out.clip_radius[2] = 0.0;
            out.clip_radius[3] = 0.0;
        }
        out.clip_bounds = cut_at(out.clip_bounds, first.link[2]);
    }
    let still = p
        .node_slot()
        .and_then(|s| rows.get(s as usize))
        .is_some_and(|r| r.text_snap() > 1.5);
    out.set_node_slot(None);
    if snap {
        snap_glyph_rounding(&mut out, if still { 0.0 } else { SNAP_BIAS });
    }
    out
}

/// How far below a half a glyph origin is rounded down, so that origins computed either way
/// round to one pixel.
const SNAP_BIAS: f32 = 1e-3;

/// The clip rect `clip` (x, y, width, height) with nothing below `bottom`. A rect left with no
/// height is put where it holds no pixel, since an empty one still covers the edge it lies on.
pub fn cut_at(clip: [f32; 4], bottom: f32) -> [f32; 4] {
    let [x, y, w, h] = clip;
    let height = (y + h).min(bottom) - y;
    if height > 0.0 {
        [x, y, w, height]
    } else {
        [NOWHERE, NOWHERE, 0.0, 0.0]
    }
}

/// A position far outside any target.
const NOWHERE: f32 = 1.0e7;

/// A glyph under a scaling row is put on a whole device pixel, so a bitmap drawn at its own size
/// is sampled texel for texel as static text is. The quad is drawn scaled about its centre by the
/// glyph's own affine, so it is the corner of that quad that lands on the pixel. Only an upright
/// glyph moves: a turned one is resampled whatever its origin is.
pub fn snap_glyph(p: &mut GpuPrimitive) {
    snap_glyph_rounding(p, SNAP_BIAS);
}

/// [`snap_glyph`], rounding an origin within `bias` of a half down.
fn snap_glyph_rounding(p: &mut GpuPrimitive, bias: f32) {
    let [a, b, c, d] = p.local_affine;
    if p.type_info[0] != PrimitiveType::Text as u32
        || p.rotation[0].abs() > 1e-4
        || b.abs() > 1e-4
        || c.abs() > 1e-4
    {
        return;
    }
    let [x, y, w, h] = p.bounds;
    let (left, top) = (x + w * 0.5 - w * a * 0.5, y + h * 0.5 - h * d * 0.5);
    p.bounds[0] += (left - bias + 0.5).floor() - left;
    p.bounds[1] += (top - bias + 0.5).floor() - top;
}

/// Where a primitive with bounds `b` and slot `slot` is drawn under `rows`: the rect after its
/// node's row and then each parent's, as the shaders apply them. The rect as given when a row
/// is missing.
pub fn drawn_bounds(rows: &[NodeRow], slot: u32, b: [f32; 4]) -> [f32; 4] {
    let mut b = b;
    let mut next = Some(slot);
    for _ in 0..NODE_CHAIN_DEPTH {
        let Some(row) = next.and_then(|s| rows.get(s as usize)) else {
            break;
        };
        b = row.apply_to_rect(b);
        next = row.parent();
    }
    b
}

/// What the rows from `depth` up in the chain from `slot` do to a point: the affine a clip that
/// follows them from there is drawn under. `None` when it changes nothing.
pub fn chain_from(rows: &[NodeRow], slot: u32, depth: u32) -> Option<Affine> {
    let mut affine: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut next = Some(slot);
    for d in 0..NODE_CHAIN_DEPTH as u32 {
        let Some(row) = next.and_then(|s| rows.get(s as usize)) else {
            break;
        };
        if d >= depth {
            affine = then(affine, row.affine());
        }
        next = row.parent();
    }
    (affine != [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).then_some(affine)
}

/// The inverse of `a`, or `None` when it has none.
pub fn invert(a: Affine) -> Option<Affine> {
    let [a, b, c, d, tx, ty] = a;
    let det = a * d - b * c;
    if det.abs() < 1e-12 {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(ia * tx + ic * ty), -(ib * tx + id * ty)])
}

/// For a renderer that applies the rows itself: give `p`'s path clip, when it follows the rows,
/// a copy of its shape rows in `aux` moved as the shaders move it with the table. A contour's
/// points are moved, as a full paint would have placed them; another shape's frame is given
/// the inverse. Run before the slot is cleared.
pub fn follow_path_clip(rows: &[NodeRow], p: &mut GpuPrimitive, aux: &mut Vec<[f32; 4]>) {
    let (Some(slot), Some(from)) = (p.node_slot(), p.node_path_from()) else {
        return;
    };
    let Some(forward) = chain_from(rows, slot, from) else {
        return;
    };
    let base = p.clip_shape[0] as usize - 1;
    let (Some(&frame), Some(&info), Some(&shape)) =
        (aux.get(base), aux.get(base + 1), aux.get(base + 2))
    else {
        return;
    };
    // Shape 4 is a rounded rect with its corner radii and shapes in two more rows; 3 is a contour.
    let contour = info[2] > 2.5 && info[2] < 3.5;
    let len = if contour {
        shape[0] as usize + (shape[1] as usize).div_ceil(2)
    } else if info[2] > 3.5 {
        5
    } else {
        3
    };
    if base + len > aux.len() {
        return;
    }
    let at = aux.len();
    aux.extend_from_within(base..base + len);
    if contour {
        // Contours are in screen space under the frame; a point at 1e30 separates them.
        let [a, b, c, d, tx, ty] = forward;
        let mv = |x: f32, y: f32| {
            if x >= 1e29 {
                (x, y)
            } else {
                (a * x + c * y + tx, b * x + d * y + ty)
            }
        };
        for row in &mut aux[at + shape[0] as usize..at + len] {
            let (x0, y0) = mv(row[0], row[1]);
            let (x1, y1) = mv(row[2], row[3]);
            *row = [x0, y0, x1, y1];
        }
        // The shape is tested at `frame * pixel + info.xy`: a moved contour under a frame that
        // is not the identity is the frame's points moved, which this does not do.
        if frame != [1.0, 0.0, 0.0, 1.0] || info[0] != 0.0 || info[1] != 0.0 {
            aux.truncate(at);
            return;
        }
    } else {
        let Some([ia, ib, ic, id, ux, uy]) = invert(forward) else {
            aux.truncate(at);
            return;
        };
        let [fx, fy, fz, fw] = frame;
        aux[at] = [
            fx * ia + fz * ib,
            fy * ia + fw * ib,
            fx * ic + fz * id,
            fy * ic + fw * id,
        ];
        aux[at + 1][0] = fx * ux + fz * uy + info[0];
        aux[at + 1][1] = fy * ux + fw * uy + info[1];
    }
    p.clip_shape[0] = (at + 1) as f32;
    p.set_node_path_from(None);
}

/// `image` as the rows draw it: its quad moved, scaled and turned by the chain from its row, its
/// opacity multiplied, its shape clip taken back through the rows it follows, and its clip rect
/// moved by those it follows, which neither turn nor shear. The image as it is when it names no
/// row.
pub fn place_dynamic_image(
    rows: &[NodeRow],
    image: &crate::primitives::DynamicImage,
) -> crate::primitives::DynamicImage {
    let mut out = image.clone();
    let Some(slot) = image.node_slot else {
        return out;
    };
    out.node_slot = None;
    out.shape_from = None;
    out.clip_from = None;
    let moved = chain(rows, slot);
    let [a, b, c, d, tx, ty] = moved.affine;
    let (cx, cy) = (
        image.dest.x() + image.dest.width() * 0.5,
        image.dest.y() + image.dest.height() * 0.5,
    );
    let (ncx, ncy) = (a * cx + c * cy + tx, b * cx + d * cy + ty);
    out.dest = blinc_core::Rect::new(
        ncx - image.dest.width() * 0.5,
        ncy - image.dest.height() * 0.5,
        image.dest.width(),
        image.dest.height(),
    );
    let [ta, tb, tc, td] = image.transform;
    out.transform = [
        a * ta + c * tb,
        b * ta + d * tb,
        a * tc + c * td,
        b * tc + d * td,
    ];
    out.opacity *= moved.opacity;
    if let Some([sx, _, _, sy, tx, ty]) = image
        .clip_from
        .and_then(|from| chain_from(rows, slot, from))
    {
        let [x, y, w, h] = image.clip_bounds;
        out.clip_bounds = [sx * x + tx, sy * y + ty, sx * w, sy * h];
        for radius in &mut out.clip_radius {
            *radius *= (sx * sy).abs().sqrt();
        }
    }
    // The shape is tested at `frame * pixel + info.xy`; the pixel is taken back first.
    if let Some(from) = image.shape_from
        && let Some([ia, ib, ic, id, ux, uy]) = chain_from(rows, slot, from).and_then(invert)
        && let Some(&[_, _, _, pointer]) = out.clip_aux.get(4)
    {
        let frame_at = pointer as usize - 1;
        if let (Some(&[fx, fy, fz, fw]), Some(&info)) =
            (out.clip_aux.get(frame_at), out.clip_aux.get(frame_at + 1))
        {
            out.clip_aux[frame_at] = [
                fx * ia + fz * ib,
                fy * ia + fw * ib,
                fx * ic + fz * id,
                fy * ic + fw * id,
            ];
            out.clip_aux[frame_at + 1][0] = fx * ux + fz * uy + info[0];
            out.clip_aux[frame_at + 1][1] = fy * ux + fw * uy + info[1];
        }
    }
    out
}

impl Default for NodeRow {
    fn default() -> Self {
        Self::REST
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cut_keeps_the_corners_of_an_open_clip_where_it_is_rounded() {
        for (height, rounded, kept) in [
            (100_000.0, true, 8.0),
            (100_000.0, false, 0.0),
            // A clip that was painted closed loses them wherever it is cut.
            (200.0, true, 0.0),
            // One the cut does not reach keeps its own.
            (40.0, false, 8.0),
        ] {
            let mut fill = GpuPrimitive::rect(0.0, 0.0, 100.0, 300.0)
                .with_clip_rounded_rect(0.0, 0.0, 100.0, height, 8.0, 8.0, 8.0, 8.0);
            fill.set_node_slot(Some(0));
            let row = NodeRow::REST.with_extent(Some(60.0), rounded, 0.0);
            let placed = resolve_primitive(&[row], &fill);
            assert_eq!(
                placed.clip_radius,
                [8.0, 8.0, kept, kept],
                "{height} rounded {rounded}"
            );
        }
    }

    #[test]
    fn a_row_rounds_a_half_pixel_the_way_it_says() {
        let mut glyph = GpuPrimitive::rect(10.5, 20.5, 8.0, 8.0);
        glyph.type_info[0] = PrimitiveType::Text as u32;
        glyph.set_node_slot(Some(0));
        for (snap, at) in [(1.0, [10.0, 20.0]), (2.0, [11.0, 21.0])] {
            let mut row = NodeRow::REST;
            row.link[1] = snap;
            let placed = resolve_primitive(&[row], &glyph);
            assert_eq!([placed.bounds[0], placed.bounds[1]], at, "snap {snap}");
        }
    }

    use super::*;

    #[test]
    fn a_row_is_three_vec4() {
        assert_eq!(std::mem::size_of::<NodeRow>(), 48);
    }

    #[test]
    fn a_rect_is_drawn_where_its_rows_put_it() {
        let rect = [10.0, 20.0, 40.0, 20.0];
        let moved = NodeRow::new([5.0, -3.0], [1.0; 2], [0.0; 2], 0.0, 1.0, None);
        assert_eq!(moved.apply_to_rect(rect), [15.0, 17.0, 40.0, 20.0]);
        // Doubled about its own centre it grows around it.
        let grown = NodeRow::new([0.0; 2], [2.0; 2], [30.0, 30.0], 0.0, 1.0, None);
        assert_eq!(grown.apply_to_rect(rect), [-10.0, 10.0, 80.0, 40.0]);
        // A turned rect is covered at any angle.
        let turned = NodeRow::new([0.0; 2], [1.0; 2], [30.0, 30.0], 0.7, 1.0, None);
        let b = turned.apply_to_rect(rect);
        assert!(b[2] >= 40.0 && b[3] >= 20.0);
        // A parent's row applies to what the child's left.
        let rows = [
            NodeRow::new([5.0, 0.0], [1.0; 2], [0.0; 2], 0.0, 1.0, Some(1)),
            NodeRow::new([0.0, 7.0], [1.0; 2], [0.0; 2], 0.0, 1.0, None),
        ];
        assert_eq!(drawn_bounds(&rows, 0, rect), [15.0, 27.0, 40.0, 20.0]);
        assert_eq!(drawn_bounds(&rows, 9, rect), rect, "no such row");
    }

    #[test]
    fn a_chain_as_an_affine_puts_a_point_where_the_rows_put_a_rect() {
        let rows = [
            NodeRow::new([7.0, -3.0], [1.5, 1.5], [30.0, 20.0], 0.4, 0.5, Some(1)),
            NodeRow::new([-5.0, 9.0], [0.8, 0.8], [80.0, 50.0], -0.2, 0.5, None),
        ];
        let rect = [10.0, 20.0, 40.0, 20.0];
        let (cx, cy) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        let c = chain(&rows, 0);
        let [a, b, cc, d, tx, ty] = c.affine;
        let by_affine = (a * cx + cc * cy + tx, b * cx + d * cy + ty);
        let drawn = drawn_bounds(&rows, 0, rect);
        let by_rows = (drawn[0] + drawn[2] * 0.5, drawn[1] + drawn[3] * 0.5);
        assert!((by_affine.0 - by_rows.0).abs() < 1e-3 && (by_affine.1 - by_rows.1).abs() < 1e-3);
        assert!((c.scale - 1.2).abs() < 1e-5);
        assert!((c.opacity - 0.25).abs() < 1e-6);
        // No such row is no change.
        assert_eq!(chain(&rows, 9).affine, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn then_applies_the_first_affine_first() {
        let move_then_double = then(
            [1.0, 0.0, 0.0, 1.0, 5.0, 0.0],
            [2.0, 0.0, 0.0, 2.0, 0.0, 0.0],
        );
        assert_eq!(move_then_double, [2.0, 0.0, 0.0, 2.0, 10.0, 0.0]);
    }

    #[test]
    fn slot_zero_is_a_parent_and_none_is_not() {
        let root = NodeRow::new([0.0; 2], [1.0; 2], [0.0; 2], 0.0, 1.0, None);
        let child = NodeRow::new([0.0; 2], [1.0; 2], [0.0; 2], 0.0, 1.0, Some(0));
        assert_eq!(root.parent(), None);
        assert_eq!(child.parent(), Some(0));
    }

    #[test]
    fn a_path_clip_that_follows_a_row_gets_its_points_moved() {
        // A triangle contour block as a path clip writes it: frame, info, shape, then points.
        let block = vec![
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 3.0, 0.0],
            [3.0, 4.0, 0.0, 0.0],
            [0.0, 0.0, 10.0, 0.0],
            [10.0, 10.0, 0.0, 0.0],
        ];
        let mut aux = vec![[9.0; 4]];
        aux.extend(block);
        let mut p = GpuPrimitive::default();
        p.clip_shape[0] = 2.0;
        p.set_node_slot(Some(0));
        p.set_node_path_from(Some(0));
        let rows = [NodeRow::new(
            [5.0, -2.0],
            [1.0, 1.0],
            [0.0, 0.0],
            0.0,
            1.0,
            None,
        )];
        follow_path_clip(&rows, &mut p, &mut aux);
        assert_eq!(p.clip_shape[0], 7.0);
        assert_eq!(p.node_path_from(), None);
        assert_eq!(aux[6], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(
            &aux[9..],
            &[[5.0, -2.0, 15.0, -2.0], [15.0, 8.0, 5.0, -2.0]]
        );
        // The block it came from is left for the primitives that do not move.
        assert_eq!(aux[4], [0.0, 0.0, 10.0, 0.0]);
    }
}

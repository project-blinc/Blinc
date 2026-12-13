//! Path fills and strokes, emitted as SDF-stream triangles or native path rows.

use super::GpuPaintContext;
use crate::path::{
    DEFAULT_TESSELLATION_TOLERANCE, extract_brush_info, tessellate_fill_with_tolerance,
    tessellate_stroke_with_tolerance,
};
use crate::primitives::{ClipType, GpuPrimitive};
use blinc_core::{Brush, Path, Stroke};

/// Scale-aware tessellation tolerance.
///
/// The path tessellators flatten curves with a tolerance measured
/// in path-space units. When the path is later drawn at a larger
/// transform scale (canvas zoom, CSS `transform: scale()`, DPI
/// scale), one path-unit of tolerance becomes `scale` screen-pixel
/// units of deviation — at large zoom, polylines visibly
/// polygonalise. Dividing the default tolerance by `scale` keeps
/// the screen-space deviation roughly constant ≈ 0.2 px regardless
/// of zoom level. The cost is more triangles when zoomed in, which
/// is exactly the trade you want for crisp curves.
pub(super) fn scale_aware_tolerance(scale: f32) -> f32 {
    (DEFAULT_TESSELLATION_TOLERANCE / scale.max(1e-3)).max(0.005)
}

/// The screen segment that gives a linear gradient from `start` to `end`, taken through an affine
/// map, the same ramp. The shader projects a fragment onto the segment. Mapping the two ends is
/// right when the map keeps angles, and not under a skew or under a scale along a slanted axis,
/// where the lines of equal colour are no longer square to the mapped axis. The segment starts
/// at the mapped start and runs along the ramp's own gradient, long enough for the ramp to reach 1.
fn screen_linear_gradient(affine: [f32; 6], start: [f32; 2], end: [f32; 2]) -> [f32; 4] {
    let [a, b, c, d, tx, ty] = affine;
    let map = |p: [f32; 2]| [a * p[0] + c * p[1] + tx, b * p[0] + d * p[1] + ty];
    let (from, to) = (map(start), map(end));
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    let (det, len2) = (a * d - b * c, dx * dx + dy * dy);
    if det.abs() < 1e-12 || len2 < 1e-12 {
        return [from[0], from[1], to[0], to[1]];
    }
    // The ramp's gradient in screen space: the local axis through the inverse transpose of the
    // map, over its own squared length.
    let (wx, wy) = (
        (d * dx - b * dy) / (det * len2),
        (a * dy - c * dx) / (det * len2),
    );
    let along = wx * wx + wy * wy;
    [from[0], from[1], from[0] + wx / along, from[1] + wy / along]
}

impl GpuPaintContext<'_> {
    pub(super) fn fill_path_impl(&mut self, path: &Path, brush: Brush) {
        // Apply current opacity to the brush
        let opacity = self.combined_opacity();
        let brush = Self::apply_opacity_to_brush(brush, opacity);

        // Solid-color fills route through the SDF primitive stream so
        // they interleave with text (and any other SDF draws) in
        // submission order. The tessellated-path pipeline sits in its
        // own draw call after every SDF pipeline, so a shape filled
        // through it would paint on top of text submitted earlier —
        // Lottie layers whose stack put text on top of a shape came
        // out with the text behind the shape. The SDF-stream route
        // avoids that entirely by sharing the primitive dispatch.
        //
        // Gradients take the same SDF-stream route via the PRIM_MESH
        // fill_type path: the SDF core shader already rasterises
        // linear and radial gradients per-fragment; routing them
        // through `push_mesh_primitives_brush` keeps gradient fills
        // in submission order with solids. Previously gradients went
        // to the path pipeline which drew in a single batch AFTER
        // every SDF primitive, so solids authored later in the
        // Lottie stack covered gradients authored earlier — the
        // "brown face / purple BG / seeker invisible" symptom on
        // the interactive_volume scene.
        if matches!(brush, Brush::Solid(_) | Brush::Gradient(_)) {
            let tess_tolerance = scale_aware_tolerance(self.current_uniform_scale());
            let mut tessellated = tessellate_fill_with_tolerance(path, &brush, tess_tolerance);
            let affine = self.current_affine();
            for vertex in &mut tessellated.vertices {
                let x = vertex.position[0];
                let y = vertex.position[1];
                vertex.position[0] =
                    affine.elements[0] * x + affine.elements[2] * y + affine.elements[4];
                vertex.position[1] =
                    affine.elements[1] * x + affine.elements[3] * y + affine.elements[5];
            }
            if !tessellated.is_empty() {
                let (clip_bounds, clip_radius, clip_corner_shape, clip_type) = self.get_clip_data();
                self.push_mesh_primitives_brush(
                    &tessellated,
                    &brush,
                    &affine,
                    clip_bounds,
                    clip_radius,
                    clip_corner_shape,
                    clip_type,
                );
            }
            return;
        }

        // Glass / image / other brush types: fall back to the
        // tessellated-path pipeline. These are rare in Lottie and
        // the path pipeline handles them today.
        let brush_info = extract_brush_info(&brush);

        let tess_tolerance = scale_aware_tolerance(self.current_uniform_scale());
        let mut tessellated = tessellate_fill_with_tolerance(path, &brush, tess_tolerance);

        let affine = self.current_affine();
        for vertex in &mut tessellated.vertices {
            let x = vertex.position[0];
            let y = vertex.position[1];
            vertex.position[0] =
                affine.elements[0] * x + affine.elements[2] * y + affine.elements[4];
            vertex.position[1] =
                affine.elements[1] * x + affine.elements[3] * y + affine.elements[5];
        }

        if !tessellated.is_empty() {
            self.emit_native_path(tessellated, &brush_info);
        }
    }

    pub(super) fn stroke_path_impl(&mut self, path: &Path, stroke: &Stroke, brush: Brush) {
        // Apply current opacity to the brush
        let opacity = self.combined_opacity();
        let brush = Self::apply_opacity_to_brush(brush, opacity);

        // Solid + gradient strokes share the SDF-stream route so
        // submission order lines up with text. See `fill_path` for
        // the rationale.
        if matches!(brush, Brush::Solid(_) | Brush::Gradient(_)) {
            let tess_tolerance = scale_aware_tolerance(self.current_uniform_scale());
            let mut tessellated =
                tessellate_stroke_with_tolerance(path, stroke, &brush, tess_tolerance);
            let affine = self.current_affine();
            for vertex in &mut tessellated.vertices {
                let x = vertex.position[0];
                let y = vertex.position[1];
                vertex.position[0] =
                    affine.elements[0] * x + affine.elements[2] * y + affine.elements[4];
                vertex.position[1] =
                    affine.elements[1] * x + affine.elements[3] * y + affine.elements[5];
            }
            if !tessellated.is_empty() {
                let (clip_bounds, clip_radius, clip_corner_shape, clip_type) = self.get_clip_data();
                self.push_mesh_primitives_brush(
                    &tessellated,
                    &brush,
                    &affine,
                    clip_bounds,
                    clip_radius,
                    clip_corner_shape,
                    clip_type,
                );
            }
            return;
        }

        let brush_info = extract_brush_info(&brush);

        let tess_tolerance = scale_aware_tolerance(self.current_uniform_scale());
        let mut tessellated =
            tessellate_stroke_with_tolerance(path, stroke, &brush, tess_tolerance);

        let affine = self.current_affine();
        for vertex in &mut tessellated.vertices {
            let x = vertex.position[0];
            let y = vertex.position[1];
            vertex.position[0] =
                affine.elements[0] * x + affine.elements[2] * y + affine.elements[4];
            vertex.position[1] =
                affine.elements[1] * x + affine.elements[3] * y + affine.elements[5];
        }

        if !tessellated.is_empty() {
            self.emit_native_path(tessellated, &brush_info);
        }
    }

    /// Emit one `GpuPrimitive` per tessellated triangle. Each
    /// primitive's three corners live at `aux_data[off+0].xy`,
    /// `aux_data[off+0].zw`, `aux_data[off+1].xy`; the SDF vertex
    /// shader pulls them directly for `vertex_index` 0..2 and
    /// collapses 3..5 to a zero-area degenerate so the underlying
    /// 6-vertex quad draw still works. Hardware rasterises each
    /// triangle the same way the old tessellated-path pipeline did,
    /// so the fragment shader only needs solid fill + silhouette AA
    /// — no per-pixel triangle walk.
    ///
    /// For anti-aliasing, each triangle also carries which of its
    /// three edges lie on the mesh silhouette (edges that appear in
    /// exactly one triangle, identified here via a shared-edge
    /// count pass). The vertex shader emits a per-vertex barycentric
    /// varying; hardware interpolates it across the triangle, and
    /// the fragment shader uses `fwidth` on the relevant barycentric
    /// component to produce a 1-pixel smoothstep at each silhouette
    /// edge. Interior tessellation seams carry a zero flag, so the
    /// fragment keeps full alpha across them and adjacent triangles
    /// don't leave visible bands.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_mesh_primitives_brush(
        &mut self,
        tessellated: &crate::path::TessellatedPath,
        brush: &Brush,
        affine: &blinc_core::Affine2D,
        clip_bounds: [f32; 4],
        clip_radius: [f32; 4],
        clip_corner_shape: [f32; 4],
        clip_type: ClipType,
    ) {
        use crate::primitives::PrimitiveType;
        use std::collections::HashMap;
        let indices = &tessellated.indices;
        let vertices = &tessellated.vertices;
        if indices.len() < 3 {
            return;
        }

        // Edge-occurrence count: (low_index, high_index) → count.
        // Silhouette edges appear exactly once across the whole
        // tessellation; interior edges appear twice.
        let mut edge_counts: HashMap<(u32, u32), u32> = HashMap::new();
        let mut i = 0;
        while i + 2 < indices.len() {
            let i0 = indices[i];
            let i1 = indices[i + 1];
            let i2 = indices[i + 2];
            i += 3;
            for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
                let key = if a < b { (a, b) } else { (b, a) };
                *edge_counts.entry(key).or_insert(0) += 1;
            }
        }
        let is_silhouette = |a: u32, b: u32| -> f32 {
            let key = if a < b { (a, b) } else { (b, a) };
            match edge_counts.get(&key).copied().unwrap_or(0) {
                1 => 1.0,
                _ => 0.0,
            }
        };

        // Encode brush into gradient fields shared across every
        // triangle emitted for this fill. The SDF core shader reads
        // `color` + `color2` + `gradient_params` via `fill_type`
        // (PRIM_MESH honours the same fill_type branches as rect /
        // circle / ellipse), so we transform gradient endpoints from
        // path-local to screen space once and reuse them per
        // triangle.
        let apply = |pt: [f32; 2]| -> [f32; 2] {
            [
                affine.elements[0] * pt[0] + affine.elements[2] * pt[1] + affine.elements[4],
                affine.elements[1] * pt[0] + affine.elements[3] * pt[1] + affine.elements[5],
            ]
        };
        let scale = {
            let a = affine.elements[0];
            let b = affine.elements[1];
            let c = affine.elements[2];
            let d = affine.elements[3];
            let sx = (a * a + b * b).sqrt();
            let sy = (c * c + d * d).sqrt();
            (sx + sy) * 0.5
        };
        let (fill_type, color_arr, color2_arr, grad_params) = match brush {
            Brush::Solid(c) => (
                0u32,
                [c.r, c.g, c.b, c.a],
                [c.r, c.g, c.b, c.a],
                [0.0, 0.0, 0.0, 0.0],
            ),
            Brush::Gradient(g) => {
                let first = g.first_color();
                let last = g.last_color();
                match g {
                    blinc_core::Gradient::Linear { start, end, .. } => (
                        1u32,
                        [first.r, first.g, first.b, first.a],
                        [last.r, last.g, last.b, last.a],
                        screen_linear_gradient(affine.elements, [start.x, start.y], [end.x, end.y]),
                    ),
                    blinc_core::Gradient::Radial { center, radius, .. } => {
                        let c = apply([center.x, center.y]);
                        (
                            2u32,
                            [first.r, first.g, first.b, first.a],
                            [last.r, last.g, last.b, last.a],
                            [c[0], c[1], radius * scale, 0.0],
                        )
                    }
                    blinc_core::Gradient::Conic { center, .. } => {
                        let c = apply([center.x, center.y]);
                        (
                            2u32,
                            [first.r, first.g, first.b, first.a],
                            [last.r, last.g, last.b, last.a],
                            [c[0], c[1], 100.0 * scale, 0.0],
                        )
                    }
                }
            }
            _ => (
                0u32,
                [1.0, 1.0, 1.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
                [0.0, 0.0, 0.0, 0.0],
            ),
        };
        // Resolve the shared clip once for this mesh, rather than per triangle.
        let (clip_bounds, clip_radius, clip_corner_shape, clip_type, clip_shape) =
            if let Some((bounds, pointer)) = self.native_primitive_path_clip() {
                (
                    bounds,
                    [0.0; 4],
                    [1.0; 4],
                    ClipType::Rect,
                    [pointer, 0.0, 0.0, 0.0],
                )
            } else {
                (
                    clip_bounds,
                    clip_radius,
                    clip_corner_shape,
                    clip_type,
                    [0.0; 4],
                )
            };
        let clip_type_u = clip_type as u32;
        // One stop table serves every triangle of the fill. The brush already carries the opacity.
        let gradient_table = self.gradient_table_at(brush, 1.0);

        let mut i = 0;
        while i + 2 < indices.len() {
            let i0 = indices[i];
            let i1 = indices[i + 1];
            let i2 = indices[i + 2];
            i += 3;

            let v0 = vertices[i0 as usize].position;
            let v1 = vertices[i1 as usize].position;
            let v2 = vertices[i2 as usize].position;

            let ax = v1[0] - v0[0];
            let ay = v1[1] - v0[1];
            let bx = v2[0] - v0[0];
            let by = v2[1] - v0[1];
            let area2 = ax * by - ay * bx;
            if area2.abs() < 1e-4 {
                continue;
            }

            let aux_data = &mut self.active_batch_mut().aux_data;
            let aux_offset = aux_data.len() as u32;
            aux_data.push([v0[0], v0[1], v1[0], v1[1]]);
            aux_data.push([v2[0], v2[1], 0.0, 0.0]);
            let min_x = v0[0].min(v1[0]).min(v2[0]);
            let min_y = v0[1].min(v1[1]).min(v2[1]);
            let max_x = v0[0].max(v1[0]).max(v2[0]);
            let max_y = v0[1].max(v1[1]).max(v2[1]);

            // Silhouette flags per edge. `corner_radius` is otherwise
            // unused for mesh primitives (no rounded corners on a
            // raw triangle), so repurpose its three spare slots:
            //   [0] = edge v0→v1 (bary.z == 0)
            //   [1] = edge v1→v2 (bary.x == 0)
            //   [2] = edge v2→v0 (bary.y == 0)
            let s01 = is_silhouette(i0, i1);
            let s12 = is_silhouette(i1, i2);
            let s20 = is_silhouette(i2, i0);

            let mut prim = GpuPrimitive {
                bounds: [min_x, min_y, max_x - min_x, max_y - min_y],
                color: color_arr,
                color2: color2_arr,
                gradient_params: grad_params,
                border: [0.0, 0.0, aux_offset as f32, 0.0],
                corner_radius: [s01, s12, s20, 0.0],
                clip_bounds,
                clip_radius,
                clip_corner_shape,
                clip_shape,
                gradient_table,
                type_info: [PrimitiveType::Mesh as u32, fill_type, clip_type_u, 0],
                ..GpuPrimitive::default()
            };
            prim.local_affine = [1.0, 0.0, 0.0, 1.0];

            self.push_native_primitive(prim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::screen_linear_gradient;

    fn map(m: [f32; 6], p: [f32; 2]) -> [f32; 2] {
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }

    /// How far along `seg` the point is, 0 at its start and 1 at its end.
    fn ramp(seg: [f32; 4], p: [f32; 2]) -> f32 {
        let (dx, dy) = (seg[2] - seg[0], seg[3] - seg[1]);
        ((p[0] - seg[0]) * dx + (p[1] - seg[1]) * dy) / (dx * dx + dy * dy)
    }

    fn maps() -> Vec<[f32; 6]> {
        let (cos, sin) = (0.6f32, 0.8f32);
        vec![
            [1.0, 0.0, 0.0, 1.0, 5.0, -3.0],
            [2.0 * cos, 2.0 * sin, -2.0 * sin, 2.0 * cos, 30.0, 4.0],
            [1.5, 0.0, 0.0, 2.0, 10.0, 10.0],
            [1.0, 0.0, 0.364, 1.0, -7.0, 2.0],
            [1.0, 0.3, 0.0, 1.0, 0.0, 0.0],
            [cos, sin, 0.5 * cos - sin, 0.5 * sin + cos, 12.0, -9.0],
            [-1.0, 0.0, 0.0, 1.0, 100.0, 0.0],
        ]
    }

    /// A point has the same place on the ramp in the box's own frame as on the screen segment.
    #[test]
    fn a_screen_segment_gives_the_ramp_of_the_local_one() {
        for (start, end) in [([0.0, 0.0], [160.0, 0.0]), ([10.0, 5.0], [40.0, 70.0])] {
            let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
            let local = [start[0], start[1], end[0], end[1]];
            for m in maps() {
                let seg = screen_linear_gradient(m, start, end);
                for q in [[0.0, 0.0], [50.0, 20.0], [160.0, 30.0], [-10.0, 40.0]] {
                    let want = ramp(local, q);
                    let got = ramp(seg, map(m, q));
                    assert!(
                        (got - want).abs() < 1e-3,
                        "{m:?} {start:?}-{end:?} at {q:?}: {got} for {want} ({dx} {dy})"
                    );
                }
            }
        }
    }

    /// A map that keeps angles takes the ends where mapping them takes them.
    #[test]
    fn a_turn_and_a_scale_map_the_ends() {
        let (cos, sin) = (0.6f32, 0.8f32);
        let m = [2.0 * cos, 2.0 * sin, -2.0 * sin, 2.0 * cos, 30.0, 4.0];
        let (start, end) = ([0.0, 0.0], [160.0, 30.0]);
        let seg = screen_linear_gradient(m, start, end);
        let (from, to) = (map(m, start), map(m, end));
        for (got, want) in seg.iter().zip([from[0], from[1], to[0], to[1]]) {
            assert!((got - want).abs() < 1e-2, "{seg:?} for {from:?} {to:?}");
        }
    }

    #[test]
    fn a_map_with_no_area_keeps_the_mapped_ends() {
        let m = [1.0, 2.0, 2.0, 4.0, 1.0, 1.0];
        let seg = screen_linear_gradient(m, [0.0, 0.0], [10.0, 0.0]);
        assert_eq!(seg, [1.0, 1.0, 11.0, 21.0]);
    }
}

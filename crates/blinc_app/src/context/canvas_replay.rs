//! Collect and refresh independently dispatched canvas output.
use super::{
    CanvasOverlay, DrawContext, GpuPaintContext, GpuPrimitive, PrimitiveBatch, Rect, RenderContext,
    RenderState, RenderTree,
};

impl RenderContext {
    /// Refresh independent canvas primitives in place. Return false when output or
    /// ownership requires a full paint.
    pub fn redraw_canvases(
        &mut self,
        tree: &blinc_layout::RenderTree,
        width: u32,
        height: u32,
    ) -> bool {
        self.redraw_canvas_output(tree, width, height)
            .is_some_and(|output| output.meshes.is_empty() && output.gpu_passes.is_empty())
    }

    /// Refresh primitive ranges and retain separately dispatched output for this frame.
    pub(super) fn redraw_canvas_output(
        &mut self,
        tree: &RenderTree,
        width: u32,
        height: u32,
    ) -> Option<CanvasOverlay> {
        if tree.had_retained_canvas_painted() {
            return None;
        }
        use blinc_core::{DrawContext, Rect, Transform, layer::Affine2D};
        use blinc_gpu::GpuPaintContext;

        let batch = self.cached_bg_batch.as_mut()?;
        let records_ref = tree.canvas_paint_records();
        if records_ref.is_empty() {
            return Some(CanvasOverlay::default());
        }
        // Only an actual ordered draw prevents splicing a canvas range. A batch can keep
        // the resolver's marker after its ordered content has been consumed.
        if batch.has_ordered_content()
            || batch.has_foreground_content()
            || batch.has_foreground_layers()
        {
            return None;
        }
        // Release the tree borrow before callbacks can access it again.
        let mut sorted: Vec<blinc_layout::renderer::CanvasPaintRecord> =
            records_ref.values().cloned().collect();
        drop(records_ref);
        sorted.sort_by_key(|r| (r.primitive_range.start, r.visit_seq));
        let mut output = CanvasOverlay::default();

        for record in &sorted {
            // Replay each callback in its saved coordinate frame.
            let mut scratch = GpuPaintContext::new(width as f32, height as f32);
            scratch.set_gpu_pass_scale_factor(tree.scale_factor() as f64);

            scratch.push_transform(Transform::Affine2D(Affine2D {
                elements: record.affine,
            }));
            scratch.push_opacity(record.opacity);
            scratch.set_z_layer(record.z_layer);

            if record.clips_content {
                let clip_rect = Rect::new(0.0, 0.0, record.bounds_wh.0, record.bounds_wh.1);
                scratch.push_clip(blinc_core::layer::ClipShape::rect(clip_rect));
            }

            let canvas_bounds = blinc_layout::canvas::CanvasBounds {
                x: 0.0,
                y: 0.0,
                width: record.bounds_wh.0,
                height: record.bounds_wh.1,
            };
            tree.with_property_updates(|| {
                (record.render_fn)(&mut scratch as &mut dyn DrawContext, canvas_bounds);
            });

            if record.clips_content {
                scratch.pop_clip();
            }

            // The scratch batch contains only the callback output to splice into the cache.
            let new_batch = scratch.take_batch();
            // A viewport is drawn from the cached batch, which holds the last paint's.
            if new_batch.has_ordered_draws()
                || new_batch.has_foreground_content()
                || new_batch.has_foreground_layers()
                || !new_batch.viewports_3d.is_empty()
                || !new_batch.particle_viewports.is_empty()
            {
                return None;
            }
            let new_count = new_batch.primitives.len();
            let old_count = record.primitive_range.end - record.primitive_range.start;
            // A splice that changes either count would shift every subsequent range.
            if new_count != old_count || new_batch.aux_data.len() != record.aux_range.len() {
                return None;
            }
            // Reject stale ranges after a tree rebuild.
            if record.primitive_range.end > batch.primitives.len()
                || record.aux_range.end > batch.aux_data.len()
            {
                return None;
            }
            // The rows the primitives reference go where the old ones were, and the references
            // move with them.
            let shift = record.aux_range.start as f32;
            for (i, mut p) in new_batch.primitives.into_iter().enumerate() {
                p.rebase_aux(shift);
                batch.primitives[record.primitive_range.start + i] = p;
            }
            batch.aux_data[record.aux_range.clone()].copy_from_slice(&new_batch.aux_data);
            output.meshes.extend(scratch.take_pending_meshes());
            output.gpu_passes.extend(scratch.take_pending_gpu_passes());
        }

        Some(output)
    }

    /// Replay the canvases painted inside scroll containers on rows into the dynamic batch, at
    /// the pose they were painted at, keeping each primitive's row so the rows move them. `false`
    /// when one draws something a splice cannot hold (a different count of primitives or rows,
    /// layers, meshes, passes or ordered draws): the frame is then painted in full.
    pub(super) fn replay_rows_canvases(&mut self, tree: &RenderTree) -> bool {
        use blinc_core::{DrawContext, Rect, Transform, layer::Affine2D};
        use blinc_gpu::GpuPaintContext;

        let records: Vec<(
            super::LayoutNodeId,
            blinc_layout::renderer::CanvasPaintRecord,
        )> = tree
            .rows_canvas_paint_records()
            .iter()
            .map(|(node, record)| (*node, record.clone()))
            .collect();
        if records.is_empty() {
            return true;
        }
        let (width, height) = self.renderer.viewport_size();
        self.viewport_canvases
            .retain(|node| records.iter().any(|(live, _)| live == node));
        let viewports_cached = [&self.cached_bg_batch, &self.cached_dynamic_batch]
            .into_iter()
            .flatten()
            .any(|batch| !batch.viewports_3d.is_empty() || !batch.particle_viewports.is_empty());
        let Some(batch) = self.cached_dynamic_batch.as_mut() else {
            return false;
        };
        for (node, record) in &records {
            if !record.wants_frames() {
                continue;
            }
            let mut scratch = GpuPaintContext::new(width as f32, height as f32);
            scratch.set_gpu_pass_scale_factor(tree.scale_factor() as f64);
            // The clips in force at the paint, in screen space before the canvas affine; the saved
            // intersection already includes the canvas's own clip. One that was empty drew nothing
            // to replace.
            let ancestor_clip = record.ancestor_clip_aabb;
            if let Some([cx, cy, cw, ch]) = ancestor_clip {
                if cw <= 0.0 || ch <= 0.0 {
                    continue;
                }
                scratch.push_clip(blinc_core::layer::ClipShape::rect(Rect::new(
                    cx, cy, cw, ch,
                )));
            }
            scratch.push_transform(Transform::Affine2D(Affine2D {
                elements: record.affine,
            }));
            scratch.push_opacity(record.opacity);
            scratch.set_z_layer(record.z_layer);
            let local_clip = record.clips_content && ancestor_clip.is_none();
            if local_clip {
                let clip = Rect::new(0.0, 0.0, record.bounds_wh.0, record.bounds_wh.1);
                scratch.push_clip(blinc_core::layer::ClipShape::rect(clip));
            }
            let bounds = blinc_layout::canvas::CanvasBounds {
                x: 0.0,
                y: 0.0,
                width: record.bounds_wh.0,
                height: record.bounds_wh.1,
            };
            tree.with_property_updates(|| {
                (record.render_fn)(&mut scratch as &mut dyn DrawContext, bounds);
            });
            if local_clip {
                scratch.pop_clip();
            }
            let new_batch = scratch.take_batch();
            let range = record.primitive_range.clone();
            let aux = record.aux_range.clone();
            let meshes = !scratch.take_pending_meshes().is_empty();
            let passes = !scratch.take_pending_gpu_passes().is_empty();
            // Rows do not move a viewport, which is drawn from its batch at the pose it was
            // painted at. A frame that shows one is painted in full. Out of view it needs no paint,
            // once the paint that took it out has cleared the one in the batch.
            if !new_batch.viewports_3d.is_empty() || !new_batch.particle_viewports.is_empty() {
                self.viewport_canvases.insert(*node);
            }
            if self.viewport_canvases.contains(node)
                && (viewports_cached || canvas_in_view(tree, *node, record))
            {
                return false;
            }
            // What no splice can hold stays with the canvas, so later paints keep it with its
            // batch; a different count of primitives or rows only needs this frame painted.
            if new_batch.has_ordered_draws()
                || new_batch.has_foreground_content()
                || new_batch.has_foreground_layers()
                || !new_batch.layer_commands.is_empty()
                || meshes
                || passes
            {
                tree.mark_canvas_unsplicable(*node);
                return false;
            }
            if new_batch.primitives.len() != range.len()
                || new_batch.aux_data.len() != aux.len()
                || range.end > batch.primitives.len()
                || aux.end > batch.aux_data.len()
            {
                return false;
            }
            batch.aux_data[aux.clone()].copy_from_slice(&new_batch.aux_data);
            let shift = aux.start as f32;
            for (i, mut p) in new_batch.primitives.into_iter().enumerate() {
                p.rebase_aux(shift);
                let old = &batch.primitives[range.start + i];
                // The ordinal, the row and the clip origin the table gave the painted primitive,
                // and its clip: drawn at the painted pose, the clip is the one painted, split into
                // the part that stays and the shape that follows the rows.
                p.node_slot = old.node_slot;
                p.clip_bounds = old.clip_bounds;
                p.clip_radius = old.clip_radius;
                p.clip_corner_shape = old.clip_corner_shape;
                p.clip_shape = old.clip_shape;
                p.type_info[2] = old.type_info[2];
                batch.primitives[range.start + i] = p;
            }
        }
        true
    }

    /// Collect independent canvas primitives for callers that do not consume other output
    /// channels.
    pub fn collect_canvas_overlay_primitives(
        &mut self,
        tree: &blinc_layout::RenderTree,
        width: u32,
        height: u32,
    ) -> Vec<blinc_gpu::primitives::GpuPrimitive> {
        let overlay = self.collect_canvas_overlay(tree, width, height);
        let mut primitives = overlay.primitives;
        let mut shift = 0.0;
        for mut batch in overlay.ordered_batches {
            Self::shift_aux_offsets(&mut batch.primitives, shift);
            shift += batch.aux_data.len() as f32;
            primitives.extend(batch.primitives);
        }
        primitives
    }

    /// Collect every independent canvas output channel in paint order.
    pub fn collect_canvas_overlay(
        &mut self,
        tree: &blinc_layout::RenderTree,
        width: u32,
        height: u32,
    ) -> CanvasOverlay {
        let records_ref = tree.canvas_paint_records();
        let records: Vec<blinc_layout::renderer::CanvasPaintRecord> =
            records_ref.values().cloned().collect();
        drop(records_ref);
        tree.with_property_updates(|| {
            self.collect_canvas_overlay_from(records, width, height, tree.scale_factor())
        })
    }

    /// Collect canvases belonging to overlay subtrees for dispatch above their hosts.
    pub fn collect_overlay_canvas_overlay(
        &mut self,
        tree: &blinc_layout::RenderTree,
        width: u32,
        height: u32,
    ) -> CanvasOverlay {
        let records_ref = tree.overlay_canvas_paint_records();
        let records: Vec<blinc_layout::renderer::CanvasPaintRecord> =
            records_ref.values().cloned().collect();
        drop(records_ref);
        tree.with_property_updates(|| {
            self.collect_canvas_overlay_from(records, width, height, tree.scale_factor())
        })
    }

    /// Replay the supplied canvas records into ordered output batches.
    pub(super) fn collect_canvas_overlay_from(
        &mut self,
        mut records: Vec<blinc_layout::renderer::CanvasPaintRecord>,
        width: u32,
        height: u32,
        scale_factor: f32,
    ) -> CanvasOverlay {
        use blinc_core::{DrawContext, Rect, Transform, layer::Affine2D};
        use blinc_gpu::GpuPaintContext;

        if records.is_empty() {
            return CanvasOverlay::default();
        }

        // Image-only callbacks have no primitive cursor to break z ties.
        records.sort_by_key(|record| (record.z_layer, record.visit_seq));

        // Reuse the scratch context across callbacks and attach the text context for canvas
        // glyphs.
        let mut scratch = GpuPaintContext::new(width as f32, height as f32);
        scratch.set_gpu_pass_scale_factor(scale_factor as f64);
        scratch.set_text_context(&mut self.text_ctx);
        let mut overlay = CanvasOverlay::default();
        let mut batches = Vec::new();
        for record in records {
            // Apply screen-space ancestor clips before the canvas affine. The saved
            // intersection already includes the canvas clip.
            let mut pushed_ancestor_clip = false;
            if let Some([cx, cy, cw, ch]) = record.ancestor_clip_aabb {
                if cw > 0.0 && ch > 0.0 {
                    scratch.push_clip(blinc_core::layer::ClipShape::rect(Rect::new(
                        cx, cy, cw, ch,
                    )));
                    pushed_ancestor_clip = true;
                } else {
                    // Empty intersection — canvas is fully clipped
                    // out, emit no primitives this frame.
                    continue;
                }
            }

            scratch.push_transform(Transform::Affine2D(Affine2D {
                elements: record.affine,
            }));
            scratch.push_opacity(record.opacity);
            scratch.set_z_layer(record.z_layer);

            // Only push the canvas's own clip when we don't have an
            // ancestor snapshot (e.g. root-level canvas). When the
            // ancestor snapshot exists it already includes the
            // canvas's own clip.
            let push_local_clip = record.clips_content && record.ancestor_clip_aabb.is_none();
            if push_local_clip {
                scratch.push_clip(blinc_core::layer::ClipShape::rect(Rect::new(
                    0.0,
                    0.0,
                    record.bounds_wh.0,
                    record.bounds_wh.1,
                )));
            }
            let canvas_bounds = blinc_layout::canvas::CanvasBounds {
                x: 0.0,
                y: 0.0,
                width: record.bounds_wh.0,
                height: record.bounds_wh.1,
            };
            (record.render_fn)(&mut scratch as &mut dyn DrawContext, canvas_bounds);
            if push_local_clip {
                scratch.pop_clip();
            }
            // Restore the stacks explicitly; draining the batch does not reset them.
            scratch.pop_transform();
            scratch.pop_opacity();
            if pushed_ancestor_clip {
                scratch.pop_clip();
            }

            // Drain every output channel before reusing the scratch context.
            batches.push(scratch.take_batch());

            overlay.meshes.extend(scratch.take_pending_meshes());
            overlay.gpu_passes.extend(scratch.take_pending_gpu_passes());
        }
        overlay.finish_batches(batches);
        overlay
    }

    /// Replay independently dispatched motion regions without replacing their saved ambient
    /// state.
    pub(super) fn collect_dynamic_region_primitives(
        &self,
        tree: &blinc_layout::RenderTree,
        render_state: &blinc_layout::RenderState,
        width: u32,
        height: u32,
    ) -> blinc_gpu::PrimitiveBatch {
        use blinc_core::DrawContext;
        use blinc_gpu::{GpuPaintContext, PrimitiveBatch};

        let regions = tree.dynamic_regions();
        if regions.is_empty() {
            return PrimitiveBatch::new();
        }

        // Reuse one scratch context; each region restores its ambient stacks.
        let mut scratch = GpuPaintContext::new(width as f32, height as f32);
        scratch.set_gpu_pass_scale_factor(tree.scale_factor() as f64);

        // Replay motion regions in paint order. Canvas and CSS regions have separate
        // dispatch paths; rewalking them here would overwrite their saved affine with an
        // extra DPI transform.
        let mut ordered: Vec<_> = regions
            .values()
            .filter(|r| {
                !matches!(
                    r.kind,
                    blinc_layout::renderer::DynamicKind::CssAnimated { .. }
                        | blinc_layout::renderer::DynamicKind::Canvas { .. }
                )
            })
            .cloned()
            .collect();
        drop(regions);
        if ordered.is_empty() {
            return PrimitiveBatch::new();
        }
        ordered.sort_by(|a, b| {
            a.ambient
                .z_layer
                .cmp(&b.ambient.z_layer)
                .then_with(|| a.root.cmp(&b.root))
        });

        // Keep the main walk's region metadata; scratch coordinates already include its DPI
        // transform.
        tree.set_region_capture_suppressed(true);
        for region in &ordered {
            // The ambient affine already maps logical coordinates to physical pixels. Route
            // the replay into the dynamic owner without another DPI transform.
            scratch.push_motion_subtree();
            tree.render_dynamic_region(&mut scratch as &mut dyn DrawContext, region, render_state);
            scratch.pop_motion_subtree();
        }
        tree.set_region_capture_suppressed(false);

        // Only dynamic output is expected. Static output would reference a different
        // auxiliary buffer.
        let out = scratch.take_dynamic_batch();
        debug_assert!(
            scratch.take_batch().primitives.is_empty(),
            "collect_dynamic_region_primitives: scratch.batch should be empty — \
             region re-walk emitted outside its motion-subtree gate"
        );
        out
    }
}

/// Whether the canvas at `node` is where its saved clip lets it be seen, at the scroll it is at
/// now. Where a bound node can move it too, it is taken to be in view.
fn canvas_in_view(
    tree: &RenderTree,
    node: super::LayoutNodeId,
    record: &blinc_layout::renderer::CanvasPaintRecord,
) -> bool {
    if tree.has_property_translation_rows() || !tree.motion_bindings_map().is_empty() {
        return true;
    }
    let (Some(clip), Some(at)) = (record.ancestor_clip_aabb, tree.get_absolute_bounds(node)) else {
        return true;
    };
    let scale = tree.scale_factor();
    rects_overlap(
        [
            at.x * scale,
            at.y * scale,
            at.width * scale,
            at.height * scale,
        ],
        clip,
    )
}

/// Whether two `[x, y, width, height]` rectangles share any area.
fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

#[cfg(test)]
mod tests {
    use super::rects_overlap;

    #[test]
    fn rects_that_touch_only_at_an_edge_do_not_overlap() {
        let window = [0.0, 0.0, 100.0, 100.0];
        assert!(rects_overlap([10.0, 10.0, 20.0, 20.0], window));
        assert!(rects_overlap([90.0, 90.0, 20.0, 20.0], window));
        assert!(!rects_overlap([0.0, 100.0, 20.0, 20.0], window));
        assert!(!rects_overlap([-20.0, 0.0, 20.0, 20.0], window));
        assert!(!rects_overlap([0.0, -300.0, 100.0, 200.0], window));
    }
}

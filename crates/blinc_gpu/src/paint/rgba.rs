//! Images share their shape stream's active batch and paint cursor.
// wgpu handles are !Send on wasm32, which has no other threads to send to.
#![cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
use super::{ClipData, GpuPaintContext};
use crate::primitives::{ClipType, DynamicImage, ImagePaintOrder, RetainedImage};
use blinc_core::{DrawContext, Rect};

impl GpuPaintContext<'_> {
    pub(super) fn emit_rgba_pixels(&mut self, data: &[u8], width: u32, height: u32, dest: Rect) {
        if width == 0
            || height == 0
            || width
                .checked_mul(height)
                .and_then(|n| n.checked_mul(4))
                .map(|n| n as usize)
                != Some(data.len())
        {
            return;
        }
        self.emit_image(data, width, height, dest, None);
    }

    /// Record a loaded texture using the active frame and clips. `dest` supplies
    /// geometry; style supplies UVs, tint, opacity, border, filter and mask state.
    pub fn draw_texture_image(
        &mut self,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        dest: Rect,
        mut style: crate::GpuImageInstance,
    ) {
        if width == 0 || height == 0 {
            return;
        }
        let scale = self.current_uniform_scale();
        style.params[0] *= scale;
        style.params[2] *= scale;
        self.emit_image(
            &[],
            width,
            height,
            dest,
            Some(std::sync::Arc::new(RetainedImage {
                view: view.clone(),
                style,
            })),
        );
    }

    fn emit_image(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        dest: Rect,
        retained: Option<std::sync::Arc<RetainedImage>>,
    ) {
        let Some(mut image) = self.image_geometry(dest) else {
            return;
        };
        image.width = width;
        image.height = height;
        image.corner_radius = retained.as_ref().map_or(0.0, |image| image.style.params[0]);
        image.retained = retained;
        image.data = data.to_vec();
        let foreground = self.emit_foreground();
        let batch = self.active_batch_mut();
        image.paint_order = Some(if foreground {
            ImagePaintOrder {
                primitive_index: batch.foreground_primitives.len(),
                path_vertex_index: batch.foreground_paths.vertices.len(),
                path_index_count: batch.foreground_paths.indices.len(),
                layer_command_count: batch.foreground_layer_commands.len(),
            }
        } else {
            ImagePaintOrder {
                primitive_index: batch.primitives.len(),
                path_vertex_index: batch.paths.vertices.len(),
                path_index_count: batch.paths.indices.len(),
                layer_command_count: batch.layer_commands.len(),
            }
        });
        if foreground {
            batch.foreground_dynamic_images.push(image);
        } else {
            batch.dynamic_images.push(image);
        }
    }

    pub(super) fn image_geometry(&mut self, dest: Rect) -> Option<DynamicImage> {
        let affine = self.current_affine_elements();
        let [a, b, c, d, ..] = affine;
        let determinant = a * d - b * c;
        if affine.iter().any(|v| !v.is_finite())
            || !determinant.is_finite()
            || determinant.abs() <= 1e-12
        {
            return None;
        }
        let transformed = self.transform_rect(dest);
        let transform = self.current_local_affine();
        if !DynamicImage::valid_geometry(transformed, transform) {
            return None;
        }
        let opacity = self.combined_opacity();
        // Under an inner clip of content that rows move, the clip rect is the part that stays and
        // the inner clips are the image's shape clip.
        let inner = self.topmost_inner_clip();
        let (clip_bounds, mut clip_radius, corner_shape, clip_type) =
            self.get_clip_data_with_path_scissor(true, inner.is_some());
        let mut clip_aux = match inner {
            Some((start, index)) => {
                let mut rows = vec![[0.0; 4]; 5];
                rows[4] = [1.0, 0.75, 0.0, 6.0];
                rows.extend_from_slice(&self.inner_shape_rows(start, index));
                rows
            }
            None => self.rgba_clip_aux(clip_type, clip_radius, transformed, transform),
        };
        self.rgba_clip_properties(
            &mut clip_aux,
            clip_type,
            clip_bounds,
            clip_radius,
            corner_shape,
        );
        if matches!(
            clip_type,
            ClipType::Circle | ClipType::Ellipse | ClipType::Polygon
        ) {
            clip_radius = [0.0; 4];
        }
        Some(DynamicImage {
            paint_order: None,
            retained: None,
            data: Vec::new(),
            width: 1,
            height: 1,
            dest: transformed,
            transform,
            opacity,
            corner_radius: 0.0,
            clip_bounds,
            clip_radius,
            clip_aux,
            node_ordinal: self.motion_node_ordinal,
            node_slot: None,
            shape_from: None,
            clip_from: None,
        })
    }

    fn rgba_clip_aux(
        &self,
        kind: ClipType,
        radius: [f32; 4],
        dest: Rect,
        transform: [f32; 4],
    ) -> Vec<[f32; 4]> {
        let start = self.composite_layer_clip_base.first().copied().unwrap_or(0);
        let selected = self.clip_stack[start..].iter().rev().find(|(shape, _, _)| {
            !matches!(
                shape,
                blinc_core::ClipShape::Rect(_) | blinc_core::ClipShape::RoundedRect { .. }
            )
        });
        if let Some((blinc_core::ClipShape::Path(shape), Some(ClipData::Path(path)), _)) = selected
        {
            return path.rows(shape).to_vec();
        }
        if !matches!(
            kind,
            ClipType::Circle | ClipType::Ellipse | ClipType::Polygon
        ) {
            return Vec::new();
        }
        let count = if kind == ClipType::Polygon {
            let count = radius[2] as usize;
            if count < 3 {
                return Vec::new();
            }
            count
        } else {
            0
        };
        // Five image clip rows precede the independent shape's frame/info/data.
        // Polygon points are copied so image-only drains never depend on batch aux offsets.
        let extra = if count == 0 {
            0
        } else {
            (count + 1).div_ceil(2)
        };
        let mut aux = Vec::with_capacity(8 + extra);
        aux.resize(8, [0.0; 4]);
        aux[4] = [1.0, 0.75, 0.0, 6.0];
        aux[5] = [1.0, 0.0, 0.0, 1.0];
        aux[6][2] = 1.0;
        aux[7] = match kind {
            ClipType::Circle => [radius[0], radius[1], radius[2], radius[2]],
            ClipType::Ellipse => radius,
            ClipType::Polygon => {
                let first = radius[3] as usize;
                let points = &self.active_batch().aux_data[first..first + count.div_ceil(2)];
                for n in (0..=count).step_by(2) {
                    let point = |i: usize| {
                        let i = if i == count { 0 } else { i };
                        let row = points[i / 2];
                        if i % 2 == 0 {
                            [row[0], row[1]]
                        } else {
                            [row[2], row[3]]
                        }
                    };
                    let a = point(n);
                    let b = if n < count { point(n + 1) } else { [0.0; 2] };
                    aux.push([a[0], a[1], b[0], b[1]]);
                }
                let [a, b, c, d] = transform;
                let det = a * d - b * c;
                let inverse = [d / det, -b / det, -c / det, a / det];
                let cx = dest.x() + dest.width() * 0.5;
                let cy = dest.y() + dest.height() * 0.5;
                aux[5] = inverse;
                aux[6] = [
                    dest.width() * 0.5 - inverse[0] * cx - inverse[2] * cy,
                    dest.height() * 0.5 - inverse[1] * cx - inverse[3] * cy,
                    3.0,
                    0.0,
                ];
                [3.0, (count + 1) as f32, radius[0], 0.0]
            }
            _ => unreachable!(),
        };
        aux
    }

    fn rgba_clip_properties(
        &self,
        aux: &mut Vec<[f32; 4]>,
        kind: ClipType,
        bounds: [f32; 4],
        radius: [f32; 4],
        corners: [f32; 4],
    ) {
        let shaped = kind == ClipType::Rect
            && radius
                .iter()
                .zip(corners)
                .any(|(r, n)| *r > 0.0 && n != 1.0);
        let start = self.composite_layer_clip_base.first().copied().unwrap_or(0);
        let fading = self.clip_stack[start..]
            .iter()
            .rev()
            .find(|(_, _, fade)| fade.iter().any(|f| *f > 0.0));
        if !shaped && fading.is_none() {
            return;
        }
        if aux.is_empty() {
            aux.reserve_exact(5 + usize::from(shaped));
            aux.resize(5, [0.0; 4]);
            aux[4] = [1.0, 0.75, 0.0, 0.0];
        }
        if let Some((clip, _, _)) = fading {
            // Fade from its own screen rectangle even when a later scissor cuts it.
            aux[2] = match clip {
                blinc_core::ClipShape::Rect(rect)
                | blinc_core::ClipShape::RoundedRect { rect, .. } => {
                    [rect.x(), rect.y(), rect.width(), rect.height()]
                }
                _ => bounds,
            };
            aux[3] = self.get_clip_fade();
        }
        if shaped {
            aux[4][2] = aux.len() as f32 + 1.0;
            aux.push(corners);
        }
    }
}

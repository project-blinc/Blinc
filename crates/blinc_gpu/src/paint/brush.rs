//! Brush resolution: GPU colour and gradient parameters, opacity, and per-vertex gradient sampling.

use super::GpuPaintContext;
use crate::primitives::FillType;
use blinc_core::{Brush, Color, Point, Rect};

impl GpuPaintContext<'_> {
    /// Convert a Brush to GPU color components and gradient parameters
    /// Returns (color1, color2, gradient_params, fill_type)
    /// Note: Glass brushes are handled separately in fill methods - this returns transparent
    pub(super) fn brush_to_colors(
        &self,
        brush: &Brush,
    ) -> ([f32; 4], [f32; 4], [f32; 4], FillType) {
        let opacity = self.combined_opacity();
        match brush {
            Brush::Solid(color) => {
                let c = [color.r, color.g, color.b, color.a * opacity];
                // Default gradient params (not used for solid)
                (c, c, [0.0, 0.0, 1.0, 0.0], FillType::Solid)
            }
            Brush::Glass(_) => {
                // Glass is handled via glass primitives, not regular primitives
                // Return transparent as a fallback (should never be used)
                ([0.0; 4], [0.0; 4], [0.0, 0.0, 1.0, 0.0], FillType::Solid)
            }
            Brush::Image(_) => {
                // Image backgrounds are handled separately via the image pipeline
                // Return transparent as a fallback
                ([0.0; 4], [0.0; 4], [0.0, 0.0, 1.0, 0.0], FillType::Solid)
            }
            Brush::Blur(_) => {
                // Blur is handled via glass primitives, not regular primitives
                // Return transparent as a fallback (should never be used)
                ([0.0; 4], [0.0; 4], [0.0, 0.0, 1.0, 0.0], FillType::Solid)
            }
            Brush::Gradient(gradient) => {
                let (stops, fill_type, gradient_params) = match gradient {
                    blinc_core::Gradient::Linear {
                        start, end, stops, ..
                    } => {
                        // Linear gradient: (x1, y1, x2, y2) in user space
                        (
                            stops,
                            FillType::LinearGradient,
                            [start.x, start.y, end.x, end.y],
                        )
                    }
                    blinc_core::Gradient::Radial {
                        center,
                        radius,
                        stops,
                        ..
                    } => {
                        // Radial gradient: (cx, cy, radius, 0) in user space
                        (
                            stops,
                            FillType::RadialGradient,
                            [center.x, center.y, *radius, 0.0],
                        )
                    }
                    // Conic gradients treated as radial for now
                    blinc_core::Gradient::Conic { center, stops, .. } => (
                        stops,
                        FillType::RadialGradient,
                        [center.x, center.y, 100.0, 0.0],
                    ),
                };

                let (c1, c2) = if stops.len() >= 2 {
                    let s1 = &stops[0];
                    let s2 = &stops[stops.len() - 1];
                    (
                        [s1.color.r, s1.color.g, s1.color.b, s1.color.a * opacity],
                        [s2.color.r, s2.color.g, s2.color.b, s2.color.a * opacity],
                    )
                } else if !stops.is_empty() {
                    let c = &stops[0].color;
                    let arr = [c.r, c.g, c.b, c.a * opacity];
                    (arr, arr)
                } else {
                    ([1.0, 1.0, 1.0, opacity], [1.0, 1.0, 1.0, opacity])
                };

                (c1, c2, gradient_params, fill_type)
            }
        }
    }

    /// The stop table of a gradient that the two-color fill cannot hold: one with more than two
    /// stops, or stops that do not run from 0 to 1, or a spread that repeats or reflects. The
    /// rows go in the aux data of the batch, in the layout the shader reads (a header with the
    /// count and the spread, the mean color, then a color row and an offset row for each stop),
    /// and the result is what `gradient_table` of the primitive holds. `[0.0; 4]` for any other
    /// brush, which is filled from `color` to `color2`.
    pub(super) fn gradient_table(&mut self, brush: &Brush) -> [f32; 4] {
        let opacity = self.combined_opacity();
        self.gradient_table_at(brush, opacity)
    }

    /// [`gradient_table`](Self::gradient_table) with `opacity` in place of the current one, for a
    /// brush that already carries it.
    pub(super) fn gradient_table_at(&mut self, brush: &Brush, opacity: f32) -> [f32; 4] {
        let Brush::Gradient(gradient) = brush else {
            return [0.0; 4];
        };
        let stops = gradient.stops();
        let spread = match gradient {
            blinc_core::Gradient::Linear { spread, .. }
            | blinc_core::Gradient::Radial { spread, .. } => *spread,
            blinc_core::Gradient::Conic { .. } => blinc_core::GradientSpread::Pad,
        };
        let ends_at_the_edges = matches!(
            (stops.first(), stops.last()),
            (Some(first), Some(last)) if first.offset == 0.0 && last.offset == 1.0
        );
        let plain = stops.len() == 2
            && ends_at_the_edges
            && matches!(spread, blinc_core::GradientSpread::Pad);
        if stops.len() < 2 || plain {
            return [0.0; 4];
        }
        let colours: Vec<[f32; 4]> = stops
            .iter()
            .map(|s| [s.color.r, s.color.g, s.color.b, s.color.a * opacity])
            .collect();
        let mean = std::array::from_fn(|c| {
            colours.iter().map(|colour| colour[c]).sum::<f32>() / colours.len() as f32
        });
        let spread = match spread {
            blinc_core::GradientSpread::Pad => 0.0,
            blinc_core::GradientSpread::Repeat => 1.0,
            blinc_core::GradientSpread::Reflect => 2.0,
        };
        let aux = &mut self.active_batch_mut().aux_data;
        let header = aux.len();
        aux.push([stops.len() as f32, spread, 0.0, 0.0]);
        aux.push(mean);
        for (stop, colour) in stops.iter().zip(colours) {
            aux.push(colour);
            aux.push([stop.offset, 0.0, 0.0, 0.0]);
        }
        // The shader reads one less, so that zero means no table.
        [(header + 1) as f32, 0.0, 0.0, 0.0]
    }

    /// Transform gradient parameters by the current transform
    /// For linear gradients, transforms (x1, y1, x2, y2) to screen space
    /// For radial gradients, transforms (cx, cy, radius, 0) to screen space
    /// Convert ObjectBoundingBox gradient coords (0..1) to local rect pixel coords.
    pub(super) fn obb_to_rect_coords(
        brush: &Brush,
        params: [f32; 4],
        rect: Rect,
        fill_type: FillType,
    ) -> [f32; 4] {
        let is_obb = matches!(
            brush,
            Brush::Gradient(blinc_core::Gradient::Linear {
                space: blinc_core::GradientSpace::ObjectBoundingBox,
                ..
            }) | Brush::Gradient(blinc_core::Gradient::Radial {
                space: blinc_core::GradientSpace::ObjectBoundingBox,
                ..
            }) | Brush::Gradient(blinc_core::Gradient::Conic {
                space: blinc_core::GradientSpace::ObjectBoundingBox,
                ..
            })
        );
        if !is_obb || fill_type == FillType::Solid {
            return params;
        }
        let is_radial = fill_type == FillType::RadialGradient;
        if is_radial {
            [
                rect.x() + params[0] * rect.width(),
                rect.y() + params[1] * rect.height(),
                params[2] * rect.width().max(rect.height()),
                params[3],
            ]
        } else {
            [
                rect.x() + params[0] * rect.width(),
                rect.y() + params[1] * rect.height(),
                rect.x() + params[2] * rect.width(),
                rect.y() + params[3] * rect.height(),
            ]
        }
    }

    pub(super) fn transform_gradient_params(&self, params: [f32; 4], is_radial: bool) -> [f32; 4] {
        if is_radial {
            // Radial gradient: (cx, cy, radius, 0)
            let center = self.transform_point(Point::new(params[0], params[1]));
            // Scale radius by average scale factor
            let affine = self.current_affine();
            let a = affine.elements[0];
            let b = affine.elements[1];
            let c = affine.elements[2];
            let d = affine.elements[3];
            let scale_x = (a * a + b * b).sqrt();
            let scale_y = (c * c + d * d).sqrt();
            let avg_scale = (scale_x + scale_y) / 2.0;
            [center.x, center.y, params[2] * avg_scale, params[3]]
        } else {
            // Linear gradient: (x1, y1, x2, y2)
            let start = self.transform_point(Point::new(params[0], params[1]));
            let end = self.transform_point(Point::new(params[2], params[3]));
            [start.x, start.y, end.x, end.y]
        }
    }

    /// Gradient geometry in the frame the shader evaluates a box in. The shader takes a fragment
    /// back through the primitive's local affine about the box centre, turn, skew and all, before
    /// it reads the gradient, so the geometry is the box's as drawn upright at its transformed
    /// centre and scaled by `scale`. Taking its points through the whole transform would apply
    /// the turn a second time. `local` is the box before the transform and `boxed` after it.
    pub(super) fn box_gradient_params(
        &self,
        params: [f32; 4],
        is_radial: bool,
        local: Rect,
        boxed: Rect,
        scale: f32,
    ) -> [f32; 4] {
        let place = |x: f32, y: f32| {
            (
                boxed.x() + (x - local.x()) * scale,
                boxed.y() + (y - local.y()) * scale,
            )
        };
        let (x1, y1) = place(params[0], params[1]);
        if is_radial {
            // The radius scales as it always has; only the centre moves into the box frame.
            let [_, _, radius, tail] = self.transform_gradient_params(params, true);
            [x1, y1, radius, tail]
        } else {
            let (x2, y2) = place(params[2], params[3]);
            [x1, y1, x2, y2]
        }
    }

    /// Apply opacity to a brush by modifying the color's alpha channel
    pub(super) fn apply_opacity_to_brush(brush: Brush, opacity: f32) -> Brush {
        if opacity >= 1.0 {
            return brush;
        }
        match brush {
            Brush::Solid(color) => {
                Brush::Solid(Color::rgba(color.r, color.g, color.b, color.a * opacity))
            }
            Brush::Gradient(mut gradient) => {
                match &mut gradient {
                    blinc_core::Gradient::Linear { stops, .. }
                    | blinc_core::Gradient::Radial { stops, .. }
                    | blinc_core::Gradient::Conic { stops, .. } => {
                        for stop in stops {
                            stop.color.a *= opacity;
                        }
                    }
                }
                Brush::Gradient(gradient)
            }
            other => other,
        }
    }
}

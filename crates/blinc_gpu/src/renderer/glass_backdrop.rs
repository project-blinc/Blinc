//! The blurred copies of the backdrop that glass samples: one for each radius, quality and clip
//! the glass of a draw asks for, made over the part those elements read.

use super::blur::{BlurArea, BlurOutput};
use super::{GpuRenderer, LayerTexture};
use crate::primitives::{GlassType, GpuGlassPrimitive};
use blinc_core::BlurQuality;

/// A radius under this many pixels leaves the backdrop as it is.
const SHARP_BELOW: f32 = 0.5;
/// How far a rim of liquid glass reads outside its element, in CSS pixels for each unit of
/// refraction, before its colours part.
const REFRACTION_REACH: f32 = 60.0;
/// The most the parting of colours adds to that reach, as a share of it.
const DISPERSION_REACH: f32 = 0.5;

/// One blurred copy a draw needs.
pub(super) struct BackdropBlur {
    radius: f32,
    quality: BlurQuality,
    /// The clip the blur takes from, in frame pixels; `None` is the whole backdrop.
    clip: Option<[f32; 4]>,
    /// What the elements read, in frame pixels as `[left, top, right, bottom]`.
    read: [f32; 4],
}

impl BackdropBlur {
    /// What `primitive` needs, `None` when it samples the backdrop as it is.
    pub(super) fn of(primitive: &GpuGlassPrimitive) -> Option<Self> {
        let radius = primitive.params[0];
        if radius < SHARP_BELOW {
            return None;
        }
        // The sign bit of the refraction word marks a value that was set.
        let refraction = primitive.type_info[3];
        let reach = if primitive.is_type(GlassType::Simple) {
            0.0
        } else {
            let refraction = if refraction & 0x8000_0000 != 0 {
                f32::from_bits(refraction).abs().max(1.0)
            } else {
                1.0
            };
            REFRACTION_REACH * refraction * primitive.optics[2] * (1.0 + DISPERSION_REACH)
        } + 2.0;
        let [x, y, width, height] = primitive.bounds;
        let [cx, cy, cw, ch] = primitive.clip_bounds;
        Some(Self {
            radius,
            quality: primitive.blur_quality(),
            clip: (cx > -5000.0).then_some([cx, cy, cx + cw, cy + ch]),
            read: [x - reach, y - reach, x + width + reach, y + height + reach],
        })
    }

    /// Takes in what `other` reads when one copy serves both.
    pub(super) fn merge(&mut self, other: &Self) -> bool {
        let same =
            self.radius == other.radius && self.quality == other.quality && self.clip == other.clip;
        if same {
            for (at, value) in self.read.iter_mut().enumerate() {
                let theirs = other.read[at];
                *value = if at < 2 {
                    value.min(theirs)
                } else {
                    value.max(theirs)
                };
            }
        }
        same
    }

    /// The area of a backdrop of `size` texels that holds a frame of `frame` pixels.
    fn area(&self, size: (u32, u32), per_pixel: [f32; 2]) -> BlurArea {
        let texels = |rect: [f32; 4], within: [u32; 4]| {
            let low = |v: f32, axis: usize| {
                ((v * per_pixel[axis]).floor().max(0.0) as u32)
                    .clamp(within[axis], within[axis + 2] - 1)
            };
            let (left, top) = (low(rect[0], 0), low(rect[1], 1));
            let high = |v: f32, axis: usize, from: u32| {
                ((v * per_pixel[axis]).ceil().max(0.0) as u32).clamp(from + 1, within[axis + 2])
            };
            [left, top, high(rect[2], 0, left), high(rect[3], 1, top)]
        };
        let all = [0, 0, size.0, size.1];
        let from = self.clip.map_or(all, |clip| texels(clip, all));
        BlurArea {
            read: texels(self.read, from),
            from,
        }
    }
}

impl GpuRenderer {
    /// `backdrop`, which holds a frame of `frame` pixels, blurred as `blur` asks, on a copy
    /// shrunk as the blur allows. Give it back to the textures kept for backdrops.
    pub(super) fn blur_backdrop(
        &mut self,
        backdrop: &wgpu::TextureView,
        frame: [f32; 2],
        blur: &BackdropBlur,
    ) -> LayerTexture {
        let size = backdrop.texture().size();
        let size = (size.width, size.height);
        let per_pixel = [
            size.0 as f32 / frame[0].max(1.0),
            size.1 as f32 / frame[1].max(1.0),
        ];
        let deviation = per_pixel.map(|scale| blur.radius * scale);
        let area = blur.area(size, per_pixel);
        let output = BlurOutput::Shrunk;
        self.blur_texture(backdrop, size, deviation, blur.quality, false, area, output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glass(x: f32, radius: f32) -> GpuGlassPrimitive {
        GpuGlassPrimitive::new(x, 20.0, 40.0, 40.0)
            .with_blur(radius)
            .with_glass_type(GlassType::Simple)
    }

    #[test]
    fn glass_that_asks_for_the_same_blur_shares_one_copy() {
        let mut first = BackdropBlur::of(&glass(10.0, 12.0)).unwrap();
        assert!(first.merge(&BackdropBlur::of(&glass(100.0, 12.0)).unwrap()));
        assert_eq!(first.read, [8.0, 18.0, 142.0, 62.0]);
        assert!(!first.merge(&BackdropBlur::of(&glass(10.0, 20.0)).unwrap()));
        let low = glass(10.0, 12.0).with_blur_quality(BlurQuality::Low);
        assert!(low.is_type(GlassType::Simple));
        assert!(!first.merge(&BackdropBlur::of(&low).unwrap()));
        let clipped = glass(10.0, 12.0).with_clip_rect(0.0, 0.0, 50.0, 50.0);
        assert!(!first.merge(&BackdropBlur::of(&clipped).unwrap()));
        assert!(BackdropBlur::of(&glass(10.0, 0.0)).is_none());
    }

    #[test]
    fn a_blur_reads_inside_its_clip_and_the_backdrop() {
        let clipped = glass(-30.0, 8.0).with_clip_rect(0.0, 0.0, 50.0, 400.0);
        let blur = BackdropBlur::of(&clipped).unwrap();
        // A backdrop at half the frame's size.
        let area = blur.area((100, 80), [0.5, 0.5]);
        assert_eq!(area.from, [0, 0, 25, 80]);
        assert_eq!(area.read, [0, 9, 6, 31]);
    }
}

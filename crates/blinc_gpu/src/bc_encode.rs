//! Runtime BC1 / BC3 / BC4 / BC5 encoding.
//!
//! Compiled only when the `bc-encode` cargo feature is enabled.
//! Produces [`TextureData`] values whose `format` is a BC variant,
//! ready for [`crate::image::GpuImage::from_compressed`].
//!
//! The 2D image widget cache only hands us plain RGBA buffers, so
//! the decision tree collapses to:
//!
//! - **effectively opaque** (every alpha ≥ 244) → BC1 (4 bpp)
//! - **has meaningful alpha** → BC3 (8 bpp)
//!
//! BC4 and BC5 are for single-channel data and normal maps, which the
//! caller asks for by name.
//!
//! The caller decides where the encode cost lives. The current
//! integration runs inline in `BlincContext::preload_images`, which is
//! off the paint path.

mod bc1;
mod bc4;

use blinc_core::draw::{TextureData, TexturePixelFormat};

/// Cutoff for "effectively opaque" — any pixel with alpha below
/// this uses BC3. 244 / 255 ≈ 0.957, matching the same heuristic
/// the mesh material path uses for auto-demoting BLEND → MASK:
/// a handful of stray near-opaque pixels from PNG antialiasing
/// shouldn't force the whole texture into the 8-bpp BC3 tier.
const OPAQUE_ALPHA_CUTOFF: u8 = 244;

/// The sixteen samples of the 4x4 block whose top left corner is `(bx, by)`, row by row.
/// A sample past the image edge is the nearest one inside it.
fn block_of<T>(
    width: u32,
    height: u32,
    (bx, by): (u32, u32),
    sample: impl Fn(u32, u32) -> T,
) -> [T; 16] {
    std::array::from_fn(|p| {
        let x = (bx + p as u32 % 4).min(width - 1);
        let y = (by + p as u32 / 4).min(height - 1);
        sample(x, y)
    })
}

/// The blocks of an image, `block_bytes` each, in row order. `write` fills one block, given the
/// pixel position of its top left corner.
fn encode_blocks(
    width: u32,
    height: u32,
    block_bytes: usize,
    mut write: impl FnMut((u32, u32), &mut [u8]),
) -> Vec<u8> {
    let (blocks_x, blocks_y) = (width.div_ceil(4), height.div_ceil(4));
    let mut out = vec![0u8; (blocks_x * blocks_y) as usize * block_bytes];
    for (i, block) in out.chunks_exact_mut(block_bytes).enumerate() {
        let i = i as u32;
        write(((i % blocks_x) * 4, (i / blocks_x) * 4), block);
    }
    out
}

/// The colour of the pixel at `(x, y)` in a packed RGBA8 image.
fn rgb_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * width + x) * 4) as usize;
    [pixels[at], pixels[at + 1], pixels[at + 2]]
}

/// One channel of the pixel at `(x, y)` in a packed RGBA8 image.
fn channel_at(pixels: &[u8], width: u32, x: u32, y: u32, channel: usize) -> u8 {
    pixels[((y * width + x) * 4) as usize + channel]
}

/// Classify an RGBA8 buffer as "effectively opaque" (BC1-eligible)
/// or "has meaningful alpha" (needs BC3). Single sequential pass;
/// short-circuits on the first non-opaque pixel.
pub fn is_effectively_opaque(pixels: &[u8]) -> bool {
    debug_assert_eq!(pixels.len() % 4, 0);
    for chunk in pixels.chunks_exact(4) {
        if chunk[3] < OPAQUE_ALPHA_CUTOFF {
            return false;
        }
    }
    true
}

/// Encode an RGBA8 buffer as BC1 (4 bpp, sRGB or linear variant
/// decided at upload time by the caller's `CompressedColorSpace`).
/// Alpha is discarded — caller must have validated opacity via
/// [`is_effectively_opaque`] first.
pub fn encode_bc1(pixels: &[u8], width: u32, height: u32) -> TextureData {
    debug_assert_eq!(pixels.len(), (width as usize) * (height as usize) * 4);
    let bytes = encode_blocks(width, height, 8, |at, block| {
        let px = block_of(width, height, at, |x, y| rgb_at(pixels, width, x, y));
        block.copy_from_slice(&bc1::encode_block(&px));
    });
    TextureData::new_compressed(bytes, TexturePixelFormat::Bc1, width, height)
}

/// Encode an RGBA8 buffer as BC3 (8 bpp). Preserves the alpha
/// channel via the BC3 alpha block.
pub fn encode_bc3(pixels: &[u8], width: u32, height: u32) -> TextureData {
    debug_assert_eq!(pixels.len(), (width as usize) * (height as usize) * 4);
    // The alpha plane is the first eight bytes of each block and the colour the last eight.
    let bytes = encode_blocks(width, height, 16, |at, block| {
        let alpha = block_of(width, height, at, |x, y| channel_at(pixels, width, x, y, 3));
        let px = block_of(width, height, at, |x, y| rgb_at(pixels, width, x, y));
        block[..8].copy_from_slice(&bc4::encode_block(&alpha));
        block[8..].copy_from_slice(&bc1::encode_block(&px));
    });
    TextureData::new_compressed(bytes, TexturePixelFormat::Bc3, width, height)
}

/// Encode the **red channel** of an RGBA8 buffer as BC4 (4 bpp, linear).
/// The other channels are discarded. For occlusion maps, which glTF keeps
/// in `.r`.
pub fn encode_bc4_red(pixels: &[u8], width: u32, height: u32) -> TextureData {
    debug_assert_eq!(pixels.len(), (width as usize) * (height as usize) * 4);
    let bytes = encode_blocks(width, height, 8, |at, block| {
        let red = block_of(width, height, at, |x, y| channel_at(pixels, width, x, y, 0));
        block.copy_from_slice(&bc4::encode_block(&red));
    });
    TextureData::new_compressed(bytes, TexturePixelFormat::Bc4, width, height)
}

/// Encode the **red and green channels** of an RGBA8 buffer as BC5 (8 bpp,
/// linear): two BC4 halves per block, red then green. For tangent-space
/// normal maps, whose blue is rebuilt in the shader.
pub fn encode_bc5_rg(pixels: &[u8], width: u32, height: u32) -> TextureData {
    debug_assert_eq!(pixels.len(), (width as usize) * (height as usize) * 4);
    let bytes = encode_blocks(width, height, 16, |at, block| {
        let red = block_of(width, height, at, |x, y| channel_at(pixels, width, x, y, 0));
        let green = block_of(width, height, at, |x, y| channel_at(pixels, width, x, y, 1));
        block[..8].copy_from_slice(&bc4::encode_block(&red));
        block[8..].copy_from_slice(&bc4::encode_block(&green));
    });
    TextureData::new_compressed(bytes, TexturePixelFormat::Bc5, width, height)
}

/// Pick BC1 or BC3 based on the alpha profile and run the encode.
/// Convenience for the 2D image cache path which doesn't know the
/// texture's role (color / normal / etc.) and just wants the
/// smallest format that preserves data.
pub fn encode_auto(pixels: &[u8], width: u32, height: u32) -> TextureData {
    if is_effectively_opaque(pixels) {
        encode_bc1(pixels, width, height)
    } else {
        encode_bc3(pixels, width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sizes that are not multiples of four still encode, and the output is
    /// the right length. The edge blocks read the nearest edge pixel.
    #[test]
    fn dimensions_that_are_not_multiples_of_four_encode() {
        for (w, h) in [(10u32, 7u32), (1, 1), (5, 4), (4, 9)] {
            let pixels: Vec<u8> = (0..w * h)
                .flat_map(|i| [(i * 13) as u8, (i * 7) as u8, 0, (i * 29) as u8])
                .collect();
            let blocks = (w.div_ceil(4) * h.div_ceil(4)) as usize;

            let len = |t: TextureData| t.with_bytes(|b| b.len()).unwrap();
            assert_eq!(len(encode_bc1(&pixels, w, h)), blocks * 8, "{w}x{h} BC1");
            assert_eq!(
                len(encode_bc4_red(&pixels, w, h)),
                blocks * 8,
                "{w}x{h} BC4"
            );
            assert_eq!(
                len(encode_bc5_rg(&pixels, w, h)),
                blocks * 16,
                "{w}x{h} BC5"
            );
            assert_eq!(len(encode_bc3(&pixels, w, h)), blocks * 16, "{w}x{h} BC3");
        }
    }
}

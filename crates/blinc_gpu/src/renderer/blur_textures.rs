//! The textures of the blurred copies glass samples, kept from frame to frame.

use super::LayerTexture;

/// How many frames a texture may go unused before it is dropped. A blur drawn every frame, or
/// every other one, finds its textures again.
const KEPT_FRAMES: u64 = 2;
/// The most textures held at once, for a renderer that is never told of frames.
const MOST: usize = 32;

/// Textures a blur of a backdrop has given back, each with the frame it was given back in. A
/// blur asks for the same sizes every frame, and several of one size at once, so each is kept
/// while recent frames use it and no longer, and a change of size leaves nothing behind.
#[derive(Default)]
pub(super) struct BlurTextures {
    free: Vec<(LayerTexture, u64)>,
}

impl BlurTextures {
    /// A texture of exactly `size`.
    pub(super) fn acquire(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> LayerTexture {
        match self.free.iter().position(|(held, _)| held.size == size) {
            Some(at) => self.free.swap_remove(at).0,
            None => LayerTexture::new(device, size, format, false),
        }
    }

    pub(super) fn release(&mut self, texture: LayerTexture, frame: u64) {
        if self.free.len() == MOST {
            let oldest = (0..MOST).min_by_key(|&at| self.free[at].1);
            self.free.swap_remove(oldest.unwrap_or(0));
        }
        self.free.push((texture, frame));
    }

    /// Drops what no frame since `frame - KEPT_FRAMES` has used.
    pub(super) fn retire(&mut self, frame: u64) {
        self.free
            .retain(|(_, used)| frame.saturating_sub(*used) <= KEPT_FRAMES);
    }

    pub(super) fn clear(&mut self) {
        self.free.clear();
    }

    /// The bytes of the textures held.
    pub(super) fn bytes(&self) -> u64 {
        self.free
            .iter()
            .map(|(held, _)| u64::from(held.size.0) * u64::from(held.size.1) * 4)
            .sum()
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.free.len()
    }
}

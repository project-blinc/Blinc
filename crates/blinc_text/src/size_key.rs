//! The key a glyph raster is cached under, as a function of its size.

/// Keys in one pixel of size.
const KEYS_PER_PIXEL: f32 = 8.0;

/// The key of a raster size. Sizes within a sixteenth of a pixel of each other share a key, and so
/// the bitmap that was made first; sizes further apart have bitmaps of their own.
pub(crate) fn size_key(font_size: f32) -> u32 {
    (font_size * KEYS_PER_PIXEL).round() as u32
}

#[cfg(test)]
mod tests {
    use super::size_key;

    #[test]
    fn sizes_a_sixteenth_apart_or_less_share_a_key() {
        assert_eq!(size_key(16.0), size_key(16.05));
        assert_eq!(size_key(16.0), size_key(15.96));
    }

    #[test]
    fn sizes_off_the_half_pixel_step_have_keys_of_their_own() {
        let keys = [16.0, 16.25, 16.5, 16.75, 17.0].map(size_key);
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn a_size_the_old_step_held_apart_stays_apart() {
        assert_ne!(size_key(14.0), size_key(14.5));
    }
}

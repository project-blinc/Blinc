//! Reclaiming space in the colour glyph atlas.
//!
//! Mirrors `GlyphAtlas::gc`: a shelf is reset only when every glyph on it
//! has gone stale, so a live glyph never moves and atlas coordinates
//! already baked into primitives stay valid.

use super::{AtlasGcReport, ColorGlyphAtlas, GlyphKey};
use rustc_hash::FxHashMap;

impl ColorGlyphAtlas {
    /// Start a new epoch. Call once per full text walk; `gc` ages glyphs
    /// against it.
    pub fn begin_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Mark a glyph as used in the current epoch, so `gc` keeps it.
    ///
    /// A caller with its own glyph cache serves hits without reaching the
    /// atlas, which would otherwise look like disuse.
    pub fn touch_glyph(&mut self, font_id: u32, glyph_id: u16, font_size: f32) {
        let key = GlyphKey::new(font_id, glyph_id, font_size);
        if self.glyphs.contains_key(&key) {
            self.last_used.insert(key, self.epoch);
        }
    }

    /// Reclaim space from glyphs unused for `max_age` epochs.
    ///
    /// Glyphs on a reclaimed shelf are dropped and their pixels zeroed. A
    /// caller holding `GlyphInfo` copies of its own must drop them when
    /// the report is not empty.
    pub fn gc(&mut self, max_age: u64) -> AtlasGcReport {
        let cutoff = self.epoch.saturating_sub(max_age);

        // Fresh is `used at or after the cutoff`, so `gc(0)` keeps what
        // this epoch touched. A missing `last_used` counts as stale.
        let mut live_rows: FxHashMap<u32, bool> = FxHashMap::default();
        for (key, info) in &self.glyphs {
            let fresh = self.last_used.get(key).is_some_and(|&used| used >= cutoff);
            *live_rows.entry(info.region.y).or_insert(false) |= fresh;
        }

        let mut report = AtlasGcReport::default();
        let width = self.width;
        let height = self.height;
        let Some(pixels) = self.pixels.as_mut() else {
            return report;
        };
        for shelf in &mut self.shelves {
            if shelf.x == 0 || live_rows.get(&shelf.y).copied().unwrap_or(false) {
                continue;
            }

            // Zero the used span so stale pixels cannot show through a
            // glyph packed here later, and send it up on the next upload.
            let used_width = shelf.x.min(width);
            for y in shelf.y..(shelf.y + shelf.height).min(height) {
                let row = (y * width * 4) as usize;
                let end = row + (used_width * 4) as usize;
                if end <= pixels.len() {
                    pixels[row..end].fill(0);
                }
            }
            self.dirty.add(0, shelf.y, used_width, shelf.height);

            report.shelves_reclaimed += 1;
            report.bytes_reclaimed += (used_width * shelf.height * 4) as usize;
            shelf.x = 0;
        }

        if report.shelves_reclaimed > 0 {
            let reclaimed: Vec<u32> = self
                .shelves
                .iter()
                .filter(|s| s.x == 0)
                .map(|s| s.y)
                .collect();
            let before = self.glyphs.len();
            self.glyphs
                .retain(|_, info| !reclaimed.contains(&info.region.y));
            self.last_used
                .retain(|key, _| self.glyphs.contains_key(key));
            report.glyphs_dropped = before - self.glyphs.len();
        }

        report
    }

    /// Share of the atlas occupied by live glyph pixels, 0.0 to 1.0.
    pub fn occupancy(&self) -> f32 {
        let used: u64 = self
            .glyphs
            .values()
            .map(|i| (i.region.width * i.region.height) as u64)
            .sum();
        used as f32 / (self.width as f32 * self.height as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u32 = 64;
    const GLYPH: u32 = 28;

    fn bitmap(value: u8) -> Vec<u8> {
        vec![value; (GLYPH * GLYPH * 4) as usize]
    }

    fn insert(atlas: &mut ColorGlyphAtlas, glyph_id: u16, value: u8) -> crate::Result<()> {
        atlas
            .insert_glyph(
                0,
                glyph_id,
                16.0,
                GLYPH,
                GLYPH,
                0,
                0,
                GLYPH as u16,
                &bitmap(value),
            )
            .map(|_| ())
    }

    fn pixel(atlas: &ColorGlyphAtlas, glyph_id: u16) -> u8 {
        let info = atlas.get_glyph(0, glyph_id, 16.0).expect("glyph is cached");
        let at = ((info.region.y * atlas.width + info.region.x) * 4) as usize;
        atlas.pixels()[at]
    }

    /// An atlas that fits four glyphs, two to a shelf.
    fn full_atlas() -> ColorGlyphAtlas {
        let mut atlas = ColorGlyphAtlas::new(SIZE, SIZE);
        for id in 1..=4 {
            insert(&mut atlas, id, 200).unwrap();
        }
        atlas
    }

    #[test]
    fn a_full_atlas_takes_a_glyph_once_stale_shelves_are_reclaimed() {
        let mut atlas = full_atlas();
        assert!(insert(&mut atlas, 5, 90).is_err(), "the atlas is full");

        for _ in 0..3 {
            atlas.begin_epoch();
        }
        let report = atlas.gc(1);
        assert_eq!(report.shelves_reclaimed, 2);
        assert_eq!(report.glyphs_dropped, 4);
        assert!(insert(&mut atlas, 5, 90).is_ok());
        assert_eq!(pixel(&atlas, 5), 90);
    }

    #[test]
    fn a_shelf_with_a_live_glyph_is_kept_whole() {
        let mut atlas = full_atlas();
        for _ in 0..3 {
            atlas.begin_epoch();
        }
        // Glyph 1 shares a shelf with glyph 2, so both stay.
        atlas.touch_glyph(0, 1, 16.0);
        let before = *atlas.get_glyph(0, 1, 16.0).unwrap();

        let report = atlas.gc(1);
        assert_eq!(report.shelves_reclaimed, 1);
        assert_eq!(report.glyphs_dropped, 2);
        let after = atlas.get_glyph(0, 1, 16.0).expect("the live glyph stays");
        assert_eq!(
            (after.region.x, after.region.y),
            (before.region.x, before.region.y)
        );
        assert!(atlas.get_glyph(0, 2, 16.0).is_some());
        assert!(atlas.get_glyph(0, 3, 16.0).is_none());
        assert!(atlas.get_glyph(0, 4, 16.0).is_none());
        assert_eq!(pixel(&atlas, 1), 200);
    }

    #[test]
    fn a_glyph_used_in_this_epoch_survives_a_collection_with_no_grace() {
        let mut atlas = full_atlas();
        atlas.begin_epoch();
        atlas.touch_glyph(0, 3, 16.0);
        let report = atlas.gc(0);
        assert_eq!(report.shelves_reclaimed, 1);
        assert!(atlas.get_glyph(0, 3, 16.0).is_some());
        assert!(atlas.get_glyph(0, 1, 16.0).is_none());
    }

    #[test]
    fn inserting_an_already_cached_glyph_counts_as_use() {
        let mut atlas = full_atlas();
        for _ in 0..3 {
            atlas.begin_epoch();
        }
        insert(&mut atlas, 1, 200).unwrap();
        let report = atlas.gc(1);
        assert_eq!(report.shelves_reclaimed, 1);
        assert!(atlas.get_glyph(0, 1, 16.0).is_some());
    }

    #[test]
    fn a_reclaimed_shelf_is_zeroed_and_marked_for_upload() {
        let mut atlas = full_atlas();
        atlas.mark_clean();
        for _ in 0..3 {
            atlas.begin_epoch();
        }
        let first = *atlas.get_glyph(0, 1, 16.0).unwrap();
        atlas.gc(1);

        let at = ((first.region.y * SIZE + first.region.x) * 4) as usize;
        assert!(atlas.pixels()[at..at + 4].iter().all(|&b| b == 0));
        let (_, y, _, h) = atlas.dirty_rect().expect("the shelf is dirty");
        assert!(y <= first.region.y && first.region.y + GLYPH <= y + h);
    }

    #[test]
    fn collecting_nothing_leaves_the_atlas_clean() {
        let mut atlas = full_atlas();
        atlas.mark_clean();
        let report = atlas.gc(10);
        assert!(report.is_empty());
        assert!(!atlas.is_dirty());
    }

    #[test]
    fn an_atlas_that_was_never_written_collects_nothing() {
        let mut atlas = ColorGlyphAtlas::new(SIZE, SIZE);
        atlas.begin_epoch();
        assert!(atlas.gc(0).is_empty());
    }

    #[test]
    fn occupancy_falls_when_glyphs_are_reclaimed() {
        let mut atlas = full_atlas();
        let full = atlas.occupancy();
        for _ in 0..3 {
            atlas.begin_epoch();
        }
        atlas.gc(1);
        assert!(atlas.occupancy() < full);
        assert_eq!(atlas.occupancy(), 0.0);
    }
}

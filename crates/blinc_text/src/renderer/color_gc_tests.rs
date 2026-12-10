//! The colour glyph atlas is reclaimed through the renderer, with the
//! renderer's own colour glyph cache kept in step.

use super::TextRenderer;
use crate::font::FontFace;

const SIZE: f32 = 48.0;

fn font() -> FontFace {
    FontFace::from_data(include_bytes!("../../tests/fixtures/colrv1.ttf").to_vec()).unwrap()
}

fn draw(renderer: &mut TextRenderer, font: &FontFace, ch: char) {
    let glyph = font.glyph_id(ch).unwrap();
    renderer
        .rasterize_color_glyph_for_font(font, 1, glyph, SIZE)
        .unwrap();
}

fn age(renderer: &mut TextRenderer, epochs: u32) {
    for _ in 0..epochs {
        renderer.begin_atlas_epoch();
    }
}

#[test]
fn an_unused_colour_glyph_is_reclaimed_and_its_cache_entry_goes() {
    let font = font();
    let mut r = TextRenderer::new();
    draw(&mut r, &font, 'A');
    assert_eq!(r.color_atlas().glyph_count(), 1);
    assert_eq!(r.color_glyph_cache_len(), 1);

    age(&mut r, 3);
    let report = r.gc_atlas(1);
    assert_eq!(report.glyphs_dropped, 1);
    assert_eq!(r.color_atlas().glyph_count(), 0);
    assert_eq!(
        r.color_glyph_cache_len(),
        0,
        "a copy would point at freed space"
    );
}

#[test]
fn a_colour_glyph_served_from_the_cache_counts_as_used() {
    let font = font();
    let mut r = TextRenderer::new();
    draw(&mut r, &font, 'A');
    age(&mut r, 3);

    // The second draw is a cache hit and never reaches the atlas.
    draw(&mut r, &font, 'A');
    let report = r.gc_atlas(1);
    assert!(report.is_empty());
    assert_eq!(r.color_atlas().glyph_count(), 1);
    assert_eq!(r.color_glyph_cache_len(), 1);
}

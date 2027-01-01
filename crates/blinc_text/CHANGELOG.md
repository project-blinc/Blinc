# Changelog

All notable changes to `blinc_text` will be documented in this file.

## [Unreleased]

## [0.7.0] - 2027-01-01

### Breaking
- `LayoutOptions` is `#[non_exhaustive]`, so a later release can add fields without a break. A struct literal does not compile outside `blinc_text`, with or without `..Default::default()`. Use `LayoutOptions::default()` and assign the fields.
- `TextShaper` has a private field, so the literal `TextShaper {}` does not compile. Use `TextShaper::new()` or `TextShaper::default()`.

### Added
- `LayoutOptions::word_spacing` adds pixels after each word separator. A `LayoutOptions` literal without `..Default::default()` needs the field.
- `FaceChoice::Joined` and `FallbackFaces::apply_to`; see the emoji sequence fix below. A `match` on `FaceChoice` needs the new arm.
- `use_fontconfig_sans()`, opt-in: on Linux it asks `fc-match` for fontconfig's default sans and makes it the face `system-ui` resolves to, through the new `FontRegistry::set_system_ui_family`. Nothing changes unless an app calls it; the default stays the built-in list, which costs nothing at startup. Call it once before drawing text.
- `FontRegistry::load_font_file` maps a font file into the database, as `FontRegistry::new` maps the known system fonts. The file stays on disk and its pages are clean memory. A file that is already loaded adds nothing. The method returns the number of faces added. `TextRenderer::load_font_file_to_registry` calls it.

- `ColorGlyphAtlas::begin_epoch`, `touch_glyph`, `gc` and `occupancy` work as the methods of the same names on `GlyphAtlas` do. `TextRenderer::color_atlas_utilization` reports how full the colour atlas is.

### Changed
- The glyph atlas keeps one bitmap for each eighth of a pixel of size, where it kept one for each half pixel. A size that is not a multiple of half a pixel, such as 16.2 or 13.75, gets a bitmap rasterized at that size, and no longer the bitmap of the nearest size that was asked for first. Text at a multiple of half a pixel looks as before. A size that changes by an eighth of a pixel or more between frames adds a bitmap for each glyph in each frame.
- Text shaping uses HarfRust. `shape_with_features` accepts `blinc_text::Feature`, re-exported from HarfRust. Font bytes remain shared and the same variable weight is applied to shaping and rasterization.
- `TextShaper` keeps the owned HarfRust font and the shape plans for each font it shapes with, so shaping a short string no longer parses the face and plans the shaping again. `FontFace::id` names a loaded face.
- `FontFace::from_file` memory-maps the file instead of reading it, so a loaded system font is clean, shared memory rather than a heap copy. New dependency off wasm: `memmap2`.

### Fixed
- On iOS, `system-ui` is the system face, `SFUI.ttf`. It was Arial, because the list of system families had no entry for iOS. Text that uses `system-ui` changes its shape and metrics. It takes a bold weight from the variable face.
- On iOS, `FontRegistry::new` finds the system faces through CoreText. It no longer reads a fixed list of paths. The iOS simulator keeps its fonts under the root of its runtime, so none of those paths existed there. No system font loaded, the generic families did not resolve, and text in a face that the app does not bundle did not draw. The system UI face, its italic and SF Mono load from the files CoreText names. A name that CoreText answers with a substitute font loads nothing.
- On iOS, the registry no longer loads a substitute font for a family it does not find. CoreText answers an unknown name, such as `Noto Sans` or `DejaVu Sans`, with Helvetica, and the registry loaded `Helvetica.ttc` again for each name, which added its faces to the database each time. The registry now loads a font only when its family, PostScript or full name is the name that was asked for, ignoring case.
- The colour glyph atlas gives space back. A glyph stayed in it for the life of the app. When the atlas reached 4096 by 4096, an emoji that was not yet cached stopped drawing. `TextRenderer::begin_atlas_epoch` and `gc_atlas` now age and collect the colour atlas as well. When every glyph on a shelf is stale, the atlas resets the shelf. A live glyph never moves. A colour glyph that the renderer serves from its own cache counts as used.
- An emoji sequence is one glyph. A skin tone (`👋🏾`), a joined family and a flag drew as the plain base emoji followed by a blank advance, one em per extra code point, and a typed one left a gap before the next word. `FallbackFaces::apply_to(text, ..)` shapes each such cluster with the emoji face and keeps the single glyph it returns; the other code points become `FaceChoice::Joined`, which has no advance and draws nothing, and the layout engine spaces letters once per sequence. `apply` is unchanged. A sequence the face does not combine keeps a glyph per code point.
- iOS draws glyphs from faces that keep their outlines in Apple's `hvgl` table, which the software rasterizer cannot read, through CoreText. Pinyin and other CJK text in PingFang no longer renders as blank space.
- `FontRegistry::resolve_styled` takes a font stack, the families of a `font-family` list joined with commas, and uses the first one that is installed before the generic family. A name with no comma resolves as before. `family_stack` splits a stack.
- On Linux the default UI face list is the shared `blinc_core::system_fonts::LINUX_SANS` and now starts with Adwaita Sans, the GNOME 48 interface font, before Cantarell, Ubuntu, Noto Sans and DejaVu Sans.
- Resolve iOS font files by their native CoreText locations and use Apple’s CJK fallback families for candidate text.
- Discover Android and iOS system colour-emoji fonts on first emoji use, including CoreText font locations in Simulator. Decode Apple’s compressed colour-emoji strikes through CoreText on iOS.

### Added
- COLRv1 colour glyph rasterization supports gradients, transforms, clipping and compositing through the existing colour atlas. Bitmap and COLRv0 glyphs retain their existing rasterization path.

## [0.6.0] - 2026-11-04

### Changed
- `ColorGlyphAtlas` lazy-allocates its CPU pixel shadow buffer (`pixels: Option<Vec<u8>>`) on first `insert_glyph`. Apps that never render a color emoji save the ~1 MB heap allocation. `pixels()` returns an empty slice when not yet allocated; `clear` / `grow` short-circuit. The matching GPU texture in `blinc_gpu::text` stays eagerly allocated because the bind group requires both atlases to be `Some` — sampling the wgpu-zeroed texture for non-color glyphs is harmless.

//! Resolve and rasterize native iOS colour fonts through CoreText.

use std::{
    ffi::{CStr, CString, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontURLAttribute: *const c_void;
    fn CTFontCreateWithName(name: *const c_void, size: f64, matrix: *const c_void)
    -> *const c_void;
    fn CTFontGetBoundingRectsForGlyphs(
        font: *const c_void,
        orientation: u32,
        glyphs: *const u16,
        bounds: *mut Rect,
        count: isize,
    ) -> Rect;
    fn CTFontGetAdvancesForGlyphs(
        font: *const c_void,
        orientation: u32,
        glyphs: *const u16,
        advances: *mut Size,
        count: isize,
    ) -> f64;
    fn CTFontDrawGlyphs(
        font: *const c_void,
        glyphs: *const u16,
        positions: *const Point,
        count: usize,
        context: *mut c_void,
    );
    fn CTFontCopyAttribute(font: *const c_void, attribute: *const c_void) -> *const c_void;
    fn CTFontGetGlyphCount(font: *const c_void) -> isize;
    fn CTFontCopyPostScriptName(font: *const c_void) -> *const c_void;
    fn CTFontCopyFamilyName(font: *const c_void) -> *const c_void;
    fn CTFontCopyFullName(font: *const c_void) -> *const c_void;
    fn CTFontCreateUIFontForLanguage(
        ui_type: u32,
        size: f64,
        language: *const c_void,
    ) -> *const c_void;
    fn CTFontCreateCopyWithSymbolicTraits(
        font: *const c_void,
        size: f64,
        matrix: *const c_void,
        traits: u32,
        mask: u32,
    ) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFURLGetFileSystemRepresentation(
        url: *const c_void,
        resolve: u8,
        buffer: *mut u8,
        length: isize,
    ) -> u8;
    fn CFRelease(value: *const c_void);
    fn CFStringCompare(a: *const c_void, b: *const c_void, options: usize) -> isize;
}

/// `kCTFontUIFontSystem`: the face the system sets its own interface in.
const UI_FONT_SYSTEM: u32 = 2;
/// `kCTFontItalicTrait`.
const TRAIT_ITALIC: u32 = 1;

/// PostScript names of the system faces the registry loads at start. A file that holds a
/// family's weights (a collection) is named once.
const SYSTEM_FACES: &[&str] = &[
    "Helvetica",
    "HelveticaNeue",
    "Avenir-Book",
    "AvenirNext-Regular",
    "Menlo-Regular",
    "CourierNewPSMT",
    "CourierNewPS-BoldMT",
    "TimesNewRomanPSMT",
    "TimesNewRomanPS-BoldMT",
    "Georgia",
    "Georgia-Bold",
    "ArialMT",
    "Arial-BoldMT",
    "Verdana",
];

struct Owned(*const c_void);
impl Owned {
    fn new(value: *const c_void) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}

/// The file CoreText resolved `font` to, as this process can open it.
fn file_of(font: &Owned) -> Option<PathBuf> {
    // CoreText returns a retained file URL for the resolved native font.
    unsafe {
        let url = Owned::new(CTFontCopyAttribute(font.0, kCTFontURLAttribute))?;
        let mut bytes = [0u8; 4096];
        if CFURLGetFileSystemRepresentation(url.0, 1, bytes.as_mut_ptr(), bytes.len() as isize) == 0
        {
            return None;
        }
        let path = CStr::from_bytes_until_nul(&bytes).ok()?;
        Some(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
    }
}

/// `kCFCompareCaseInsensitive`.
const COMPARE_CASE_INSENSITIVE: usize = 1;

/// The font CoreText resolves `name` to, and `name` as a CoreFoundation string.
fn resolve(name: &str) -> Option<(Owned, Owned)> {
    let name = CString::new(name).ok()?;
    unsafe {
        let name = Owned::new(CFStringCreateWithCString(
            std::ptr::null(),
            name.as_ptr(),
            0x08000100,
        ))?;
        let font = Owned::new(CTFontCreateWithName(name.0, 16.0, std::ptr::null()))?;
        Some((font, name))
    }
}

/// Whether the string `copy` returns for `font` is `name`, ignoring case.
fn has_name(
    font: &Owned,
    name: &Owned,
    copy: unsafe extern "C" fn(*const c_void) -> *const c_void,
) -> bool {
    let found = Owned::new(unsafe { copy(font.0) });
    found.is_some_and(|found| unsafe {
        CFStringCompare(found.0, name.0, COMPARE_CASE_INSENSITIVE) == 0
    })
}

/// The file of the face that goes by `name`: its family, PostScript or full name. CoreText
/// answers a name it does not know with a substitute, which this does not return.
pub(crate) fn font_path(name: &str) -> Option<PathBuf> {
    let (font, name) = resolve(name)?;
    let known = has_name(&font, &name, CTFontCopyFamilyName)
        || has_name(&font, &name, CTFontCopyPostScriptName)
        || has_name(&font, &name, CTFontCopyFullName);
    known.then(|| file_of(&font))?
}

/// The file of the face with this PostScript name. CoreText answers a name it does not know
/// with a substitute, so a font whose PostScript name differs from `postscript` gives none.
fn exact_font_path(postscript: &str) -> Option<PathBuf> {
    let (font, name) = resolve(postscript)?;
    has_name(&font, &name, CTFontCopyPostScriptName).then(|| file_of(&font))?
}

fn push_unique(files: &mut Vec<PathBuf>, path: Option<PathBuf>) {
    if let Some(path) = path
        && !files.contains(&path)
    {
        files.push(path);
    }
}

/// The font files of the system faces the registry loads at start, found through CoreText. A
/// fixed path does not work: the simulator keeps its fonts under the runtime's own root, and
/// the files a runtime ships change between versions.
pub(crate) fn system_font_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    unsafe {
        if let Some(ui) = Owned::new(CTFontCreateUIFontForLanguage(
            UI_FONT_SYSTEM,
            16.0,
            std::ptr::null(),
        )) {
            push_unique(&mut files, file_of(&ui));
            if let Some(italic) = Owned::new(CTFontCreateCopyWithSymbolicTraits(
                ui.0,
                16.0,
                std::ptr::null(),
                TRAIT_ITALIC,
                TRAIT_ITALIC,
            )) {
                push_unique(&mut files, file_of(&italic));
            }
        }
    }
    // CoreText has no name for SF Mono; its file sits beside the system face.
    let mono = files
        .first()
        .and_then(|ui| ui.parent())
        .map(|dir| dir.join("SFUIMono.ttf"))
        .filter(|path| path.exists());
    push_unique(&mut files, mono);
    for name in SYSTEM_FACES {
        push_unique(&mut files, exact_font_path(name));
    }
    files
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Size {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    origin: Point,
    size: Size,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
    fn CGColorSpaceRelease(space: *const c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        stride: usize,
        space: *const c_void,
        flags: u32,
    ) -> *mut c_void;
    fn CGContextTranslateCTM(context: *mut c_void, x: f64, y: f64);
    fn CGContextSetShouldSmoothFonts(context: *mut c_void, should_smooth: bool);
    fn CGContextRelease(context: *mut c_void);
}

pub(crate) fn rasterize(
    font: &crate::font::FontFace,
    glyph: u16,
    size: f32,
) -> Option<crate::rasterizer::RasterizedGlyph> {
    use crate::rasterizer::{GlyphFormat, RasterizedGlyph};
    use ttf_parser::GlyphId;
    // Apple's compressed sbix strikes require the platform's decoder.
    let face = font.as_ttf_face()?;
    let name = postscript_name(font)?;
    if !matches!(name.as_str(), "AppleColorEmoji" | ".AppleColorEmojiUI")
        || face.tables().sbix.is_none()
        || face
            .glyph_raster_image(GlyphId(glyph), size.ceil() as u16)
            .is_some()
        || !size.is_finite()
        || size <= 0.0
    {
        return None;
    }
    let name = CString::new(name).ok()?;
    unsafe {
        let name = Owned::new(CFStringCreateWithCString(
            std::ptr::null(),
            name.as_ptr(),
            0x08000100,
        ))?;
        let native = Owned::new(CTFontCreateWithName(name.0, size as f64, std::ptr::null()))?;
        let bounds = CTFontGetBoundingRectsForGlyphs(native.0, 0, &glyph, std::ptr::null_mut(), 1);
        let left = bounds.origin.x.floor() - 1.0;
        let bottom = bounds.origin.y.floor() - 1.0;
        let top = (bounds.origin.y + bounds.size.height).ceil() + 1.0;
        let width = ((bounds.origin.x + bounds.size.width).ceil() + 1.0 - left) as usize;
        let height = (top - bottom) as usize;
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return None;
        }
        let mut advance = Size::default();
        CTFontGetAdvancesForGlyphs(native.0, 0, &glyph, &mut advance, 1);
        let mut bitmap = vec![0u8; width * height * 4];
        let space = CGColorSpaceCreateDeviceRGB();
        if space.is_null() {
            return None;
        }
        // RGBA bytes with premultiplied alpha, independent of host endianness.
        let context = CGBitmapContextCreate(
            bitmap.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            space,
            1 | (4 << 12),
        );
        CGColorSpaceRelease(space);
        if context.is_null() {
            return None;
        }
        CGContextTranslateCTM(context, -left, -bottom);
        CTFontDrawGlyphs(native.0, &glyph, &Point::default(), 1, context);
        CGContextRelease(context);
        for pixel in bitmap.as_chunks_mut::<4>().0 {
            if pixel[3] > 0 {
                for i in 0..3 {
                    pixel[i] = ((pixel[i] as u32 * 255 + pixel[3] as u32 / 2) / pixel[3] as u32)
                        .min(255) as u8;
                }
            }
        }
        Some(RasterizedGlyph {
            bitmap,
            width: width as u32,
            height: height as u32,
            bearing_x: left as i16,
            bearing_y: top as i16,
            advance: advance.width.round() as u16,
            format: GlyphFormat::Rgba,
        })
    }
}

/// The face's PostScript name, which Apple's name table may store only as Macintosh ASCII.
fn postscript_name(font: &crate::font::FontFace) -> Option<String> {
    let face = font.as_ttf_face()?;
    face.names().into_iter().find_map(|entry| {
        (entry.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
            .then(|| {
                entry.to_string().or_else(|| {
                    entry
                        .name
                        .is_ascii()
                        .then(|| String::from_utf8_lossy(entry.name).into_owned())
                })
            })
            .flatten()
    })
}

/// The CoreText font for `font`'s face at `size`, looked up by PostScript name.
///
/// A name that CoreText answers with a different font is refused: glyph ids only mean the same
/// thing in a font with the same glyph count.
fn native_font(font: &crate::font::FontFace, size: f32) -> Option<Owned> {
    let name = CString::new(postscript_name(font)?).ok()?;
    unsafe {
        let name = Owned::new(CFStringCreateWithCString(
            std::ptr::null(),
            name.as_ptr(),
            0x08000100,
        ))?;
        let native = Owned::new(CTFontCreateWithName(name.0, size as f64, std::ptr::null()))?;
        (CTFontGetGlyphCount(native.0) == font.glyph_count() as isize).then_some(native)
    }
}

/// Draw one glyph of `font` through CoreText into an alpha bitmap.
///
/// For faces whose outlines the software rasterizer cannot read. `None` when
/// CoreText has nothing to draw for the glyph.
pub(crate) fn rasterize_outline(
    font: &crate::font::FontFace,
    glyph: u16,
    size: f32,
    offset_x: f32,
    advance: u16,
) -> Option<crate::rasterizer::RasterizedGlyph> {
    use crate::rasterizer::{GlyphFormat, RasterizedGlyph};
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let native = native_font(font, size)?;
    unsafe {
        let bounds = CTFontGetBoundingRectsForGlyphs(native.0, 0, &glyph, std::ptr::null_mut(), 1);
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return None;
        }
        let shift = offset_x as f64;
        let left = (bounds.origin.x + shift).floor() - 1.0;
        let bottom = bounds.origin.y.floor() - 1.0;
        let top = (bounds.origin.y + bounds.size.height).ceil() + 1.0;
        let right = (bounds.origin.x + bounds.size.width + shift).ceil() + 1.0;
        let (width, height) = ((right - left) as usize, (top - bottom) as usize);
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return None;
        }
        let mut bitmap = vec![0u8; width * height];
        // An alpha-only context (kCGImageAlphaOnly) takes no colour space.
        let context = CGBitmapContextCreate(
            bitmap.as_mut_ptr().cast(),
            width,
            height,
            8,
            width,
            std::ptr::null(),
            7,
        );
        if context.is_null() {
            return None;
        }
        CGContextSetShouldSmoothFonts(context, false);
        CGContextTranslateCTM(context, shift - left, -bottom);
        CTFontDrawGlyphs(native.0, &glyph, &Point::default(), 1, context);
        CGContextRelease(context);
        Some(RasterizedGlyph {
            bitmap,
            width: width as u32,
            height: height as u32,
            bearing_x: left as i16,
            bearing_y: top as i16,
            advance,
            format: GlyphFormat::Alpha,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{FontRegistry, GenericFont};

    fn names(files: &[PathBuf]) -> Vec<&str> {
        files
            .iter()
            .filter_map(|file| file.file_name()?.to_str())
            .collect()
    }

    #[test]
    fn the_system_faces_resolve_to_files_that_open() {
        let files = system_font_files();
        let found = names(&files);
        for expected in ["SFUI.ttf", "SFUIItalic.ttf", "Helvetica.ttc", "Menlo.ttc"] {
            assert!(found.contains(&expected), "{expected} not in {found:?}");
        }
        for file in &files {
            assert!(std::fs::File::open(file).is_ok(), "{file:?} does not open");
        }
    }

    #[test]
    fn a_family_coretext_substitutes_resolves_to_nothing() {
        for unknown in [
            "Noto Sans",
            "Noto Sans Symbols",
            "Noto Sans Symbols2",
            "FreeSans",
            "DejaVu Sans",
            "Blinc Noto Symbols",
        ] {
            assert!(font_path(unknown).is_none(), "{unknown}");
        }
        for known in [
            "Helvetica",
            "helvetica",
            "Helvetica Neue",
            "AppleColorEmoji",
        ] {
            assert!(font_path(known).is_some(), "{known}");
        }
    }

    #[test]
    fn a_name_coretext_substitutes_resolves_to_nothing() {
        assert!(exact_font_path("Helvetica").is_some());
        assert!(exact_font_path("NotARealFont").is_none());
        assert!(exact_font_path(".SF UI").is_none());
    }

    #[test]
    fn system_ui_is_the_system_face_and_takes_a_bold_weight() {
        let mut registry = FontRegistry::new();
        let system = registry.load_generic(GenericFont::System).unwrap();
        let sans = registry.load_generic(GenericFont::SansSerif).unwrap();
        assert_ne!(system.family_name(), sans.family_name());
        let bold = registry
            .load_generic_with_style(GenericFont::System, 700, false)
            .unwrap();
        assert_eq!(bold.family_name(), system.family_name());
        assert!(bold.has_weight_axis());
        assert_eq!(bold.variation_weight(), Some(700.0));
    }

    #[test]
    fn a_fresh_registry_answers_every_generic_family_and_a_bold_weight() {
        let mut registry = FontRegistry::new();
        for generic in [
            GenericFont::System,
            GenericFont::SansSerif,
            GenericFont::Serif,
            GenericFont::Monospace,
        ] {
            assert!(registry.load_generic(generic).is_ok(), "{generic:?}");
        }
        let bold = registry
            .load_generic_with_style(GenericFont::SansSerif, 700, false)
            .expect("bold sans");
        let regular = registry.load_generic(GenericFont::SansSerif).unwrap();
        assert_ne!(bold.weight(), regular.weight());
    }
}

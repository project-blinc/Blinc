//! Font registry for system font discovery and caching
//!
//! Uses fontdb to discover and load system fonts by name or generic category.
//! Uses memory mapping to avoid loading large fonts (like 180MB Apple Color Emoji) fully into RAM.
//!
//! # Memory Optimization
//!
//! The registry uses lazy loading to minimize memory usage:
//! - Only known essential system fonts are loaded at startup (by path)
//! - Full system font scan is deferred until a font lookup fails
//! - Emoji/symbol fonts are loaded lazily on first use

use crate::font::{FontData, FontFace};
use crate::{Result, TextError};
use fontdb::{Database, Family, Query, Source, Stretch, Style, Weight};
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Generic font category for fallback
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GenericFont {
    /// Default system UI font
    #[default]
    System,
    /// Monospace font for code
    Monospace,
    /// Serif font
    Serif,
    /// Sans-serif font
    SansSerif,
    /// Emoji font (color emoji)
    Emoji,
    /// Symbol font (Unicode symbols, arrows, math, etc.)
    Symbol,
}

/// Known system font paths for each platform
/// These are loaded directly without scanning all system fonts
#[cfg(target_os = "macos")]
const KNOWN_FONT_PATHS: &[&str] = &[
    // System UI fonts
    "/System/Library/Fonts/SFNS.ttf",      // SF Pro (System)
    "/System/Library/Fonts/SFNSMono.ttf",  // SF Mono
    "/System/Library/Fonts/Helvetica.ttc", // Helvetica
    "/System/Library/Fonts/Times.ttc",     // Times (Serif)
    "/System/Library/Fonts/Menlo.ttc",     // Menlo (Monospace with symbols)
    "/System/Library/Fonts/Monaco.ttf",    // Monaco (Monospace)
    // Common user fonts
    "/Library/Fonts/Arial.ttf",
    "/Library/Fonts/Georgia.ttf",
];

// Each family's weights and italics are separate files here, and a query
// only chooses among faces already loaded, so a family loaded regular-only
// answers every weight with its regular face.
#[cfg(target_os = "windows")]
const KNOWN_FONT_PATHS: &[&str] = &[
    "C:\\Windows\\Fonts\\segoeui.ttf",  // Segoe UI (System)
    "C:\\Windows\\Fonts\\seguisb.ttf",  // Segoe UI Semibold
    "C:\\Windows\\Fonts\\segoeuib.ttf", // Segoe UI Bold
    "C:\\Windows\\Fonts\\seguibl.ttf",  // Segoe UI Black
    "C:\\Windows\\Fonts\\segoeuii.ttf", // Segoe UI Italic
    "C:\\Windows\\Fonts\\segoeuiz.ttf", // Segoe UI Bold Italic
    "C:\\Windows\\Fonts\\consola.ttf",  // Consolas (Monospace)
    "C:\\Windows\\Fonts\\consolab.ttf", // Consolas Bold
    "C:\\Windows\\Fonts\\arial.ttf",    // Arial (Sans-serif)
    "C:\\Windows\\Fonts\\arialbd.ttf",  // Arial Bold
    "C:\\Windows\\Fonts\\times.ttf",    // Times New Roman (Serif)
    "C:\\Windows\\Fonts\\timesbd.ttf",  // Times New Roman Bold
    "C:\\Windows\\Fonts\\cour.ttf",     // Courier New (Monospace)
];

#[cfg(target_os = "android")]
const KNOWN_FONT_PATHS: &[&str] = &[
    // Android system fonts
    "/system/fonts/Roboto-Regular.ttf",
    "/system/fonts/Roboto-Bold.ttf",
    "/system/fonts/Roboto-Medium.ttf",
    "/system/fonts/RobotoMono-Regular.ttf",
    "/system/fonts/DroidSans.ttf",
    "/system/fonts/DroidSansMono.ttf",
    "/system/fonts/DroidSerif-Regular.ttf",
    "/system/fonts/NotoSansCJK-Regular.ttc",
];

/// The font files the registry loads when it is made. iOS has no fixed list: CoreText finds them,
/// because the simulator keeps its fonts under the runtime's own root.
#[cfg(target_os = "ios")]
fn known_font_files() -> Vec<PathBuf> {
    crate::apple::system_font_files()
}

#[cfg(not(target_os = "ios"))]
fn known_font_files() -> Vec<PathBuf> {
    KNOWN_FONT_PATHS.iter().map(PathBuf::from).collect()
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "android",
    target_os = "ios"
)))]
const KNOWN_FONT_PATHS: &[&str] = &[
    // Debian/Ubuntu
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoMono-Regular.ttf",
    // Arch/openSUSE
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSerif.ttf",
    "/usr/share/fonts/TTF/DejaVuSerif-Bold.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationMono-Bold.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/noto/NotoMono-Regular.ttf",
    // Fedora/RHEL package paths
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
    "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Bold.ttf",
    "/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif.ttf",
    "/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif-Bold.ttf",
    "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
    "/usr/share/fonts/liberation-mono/LiberationMono-Regular.ttf",
    "/usr/share/fonts/liberation-mono/LiberationMono-Bold.ttf",
    "/usr/share/fonts/google-noto-sans/NotoSans-Regular.ttf",
    "/usr/share/fonts/google-noto-sans/NotoSans-Bold.ttf",
    "/usr/share/fonts/google-noto-mono/NotoMono-Regular.ttf",
];

/// Font registry that discovers and caches system fonts
pub struct FontRegistry {
    /// fontdb database containing system fonts
    db: Database,
    /// Cached FontFace instances (Some = found, None = not found)
    faces: FxHashMap<String, Option<Arc<FontFace>>>,
    /// Immutable private faces registered by an adapter, independent of embedded family names.
    registered: FxHashMap<String, Arc<FontFace>>,
    /// Whether full system font scan has been performed
    system_fonts_loaded: bool,
    /// Counts the changes to what a lookup can answer, so a cache of results made from lookups knows when it is stale.
    generation: u64,
    /// The full system scan. Replaced in tests with a known set of faces.
    scan_system: fn(&mut Database),
    /// A family the app asked `system-ui` to resolve to, ahead of the platform's own list.
    system_ui_override: Option<String>,
}

impl FontRegistry {
    /// A number that changes whenever a lookup could answer differently: a font was loaded, a face registered or released, or the generic cache dropped.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Create a new font registry with lazy loading
    ///
    /// Only loads known essential system fonts by path.
    /// Full system font scan is deferred until needed.
    pub fn new() -> Self {
        let mut db = Database::new();

        // Load only known essential fonts by path (fast, minimal memory)
        let mut loaded_count = 0;
        for path in known_font_files() {
            if path.exists() {
                db.load_font_file(&path).ok();
                loaded_count += 1;
            }
        }
        tracing::debug!("Loaded {} known system fonts", loaded_count);

        // Debug: list loaded fonts
        for face in db.faces() {
            for family in face.families.iter() {
                tracing::debug!(
                    "Font loaded: '{}' (family='{}', weight={:?}, style={:?})",
                    face.post_script_name,
                    family.0,
                    face.weight,
                    face.style
                );
            }
        }

        Self {
            db,
            faces: FxHashMap::default(),
            registered: FxHashMap::default(),
            system_fonts_loaded: false,
            generation: 0,
            scan_system: Database::load_system_fonts,
            system_ui_override: None,
        }
        // Note: We don't preload generic fonts here anymore.
        // They'll be loaded on first use. This avoids triggering a full
        // system font scan at startup.
    }

    /// Load a font from raw data (e.g., embedded or bundled fonts)
    ///
    /// This is useful for loading fonts that aren't in the standard system paths,
    /// such as app-bundled fonts or fonts loaded via CoreText on iOS.
    ///
    /// Returns the number of font faces loaded from the data.
    pub fn load_font_data(&mut self, data: Vec<u8>) -> usize {
        let before = self.db.faces().count();
        self.db.load_font_data(data);
        let after = self.db.faces().count();
        let loaded = after - before;
        if loaded > 0 {
            self.generation += 1;
            tracing::debug!("Loaded {} font faces from data", loaded);
        }
        loaded
    }

    /// Map a font file into the database, as the known system fonts are: the file stays on disk
    /// and its pages are clean memory the system can drop. A file that is already loaded adds
    /// nothing. Returns the number of faces added.
    pub fn load_font_file(&mut self, path: impl AsRef<Path>) -> usize {
        let path = path.as_ref();
        let loaded = self.db.faces().any(|face| match &face.source {
            Source::File(file) | Source::SharedFile(file, _) => file == path,
            Source::Binary(_) => false,
        });
        if loaded {
            return 0;
        }
        let before = self.db.faces().count();
        if let Err(error) = self.db.load_font_file(path) {
            tracing::debug!("Font file {:?} not loaded: {}", path, error);
            return 0;
        }
        let added = self.db.faces().count() - before;
        if added > 0 {
            self.generation += 1;
        }
        added
    }

    /// Register a parsed face under an adapter-owned, unique name. Its variation axes
    /// are already selected by the caller. Every weight/style lookup of this name
    /// returns this face; CSS family matching remains the adapter's responsibility.
    ///
    /// Names are immutable: replacing a font must use a new name so renderer layout
    /// and glyph caches cannot reuse data from the previous face. Returns false if
    /// the name is already registered.
    pub fn register_face(&mut self, name: String, face: Arc<FontFace>) -> bool {
        if self.registered.contains_key(&name) {
            return false;
        }
        self.registered.insert(name, face);
        self.generation += 1;
        true
    }

    /// Release an adapter-owned name. Previously returned faces remain alive while
    /// their owners use them. This does not remove installed/system fonts.
    pub fn unregister_face(&mut self, name: &str) -> bool {
        let removed = self.registered.remove(name).is_some();
        if removed {
            self.generation += 1;
        }
        removed
    }

    /// Ensure all system fonts are loaded (lazy initialization)
    ///
    /// Called automatically when a font lookup fails.
    /// This scans all system font directories which can be slow.
    fn ensure_system_fonts_loaded(&mut self) {
        if self.system_fonts_loaded {
            return;
        }

        tracing::debug!("Loading all system fonts (lazy scan)...");
        (self.scan_system)(&mut self.db);
        self.system_fonts_loaded = true;
        tracing::debug!("System fonts loaded: {} faces", self.db.faces().count());
    }

    /// Preload essential generic font categories.
    ///
    /// `new()` deliberately does not call this: on the renderer path the
    /// renderer fills the cache, and preloading there risks a full system
    /// font scan at startup. A caller measuring text WITHOUT a renderer has
    /// to call it, because `get_for_render_with_style` only reads the cache
    /// and an empty cache measures as an estimate.
    ///
    /// Usually resolves from the known font paths `new()` already loaded;
    /// it falls back to a full scan only where those miss.
    ///
    /// Emoji and Symbol are left out - they load on first use, which keeps
    /// Apple Color Emoji's ~180MB out of a process that never shows one.
    pub fn preload_generic_fonts(&mut self) {
        // Only preload essential text fonts - NOT emoji/symbol
        // Emoji font is 180MB+ on macOS, so lazy loading saves significant memory
        for generic in [
            GenericFont::System,
            GenericFont::SansSerif,
            GenericFont::Serif,
            GenericFont::Monospace,
            // GenericFont::Emoji,  // Lazy loaded on first emoji use
            // GenericFont::Symbol, // Lazy loaded on first symbol use
        ] {
            if let Err(e) = self.load_generic(generic) {
                tracing::warn!("Failed to preload generic font {:?}: {:?}", generic, e);
            }
        }
    }

    /// Preload specific fonts by name with all available variants
    /// (call at startup for fonts your app uses)
    ///
    /// This discovers and loads all variants (bold, italic, etc.) of each font.
    /// Note: This may trigger a full system font scan if the font isn't found
    /// in the known fonts.
    pub fn preload_fonts(&mut self, names: &[&str]) {
        for name in names {
            if self.has_font(name) {
                self.preload_font_family(name);
                tracing::debug!("Preloaded font family with all variants: {}", name);
            } else {
                tracing::debug!("Font not available: {}", name);
            }
        }
    }

    /// Load a font by name (e.g., "Fira Code", "Inter", "Arial")
    pub fn load_font(&mut self, name: &str) -> Result<Arc<FontFace>> {
        self.load_font_with_style(name, 400, false)
    }

    /// Load a font by name with specific weight and italic style
    ///
    /// # Arguments
    /// * `name` - Font family name (e.g., "Fira Code", "Inter")
    /// * `weight` - Font weight (100-900, where 400 is normal, 700 is bold)
    /// * `italic` - Whether to load italic variant
    pub fn load_font_with_style(
        &mut self,
        name: &str,
        weight: u16,
        italic: bool,
    ) -> Result<Arc<FontFace>> {
        if let Some(face) = self.registered.get(name) {
            return Ok(Arc::clone(face));
        }
        // Create cache key that includes weight and style
        let cache_key = format!("{}:w{}:{}", name, weight, if italic { "i" } else { "n" });

        // Check cache first (includes failed lookups as None)
        if let Some(cached) = self.faces.get(&cache_key) {
            return cached.clone().ok_or_else(|| {
                TextError::FontLoadError(format!(
                    "Font '{}' (weight={}, italic={}) not found (cached)",
                    name, weight, italic
                ))
            });
        }

        #[cfg(target_os = "ios")]
        if self.find_font_id(name, weight, italic).is_none()
            && let Some(path) = crate::apple::font_path(name)
        {
            let _ = self.db.load_font_file(path);
        }

        // Try to find the font (may need to load system fonts lazily)
        let id = self.find_font_id(name, weight, italic);

        // If not found in known fonts, try loading all system fonts
        let id = match id {
            Some(id) => id,
            None if !self.system_fonts_loaded => {
                // Lazy load all system fonts and retry
                self.ensure_system_fonts_loaded();
                match self.find_font_id(name, weight, italic) {
                    Some(id) => id,
                    None => {
                        self.faces.insert(cache_key.clone(), None);
                        return Err(TextError::FontLoadError(format!(
                            "Font '{}' (weight={}, italic={}) not found",
                            name, weight, italic
                        )));
                    }
                }
            }
            None => {
                self.faces.insert(cache_key.clone(), None);
                return Err(TextError::FontLoadError(format!(
                    "Font '{}' (weight={}, italic={}) not found",
                    name, weight, italic
                )));
            }
        };
        let id = self.closest_face(id, weight, italic);

        // Get the font data
        let mut face = self.load_face_by_id(id)?;
        // A variable file answers every weight with the same face, so
        // ask its `wght` axis for the one requested. A no-op on a static
        // face, where the id above already chose by weight. The cache
        // key carries the weight, so each gets its own axis value.
        face.set_variation_weight(weight);
        let face = Arc::new(face);

        // Cache it
        self.faces.insert(cache_key, Some(Arc::clone(&face)));

        Ok(face)
    }

    /// Find a font ID by name, weight, and italic style
    /// The families a platform's UI actually uses, best first.
    ///
    /// `GenericFont::System` means `system-ui`: the face the OS sets its
    /// own interface in, which is what a browser resolves `system-ui`
    /// to. Mapping it to the generic sans instead gives Helvetica on
    /// macOS, whose metrics sit capitals about a pixel above centre in a
    /// small button where SF Pro's centre them.
    ///
    /// Empty where there is no single answer, so the lookup falls
    /// through to the generic sans.
    fn system_ui_families() -> &'static [&'static str] {
        if cfg!(target_os = "macos") {
            // `.SF NS` is the real face; the others are what older
            // systems and some installs expose it as. SF Pro is a
            // variable font, so its weights need the `wght` axis, which
            // the registry now sets.
            &[
                ".SF NS",
                ".SF NS Text",
                "SF Pro Text",
                "SF Pro",
                "Helvetica Neue",
            ]
        } else if cfg!(target_os = "windows") {
            &["Segoe UI Variable Text", "Segoe UI"]
        } else if cfg!(target_os = "ios") {
            // `SFUI.ttf` is the system face, a variable font. Its English
            // family name is "System Font"; ".SF UI" is the name in its
            // Unicode name table.
            &["System Font", ".SF UI"]
        } else {
            // Linux has no one UI face. These are the common desktop
            // defaults; anything else falls through to the generic sans.
            blinc_core::system_fonts::LINUX_SANS
        }
    }

    /// `id`, unless it is not the weight or style asked for and the lookup
    /// that found it only chose among the preloaded faces. Then the system is
    /// scanned, once, and the same family asked again, keeping `id` if the
    /// family has nothing closer. A variable face takes any weight.
    fn closest_face(&mut self, id: fontdb::ID, weight: u16, italic: bool) -> fontdb::ID {
        if self.system_fonts_loaded || self.face_answers(id, weight, italic) {
            return id;
        }
        let family = self
            .db
            .face(id)
            .and_then(|f| f.families.first())
            .map(|(name, _)| name.clone());
        self.ensure_system_fonts_loaded();
        family
            .and_then(|name| self.find_font_id(&name, weight, italic))
            .unwrap_or(id)
    }

    /// Whether face `id` is drawn at `weight` in the style asked for.
    fn face_answers(&self, id: fontdb::ID, weight: u16, italic: bool) -> bool {
        let Some(info) = self.db.face(id) else {
            return true;
        };
        if (info.style != Style::Normal) != italic {
            return false;
        }
        info.weight.0 == weight
            || self
                .db
                .with_face_data(id, |data, index| {
                    ttf_parser::Face::parse(data, index)
                        .map(|f| {
                            f.variation_axes()
                                .into_iter()
                                .any(|a| a.tag == ttf_parser::Tag::from_bytes(b"wght"))
                        })
                        .unwrap_or(false)
                })
                .unwrap_or(false)
    }

    fn find_font_id(&self, name: &str, weight: u16, italic: bool) -> Option<fontdb::ID> {
        // Query fontdb for the font by family name with requested weight/style
        let query = Query {
            families: &[Family::Name(name)],
            weight: Weight(weight),
            style: if italic { Style::Italic } else { Style::Normal },
            stretch: Stretch::Normal,
        };

        if let Some(id) = self.db.query(&query) {
            return Some(id);
        }

        // Try with Oblique if Italic wasn't found
        if italic {
            let oblique_query = Query {
                families: &[Family::Name(name)],
                weight: Weight(weight),
                style: Style::Oblique,
                stretch: Stretch::Normal,
            };
            if let Some(id) = self.db.query(&oblique_query) {
                return Some(id);
            }
        }

        None
    }

    /// Find a generic font ID by family, weight, and italic style
    fn find_generic_font_id(
        &self,
        family: Family,
        weight: u16,
        italic: bool,
    ) -> Option<fontdb::ID> {
        tracing::debug!(
            "find_generic_font_id: querying family={:?}, weight={}, italic={}, db_faces={}",
            family,
            weight,
            italic,
            self.db.faces().count()
        );

        let query = Query {
            families: &[family],
            weight: Weight(weight),
            style: if italic { Style::Italic } else { Style::Normal },
            stretch: Stretch::Normal,
        };

        if let Some(id) = self.db.query(&query) {
            tracing::debug!("find_generic_font_id: found font id={:?}", id);
            return Some(id);
        }

        tracing::debug!(
            "find_generic_font_id: no font found for family={:?}, trying named fonts",
            family
        );

        // Generic family queries may not match fonts loaded by path
        // Try common font names as fallback based on the generic family
        let fallback_names: &[&str] = match family {
            Family::SansSerif => &[
                "Roboto",
                "SF Pro",
                "Helvetica",
                "Arial",
                "Noto Sans",
                "DejaVu Sans",
            ],
            Family::Serif => &["Noto Serif", "Times New Roman", "Georgia", "DejaVu Serif"],
            Family::Monospace => &[
                "JetBrains Mono",
                "Fira Code",
                "Roboto Mono",
                "Droid Sans Mono",
                "SF Mono",
                "Menlo",
                "Consolas",
                "DejaVu Sans Mono",
            ],
            _ => &[],
        };

        for name in fallback_names {
            let named_query = Query {
                families: &[Family::Name(name)],
                weight: Weight(weight),
                style: if italic { Style::Italic } else { Style::Normal },
                stretch: Stretch::Normal,
            };
            if let Some(id) = self.db.query(&named_query) {
                tracing::debug!(
                    "find_generic_font_id: found named font '{}' id={:?}",
                    name,
                    id
                );
                return Some(id);
            }
        }

        // Try with Oblique if Italic wasn't found
        if italic {
            let oblique_query = Query {
                families: &[family],
                weight: Weight(weight),
                style: Style::Oblique,
                stretch: Stretch::Normal,
            };
            if let Some(id) = self.db.query(&oblique_query) {
                return Some(id);
            }
        }

        None
    }

    /// Load the system emoji font
    ///
    /// Tries platform-specific emoji fonts:
    /// - macOS: Apple Color Emoji
    /// - Windows: Segoe UI Emoji
    /// - Linux: Noto Color Emoji, Noto Emoji, Twitter Color Emoji
    fn load_emoji_font(&mut self) -> Result<Arc<FontFace>> {
        let cache_key = "__generic_Emoji:w400:n".to_string();

        // Check cache first
        if let Some(cached) = self.faces.get(&cache_key) {
            return cached.clone().ok_or_else(|| {
                TextError::FontLoadError("Emoji font not found (cached)".to_string())
            });
        }

        // Platform-specific emoji and symbol font names to try
        // These fonts provide coverage for emoji and special Unicode symbols
        #[cfg(target_os = "android")]
        {
            // fontdb does not discover Android's system font directory.
            let _ = self.db.load_font_file("/system/fonts/NotoColorEmoji.ttf");
        }
        #[cfg(target_os = "ios")]
        if let Some(path) = crate::apple::font_path("AppleColorEmoji") {
            let _ = self.db.load_font_file(path);
        }
        let emoji_fonts = if cfg!(any(target_os = "macos", target_os = "ios")) {
            vec![
                "Apple Color Emoji", // Color emoji
                "Apple Symbols",     // Unicode symbols (arrows, math, etc.)
            ]
        } else if cfg!(target_os = "windows") {
            vec![
                "Segoe UI Emoji",  // Color emoji
                "Segoe UI Symbol", // Unicode symbols
                "Segoe UI",        // Additional symbol coverage
            ]
        } else {
            // Linux and others
            vec![
                "Noto Color Emoji",   // Color emoji
                "Noto Emoji",         // Monochrome emoji fallback
                "Noto Sans Symbols",  // Unicode symbols
                "Noto Sans Symbols2", // Additional symbols
                "Twitter Color Emoji",
                "EmojiOne Color",
                "JoyPixels",
                "DejaVu Sans", // Good Unicode coverage
            ]
        };

        for font_name in emoji_fonts {
            if let Ok(face) = self.load_font(font_name) {
                // Cache it under the generic emoji key
                self.faces
                    .insert(cache_key.clone(), Some(Arc::clone(&face)));
                tracing::debug!("Loaded emoji font: {}", font_name);
                return Ok(face);
            }
        }

        // No emoji font found on the system.
        //
        // Users who want a guaranteed color-emoji fallback (wasm,
        // headless Linux, minimal Android images, etc.) can add the
        // `blinc_noto_emoji` plugin crate to their `Cargo.toml` —
        // it ships a ~142 KB NotoColorEmoji subset and auto-
        // registers itself with this registry at binary init via
        // a `#[ctor]` function, so no code changes are needed
        // beyond the dependency line. By that point `load_font`
        // above has already resolved the plugin's fonts out of the
        // `Noto Color Emoji` family.
        self.faces.insert(cache_key, None);
        Err(TextError::FontLoadError(
            "No emoji font found on system".to_string(),
        ))
    }

    /// Load the system symbol font
    ///
    /// Tries platform-specific symbol fonts for Unicode symbols:
    /// - macOS: Menlo (has dingbats like ✓✗), Apple Symbols
    /// - Windows: Segoe UI Symbol
    /// - Linux: Noto Sans Symbols, DejaVu Sans
    fn load_symbol_font(&mut self) -> Result<Arc<FontFace>> {
        let cache_key = "__generic_Symbol:w400:n".to_string();

        // Check cache first
        if let Some(cached) = self.faces.get(&cache_key) {
            return cached.clone().ok_or_else(|| {
                TextError::FontLoadError("Symbol font not found (cached)".to_string())
            });
        }

        // Platform-specific symbol font names to try.
        // Priority: fonts with good dingbat/symbol coverage (✓, ✗, etc.) first.
        //
        // The first entry is platform-agnostic — it points at the
        // merged NotoSans+NotoSansMath subset shipped by the
        // `blinc_noto_symbols` plugin crate. The subset registers
        // under the blinc-specific family name "Blinc Noto Symbols"
        // (NOT "Noto Sans" / "Noto Sans Math") so `find_generic_font_id`'s
        // generic sans-serif fallback chain doesn't accidentally
        // pick it as the *primary* text font — that would break
        // all Latin text because the subset only carries the
        // non-ASCII codepoints harvested by the scanner. Listing
        // it here (and only here) means the renderer consults it
        // for actual-missing-glyph fallback, which is exactly what
        // we want. If the plugin isn't in the dependency tree,
        // `load_font` silently falls through to the platform
        // entries below and the chain behaves exactly as before.
        let mut symbol_fonts: Vec<&str> = vec!["Blinc Noto Symbols"];
        symbol_fonts.extend(if cfg!(target_os = "macos") {
            vec![
                "Menlo",         // Has ✓ ✗ ✔ ✖ and other dingbats
                "Lucida Grande", // Has ✓ and many symbols
                "Apple Symbols", // Unicode symbols (arrows, math, but NOT ✓✗)
            ]
        } else if cfg!(target_os = "windows") {
            vec![
                "Segoe UI Symbol", // Unicode symbols
                "Segoe UI",        // Additional symbol coverage
                "Arial Unicode MS",
            ]
        } else {
            // Linux and others
            vec![
                "DejaVu Sans",        // Good Unicode coverage including dingbats
                "Noto Sans Symbols",  // Unicode symbols
                "Noto Sans Symbols2", // Additional symbols
                "FreeSans",
            ]
        });

        for font_name in symbol_fonts {
            if let Ok(face) = self.load_font(font_name) {
                // Cache it under the generic symbol key
                self.faces
                    .insert(cache_key.clone(), Some(Arc::clone(&face)));
                tracing::debug!("Loaded symbol font: {}", font_name);
                return Ok(face);
            }
        }

        // No symbol font found
        self.faces.insert(cache_key, None);
        Err(TextError::FontLoadError(
            "No symbol font found on system".to_string(),
        ))
    }

    /// Load a font face by fontdb ID
    ///
    /// Uses memory mapping when available to avoid loading large fonts into RAM.
    fn load_face_by_id(&mut self, id: fontdb::ID) -> Result<FontFace> {
        // Try to get shared face data first (memory-mapped if from file)
        // This keeps the mmap alive via Arc, avoiding a copy of the 180MB emoji font
        //
        // SAFETY: We accept the risk of file changes on disk since fonts rarely change
        // and the benefit of not copying 180MB outweighs the risk
        //
        // Note: make_shared_face_data is only available when fontdb has "fs" and "memmap" features,
        // which are enabled by default. If they're disabled, this will fail to compile.
        if let Some((shared_data, face_index)) = unsafe { self.db.make_shared_face_data(id) } {
            let font_data = FontData::from_mapped(shared_data);
            return FontFace::from_font_data(font_data, face_index);
        }

        // Fallback: Get the face source info and load manually
        // This path is taken for Binary sources that don't come from files
        let (src, face_index) = self
            .db
            .face_source(id)
            .ok_or_else(|| TextError::FontLoadError("Font source not found".to_string()))?;

        // Load the font data - use FontData to avoid copying memory-mapped data
        let font_data = match src {
            Source::File(path) => {
                // File source - shouldn't reach here if make_shared_face_data worked
                tracing::warn!("Loading font via fs::read (mmap failed): {:?}", path);
                let data = std::fs::read(&path).map_err(|e| {
                    TextError::FontLoadError(format!("Failed to read font file {:?}: {}", path, e))
                })?;
                FontData::from_vec(data)
            }
            Source::Binary(arc) => {
                // Binary data - wrap the Arc directly without copying
                FontData::from_mapped(arc)
            }
            Source::SharedFile(_path, data) => {
                // Memory-mapped file - use directly without copying!
                // This is the key optimization for large fonts like Apple Color Emoji
                FontData::from_mapped(data)
            }
        };

        // Create FontFace with the memory-mapped or owned data
        FontFace::from_font_data(font_data, face_index)
    }

    /// Load a generic font category
    pub fn load_generic(&mut self, generic: GenericFont) -> Result<Arc<FontFace>> {
        self.load_generic_with_style(generic, 400, false)
    }

    /// Load a generic font category with specific weight and italic style
    ///
    /// # Arguments
    /// * `generic` - Generic font category (System, Monospace, Serif, SansSerif)
    /// * `weight` - Font weight (100-900, where 400 is normal, 700 is bold)
    /// * `italic` - Whether to load italic variant
    pub fn load_generic_with_style(
        &mut self,
        generic: GenericFont,
        weight: u16,
        italic: bool,
    ) -> Result<Arc<FontFace>> {
        let cache_key = format!(
            "__generic_{:?}:w{}:{}",
            generic,
            weight,
            if italic { "i" } else { "n" }
        );

        // Check cache first (includes failed lookups as None)
        if let Some(cached) = self.faces.get(&cache_key) {
            return cached.clone().ok_or_else(|| {
                TextError::FontLoadError(format!(
                    "Generic font {:?} (weight={}, italic={}) not found (cached)",
                    generic, weight, italic
                ))
            });
        }

        // Map GenericFont to fontdb Family
        // For Emoji and Symbol, we try platform-specific fonts by name
        if generic == GenericFont::Emoji {
            return self.load_emoji_font();
        }
        if generic == GenericFont::Symbol {
            return self.load_symbol_font();
        }

        let family = match generic {
            GenericFont::System => Family::SansSerif,
            GenericFont::Monospace => Family::Monospace,
            GenericFont::Serif => Family::Serif,
            GenericFont::SansSerif => Family::SansSerif,
            GenericFont::Emoji => unreachable!(), // Handled above
            GenericFont::Symbol => unreachable!(), // Handled above
        };

        // `system-ui` is the platform's own interface face, so try that
        // before the generic sans. Falls through when none is installed.
        let id = if generic == GenericFont::System {
            self.find_system_ui_override(weight, italic)
                .or_else(|| {
                    Self::system_ui_families()
                        .iter()
                        .find_map(|name| self.find_font_id(name, weight, italic))
                })
                .or_else(|| self.find_generic_font_id(family, weight, italic))
        } else {
            self.find_generic_font_id(family, weight, italic)
        };

        // If not found in known fonts, try loading all system fonts
        let id = match id {
            Some(id) => id,
            None if !self.system_fonts_loaded => {
                // Lazy load all system fonts and retry
                self.ensure_system_fonts_loaded();
                match self.find_generic_font_id(family, weight, italic) {
                    Some(id) => id,
                    None => {
                        self.faces.insert(cache_key.clone(), None);
                        return Err(TextError::FontLoadError(format!(
                            "Generic font {:?} (weight={}, italic={}) not found",
                            generic, weight, italic
                        )));
                    }
                }
            }
            None => {
                self.faces.insert(cache_key.clone(), None);
                return Err(TextError::FontLoadError(format!(
                    "Generic font {:?} (weight={}, italic={}) not found",
                    generic, weight, italic
                )));
            }
        };
        let id = self.closest_face(id, weight, italic);

        let mut face = self.load_face_by_id(id)?;
        // A variable file answers every weight with the same face, so
        // ask its `wght` axis for the one requested. A no-op on a static
        // face, where the id above already chose by weight. The cache
        // key carries the weight, so each gets its own axis value.
        face.set_variation_weight(weight);
        let face = Arc::new(face);

        // Cache it
        self.faces.insert(cache_key, Some(Arc::clone(&face)));

        Ok(face)
    }

    /// Clear cached negative lookups for generic fonts so the next
    /// `load_generic_with_style` call retries font resolution. Call
    /// this after loading new font data into the registry — cached
    /// `None` entries from before the font was loaded would otherwise
    /// prevent the newly-loaded font from being found.
    pub fn invalidate_generic_cache(&mut self) {
        self.generation += 1;
        self.faces
            .retain(|key, val| !key.starts_with("__generic_") || val.is_some());
    }

    /// Make `family` the face `system-ui` resolves to, ahead of the platform's own list; `None`
    /// restores the platform list. Opt-in: nothing sets it unless the app does, for example
    /// through [`crate::use_fontconfig_sans`].
    ///
    /// Call it before text is drawn. Glyphs already cached for a family do not change under it.
    pub fn set_system_ui_family(&mut self, family: Option<String>) {
        self.system_ui_override = family;
        self.faces
            .retain(|key, _| !key.starts_with("__generic_System"));
        self.generation += 1;
    }

    /// The face the app asked `system-ui` to resolve to. A family the preloaded set lacks is
    /// looked for after the system scan, which the app chose by asking.
    fn find_system_ui_override(&mut self, weight: u16, italic: bool) -> Option<fontdb::ID> {
        let name = self.system_ui_override.clone()?;
        if let Some(id) = self.find_font_id(&name, weight, italic) {
            return Some(id);
        }
        if self.system_fonts_loaded {
            return None;
        }
        self.ensure_system_fonts_loaded();
        self.find_font_id(&name, weight, italic)
    }

    /// Load a font with fallback to generic category
    pub fn load_with_fallback(
        &mut self,
        name: Option<&str>,
        generic: GenericFont,
    ) -> Result<Arc<FontFace>> {
        self.load_with_fallback_styled(name, generic, 400, false)
    }

    /// Load a font with fallback to generic category, with specific weight and style
    pub fn load_with_fallback_styled(
        &mut self,
        name: Option<&str>,
        generic: GenericFont,
        weight: u16,
        italic: bool,
    ) -> Result<Arc<FontFace>> {
        // Try named font first
        if let Some(name) = name {
            // Check if we've already tried this font (avoid repeated warnings)
            let cache_key = format!("{}:w{}:{}", name, weight, if italic { "i" } else { "n" });
            let already_tried = self.faces.contains_key(&cache_key);

            tracing::trace!(
                "load_with_fallback_styled: name={}, weight={}, italic={}, already_tried={}, cache_size={}",
                name,
                weight,
                italic,
                already_tried,
                self.faces.len()
            );

            if let Ok(face) = self.load_font_with_style(name, weight, italic) {
                return Ok(face);
            }

            // Only warn on the first failure for this font
            if !already_tried {
                tracing::warn!(
                    "Font '{}' (weight={}, italic={}) not found, falling back to {:?}",
                    name,
                    weight,
                    italic,
                    generic
                );
            }
        }

        // Fall back to generic with same style
        self.load_generic_with_style(generic, weight, italic)
    }

    /// Get cached font by name (doesn't load - for use during render)
    pub fn get_cached(&self, name: &str) -> Option<Arc<FontFace>> {
        // Legacy: check for normal weight/style first
        if let Some(face) = self.registered.get(name) {
            return Some(Arc::clone(face));
        }
        let cache_key = format!("{}:w400:n", name);
        self.faces.get(&cache_key).and_then(|opt| opt.clone())
    }

    /// Get cached font by name with specific weight and style
    pub fn get_cached_with_style(
        &self,
        name: &str,
        weight: u16,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        if let Some(face) = self.registered.get(name) {
            return Some(Arc::clone(face));
        }
        let cache_key = format!("{}:w{}:{}", name, weight, if italic { "i" } else { "n" });
        self.faces.get(&cache_key).and_then(|opt| opt.clone())
    }

    /// Get cached generic font (doesn't load - for use during render)
    pub fn get_cached_generic(&self, generic: GenericFont) -> Option<Arc<FontFace>> {
        // Legacy: check for normal weight/style first
        let cache_key = format!("__generic_{:?}:w400:n", generic);
        self.faces.get(&cache_key).and_then(|opt| opt.clone())
    }

    /// Get cached generic font with specific weight and style
    pub fn get_cached_generic_with_style(
        &self,
        generic: GenericFont,
        weight: u16,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        let cache_key = format!(
            "__generic_{:?}:w{}:{}",
            generic,
            weight,
            if italic { "i" } else { "n" }
        );
        self.faces.get(&cache_key).and_then(|opt| opt.clone())
    }

    /// Fast font lookup for rendering - only uses cache, never loads
    /// Returns the requested font if cached, or None if loading is needed
    pub fn get_for_render(
        &self,
        name: Option<&str>,
        generic: GenericFont,
    ) -> Option<Arc<FontFace>> {
        self.get_for_render_with_style(name, generic, 400, false)
    }

    /// Fast font lookup for rendering with specific weight and style
    /// The face text in this family, weight and style is drawn in: the
    /// cached one, else loaded now. `name` is a font stack, its families
    /// joined with commas as `font-family` lists them, and the first one
    /// installed wins. Then the generic family in the style, then the
    /// normal style, then sans-serif. Measuring and drawing both resolve
    /// here, so text is measured in the face it is drawn in.
    pub fn resolve_styled(
        &mut self,
        name: Option<&str>,
        generic: GenericFont,
        weight: u16,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        let stack: Vec<String> = name.map(family_stack).unwrap_or_default();
        if stack.is_empty()
            && let Some(font) = self.get_for_render_with_style(None, generic, weight, italic)
        {
            return Some(font);
        }
        for family in &stack {
            if let Some(font) = self.get_cached_with_style(family, weight, italic) {
                return Some(font);
            }
            if let Ok(font) = self.load_font_with_style(family, weight, italic) {
                return Some(font);
            }
        }
        if let Ok(font) = self.load_generic_with_style(generic, weight, italic) {
            return Some(font);
        }
        if weight != 400 || italic {
            if stack.is_empty()
                && let Some(font) = self.get_for_render_with_style(None, generic, 400, false)
            {
                return Some(font);
            }
            for family in &stack {
                if let Some(font) = self.get_cached_with_style(family, 400, false) {
                    return Some(font);
                }
            }
            if let Ok(font) = self.load_generic_with_style(generic, 400, false) {
                return Some(font);
            }
        }
        self.get_cached_generic(GenericFont::SansSerif)
            .or_else(|| self.load_generic(GenericFont::SansSerif).ok())
    }

    pub fn get_for_render_with_style(
        &self,
        name: Option<&str>,
        generic: GenericFont,
        weight: u16,
        italic: bool,
    ) -> Option<Arc<FontFace>> {
        // Try named font from cache first
        if let Some(name) = name {
            // For named fonts, only return if we have that specific font cached
            // Return None to trigger loading if not found
            return self.get_cached_with_style(name, weight, italic);
        }

        // For generic-only requests, use cached generic font with style
        self.get_cached_generic_with_style(generic, weight, italic)
            .or_else(|| self.get_cached_generic_with_style(GenericFont::SansSerif, weight, italic))
    }

    /// Get the emoji font if available (cached)
    ///
    /// Returns the cached emoji font if it was successfully loaded during
    /// initialization, or None if no emoji font is available.
    pub fn get_emoji_font(&self) -> Option<Arc<FontFace>> {
        self.get_cached_generic(GenericFont::Emoji)
    }

    /// Check if a character needs an emoji font
    ///
    /// Returns true for emoji characters that typically need a color emoji font.
    pub fn needs_emoji_font(c: char) -> bool {
        crate::emoji::is_emoji(c)
    }

    /// List available font families on the system
    ///
    /// Note: This triggers a full system font scan if not already done.
    pub fn list_families(&mut self) -> Vec<String> {
        // Ensure all system fonts are loaded for a complete list
        self.ensure_system_fonts_loaded();

        let mut families: Vec<String> = self
            .db
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect();

        families.sort();
        families.dedup();
        families
    }

    /// Check if a font is available
    ///
    /// Note: This may trigger a full system font scan if the font
    /// isn't found in the initially loaded fonts.
    pub fn has_font(&mut self, name: &str) -> bool {
        if self.registered.contains_key(name) {
            return true;
        }
        let query = Query {
            families: &[Family::Name(name)],
            weight: Weight::NORMAL,
            style: Style::Normal,
            stretch: Stretch::Normal,
        };

        // Check in already loaded fonts first
        if self.db.query(&query).is_some() {
            return true;
        }

        // If not found and we haven't loaded all system fonts, try that
        if !self.system_fonts_loaded {
            self.ensure_system_fonts_loaded();
            return self.db.query(&query).is_some();
        }

        false
    }

    /// Preload all variants (weights and styles) of a font family
    ///
    /// This discovers all available variants of the font using fontdb
    /// and loads each one into the cache.
    pub fn preload_font_family(&mut self, name: &str) {
        // Find all faces that belong to this font family
        let face_ids: Vec<_> = self
            .db
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(family_name, _)| family_name == name)
            })
            .map(|face| (face.id, face.weight.0, face.style))
            .collect();

        // Load each variant
        for (id, weight, style) in face_ids {
            let italic = matches!(style, Style::Italic | Style::Oblique);
            let cache_key = format!("{}:w{}:{}", name, weight, if italic { "i" } else { "n" });

            // Skip if already cached
            if self.faces.contains_key(&cache_key) {
                continue;
            }

            // Load the face
            match self.load_face_by_id(id) {
                Ok(face) => {
                    self.faces.insert(cache_key, Some(Arc::new(face)));
                }
                Err(e) => {
                    tracing::warn!("Failed to load font variant {}: {:?}", cache_key, e);
                    self.faces.insert(cache_key, None);
                }
            }
        }
    }
}

impl Default for FontRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// The families of a font stack, in order: `name` split at the commas outside quotes. A family
/// in quotes is read as written, with `\\` and `"` escaped inside, so one that holds a comma can
/// be named; either quote character works. A name with no comma is a stack of one.
pub fn family_stack(name: &str) -> Vec<String> {
    let mut stack = Vec::new();
    let mut current = String::new();
    let (mut quote, mut escaped) = (None::<char>, false);
    let mut finish = |current: &mut String| {
        let family = current.trim();
        if !family.is_empty() {
            stack.push(family.to_string());
        }
        current.clear();
    };
    for ch in name.chars() {
        match (quote, ch) {
            (Some(_), _) if escaped => {
                current.push(ch);
                escaped = false;
            }
            (Some(_), '\\') => escaped = true,
            (Some(q), _) if ch == q => quote = None,
            (Some(_), _) => current.push(ch),
            (None, '"' | '\'') => quote = Some(ch),
            (None, ',') => finish(&mut current),
            (None, _) => current.push(ch),
        }
    }
    finish(&mut current);
    stack
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::FontWeight;

    /// CoreText answers an unknown family with a substitute face. The registry must not load
    /// that file under the unknown name.
    #[cfg(target_os = "ios")]
    #[test]
    fn an_unknown_family_adds_no_face_on_ios() {
        let mut registry = FontRegistry::new();
        let _ = registry.load_font_with_style("Noto Sans", 400, false);
        let before = registry.db.len();
        for unknown in ["DejaVu Sans", "FreeSans", "Blinc Noto Symbols"] {
            assert!(registry.load_font_with_style(unknown, 400, false).is_err());
        }
        assert_eq!(registry.db.len(), before);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_resolves_the_shared_sans_list() {
        assert_eq!(
            FontRegistry::system_ui_families(),
            blinc_core::system_fonts::LINUX_SANS
        );
    }

    /// With the first family of the list missing, the system face is the first listed family
    /// that is installed, not a substitute the platform picks.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_missing_first_family_falls_through_to_the_next_installed() {
        let mut registry = FontRegistry::new();
        let Some(installed) = blinc_core::system_fonts::LINUX_SANS
            .iter()
            .find(|name| registry.load_font(name).is_ok())
        else {
            return;
        };
        let named = registry.load_font(installed).unwrap();
        let system = registry.load_generic(GenericFont::System).unwrap();
        assert_eq!(system.family_name(), named.family_name());
    }

    /// The bundled Arial, its OS/2 table claiming `weight`.
    fn arial_at(weight: u16) -> Vec<u8> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/Arial.ttf");
        let mut data = std::fs::read(path).expect("bundled Arial");
        let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
        let os2 = (0..tables)
            .map(|i| 12 + i * 16)
            .find(|&r| &data[r..r + 4] == b"OS/2")
            .map(|r| u32::from_be_bytes([data[r + 8], data[r + 9], data[r + 10], data[r + 11]]))
            .expect("an OS/2 table") as usize;
        data[os2 + 4..os2 + 6].copy_from_slice(&weight.to_be_bytes());
        data
    }

    static SCANS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// A "system" holding the bold Arial the preload lacks.
    fn scan_bold(db: &mut Database) {
        SCANS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        db.load_font_data(arial_at(700));
    }

    /// A registry that preloaded regular Arial only.
    fn regular_only() -> FontRegistry {
        let mut db = Database::new();
        db.load_font_data(arial_at(400));
        FontRegistry {
            db,
            faces: FxHashMap::default(),
            registered: FxHashMap::default(),
            system_fonts_loaded: false,
            generation: 0,
            scan_system: scan_bold,
            system_ui_override: None,
        }
    }

    /// A stack resolves to the first of its families that is installed, whatever is cached.
    #[test]
    fn a_font_stack_resolves_to_the_first_installed_family() {
        let mut registry = regular_only();
        registry.system_fonts_loaded = true;
        let fira = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/FiraCode-Regular.ttf"
        ))
        .unwrap();
        let fira = Arc::new(FontFace::from_data(fira).unwrap());
        assert!(registry.register_face("Fira Test".to_string(), Arc::clone(&fira)));

        let resolve = |registry: &mut FontRegistry, stack: &str| {
            registry
                .resolve_styled(Some(stack), GenericFont::SansSerif, 400, false)
                .unwrap()
        };
        // The first family is missing: the next installed one is used, not the generic.
        let arial = resolve(&mut registry, "No Such Font, Arial");
        assert_eq!(arial.family_name(), "Arial");
        let second = resolve(&mut registry, "No Such Font, \"Fira Test\", Arial");
        assert!(Arc::ptr_eq(&second, &fira));
        // An installed first family wins over a later one that is already cached.
        let first = resolve(&mut registry, "Arial, Fira Test");
        assert_eq!(first.family_name(), "Arial");
        // A family whose name holds a comma is named in quotes and resolves whole.
        assert!(registry.register_face("Fira, Comma".to_string(), Arc::clone(&fira)));
        let comma = resolve(&mut registry, "\"Fira, Comma\", Arial");
        assert!(Arc::ptr_eq(&comma, &fira));
        // A stack of one family behaves as before.
        assert!(Arc::ptr_eq(&resolve(&mut registry, "Fira Test"), &fira));
        assert_eq!(family_stack("A, \"B C\", 'D'"), ["A", "B C", "D"]);
        // A quoted family may hold a comma, and is one family.
        assert_eq!(family_stack("\"Foo, Bar\", Arial"), ["Foo, Bar", "Arial"]);
        assert_eq!(family_stack("\"Say \\\"hi\\\"\", B"), ["Say \"hi\"", "B"]);
    }

    /// A "system" holding Fira Code, which the preload lacks.
    fn scan_fira(db: &mut Database) {
        let data = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/FiraCode-Regular.ttf"
        ))
        .unwrap();
        db.load_font_data(data);
    }

    /// An app that asks for a family as the system UI face gets it, found after the system scan
    /// when the preload lacks it, and can ask for the platform list back.
    #[test]
    fn the_system_ui_face_can_be_set_by_the_app() {
        let mut registry = regular_only();
        registry.scan_system = scan_fira;
        let before = registry.load_generic(GenericFont::System).unwrap();
        assert_ne!(before.family_name(), "Fira Code");
        let generation = registry.generation();

        registry.set_system_ui_family(Some("Fira Code".to_string()));
        assert!(registry.generation() > generation);
        let set = registry.load_generic(GenericFont::System).unwrap();
        assert_eq!(set.family_name(), "Fira Code");

        registry.set_system_ui_family(None);
        let restored = registry.load_generic(GenericFont::System).unwrap();
        assert_ne!(restored.family_name(), "Fira Code");
    }

    #[test]
    fn private_faces_override_failed_lookups_without_scanning_or_replacing() {
        let mut registry = regular_only();
        registry.system_fonts_loaded = true;
        let name = "blinc-test-private-face";
        assert!(registry.load_font(name).is_err());
        let data = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/FiraCode-Regular.ttf"
        ))
        .unwrap();
        let face = Arc::new(FontFace::from_data(data).unwrap());
        assert!(registry.register_face(name.to_string(), Arc::clone(&face)));
        assert!(registry.has_font(name));
        assert!(!registry.register_face(name.to_string(), Arc::clone(&face)));
        let styled = registry
            .get_for_render_with_style(Some(name), GenericFont::System, 700, true)
            .unwrap();
        assert!(Arc::ptr_eq(&styled, &face));
        assert!(Arc::ptr_eq(
            &registry.load_font_with_style(name, 300, false).unwrap(),
            &face
        ));
        assert!(registry.unregister_face(name));
        assert!(!registry.unregister_face(name));
        assert!(!registry.has_font(name));
        assert!(registry.get_cached(name).is_none());
        // Releasing a name cannot invalidate a face currently being measured/drawn.
        assert!(styled.glyph_id('A').is_some());
    }

    #[test]
    fn a_weight_the_preload_lacks_is_found_by_scanning_once() {
        let mut registry = regular_only();
        let before = SCANS.load(std::sync::atomic::Ordering::SeqCst);

        let regular = registry.load_font_with_style("Arial", 400, false).unwrap();
        assert_eq!(regular.weight(), FontWeight::Regular);
        assert_eq!(
            SCANS.load(std::sync::atomic::Ordering::SeqCst),
            before,
            "a weight the preload has scanned the system"
        );

        let bold = registry.load_font_with_style("Arial", 700, false).unwrap();
        assert_eq!(
            bold.weight(),
            FontWeight::Bold,
            "bold resolved to another weight"
        );
        let black = registry.load_font_with_style("Arial", 900, false).unwrap();
        assert_eq!(
            black.weight(),
            FontWeight::Bold,
            "black is the family's heaviest"
        );
        assert_eq!(
            SCANS.load(std::sync::atomic::Ordering::SeqCst),
            before + 1,
            "the system was not scanned exactly once"
        );
    }

    #[test]
    fn test_load_generic_fonts() {
        let mut registry = FontRegistry::new();

        // Try to load generic fonts - may not be available in minimal CI environments
        let sans = registry.load_generic(GenericFont::SansSerif);
        let mono = registry.load_generic(GenericFont::Monospace);

        // At least one generic font should be available on most systems
        if sans.is_err() && mono.is_err() {
            println!("No generic fonts available - skipping test (CI environment)");
            return;
        }

        // If we have fonts, verify they loaded correctly
        if let Ok(font) = sans {
            println!("Loaded sans-serif: {}", font.family_name());
        }
        if let Ok(font) = mono {
            println!("Loaded monospace: {}", font.family_name());
        }
    }

    #[test]
    fn test_list_families() {
        let mut registry = FontRegistry::new();
        let families = registry.list_families();
        // May be empty in minimal CI environments without fonts
        println!("Found {} font families", families.len());
        if families.is_empty() {
            println!("No fonts found - likely minimal CI environment");
        }
    }

    #[test]
    fn test_check_cross_glyph_coverage() {
        let mut registry = FontRegistry::new();

        // Test characters: check and cross marks
        let test_chars = ['✓', '✗', '✔', '✖'];

        println!("\n=== Testing glyph coverage for check/cross marks ===\n");

        // Test common fonts
        let fonts_to_test = [
            "Arial",
            "Helvetica",
            "Helvetica Neue",
            "SF Pro",
            "SF Pro Text",
            "Menlo",
            "Monaco",
            "Lucida Grande",
            "Times New Roman",
            "Apple Symbols",
            "Apple Color Emoji",
        ];

        for font_name in fonts_to_test {
            match registry.load_font(font_name) {
                Ok(font) => {
                    print!("{:20} ", font_name);
                    for c in test_chars {
                        let glyph_id = font.glyph_id(c);
                        match glyph_id {
                            Some(id) if id > 0 => print!("'{}':✓({}) ", c, id),
                            _ => print!("'{}':✗     ", c),
                        }
                    }
                    println!();
                }
                Err(_) => {
                    println!("{:20} NOT AVAILABLE", font_name);
                }
            }
        }

        // Test generic fonts
        println!("\n--- Generic Fonts ---");

        if let Ok(font) = registry.load_generic(GenericFont::System) {
            print!("{:20} ", format!("System ({})", font.family_name()));
            for c in test_chars {
                let glyph_id = font.glyph_id(c);
                match glyph_id {
                    Some(id) if id > 0 => print!("'{}':✓({}) ", c, id),
                    _ => print!("'{}':✗     ", c),
                }
            }
            println!();
        }

        if let Ok(font) = registry.load_generic(GenericFont::Symbol) {
            print!("{:20} ", format!("Symbol ({})", font.family_name()));
            for c in test_chars {
                let glyph_id = font.glyph_id(c);
                match glyph_id {
                    Some(id) if id > 0 => print!("'{}':✓({}) ", c, id),
                    _ => print!("'{}':✗     ", c),
                }
            }
            println!();
        }
    }

    #[test]
    fn test_list_all_fonts_with_check() {
        let mut registry = FontRegistry::new();
        let families = registry.list_families();

        println!("\n=== Fonts with ✓ (U+2713) glyph ===\n");

        let mut fonts_with_check = Vec::new();
        for family in &families {
            if let Ok(font) = registry.load_font(family)
                && let Some(gid) = font.glyph_id('✓')
                && gid > 0
            {
                fonts_with_check.push((family.clone(), gid));
            }
        }

        for (name, gid) in &fonts_with_check {
            println!("{}: glyph_id={}", name, gid);
        }
        println!("\nTotal fonts with ✓: {}", fonts_with_check.len());
    }

    #[test]
    fn test_menlo_font_loading() {
        let mut registry = FontRegistry::new();

        // Try to load Menlo
        match registry.load_font("Menlo") {
            Ok(font) => {
                println!("\n=== Menlo Font Info ===");
                println!("Family name: {}", font.family_name());
                println!("Face index: {}", font.face_index());
                println!("Weight: {:?}", font.weight());
                println!("Style: {:?}", font.style());
                println!("Glyph count: {}", font.glyph_count());

                // Test some glyph IDs
                for c in ['A', 'F', 'S', 'M', 'i', 'n', 'l'] {
                    if let Some(id) = font.glyph_id(c) {
                        println!("  '{}' -> glyph_id {}", c, id);
                    } else {
                        println!("  '{}' -> NOT FOUND", c);
                    }
                }
            }
            Err(e) => {
                println!("Failed to load Menlo: {:?}", e);
            }
        }
    }

    #[test]
    fn test_sf_mono_loading() {
        let mut registry = FontRegistry::new();

        // Try to load SF Mono
        match registry.load_font("SF Mono") {
            Ok(font) => {
                println!("\n=== SF Mono Font Info ===");
                println!("Family name: {}", font.family_name());
                println!("Face index: {}", font.face_index());
                println!("Weight: {:?}", font.weight());
                println!("Style: {:?}", font.style());
                println!("Glyph count: {}", font.glyph_count());

                // Test glyph IDs for "SF" - these should NOT be the same as "SI"
                println!("\nGlyph mappings:");
                for c in ['S', 'F', 'I', ' ', 'M', 'o', 'n'] {
                    if let Some(id) = font.glyph_id(c) {
                        println!("  '{}' (U+{:04X}) -> glyph_id {}", c, c as u32, id);
                    } else {
                        println!("  '{}' -> NOT FOUND", c);
                    }
                }
            }
            Err(e) => {
                println!("SF Mono not available: {:?}", e);
            }
        }
    }

    #[test]
    fn test_text_shaping() {
        use crate::shaper::TextShaper;

        let mut registry = FontRegistry::new();
        let shaper = TextShaper::new();

        // Try to load a font - SF Mono, then monospace, then any available
        let font = match registry.load_font("SF Mono") {
            Ok(f) => f,
            Err(_) => match registry.load_generic(GenericFont::Monospace) {
                Ok(f) => f,
                Err(_) => match registry.load_generic(GenericFont::SansSerif) {
                    Ok(f) => f,
                    Err(_) => {
                        println!("No fonts available - skipping test (CI environment)");
                        return;
                    }
                },
            },
        };

        println!("\n=== Testing text shaping ===");
        println!(
            "Using font: {} (face_index={})",
            font.family_name(),
            font.face_index()
        );

        // Shape the text "SF"
        let shaped = shaper.shape("SF", &font, 24.0);

        println!("Shaped 'SF' -> {} glyphs:", shaped.glyphs.len());
        for (i, glyph) in shaped.glyphs.iter().enumerate() {
            println!(
                "  [{}] glyph_id={}, x_advance={}, cluster={}",
                i, glyph.glyph_id, glyph.x_advance, glyph.cluster
            );
        }

        // The glyph IDs for 'S' and 'F' should be different
        if shaped.glyphs.len() >= 2 {
            let s_glyph = shaped.glyphs[0].glyph_id;
            let f_glyph = shaped.glyphs[1].glyph_id;
            println!("\nS glyph_id: {}, F glyph_id: {}", s_glyph, f_glyph);
            assert_ne!(s_glyph, f_glyph, "S and F should have different glyph IDs");
        }
    }

    #[test]
    fn test_full_text_rendering() {
        use crate::layout::LayoutOptions;
        use crate::renderer::TextRenderer;

        let mut renderer = TextRenderer::new();

        // Preload SF Mono
        renderer.preload_fonts(&["SF Mono"]);

        println!("\n=== Testing full text rendering for 'SF Mono' ===");

        // Prepare text through the full pipeline
        let options = LayoutOptions::default();
        let result = renderer.prepare_text_with_font(
            "SF Mono",
            24.0,
            [0.0, 0.0, 0.0, 1.0],
            &options,
            Some("SF Mono"),
            GenericFont::Monospace,
        );

        match result {
            Ok(prepared) => {
                println!("Prepared {} glyphs for 'SF Mono':", prepared.glyphs.len());
                for (i, glyph) in prepared.glyphs.iter().enumerate() {
                    println!(
                        "  [{}] bounds=[{:.1}, {:.1}, {:.1}, {:.1}], uv=[{:.4}, {:.4}, {:.4}, {:.4}]",
                        i,
                        glyph.bounds[0],
                        glyph.bounds[1],
                        glyph.bounds[2],
                        glyph.bounds[3],
                        glyph.uv_bounds[0],
                        glyph.uv_bounds[1],
                        glyph.uv_bounds[2],
                        glyph.uv_bounds[3]
                    );
                }
            }
            Err(e) => {
                println!("Error preparing text: {:?}", e);
            }
        }
    }

    #[test]
    fn test_fira_code_loading() {
        let mut registry = FontRegistry::new();

        // Try to load Fira Code
        match registry.load_font("Fira Code") {
            Ok(font) => {
                println!("\n=== Fira Code Font Info ===");
                println!("Family name: {}", font.family_name());
                println!("Face index: {}", font.face_index());
                println!("Weight: {:?}", font.weight());
                println!("Style: {:?}", font.style());
                println!("Glyph count: {}", font.glyph_count());

                // Test glyph IDs - specifically F and B which should be different
                println!("\nGlyph mappings:");
                for c in ['F', 'B', 'i', 'r', 'a', ' ', 'C', 'o', 'd', 'e'] {
                    if let Some(id) = font.glyph_id(c) {
                        println!("  '{}' (U+{:04X}) -> glyph_id {}", c, c as u32, id);
                    } else {
                        println!("  '{}' -> NOT FOUND", c);
                    }
                }
            }
            Err(e) => {
                println!("Fira Code not available: {:?}", e);
            }
        }
    }
}

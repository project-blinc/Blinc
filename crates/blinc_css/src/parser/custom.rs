//! Custom properties that a rule sets on the elements it matches, and the declarations that
//! read them.
//!
//! A `var()` in a rule is read when the sheet is parsed, against the variables of `:root` and
//! the theme. That is right for a variable no rule sets on an element. A rule can also set a
//! custom property on the elements it matches, and the elements below inherit it, so what a
//! `var()` gives depends on the element. A rule that reads `var()` keeps its declarations as
//! written ([`DeferredStyle`]) so that they can be read again for an element, and a rule that
//! sets a custom property lists it ([`ElementStyle::custom_properties`]).
//!
//! [`ElementStyle::custom_properties`]: crate::element_style::ElementStyle::custom_properties

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::element_style::ElementStyle;
use crate::parser::resolve_var_references_with;

/// The declarations of a rule that read `var()`, as written.
#[derive(Clone, Debug, Default)]
pub struct DeferredStyle {
    /// Every declaration of the rule as `(property, value)` in source order, apart from the
    /// custom properties. The order matters: a later declaration wins over an earlier one.
    pub(crate) declarations: Vec<(String, String)>,
    /// The names of the custom properties the values read, without `--`.
    pub(crate) reads: Vec<String>,
    /// Whether a declaration can set a property that the layout reads.
    pub(crate) layout: bool,
}

impl DeferredStyle {
    /// The deferred part of the rule that has these `declarations`, or `None` when none of them
    /// reads `var()`.
    pub(crate) fn of(declarations: &[(&str, &str)]) -> Option<Arc<Self>> {
        let mut reads = Vec::new();
        for (_, value) in declarations {
            for name in var_reads(value) {
                if !reads.contains(&name) {
                    reads.push(name);
                }
            }
        }
        if reads.is_empty() {
            return None;
        }
        Some(Arc::new(Self {
            declarations: declarations
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            reads,
            layout: declarations.iter().any(|(name, _)| can_set_layout(name)),
        }))
    }

    /// Whether a declaration can set a property that the layout reads, once its `var()` is read.
    pub fn may_set_layout(&self) -> bool {
        self.layout
    }

    /// The names of the custom properties the declarations read, without `--`.
    pub fn reads(&self) -> &[String] {
        &self.reads
    }

    /// Whether the rule declares `property`.
    pub fn declares(&self, property: &str) -> bool {
        self.declarations.iter().any(|(name, _)| name == property)
    }
}

/// The names `var(--name)` reads in `value`, fallbacks included, without `--`.
pub(crate) fn var_reads(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.find("var(") {
        rest = &rest[at + 4..];
        let end = rest.find([',', ')']).unwrap_or(rest.len());
        if let Some(name) = rest[..end].trim().strip_prefix("--") {
            names.push(name.to_string());
        }
    }
    names
}

/// Whether the property named can change what the layout reads. The name is judged for the
/// shorthands too, so a shorthand that sets one layout longhand counts.
fn can_set_layout(property: &str) -> bool {
    const EXACT: &[&str] = &[
        "display",
        "position",
        "top",
        "right",
        "bottom",
        "left",
        "inset",
        "visibility",
        "order",
        "gap",
        "row-gap",
        "column-gap",
        "aspect-ratio",
        "font-family",
        "border",
        "border-width",
        "border-color",
        "overflow",
        "overflow-x",
        "overflow-y",
        "box-sizing",
    ];
    const PREFIXES: &[&str] = &[
        "width",
        "height",
        "min-",
        "max-",
        "flex",
        "align-",
        "justify-",
        "place-",
        "padding",
        "margin",
        "grid",
        "border-top",
        "border-right",
        "border-bottom",
        "border-left",
    ];
    EXACT.contains(&property) || PREFIXES.iter().any(|prefix| property.starts_with(prefix))
}

/// What a walk through the declarations of one element has met.
#[derive(Default)]
struct Walk {
    /// The names being resolved, outermost first.
    open: RefCell<Vec<String>>,
    /// The names found to read themselves.
    cyclic: RefCell<HashSet<String>>,
}

/// The custom properties that an element has: its own, from the rules that match it, over those
/// it inherits from its parent. Each value is final, with its own `var()` read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomScope {
    values: HashMap<String, String>,
}

impl CustomScope {
    /// The scope of an element that no rule sets a custom property on, and no ancestor does.
    pub fn new() -> Self {
        Self::default()
    }

    /// The value of `--name`, given as `name`, or `None` when no rule sets it here.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// Whether any rule sets `--name` on the element or on an ancestor.
    pub fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// Whether no rule sets a custom property on the element or on an ancestor.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The scope of an element inside `parent` that the rules `declared` match, the rule of
    /// the highest rank last. A value that reads `var()` takes a name from the element's own
    /// declarations first, then from `parent`, then from `globals`, the variables of `:root`
    /// and the theme. A value that reads itself, directly or through others, is not set.
    pub fn inside<'a>(
        parent: &CustomScope,
        declared: impl IntoIterator<Item = &'a ElementStyle>,
        globals: &HashMap<String, String>,
    ) -> Self {
        let mut own: HashMap<&str, &str> = HashMap::new();
        for style in declared {
            for (name, value) in style.custom_properties() {
                own.insert(name, value);
            }
        }
        if own.is_empty() {
            return parent.clone();
        }
        let mut values = parent.values.clone();
        let walk = Walk::default();
        for name in own.keys() {
            match Self::resolve(name, &own, parent, globals, &walk) {
                Some(value) => values.insert(name.to_string(), value),
                None => values.remove(*name),
            };
        }
        Self { values }
    }

    /// The value of `name` for an element that declares `own`, or `None` when it is in a cycle.
    fn resolve(
        name: &str,
        own: &HashMap<&str, &str>,
        parent: &CustomScope,
        globals: &HashMap<String, String>,
        walk: &Walk,
    ) -> Option<String> {
        let open = walk.open.borrow().iter().position(|seen| seen == name);
        if let Some(at) = open {
            let members: Vec<String> = walk.open.borrow()[at..].to_vec();
            walk.cyclic.borrow_mut().extend(members);
            return None;
        }
        let raw = own.get(name)?;
        walk.open.borrow_mut().push(name.to_string());
        let value = resolve_var_references_with(raw, &|read| {
            if own.contains_key(read) {
                Self::resolve(read, own, parent, globals, walk)
            } else {
                parent
                    .get(read)
                    .map(str::to_owned)
                    .or_else(|| globals.get(read).cloned())
            }
        });
        walk.open.borrow_mut().pop();
        (!walk.cyclic.borrow().contains(name)).then_some(value)
    }

    /// The names the scope sets.
    pub fn names(&self) -> HashSet<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// The names that have another value in `other`, or that only one of the two sets. A rule
    /// that reads none of them reads the same in both scopes.
    pub fn differing(&self, other: &CustomScope) -> Vec<String> {
        let changed = |name: &&String| self.values.get(*name) != other.values.get(*name);
        self.values
            .keys()
            .filter(changed)
            .chain(
                other
                    .values
                    .keys()
                    .filter(|name| !self.values.contains_key(*name)),
            )
            .cloned()
            .collect()
    }

    /// This scope with the `color` of the element, as a CSS color. A `currentColor` that a rule
    /// reads is this value.
    pub fn with_current_color(mut self, color: impl Into<String>) -> Self {
        self.values.insert(CURRENT_COLOR.to_string(), color.into());
        self
    }

    /// The `color` of the element, as a CSS color, if the scope has it.
    pub fn current_color(&self) -> Option<&str> {
        self.get(CURRENT_COLOR)
    }

    /// This scope with the font size of the element and of its parent, as lengths in pixels.
    /// An `em` that a rule reads is the first, and in `font-size` the second.
    pub fn with_font_sizes(mut self, parent: f32, own: f32) -> Self {
        self.values
            .insert(PARENT_EM.to_string(), format!("{parent}px"));
        self.values.insert(EM.to_string(), format!("{own}px"));
        self
    }

    /// The font size of the element in pixels, if the scope has it.
    pub fn font_size(&self) -> Option<f32> {
        self.get(EM)?.strip_suffix("px")?.parse().ok()
    }
}

/// The custom property that stands for the font size of the element, in a value that is read
/// again for each element. `1.5em` is rewritten to `calc(1.5 * var(--blinc-em, 1em))`.
pub(crate) const EM: &str = "blinc-em";

/// The same for `font-size`, where `em` is the font size of the parent.
pub(crate) const PARENT_EM: &str = "blinc-parent-em";

/// The properties whose `em` is not read again: a spacing between letters or words takes it
/// against the font size of its own rule.
const EM_READ_BY_ITSELF: &[&str] = &["letter-spacing", "word-spacing"];

/// `value` with each length in `em` replaced by a read of the font size of the element, or
/// `None` when the property takes `em` as it is or the value has none. `rem`, and a word that
/// only ends in `em`, are not `em`.
pub(crate) fn read_em(property: &str, value: &str) -> Option<String> {
    if EM_READ_BY_ITSELF.contains(&property) {
        return None;
    }
    let font = if property == "font-size" {
        PARENT_EM
    } else {
        EM
    };
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '#';
    let lower = value.to_ascii_lowercase();
    let mut out = String::with_capacity(value.len() + 24);
    let (mut last, mut found) = (0, false);
    for (end, _) in lower.match_indices("em") {
        if lower[end + 2..].chars().next().is_some_and(word) {
            continue;
        }
        let number_start = lower[..end]
            .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map_or(0, |i| i + 1);
        let mut start = number_start;
        if lower[..number_start].ends_with(['-', '+']) {
            start -= 1;
        }
        let number = &lower[number_start..end];
        let before = lower[..start].chars().next_back();
        if number.is_empty()
            || number.parse::<f32>().is_err()
            || start < last
            || before.is_some_and(word)
        {
            continue;
        }
        out.push_str(&value[last..start]);
        let sign = if start < number_start {
            &lower[start..number_start]
        } else {
            ""
        };
        let sign = if sign == "-" { "-" } else { "" };
        // Where nothing sets the font size, the `em` of `calc()` reads it as it did before.
        out.push_str(&format!("calc({sign}{number} * var(--{font}, 1em))"));
        last = end + 2;
        found = true;
    }
    out.push_str(&value[last..]);
    found.then_some(out)
}

/// The custom property that stands for `currentColor` in a value that is read again for each
/// element. A value is rewritten to `var(--blinc-current-color)`, and the scope of an element
/// sets it to the `color` of the element.
pub(crate) const CURRENT_COLOR: &str = "blinc-current-color";

/// The properties that read `currentColor` themselves, as it is, so their values are not read
/// again: `color` takes it as `inherit`, and a shadow or a filter keeps it for the painter.
const READS_CURRENT_COLOR_ITSELF: &[&str] = &[
    "color",
    "box-shadow",
    "text-shadow",
    "filter",
    "backdrop-filter",
    "outline",
];

/// `value` with each `currentColor` replaced by a read of the color of the element, or `None`
/// when the property takes it as it is or the value has none. A word that only holds the name,
/// such as `currentColorful`, is not it.
pub(crate) fn read_current_color(property: &str, value: &str) -> Option<String> {
    if READS_CURRENT_COLOR_ITSELF.contains(&property) {
        return None;
    }
    const WORD: &str = "currentcolor";
    let lower = value.to_ascii_lowercase();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let mut out = String::with_capacity(value.len() + 16);
    let (mut last, mut found) = (0, false);
    for (at, _) in lower.match_indices(WORD) {
        let end = at + WORD.len();
        let before = lower[..at].chars().next_back();
        let after = lower[end..].chars().next();
        if before.is_some_and(word) || after.is_some_and(word) {
            continue;
        }
        out.push_str(&value[last..at]);
        out.push_str(&format!("var(--{CURRENT_COLOR})"));
        last = end;
        found = true;
    }
    out.push_str(&value[last..]);
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn var_reads_names_every_var_including_fallbacks() {
        assert_eq!(var_reads("var(--a)"), ["a"]);
        assert_eq!(var_reads("calc(var(--a) + var(--b, 4px))"), ["a", "b"]);
        assert_eq!(var_reads("var(--a, var(--b, 1px))"), ["a", "b"]);
        assert!(var_reads("10px solid red").is_empty());
        assert!(var_reads("var(a)").is_empty());
    }

    #[test]
    fn current_color_becomes_a_read_of_the_color_of_the_element() {
        let read = |property, value| read_current_color(property, value);
        assert_eq!(
            read("background", "currentColor").as_deref(),
            Some("var(--blinc-current-color)")
        );
        assert_eq!(
            read("border", "1px solid CURRENTCOLOR").as_deref(),
            Some("1px solid var(--blinc-current-color)")
        );
        assert_eq!(
            read("background", "linear-gradient(currentcolor, transparent)").as_deref(),
            Some("linear-gradient(var(--blinc-current-color), transparent)")
        );
        assert_eq!(read("background", "red"), None);
        assert_eq!(read("background", "currentColorful"), None);
        assert_eq!(read("background", "var(--currentcolor-x)"), None);
        for property in ["color", "box-shadow", "text-shadow", "filter", "outline"] {
            assert_eq!(read(property, "currentColor"), None, "{property}");
        }
    }

    #[test]
    fn em_becomes_a_read_of_the_font_size_of_the_element() {
        let read = |property, value| read_em(property, value);
        assert_eq!(
            read("margin", "0.67em 0").as_deref(),
            Some("calc(0.67 * var(--blinc-em, 1em)) 0")
        );
        assert_eq!(
            read("width", "-.5EM").as_deref(),
            Some("calc(-.5 * var(--blinc-em, 1em))")
        );
        assert_eq!(
            read("padding", "1em 2em").as_deref(),
            Some("calc(1 * var(--blinc-em, 1em)) calc(2 * var(--blinc-em, 1em))")
        );
        assert_eq!(
            read("font-size", "1.5em").as_deref(),
            Some("calc(1.5 * var(--blinc-parent-em, 1em))")
        );
        assert_eq!(
            read("width", "var(--w, 2em)").as_deref(),
            Some("var(--w, calc(2 * var(--blinc-em, 1em)))")
        );
        for (property, value) in [
            ("width", "10px"),
            ("width", "2rem"),
            ("width", "2item"),
            ("width", "em"),
            ("letter-spacing", "0.05em"),
            ("word-spacing", "1em"),
            ("background", "#1em"),
        ] {
            assert_eq!(read(property, value), None, "{property}: {value}");
        }
    }

    #[test]
    fn layout_properties_are_found_by_name() {
        for name in [
            "width",
            "min-height",
            "padding-left",
            "margin",
            "flex-basis",
            "gap",
        ] {
            assert!(can_set_layout(name), "{name}");
        }
        for name in ["background", "color", "opacity", "transform", "box-shadow"] {
            assert!(!can_set_layout(name), "{name}");
        }
    }
}

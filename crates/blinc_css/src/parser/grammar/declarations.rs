//! The declarations of a rule: how `var()` is read in them, and the style they give.

use crate::element_style::ElementStyle;
use crate::parser::*;

/// Resolve var(--name) references in a value string. A name that `lookup` does not know takes
/// the fallback of its `var()`, or nothing.
pub(crate) fn resolve_var_references_with(
    value: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut result = value.to_string();
    let mut iterations = 0;
    const MAX_ITERATIONS: usize = 10; // Prevent infinite loops from circular references

    // Keep resolving until no more var() references
    while result.contains("var(") && iterations < MAX_ITERATIONS {
        iterations += 1;

        // Find var( and its matching )
        if let Some(start) = result.find("var(") {
            let after_var = &result[start + 4..];

            // Find matching closing paren (handling nested parens)
            let mut depth = 1;
            let mut end_offset = 0;
            for (i, c) in after_var.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end_offset = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }

            if depth == 0 {
                let var_content = &after_var[..end_offset];
                let full_var = &result[start..start + 4 + end_offset + 1];

                // Parse var content: --name or --name, fallback
                let (name, fallback) = match var_content.find(',') {
                    Some(comma_pos) => (
                        var_content[..comma_pos].trim(),
                        var_content[comma_pos + 1..].trim(),
                    ),
                    None => (var_content.trim(), ""),
                };
                let resolved = name
                    .strip_prefix("--")
                    .and_then(lookup)
                    .unwrap_or_else(|| fallback.to_string());

                result = result.replace(full_var, &resolved);
            } else {
                // Malformed var(), break to avoid infinite loop
                break;
            }
        }
    }

    result
}

/// The value of a declaration with each `var()` read through `lookup`, and whether a `var()`
/// was not found, in which case a value that does not parse is not reported: the element that
/// the rule matches can set what the `var()` names.
pub(crate) fn read_declaration(
    value: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> (String, bool) {
    let unread = std::cell::Cell::new(false);
    let resolved = resolve_var_references_with(value, &|read| {
        let found = lookup(read);
        unread.set(unread.get() || found.is_none());
        found
    });
    (resolved, unread.get())
}

/// The style that `properties`, as `(name, value)` pairs in source order, give. A `var()` in a
/// value is read through `lookup`, and a declaration that does not parse is reported to
/// `errors` at the position of `input` in `original_css`.
pub(crate) fn style_of_declarations(
    properties: &[(&str, &str)],
    lookup: &dyn Fn(&str) -> Option<String>,
    original_css: &str,
    input: &str,
    errors: &mut Vec<ParseError>,
) -> ElementStyle {
    let mut style = ElementStyle::new();
    for &(name, value) in properties {
        let (value, important) = property_importance(value);
        if important
            && !matches!(
                name,
                "background" | "background-color" | "color" | "border-color"
            )
        {
            let (line, column, _) = calculate_position(original_css, input);
            errors.push(ParseError::new(
                Severity::Error,
                format!(
                    "!important is supported on background, color and border-color; not `{name}`"
                ),
                line,
                column,
            ));
            continue;
        }
        // A `var()` that nothing sets here can still be set on the element a rule matches. A value
        // that does not parse after it is read is not reported, because the element decides it.
        let (resolved_value, unread) = read_declaration(value, lookup);
        let mut declaration = ElementStyle::new();
        let target = if important {
            &mut declaration
        } else {
            &mut style
        };
        let mut found = Vec::new();
        apply_property_with_errors(
            target,
            name,
            &resolved_value,
            original_css,
            input,
            &mut found,
        );
        if !unread {
            errors.extend(found);
        }
        if important {
            declaration.protect_color(name);
            style = style.merge(&declaration);
        }
        style.restore_important_colors();
    }
    style
}

pub(crate) fn property_importance(value: &str) -> (&str, bool) {
    match value.rsplit_once('!') {
        Some((value, annotation)) if annotation.trim().eq_ignore_ascii_case("important") => {
            (value.trim_end(), true)
        }
        _ => (value, false),
    }
}

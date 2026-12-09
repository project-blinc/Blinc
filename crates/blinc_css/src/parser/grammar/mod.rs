//! The CSS grammar: comments, declarations, rules, and the sheet driver.
//!
//! `parse_stylesheet_with_errors` is the entry point. It walks top-level
//! blocks, dispatches `@keyframes` to its own parser, and
//! turns everything else into rules. A rule that fails to parse is skipped
//! to its closing brace and recorded as an error, so the rest of the sheet
//! still loads.
//!
//! Custom properties are resolved here too: `:root` variables are collected
//! first, then `var()` references are substituted before values are parsed.

use std::collections::HashMap;

use nom::{
    IResult,
    branch::alt,
    bytes::complete::{tag, take_until, take_while1},
    character::complete::{char, multispace1},
    combinator::{opt, value},
    error::{ParseError as NomParseError, VerboseError, context},
    multi::many0,
    sequence::{delimited, preceded},
};

use crate::element_style::ElementStyle;
use crate::parser::*;

mod keyframes;
mod selector;

pub(crate) use keyframes::*;
pub(crate) use selector::*;

/// Parse whitespace and comments
pub(crate) fn ws<'a, E: NomParseError<&'a str>>(input: &'a str) -> IResult<&'a str, (), E> {
    value(
        (),
        many0(alt((
            value((), multispace1),
            value((), parse_comment),
            value((), parse_line_comment),
        ))),
    )(input)
}

/// Parse a block comment /* ... */
pub(crate) fn parse_comment<'a, E: NomParseError<&'a str>>(
    input: &'a str,
) -> IResult<&'a str, &'a str, E> {
    delimited(tag("/*"), take_until("*/"), tag("*/"))(input)
}

/// Parse a `//` line comment.
///
/// Not CSS, but `.blinc` `style { }` blocks are written in a file whose
/// every other comment is `//`, and authors write them here too.
/// Without this the `//` line parses as the start of a selector and
/// swallows the rule after it — silently, so the rule simply never
/// applies and nothing says why.
pub(crate) fn parse_line_comment<'a, E: NomParseError<&'a str>>(
    input: &'a str,
) -> IResult<&'a str, &'a str, E> {
    preceded(tag("//"), nom::bytes::complete::take_till(|c| c == '\n'))(input)
}

/// Parse an identifier (alphanumeric, hyphen, underscore)
pub(crate) fn identifier<'a, E: NomParseError<&'a str>>(
    input: &'a str,
) -> IResult<&'a str, &'a str, E> {
    take_while1(|c: char| c.is_alphanumeric() || c == '-' || c == '_')(input)
}

/// Parse a property name (including CSS custom properties like --var-name)
pub(crate) fn property_name(input: &str) -> ParseResult<&str> {
    context(
        "property name",
        take_while1(|c: char| c.is_alphanumeric() || c == '-' || c == '_'),
    )(input)
}

/// Parse a property value (everything until ; or })
pub(crate) fn property_value(input: &str) -> ParseResult<&str> {
    let (input, value) = context(
        "property value",
        take_while1(|c: char| c != ';' && c != '}'),
    )(input)?;
    Ok((input, value.trim()))
}

/// Parse a single property declaration: name: value;
pub(crate) fn property_declaration(input: &str) -> ParseResult<(&str, &str)> {
    let (input, _) = ws(input)?;
    let (input, name) = context("property name", property_name)(input)?;
    let (input, _) = ws(input)?;
    let (input, _) = context("colon after property name", char(':'))(input)?;
    let (input, _) = ws(input)?;
    let (input, value) = context("property value", property_value)(input)?;
    let (input, _) = ws(input)?;
    let (input, _) = opt(char(';'))(input)?;
    Ok((input, (name, value)))
}

/// Parse a rule block: { property: value; ... }
pub(crate) fn rule_block(input: &str) -> ParseResult<Vec<(&str, &str)>> {
    let (input, _) = ws::<VerboseError<&str>>(input)?;
    let (input, _) = context("opening brace", char('{'))(input)?;
    let (input, _) = ws::<VerboseError<&str>>(input)?;
    let (input, properties) = many0(property_declaration)(input)?;
    let (input, _) = ws::<VerboseError<&str>>(input)?;
    let (input, _) = context("closing brace", char('}'))(input)?;
    Ok((input, properties))
}

/// Parse a :root block for CSS variables
pub(crate) fn root_block(input: &str) -> ParseResult<Vec<(String, String)>> {
    let (input, _) = ws(input)?;
    let (input, _) = tag(":root")(input)?;
    let (input, _) = ws(input)?;
    let (input, _) = char('{')(input)?;
    let (input, _) = ws(input)?;

    // Parse variable declarations
    let (input, declarations) = many0(|i| {
        let (i, _) = ws(i)?;
        let (i, _) = tag("--")(i)?;
        let (i, name) = identifier(i)?;
        let (i, _) = ws(i)?;
        let (i, _) = char(':')(i)?;
        let (i, _) = ws(i)?;
        let (i, value) = property_value(i)?;
        let (i, _) = ws(i)?;
        let (i, _) = opt(char(';'))(i)?;
        Ok((i, (name.to_string(), value.to_string())))
    })(input)?;

    let (input, _) = ws(input)?;
    let (input, _) = char('}')(input)?;
    Ok((input, declarations))
}

/// The custom properties a `:root { .. }` block declares among others, as
/// `(name, value)` without the `--`.
fn root_custom_properties(input: &str) -> Vec<(String, String)> {
    let Some(open) = input.find('{') else {
        return Vec::new();
    };
    let Some(close) = input[open..].find('}') else {
        return Vec::new();
    };
    let mut body = input[open + 1..open + close].to_string();
    // Comments between declarations.
    while let Some(start) = body.find("/*") {
        let Some(end) = body[start..].find("*/") else {
            break;
        };
        body.replace_range(start..start + end + 2, "");
    }
    body.split(';')
        .filter_map(|decl| {
            let (name, value) = decl.trim().split_once(':')?;
            let name = name.trim().strip_prefix("--")?;
            Some((name.to_string(), value.trim().to_string()))
        })
        .collect()
}

/// Parse a complete rule: #id { ... } or #id:state { ... }
pub(crate) fn css_rule(input: &str) -> ParseResult<(String, ElementStyle)> {
    let (input, _) = ws(input)?;
    let (input, selector) = context("CSS rule selector", id_selector)(input)?;
    let (input, _) = ws(input)?;
    let (input, properties) = context("CSS rule block", rule_block)(input)?;

    let mut style = ElementStyle::new();
    for (name, value) in properties {
        let (value, important) = property_importance(value);
        apply_property(&mut style, name, value);
        if important {
            style.protect_color(name);
        }
        style.restore_important_colors();
    }

    // Use the selector key (id or id:state)
    Ok((input, (selector.key(), style)))
}

/// Parse an entire stylesheet
#[allow(dead_code)]
pub(crate) fn parse_stylesheet(input: &str) -> ParseResult<Vec<(String, ElementStyle)>> {
    let (input, _) = ws(input)?;
    let (input, rules) = many0(css_rule)(input)?;
    let (input, _) = ws(input)?;
    Ok((input, rules))
}

pub(crate) struct ParsedStylesheet {
    pub(crate) rules: Vec<(String, ElementStyle)>,
    pub(crate) complex_rules: Vec<(ComplexSelector, ElementStyle)>,
    pub(crate) variables: HashMap<String, String>,
    pub(crate) keyframes: Vec<CssKeyframes>,
    /// The `@media` blocks, in source order. Their rules are not in `rules` or `complex_rules`.
    pub(crate) media: Vec<ParsedMedia>,
}

/// One `@media` block.
pub(crate) struct ParsedMedia {
    pub(crate) query: MediaQueryList,
    /// How many simple and complex rules of the sheet were written before the block, which
    /// places it among them.
    pub(crate) rules_before: usize,
    pub(crate) complex_before: usize,
    /// The `:root` variables the block sets. While it matches they replace the sheet's own.
    pub(crate) variables: HashMap<String, String>,
    pub(crate) rules: Vec<(String, ElementStyle)>,
    pub(crate) complex_rules: Vec<(ComplexSelector, ElementStyle)>,
    pub(crate) keyframes: Vec<CssKeyframes>,
}

/// Parse an entire stylesheet with error collection
///
/// `overlay` holds variables that replace the ones the sheet sets, as a matching `@media` block does.
pub(crate) fn parse_stylesheet_with_errors<'a>(
    css: &'a str,
    errors: &mut Vec<ParseError>,
    variables: &HashMap<String, String>,
    overlay: &HashMap<String, String>,
) -> ParseResult<'a, ParsedStylesheet> {
    if let Some(message) = block_boundary_error(css) {
        let (line, column, _) = calculate_position(css, &css[css.len()..]);
        errors.push(ParseError::new(Severity::Error, message, line, column));
    }
    let mut globals = variables.clone();
    collect_root_variables(css, &mut globals);
    globals.extend(
        overlay
            .iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    parse_stylesheet_resolved(css, errors, &globals)
}

fn block_boundary_error(css: &str) -> Option<&'static str> {
    let bytes = css.as_bytes();
    let (mut i, mut depth, mut parens, mut quote, mut comment) = (0, 0_usize, 0_usize, None, false);
    while i < bytes.len() {
        let byte = bytes[i];
        if comment {
            if byte == b'*' && bytes.get(i + 1) == Some(&b'/') {
                comment = false;
                i += 1;
            }
        } else if let Some(mark) = quote {
            if byte == b'\\' {
                i += 1;
            } else if byte == mark {
                quote = None;
            }
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
            comment = true;
            i += 1;
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'/') && parens == 0 {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if byte == b'\'' || byte == b'"' {
            quote = Some(byte);
        } else if byte == b'\\' {
            i += 1;
        } else if byte == b'(' {
            parens += 1;
        } else if byte == b')' {
            parens = parens.saturating_sub(1);
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            if depth == 0 {
                return Some("Unexpected closing brace");
            }
            depth -= 1;
        }
        i += 1;
    }
    if comment {
        Some("Unterminated comment")
    } else if quote.is_some() {
        Some("Unterminated string")
    } else if depth > 0 {
        Some("Expected closing brace")
    } else {
        None
    }
}

// Root variables apply to earlier rules and to rules inside component layers.
fn collect_root_variables(mut css: &str, variables: &mut HashMap<String, String>) {
    loop {
        css = css.trim_start();
        if let Some(comment) = css.strip_prefix("//") {
            let Some(end) = comment.find('\n') else {
                return;
            };
            css = &comment[end + 1..];
            continue;
        }
        if let Some(comment) = css.strip_prefix("/*") {
            let Some(end) = comment.find("*/") else {
                return;
            };
            css = &comment[end + 2..];
            continue;
        }
        if css.starts_with("@layer")
            && let Some((inner, rest)) = layer_block(css)
        {
            collect_root_variables(inner, variables);
            css = rest;
            continue;
        }
        if css.starts_with(":root") {
            variables.extend(
                root_block(css)
                    .map(|(_, values)| values)
                    .unwrap_or_else(|_| root_custom_properties(css)),
            );
        }
        let Some(next) = skip_failed_rule(css) else {
            return;
        };
        css = &css[next..];
    }
}

fn parse_stylesheet_resolved<'a>(
    css: &'a str,
    errors: &mut Vec<ParseError>,
    variables: &HashMap<String, String>,
) -> ParseResult<'a, ParsedStylesheet> {
    let (input, _) = ws(css)?;

    // Parse blocks one at a time to collect errors
    let mut rules = Vec::new();
    let mut complex_rules = Vec::new();
    let mut parsed_variables = variables.clone();
    let mut parsed_keyframes = Vec::new();
    let mut parsed_media = Vec::new();
    let mut remaining = input;

    loop {
        let trimmed = remaining.trim_start();
        if trimmed.is_empty() {
            break;
        }

        // Skip CSS comments at the top level
        if trimmed.starts_with("/*") {
            if let Some(end) = trimmed.find("*/") {
                remaining = &trimmed[end + 2..];
                continue;
            } else {
                break; // Unterminated comment
            }
        }

        // Try to parse a :root block first
        if trimmed.starts_with(":root") {
            match root_block(trimmed) {
                Ok((rest, vars)) => {
                    for (name, value) in vars {
                        parsed_variables.insert(name, value);
                    }
                    remaining = rest;
                    continue;
                }
                Err(_) => {
                    // Ordinary properties beside the variables: keep the
                    // variables, and parse the block as a rule for the rest.
                    for (name, value) in root_custom_properties(trimmed) {
                        parsed_variables.insert(name, value);
                    }
                }
            }
        }

        // `@layer name { ... }`: the rules inside are a component's own and
        // sit below every unlayered rule, whatever their specificity.
        if trimmed.starts_with("@layer")
            && let Some((inner, rest)) = layer_block(trimmed)
        {
            if let Ok((_, mut layered)) = parse_stylesheet_resolved(inner, errors, variables) {
                let offset = rules.len() + complex_rules.len();
                for (_, style) in &mut layered.complex_rules {
                    style.mark_component();
                    style.offset_important_order(offset);
                }
                for (_, style) in &mut layered.rules {
                    style.mark_important_component();
                    style.offset_important_order(offset);
                }
                // A block in a layer sits where it was written, with its rules in the layer.
                for block in &mut layered.media {
                    for (_, style) in &mut block.complex_rules {
                        style.mark_component();
                        style.offset_important_order(offset);
                    }
                    for (_, style) in &mut block.rules {
                        style.mark_important_component();
                        style.offset_important_order(offset);
                    }
                    block.rules_before += rules.len();
                    block.complex_before += complex_rules.len();
                }
                parsed_media.append(&mut layered.media);
                rules.extend(layered.rules);
                complex_rules.extend(layered.complex_rules);
                parsed_variables.extend(layered.variables);
                parsed_keyframes.extend(layered.keyframes);
            }
            remaining = rest;
            continue;
        }

        // `@media <query> { ... }`: the rules inside apply while the query matches.
        if let Some((prelude, inner, rest)) = media_block(trimmed) {
            let (line, column, _) = calculate_position(css, trimmed);
            match MediaQueryList::parse(prelude) {
                Ok(query) => {
                    // The block's own variables apply to its rules, and to the sheet while it
                    // matches.
                    let mut overlay = HashMap::new();
                    collect_root_variables(inner, &mut overlay);
                    let mut inside = variables.clone();
                    inside.extend(overlay.iter().map(|(n, v)| (n.clone(), v.clone())));
                    if let Ok((_, block)) = parse_stylesheet_resolved(inner, errors, &inside) {
                        push_block(
                            &mut parsed_media,
                            query,
                            (rules.len(), complex_rules.len()),
                            overlay,
                            block,
                        );
                    }
                }
                Err(e) => errors.push(ParseError::new(
                    Severity::Warning,
                    format!("`@media` block skipped: {e}"),
                    line,
                    column,
                )),
            }
            remaining = rest;
            continue;
        }

        // Try to parse @keyframes block
        if trimmed.starts_with("@keyframes") {
            match keyframes_block(trimmed, errors, variables) {
                Ok((rest, keyframes)) => {
                    parsed_keyframes.push(keyframes);
                    remaining = rest;
                    continue;
                }
                Err(_) => {
                    // Not a valid @keyframes block, try as a rule
                }
            }
        }

        // Try to parse a rule (complex selector or simple #id selector)
        // Supports comma-separated selector lists: #a, #b { ... }
        let parsed = css_rule_complex_or_simple(css, errors, variables)(trimmed);
        match parsed {
            Ok((rest, parsed_rules)) => {
                for rule in parsed_rules {
                    match rule {
                        ParsedRule::Simple(key, mut style) => {
                            style.important_order(rules.len() + complex_rules.len());
                            rules.push((key, style));
                        }
                        ParsedRule::Complex(selector, mut style) => {
                            style.important_order(rules.len() + complex_rules.len());
                            complex_rules.push((selector, style))
                        }
                    }
                }
                remaining = rest;
            }
            Err(nom::Err::Error(_)) | Err(nom::Err::Failure(_)) => {
                // Rule failed to parse — skip past its `{ ... }` block
                // (or to the next `;` for at-rule-style declarations) and
                // continue with the next rule instead of breaking. Before
                // this recovery a single bad selector (e.g. an unknown
                // pseudo whose parser leaked `(...)` into rule_block's
                // expected `{`) silently dropped EVERY subsequent rule
                // in the stylesheet.
                {
                    let selector = trimmed.split('{').next().unwrap_or(trimmed).trim();
                    let (line, column, _) = calculate_position(css, trimmed);
                    errors.push(ParseError::new(
                        Severity::Warning,
                        format!("Rule skipped: unsupported selector `{selector}`"),
                        line,
                        column,
                    ));
                }
                if let Some(skip) = skip_failed_rule(trimmed) {
                    // `trimmed` may sit at a different offset than
                    // `remaining` (we trimmed leading whitespace earlier
                    // in the loop). Recompute the corresponding offset
                    // in `remaining` by finding the trimmed slice's
                    // start position via pointer arithmetic.
                    let trim_offset = trimmed.as_ptr() as usize - remaining.as_ptr() as usize;
                    let skip_offset = trim_offset + skip;
                    if skip_offset < remaining.len() {
                        remaining = &remaining[skip_offset..];
                        continue;
                    }
                    break;
                }
                // No recovery point found — bail.
                break;
            }
            Err(nom::Err::Incomplete(_)) => {
                break;
            }
        }
    }

    let (input, _) = ws(remaining)?;
    Ok((
        input,
        ParsedStylesheet {
            rules,
            complex_rules,
            variables: parsed_variables,
            keyframes: parsed_keyframes,
            media: parsed_media,
        },
    ))
}

/// Adds a block and the blocks written inside it to `media`. A block inside a block matches
/// while both queries do, so the blocks are cut where a nested one starts and each cut is a
/// block of its own, in the order they were written. `before` is how many rules of the sheet
/// the block follows. The first cut with anything in it takes the variables and keyframes.
fn push_block(
    media: &mut Vec<ParsedMedia>,
    query: MediaQueryList,
    before: (usize, usize),
    variables: HashMap<String, String>,
    block: ParsedStylesheet,
) {
    let ParsedStylesheet {
        mut rules,
        mut complex_rules,
        keyframes,
        media: nested,
        ..
    } = block;
    let total = (rules.len(), complex_rules.len());
    let mut carried = Some((variables, keyframes));
    let mut cut_at = (0, 0);
    let mut cut = |media: &mut Vec<ParsedMedia>, to: (usize, usize)| {
        let piece_rules: Vec<_> = rules.drain(..to.0 - cut_at.0).collect();
        let piece_complex: Vec<_> = complex_rules.drain(..to.1 - cut_at.1).collect();
        cut_at = to;
        let has_content = |carried: &Option<(HashMap<String, String>, Vec<CssKeyframes>)>| {
            carried
                .as_ref()
                .is_some_and(|(vars, frames)| !vars.is_empty() || !frames.is_empty())
        };
        if piece_rules.is_empty() && piece_complex.is_empty() && !has_content(&carried) {
            return;
        }
        let (variables, keyframes) = carried.take().unwrap_or_default();
        media.push(ParsedMedia {
            query: query.clone(),
            rules_before: before.0,
            complex_before: before.1,
            variables,
            rules: piece_rules,
            complex_rules: piece_complex,
            keyframes,
        });
    };
    for inner in nested {
        cut(media, (inner.rules_before, inner.complex_before));
        media.push(ParsedMedia {
            query: inner.query.inside(&query),
            rules_before: before.0,
            complex_before: before.1,
            ..inner
        });
    }
    cut(media, total);
}

/// Splits `@media <query> { body } rest` into `(query, body, rest)`. `None` if the input does
/// not start with `@media`, or the braces do not balance.
fn media_block(input: &str) -> Option<(&str, &str, &str)> {
    let after = input.strip_prefix("@media")?;
    if !after.starts_with(|c: char| c.is_whitespace() || c == '(') {
        return None;
    }
    let open = after.find('{')?;
    if after[..open].contains(';') {
        return None;
    }
    let mut depth = 0usize;
    for (i, ch) in after[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let close = open + i;
                    return Some((
                        after[..open].trim(),
                        &after[open + 1..close],
                        &after[close + 1..],
                    ));
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits `@layer name { body } rest` into `(body, rest)`. A block-less
/// `@layer a, b;` ordering statement yields an empty body, since layers
/// here are a single level. `None` if the braces do not balance.
fn layer_block(input: &str) -> Option<(&str, &str)> {
    let open = input.find('{');
    let semi = input.find(';');
    if let Some(semi) = semi
        && open.is_none_or(|open| semi < open)
    {
        return Some(("", &input[semi + 1..]));
    }
    let open = open?;
    let mut depth = 0usize;
    for (i, ch) in input[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let close = open + i;
                    return Some((&input[open + 1..close], &input[close + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// Recovery helper for the stylesheet loop: when a rule fails to
/// parse, find the byte offset where the NEXT rule probably starts
/// so we can skip the bad block and keep parsing instead of breaking
/// the entire stylesheet at the first failure.
///
/// Strategy:
///   1. Scan for the matching `}` of the current rule's body, tracking
///      paren nesting so `}` inside `:has(...)` or attribute selectors
///      doesn't get mistaken for the rule terminator. Return one past
///      the closing brace.
///   2. If no `{` appears at all (the failure was inside the selector
///      with no following block), advance past the next `;` or whole
///      input to skip the malformed fragment.
pub(crate) fn skip_failed_rule(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut paren_depth: i32 = 0;
    let mut brace_depth: i32 = 0;
    let mut saw_brace = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => paren_depth += 1,
            b')' => paren_depth = (paren_depth - 1).max(0),
            b'{' if paren_depth == 0 => {
                brace_depth += 1;
                saw_brace = true;
            }
            b'}' if paren_depth == 0 => {
                brace_depth -= 1;
                if saw_brace && brace_depth <= 0 {
                    return Some(i + 1);
                }
            }
            b';' if paren_depth == 0 && !saw_brace => {
                return Some(i + 1);
            }
            _ => {}
        }
    }
    if input.is_empty() {
        None
    } else {
        Some(input.len())
    }
}

/// Result of parsing a CSS rule — either a simple #id rule or a complex selector rule
pub(crate) enum ParsedRule {
    /// Simple rule: key is "id" or "id:state"
    Simple(String, ElementStyle),
    /// Complex rule with a full selector chain
    Complex(ComplexSelector, ElementStyle),
}

/// Parse a CSS rule with either a complex or simple selector.
/// Supports comma-separated selector lists: `#a, .b, div > span { ... }`
pub(crate) fn css_rule_complex_or_simple<'a, 'b>(
    original_css: &'a str,
    errors: &'b mut Vec<ParseError>,
    variables: &'b HashMap<String, String>,
) -> impl FnMut(&'a str) -> ParseResult<'a, Vec<ParsedRule>> + 'b
where
    'a: 'b,
{
    move |input: &'a str| {
        let (input, _) = ws(input)?;

        // Parse first selector
        let (mut remaining, first_selector) =
            context("CSS rule selector", parse_complex_selector)(input)?;
        let (trimmed, _) = ws(remaining)?;
        remaining = trimmed;

        let mut selectors = vec![first_selector];

        // Parse additional comma-separated selectors
        while remaining.starts_with(',') {
            let after_comma = &remaining[1..];
            let (trimmed, _) = ws(after_comma)?;
            match parse_complex_selector(trimmed) {
                Ok((rest, selector)) => {
                    selectors.push(selector);
                    let (trimmed, _) = ws(rest)?;
                    remaining = trimmed;
                }
                Err(_) => break,
            }
        }

        // Parse the rule block (shared by all selectors)
        let (input, properties) = context("CSS rule block", rule_block)(remaining)?;

        // The custom properties of a `:root` rule are variables, collected before the rules
        // are parsed, so the rule has no declaration to apply for them.
        let root_only = selectors.iter().all(|selector| {
            matches!(
                selector.segments.as_slice(),
                [(compound, _)]
                    if matches!(
                        compound.parts.as_slice(),
                        [SelectorPart::PseudoClass(StructuralPseudo::Root)]
                    )
            )
        });

        let mut style = ElementStyle::new();
        for (name, value) in properties {
            if root_only && name.starts_with("--") {
                continue;
            }
            let (value, important) = property_importance(value);
            if important
                && !matches!(
                    name,
                    "background" | "background-color" | "color" | "border-color"
                )
            {
                let (line, column, _) = calculate_position(original_css, input);
                errors.push(ParseError::new(Severity::Error,
                    format!("!important is supported on background, color and border-color; not `{name}`"), line, column));
                continue;
            }
            let resolved_value = resolve_var_references(value, variables);
            let mut declaration = ElementStyle::new();
            let target = if important {
                &mut declaration
            } else {
                &mut style
            };
            apply_property_with_errors(target, name, &resolved_value, original_css, input, errors);
            if important {
                declaration.protect_color(name);
                style = style.merge(&declaration);
            }
            style.restore_important_colors();
        }

        // Create a rule for each selector in the comma-separated list
        let mut rules = Vec::with_capacity(selectors.len());
        for selector in selectors {
            let mut style = style.clone();
            style.important_selector(selector.specificity());
            let rule = if selector.is_simple() {
                let compound = &selector.segments[0].0;
                if let Some(simple_key) = try_as_simple_selector(compound) {
                    // A pointer or focus state rule is kept as a simple rule, for the state table
                    // and its animations, and also as a complex rule, which orders it against
                    // the other rules by specificity and position.
                    if compound
                        .parts
                        .iter()
                        .any(|part| matches!(part, SelectorPart::State(_)))
                    {
                        rules.push(ParsedRule::Complex(selector.clone(), style.clone()));
                    }
                    ParsedRule::Simple(simple_key, style.clone())
                } else {
                    ParsedRule::Complex(selector, style.clone())
                }
            } else {
                ParsedRule::Complex(selector, style.clone())
            };
            rules.push(rule);
        }

        Ok((input, rules))
    }
}

fn property_importance(value: &str) -> (&str, bool) {
    match value.rsplit_once('!') {
        Some((value, annotation)) if annotation.trim().eq_ignore_ascii_case("important") => {
            (value.trim_end(), true)
        }
        _ => (value, false),
    }
}

/// Try to convert a compound selector to a simple "id" or "id:state" key.
/// Returns Some(key) if the compound is just #id or #id:state, None otherwise.
pub(crate) fn try_as_simple_selector(compound: &CompoundSelector) -> Option<String> {
    let mut id = None;
    let mut state = None;
    let mut pseudo_element = None;

    for part in &compound.parts {
        match part {
            SelectorPart::Id(i) => {
                if id.is_some() {
                    return None; // Multiple IDs
                }
                id = Some(i.as_str());
            }
            SelectorPart::State(s) => {
                if state.is_some() {
                    return None; // Multiple states
                }
                // `:checked`, `:disabled` and `:indeterminate` are attributes of the element: the
                // complex-selector rules match them, order them by specificity against the
                // widgets' own rules, and follow them as they change.
                if !s.is_pointer_driven() {
                    return None;
                }
                state = Some(s);
            }
            SelectorPart::PseudoElement(name) => {
                if pseudo_element.is_some() {
                    return None; // Multiple pseudo-elements
                }
                pseudo_element = Some(name.as_str());
            }
            // If there are type selectors, classes, structural pseudos, universal, :not(), :is(), or :has(), it's not simple
            SelectorPart::Type(_)
            | SelectorPart::Class(_)
            | SelectorPart::PseudoClass(_)
            | SelectorPart::Universal
            | SelectorPart::Attribute { .. }
            | SelectorPart::Not(_)
            | SelectorPart::Is(_)
            | SelectorPart::Has(_) => return None,
        }
    }

    let id = id?; // Must have an ID to be a simple selector

    // Can't have both state and pseudo-element
    if state.is_some() && pseudo_element.is_some() {
        return None;
    }

    if let Some(pe) = pseudo_element {
        Some(format!("{}::{}", id, pe))
    } else {
        match state {
            Some(s) => Some(format!("{}:{}", id, s)),
            None => Some(id.to_string()),
        }
    }
}

/// Resolve var(--name) references in a value string
pub(crate) fn resolve_var_references(value: &str, variables: &HashMap<String, String>) -> String {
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
                let resolved = if let Some(comma_pos) = var_content.find(',') {
                    let var_name = var_content[..comma_pos].trim();
                    let fallback = var_content[comma_pos + 1..].trim();

                    if let Some(name) = var_name.strip_prefix("--") {
                        variables
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| fallback.to_string())
                    } else {
                        fallback.to_string()
                    }
                } else {
                    let var_name = var_content.trim();
                    if let Some(name) = var_name.strip_prefix("--") {
                        variables.get(name).cloned().unwrap_or_default()
                    } else {
                        String::new()
                    }
                };

                result = result.replace(full_var, &resolved);
            } else {
                // Malformed var(), break to avoid infinite loop
                break;
            }
        }
    }

    result
}

// ============================================================================
// Property Application
// ============================================================================

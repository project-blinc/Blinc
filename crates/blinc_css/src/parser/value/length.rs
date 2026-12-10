//! Lengths, times, dimensions, and `calc()`.
//!
//! Covers the scalar value grammars: pixel and percentage lengths, angles,
//! durations, spacing shorthands, and the `calc()` entry point that defers
//! evaluation to the calc engine when a value contains `env()`.

use nom::{
    IResult,
    branch::alt,
    bytes::complete::{tag, tag_no_case},
    combinator::opt,
    error::ParseError as NomParseError,
    number::complete::float,
};

use crate::element_style::SpacingRect;
use crate::parser::*;
use crate::units::Length;

/// Parse a CSS length value with unit suffix and return as Length enum
///
/// Supports:
/// - `px` - pixels (e.g., "16px")
/// - `sp` - spacing units, 4px grid (e.g., "4sp" = 16px)
/// - `%` - percentage (e.g., "50%")
/// - `vw`, `vh` - a share of the window, fixed in pixels now (e.g., "2vw"); `None` with no window
/// - unitless - treated as pixels for backwards compatibility
pub(crate) fn parse_css_length(input: &str) -> Option<Length> {
    let input = input.trim();

    if let Some(px) = viewport_length_px(input) {
        return Some(Length::Px(px));
    }

    // Try percentage first
    if let Some(pct_str) = input.strip_suffix('%') {
        return pct_str.trim().parse::<f32>().ok().map(Length::Pct);
    }

    // Try spacing units (4px grid)
    if let Some(sp_str) = input.strip_suffix("sp") {
        return sp_str.trim().parse::<f32>().ok().map(Length::Sp);
    }

    // Try pixels (explicit or implicit)
    let num_str = input.strip_suffix("px").unwrap_or(input).trim();
    num_str.parse::<f32>().ok().map(Length::Px)
}

/// Parse a length value with optional px/sp suffix using nom
pub(crate) fn parse_length<'a, E: NomParseError<&'a str>>(
    input: &'a str,
) -> IResult<&'a str, Length, E> {
    let (input, value) = float(input)?;
    // Try to match a unit suffix
    let (input, unit) = opt(alt((tag_no_case("px"), tag_no_case("sp"), tag("%"))))(input)?;

    let length = match unit {
        Some("sp") | Some("SP") => Length::Sp(value),
        Some("%") => Length::Pct(value),
        _ => Length::Px(value), // px or unitless
    };

    Ok((input, length))
}

/// Parse a length value from a string slice, returning pixels (f32)
///
/// This is a convenience wrapper that converts Length to pixels for
/// properties that need raw pixel values (like shadow offsets).
pub(crate) fn parse_length_value(input: &str) -> Option<f32> {
    if is_math_expression(input) {
        return parse_css_px(input);
    }
    parse_css_length(input).map(|len| len.to_px())
}

/// Parse opacity value
pub(crate) fn parse_opacity<'a, E: NomParseError<&'a str>>(
    input: &'a str,
) -> IResult<&'a str, f32, E> {
    let (input, _) = ws(input)?;
    float(input)
}

/// Parse a time value (e.g., "300ms", "0.5s", "1s")
pub(crate) fn parse_time_value(input: &str) -> Option<u32> {
    let input = input.trim();

    // Try milliseconds
    if let Some(ms_str) = input.strip_suffix("ms") {
        return ms_str.trim().parse::<f32>().ok().map(|ms| ms as u32);
    }

    // Try seconds
    if let Some(s_str) = input.strip_suffix('s') {
        return s_str
            .trim()
            .parse::<f32>()
            .ok()
            .map(|s| (s * 1000.0) as u32);
    }

    // Try plain number (assume milliseconds)
    input.parse::<f32>().ok().map(|ms| ms as u32)
}

/// Parse a CSS length value in pixels (e.g. "100px", "50", "10.5px")
pub(crate) fn parse_css_px(input: &str) -> Option<f32> {
    let trimmed = input.trim();

    // Support calc() expressions — evaluate static calcs immediately
    if is_math_expression(trimmed) {
        if let Some(expr) = crate::calc::parse_calc(trimmed) {
            // A percentage needs a parent size, which a length in pixels does not have.
            if expr.has_percentage() {
                return None;
            }
            let ctx = viewport_calc_context();
            if expr.uses_viewport_units() && !viewport_is_set(&ctx) {
                return None;
            }
            // A calc over viewport units is only "dynamic" for want of a
            // viewport; with one in hand it evaluates like any other.
            if !expr.is_dynamic() || ctx.viewport_height > 0.0 {
                return Some(expr.eval(&ctx));
            }
        }
        return None;
    }

    if let Some(px_str) = trimmed.strip_suffix("px") {
        return px_str.trim().parse::<f32>().ok();
    }

    if let Some(px) = viewport_length_px(trimmed) {
        return Some(px);
    }

    // Unitless number = px
    trimmed.parse::<f32>().ok()
}

/// A bare `vw` or `vh` length in pixels, against the window as it is now. `None` when the
/// text is not one, and when no window size is set, because a share of nothing has no value.
fn viewport_length_px(input: &str) -> Option<f32> {
    for suffix in ["vh", "vw"] {
        if let Some(num) = input.strip_suffix(suffix) {
            let value = num.trim().parse::<f32>().ok()?;
            let ctx = viewport_calc_context();
            if !viewport_is_set(&ctx) {
                return None;
            }
            let unit = crate::calc::CalcUnit::parse(suffix)?;
            return Some(unit.to_pixels(value, &ctx));
        }
    }
    None
}

/// Whether the context holds a window size. Without one, a viewport unit has no value.
fn viewport_is_set(ctx: &crate::calc::CalcContext) -> bool {
    ctx.viewport_width > 0.0 && ctx.viewport_height > 0.0
}

/// `CalcContext` seeded with the live viewport, so viewport-relative
/// units resolve. Falls back to the default (zero viewport) before the
/// window exists.
pub(crate) fn viewport_calc_context() -> crate::calc::CalcContext {
    let mut ctx = crate::calc::CalcContext::default();
    if blinc_core::context_state::BlincContextState::is_initialized() {
        let (w, h) = blinc_core::context_state::BlincContextState::get().viewport_size();
        if w > 0.0 && h > 0.0 {
            ctx.viewport_width = w;
            ctx.viewport_height = h;
        }
    }
    ctx
}

/// Parse a CSS `object-position` value into [x, y] in 0.0-1.0 range.
///
/// Supports keywords (`left`, `center`, `right`, `top`, `bottom`),
/// percentages (`25%`), and two-value combinations (`left top`, `50% 25%`).
pub(crate) fn parse_object_position(input: &str) -> Option<[f32; 2]> {
    let trimmed = input.trim();

    // Helper: parse a single keyword or percentage to a 0.0-1.0 value
    fn keyword_or_pct(s: &str) -> Option<f32> {
        match s {
            "left" | "top" => Some(0.0),
            "center" => Some(0.5),
            "right" | "bottom" => Some(1.0),
            _ => {
                if let Some(pct_str) = s.strip_suffix('%') {
                    pct_str.trim().parse::<f32>().ok().map(|v| v / 100.0)
                } else {
                    None
                }
            }
        }
    }

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    match parts.len() {
        1 => {
            // Single value: applied to x, y defaults to 50%
            let v = keyword_or_pct(parts[0])?;
            // Keywords top/bottom are y-axis → put in y, x = 50%
            match parts[0] {
                "top" | "bottom" => Some([0.5, v]),
                _ => Some([v, 0.5]),
            }
        }
        2 => {
            let x = keyword_or_pct(parts[0])?;
            let y = keyword_or_pct(parts[1])?;
            Some([x, y])
        }
        _ => None,
    }
}

/// Whether a value is a math expression: a `calc()`, or one of the math functions that CSS lets
/// stand alone as a value.
pub(crate) fn is_math_expression(value: &str) -> bool {
    let value = value.trim_start();
    ["calc(", "min(", "max(", "clamp("]
        .iter()
        .any(|function| value.starts_with(function))
}

/// Parse a CSS dimension value: `Npx`, `N%`, `auto`, `fit-content`, `max-content`, or `calc(...)`
pub(crate) fn parse_css_dimension(input: &str) -> Option<crate::element_style::StyleDimension> {
    use crate::element_style::StyleDimension;
    let trimmed = input.trim();

    // A calc() is a length, or a size that depends on the parent when it holds a percentage, or
    // on the window when it holds a viewport unit.
    if is_math_expression(trimmed) {
        let expr = crate::calc::parse_calc(trimmed)?;
        if expr.is_dynamic() || !expr.percentage_use_is_valid() {
            return None;
        }
        let ctx = crate::calc::CalcContext::default();
        if expr.uses_viewport_units() {
            return Some(viewport_dimension(expr, &ctx));
        }
        return Some(match expr.linear_in_percent(&ctx) {
            Some((0.0, px)) => StyleDimension::Length(px),
            Some((percent, px)) => {
                StyleDimension::Calc(crate::element_style::PercentCalc::linear(percent, px))
            }
            // A percentage under `min`, `max` or `clamp` has to wait for the parent size.
            None => StyleDimension::Calc(crate::element_style::PercentCalc::Expr(
                crate::element_style::PercentExpr::intern(expr, &ctx),
            )),
        });
    }

    if let Some(expr) = bare_viewport_length(trimmed) {
        return Some(viewport_dimension(
            expr,
            &crate::calc::CalcContext::default(),
        ));
    }

    match trimmed.to_lowercase().as_str() {
        "auto" | "fit-content" | "max-content" => Some(StyleDimension::Auto),
        _ => {
            if let Some(pct_str) = trimmed.strip_suffix('%') {
                let pct = pct_str.trim().parse::<f32>().ok()?;
                Some(StyleDimension::Percent(pct / 100.0))
            } else {
                parse_css_px(trimmed).map(StyleDimension::Length)
            }
        }
    }
}

/// A size that follows the window: the layout step gives it the window size.
fn viewport_dimension(
    expr: crate::calc::CalcExpr,
    ctx: &crate::calc::CalcContext,
) -> crate::element_style::StyleDimension {
    use crate::element_style::{PercentCalc, PercentExpr, StyleDimension};

    StyleDimension::Calc(PercentCalc::Expr(PercentExpr::intern(expr, ctx)))
}

/// `50vw` or `10vh` as an expression.
fn bare_viewport_length(input: &str) -> Option<crate::calc::CalcExpr> {
    ["vh", "vw"].into_iter().find_map(|suffix| {
        let value = input.strip_suffix(suffix)?.trim().parse::<f32>().ok()?;
        let unit = crate::calc::CalcUnit::parse(suffix)?;
        Some(crate::calc::CalcExpr::Dimension(value, unit))
    })
}

/// Parse one side of padding, margin or an inset, or a gap: a length, a percentage, or a `calc()`
/// that may hold a percentage. `auto` is not one.
pub(crate) fn parse_css_side(input: &str) -> Option<crate::element_style::SideLength> {
    use crate::element_style::{SideLength, StyleDimension};

    match parse_css_dimension(input)? {
        StyleDimension::Length(px) => Some(SideLength::Px(px)),
        StyleDimension::Percent(share) => Some(SideLength::percent(share)),
        StyleDimension::Calc(calc) => Some(SideLength::Calc(calc)),
        StyleDimension::Auto => None,
    }
}

/// Parse a CSS spacing value (uniform or per-side)
/// Supports: "10px", "10px 20px" (vert horiz), "10px 20px 30px 40px" (top right bottom left)
/// A value can be a `calc(...)`, which holds spaces and stays one value.
pub(crate) fn parse_css_spacing(input: &str) -> Option<SpacingRect> {
    let parts = crate::parser::util::split_whitespace_respecting_parens(input);
    match parts.as_slice() {
        [all] => {
            let all = parse_css_side(all)?;
            Some(SpacingRect::of(all, all, all, all))
        }
        [vert, horiz] => {
            let (vert, horiz) = (parse_css_side(vert)?, parse_css_side(horiz)?);
            Some(SpacingRect::of(vert, horiz, vert, horiz))
        }
        [top, horiz, bottom] => {
            let horiz = parse_css_side(horiz)?;
            Some(SpacingRect::of(
                parse_css_side(top)?,
                horiz,
                parse_css_side(bottom)?,
                horiz,
            ))
        }
        [top, right, bottom, left] => Some(SpacingRect::of(
            parse_css_side(top)?,
            parse_css_side(right)?,
            parse_css_side(bottom)?,
            parse_css_side(left)?,
        )),
        _ => None,
    }
}

// ============================================================================
// Color Parsing
// ============================================================================

/// Parse angle value (e.g., "45deg", "0.5turn", "100grad")
/// Result of attempting to parse a CSS value as a calc() expression.
pub(crate) enum CalcParseResult {
    /// Contains env() — needs per-frame evaluation
    Dynamic(crate::calc::CalcExpr),
    /// Pure calc() with no env() — evaluate once to a fixed value
    Static(f32),
    /// Not a calc expression — fall through to normal parsing
    NotCalc,
}

/// Try to parse a CSS property value as a calc() expression.
/// Returns Dynamic if it contains env() references (needs per-frame eval),
/// Static if it's a pure calc, or NotCalc to fall through.
pub(crate) fn try_parse_calc(value: &str) -> CalcParseResult {
    let v = value.trim();
    if (is_math_expression(v) || v.contains("env("))
        && let Some(expr) = crate::calc::parse_calc(v)
    {
        if expr.is_dynamic() {
            return CalcParseResult::Dynamic(expr);
        } else if !expr.has_percentage() {
            let ctx = viewport_calc_context();
            if !expr.uses_viewport_units() || viewport_is_set(&ctx) {
                return CalcParseResult::Static(expr.eval(&ctx));
            }
        }
        // A percentage needs a parent size that these properties do not have, and a viewport
        // unit needs a window size that may not exist yet. The value falls through to the
        // normal parse, which does not take a calc() and rejects it.
    }
    CalcParseResult::NotCalc
}

pub(crate) fn parse_angle_value(input: &str) -> Option<f32> {
    let input = input.trim();

    if let Some(deg_str) = input.strip_suffix("deg") {
        return deg_str.trim().parse::<f32>().ok();
    }

    if let Some(turn_str) = input.strip_suffix("turn") {
        return turn_str.trim().parse::<f32>().ok().map(|t| t * 360.0);
    }

    if let Some(rad_str) = input.strip_suffix("rad") {
        return rad_str
            .trim()
            .parse::<f32>()
            .ok()
            .map(|r| r * 180.0 / std::f32::consts::PI);
    }

    if let Some(grad_str) = input.strip_suffix("grad") {
        return grad_str.trim().parse::<f32>().ok().map(|g| g * 0.9);
    }

    // Try parsing as plain number (assumed degrees)
    input.parse::<f32>().ok()
}

/// `inherit`, `currentColor` and `unset` on an inherited property mean what
/// leaving it unset already does, so they are accepted and write nothing.
pub(crate) fn is_inherit_keyword(value: &str) -> bool {
    let v = value.trim();
    v.eq_ignore_ascii_case("inherit")
        || v.eq_ignore_ascii_case("currentcolor")
        || v.eq_ignore_ascii_case("unset")
}

/// A `letter-spacing` or `word-spacing`: `normal`, or a length. `em` is taken
/// against the rule's own font size when it was declared before this property,
/// else against 14px, which differs from the true size by well under a pixel
/// at the tracking values themes use.
pub(crate) fn parse_text_spacing(value: &str, font_size: Option<f32>) -> Option<f32> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("normal") {
        return Some(0.0);
    }
    if let Some(em) = v.strip_suffix("em").filter(|_| !v.ends_with("rem")) {
        return em
            .trim()
            .parse::<f32>()
            .ok()
            .map(|e| e * font_size.unwrap_or(14.0));
    }
    parse_length_value(v)
}

/// A `font-family` list: the named families in order up to the first generic keyword, which
/// ends the list as in CSS, and that keyword. A quoted word is a family name, never a
/// keyword. The names are joined with `, ` in `name`, which the font registry walks in order;
/// a name holding a comma, quote or backslash is written in double quotes there.
pub(crate) fn parse_font_family(value: &str) -> Option<crate::element_style::StyleFontFamily> {
    use crate::element_style::{StyleFontFamily, StyleGenericFont};
    let mut family = StyleFontFamily::default();
    let mut generic_seen = false;
    let mut names: Vec<String> = Vec::new();
    let mut any = false;
    for item in split_family_list(value) {
        let item = item.trim();
        let (name, quoted) = match item.chars().next() {
            Some(q @ ('"' | '\'')) if item.len() >= 2 && item.ends_with(q) => {
                (item[1..item.len() - 1].trim(), true)
            }
            _ => (item, false),
        };
        if name.is_empty() {
            continue;
        }
        any = true;
        let generic = if quoted {
            None
        } else {
            match name.to_ascii_lowercase().as_str() {
                "monospace" | "ui-monospace" => Some(StyleGenericFont::Monospace),
                "serif" | "ui-serif" => Some(StyleGenericFont::Serif),
                "sans-serif" | "ui-sans-serif" => Some(StyleGenericFont::SansSerif),
                "system-ui" | "-apple-system" | "blinkmacsystemfont" => {
                    Some(StyleGenericFont::System)
                }
                _ => None,
            }
        };
        match generic {
            Some(g) if !generic_seen => {
                family.generic = g;
                generic_seen = true;
            }
            Some(_) => {}
            None if !generic_seen => names.push(stack_entry(name)),
            None => {}
        }
    }
    if !names.is_empty() {
        family.name = Some(names.join(", "));
    }
    any.then_some(family)
}

/// The items of a `font-family` value: split at the commas outside quotes and parentheses.
fn split_family_list(value: &str) -> Vec<&str> {
    let (mut depth, mut start) = (0usize, 0usize);
    let (mut quote, mut escaped) = (None::<char>, false);
    let mut items = Vec::new();
    for (i, ch) in value.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                items.push(&value[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&value[start..]);
    items
}

/// One family as it is written in a stack: bare, or in double quotes, with `\` and `"` escaped,
/// when it holds a comma, quote or backslash. The font registry's `family_stack` reads it back.
fn stack_entry(name: &str) -> String {
    if name.contains([',', '"', '\\']) {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        name.to_string()
    }
}

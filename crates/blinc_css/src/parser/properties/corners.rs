//! The corner longhands of `border-radius`.

use crate::element_style::ElementStyle;
use crate::parser::util::split_whitespace_respecting_parens;
use crate::parser::value::{CalcParseResult, parse_radius, try_parse_calc};

/// In the order [`ElementStyle::corner_radius_longhands`] holds them.
const CORNERS: [&str; 4] = [
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
];

/// Applies a corner longhand. `None` if `name` is not one; otherwise whether
/// the value parsed: one length or percentage, as a corner here is circular.
pub(crate) fn apply_corner_property(
    style: &mut ElementStyle,
    name: &str,
    value: &str,
) -> Option<bool> {
    let corner = CORNERS.iter().position(|c| *c == name)?;
    let radius = match try_parse_calc(value) {
        CalcParseResult::Static(px) => Some(px.max(0.0)),
        CalcParseResult::Dynamic(_) => None,
        CalcParseResult::NotCalc => (split_whitespace_respecting_parens(value).len() == 1)
            .then(|| parse_radius(value))
            .flatten()
            .map(|r| r.top_left)
            .filter(|px| *px >= 0.0),
    };
    if radius.is_some() {
        style.corner_radius_longhands[corner] = radius;
    }
    Some(radius.is_some())
}

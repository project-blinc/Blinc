//! Keyword-valued style properties.
//!
//! One enum per CSS property whose value comes from a fixed set of
//! keywords, plus `SpacingRect` for the four-sided shorthands.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::calc::{CalcContext, CalcExpr};

/// Text decoration line types
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextDecoration {
    /// No decoration
    None,
    /// Underline
    Underline,
    /// Line through the middle of the text
    LineThrough,
}

/// CSS font-style
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    /// Upright
    Normal,
    /// Slanted
    Italic,
}

impl FontStyle {
    /// Whether this style renders italic
    pub fn is_italic(self) -> bool {
        matches!(self, Self::Italic)
    }
}

/// CSS text-overflow behavior
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOverflow {
    /// Clip overflowing text (default)
    Clip,
    /// Show ellipsis (...) when text overflows
    Ellipsis,
}

/// CSS white-space property
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhiteSpace {
    /// Normal whitespace handling (collapse + wrap)
    Normal,
    /// No wrapping (single line)
    Nowrap,
    /// Preserve whitespace and newlines (no wrap)
    Pre,
    /// Preserve whitespace but allow wrapping
    PreWrap,
}

/// CSS scrollbar-width values
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollbarWidth {
    /// Default scrollbar width
    Auto,
    /// Thin scrollbar
    Thin,
    /// Hidden scrollbar (no space taken)
    None,
}

// ============================================================================
// Layout Style Types
// ============================================================================

/// A length for one side of padding, margin or an inset, or for a gap: pixels, or a share of the
/// parent plus pixels. A percentage is a share with no pixels. An inset can also be `auto`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SideLength {
    /// Pixels
    Px(f32),
    /// A percentage, or a `calc()` that holds one, such as `calc(100% - 8px)`
    Calc(PercentCalc),
    /// The `auto` keyword of an inset: the side does not offset the box, and it replaces an
    /// offset that an earlier rule set. Padding and gaps never hold it.
    Auto,
}

impl SideLength {
    /// A share of the parent (0.0-1.0).
    pub fn percent(share: f32) -> Self {
        Self::Calc(PercentCalc::linear(share, 0.0))
    }

    /// The pixels, if this is a plain length.
    pub fn px(self) -> Option<f32> {
        match self {
            Self::Px(px) => Some(px),
            Self::Calc(_) | Self::Auto => None,
        }
    }
}

impl From<f32> for SideLength {
    fn from(px: f32) -> Self {
        Self::Px(px)
    }
}

/// Padding or margin per side. A side that is `None` is not
/// declared by this style, so the cascade leaves it to the styles below.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpacingRect {
    pub top: Option<SideLength>,
    pub right: Option<SideLength>,
    pub bottom: Option<SideLength>,
    pub left: Option<SideLength>,
}

impl SpacingRect {
    /// All sides equal, in pixels
    pub fn uniform(px: f32) -> Self {
        Self::new(px, px, px, px)
    }

    /// Horizontal and vertical, in pixels
    pub fn xy(x: f32, y: f32) -> Self {
        Self::new(y, x, y, x)
    }

    /// Individual sides, in pixels
    pub fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self::of(
            SideLength::Px(top),
            SideLength::Px(right),
            SideLength::Px(bottom),
            SideLength::Px(left),
        )
    }

    /// Individual sides, each pixels or a share of the parent
    pub fn of(top: SideLength, right: SideLength, bottom: SideLength, left: SideLength) -> Self {
        Self {
            top: Some(top),
            right: Some(right),
            bottom: Some(bottom),
            left: Some(left),
        }
    }

    /// `self` with the sides that `over` declares taken from `over`
    pub fn merge(self, over: Self) -> Self {
        Self {
            top: over.top.or(self.top),
            right: over.right.or(self.right),
            bottom: over.bottom.or(self.bottom),
            left: over.left.or(self.left),
        }
    }

    /// The sides as top, right, bottom, left
    pub fn sides(self) -> [Option<SideLength>; 4] {
        [self.top, self.right, self.bottom, self.left]
    }
}

/// Flex direction
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleFlexDirection {
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

/// Display mode
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleDisplay {
    Flex,
    Block,
    Grid,
    None,
}

/// Alignment for align-items and align-self
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleAlign {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

/// Justify content values
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleJustify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// Overflow behavior
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleOverflow {
    Visible,
    Clip,
    Scroll,
}

/// CSS visibility property
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleVisibility {
    Visible,
    Hidden,
}

/// CSS position property
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StylePosition {
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

/// A length that depends on the size of the parent or of the window, as a `calc()` or a math
/// function that holds a percentage, a `vw` or a `vh` comes to. The layout step knows both
/// sizes: the parent size is the basis, and the window size is the viewport.
#[derive(Clone, Copy, Debug)]
pub enum PercentCalc {
    /// `percent * basis + px`, such as `calc(100% - 40px)`
    Linear {
        /// The share of the basis (0.0-1.0)
        percent: f32,
        /// The fixed part, in pixels
        px: f32,
    },
    /// Any other use of a percentage that CSS allows, such as `min(50%, 300px)`, and any length
    /// in `vw` or `vh`, such as `calc(100vw - 300px)`
    Expr(&'static PercentExpr),
}

impl PercentCalc {
    /// `percent * basis + px`.
    pub fn linear(percent: f32, px: f32) -> Self {
        Self::Linear { percent, px }
    }

    /// The length for a parent of size `basis` in a window of size `viewport`, as (width,
    /// height).
    pub fn resolve(self, basis: f32, viewport: (f32, f32)) -> f32 {
        match self {
            Self::Linear { percent, px } => percent * basis + px,
            Self::Expr(expr) => expr.eval(basis, viewport),
        }
    }

    /// Whether the length changes with the window size.
    pub fn uses_viewport(self) -> bool {
        match self {
            Self::Linear { .. } => false,
            Self::Expr(expr) => expr.uses_viewport(),
        }
    }
}

impl PartialEq for PercentCalc {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Linear { percent: a, px: b }, Self::Linear { percent: c, px: d }) => {
                a == c && b == d
            }
            // Equal expressions share one allocation.
            (Self::Expr(a), Self::Expr(b)) => std::ptr::eq(*a, *b),
            _ => false,
        }
    }
}

/// An expression that `percent * basis + px` cannot hold. Font units are fixed when it is made.
/// The percentage and the viewport units are left for the layout step.
#[derive(Debug)]
pub struct PercentExpr {
    expr: CalcExpr,
    font_size: f32,
    root_font_size: f32,
    uses_viewport: bool,
}

type ExprTable = HashMap<String, &'static PercentExpr>;

static EXPRS: Mutex<Option<ExprTable>> = Mutex::new(None);

impl PercentExpr {
    /// The one allocation for this expression and the font units in `ctx`. It lives as long as
    /// the process, so equal expressions give the same reference.
    pub fn intern(expr: CalcExpr, ctx: &CalcContext) -> &'static PercentExpr {
        let key = format!(
            "{expr:?}|{}|{}",
            ctx.font_size.to_bits(),
            ctx.root_font_size.to_bits()
        );
        let mut guard = EXPRS.lock().unwrap_or_else(|e| e.into_inner());
        let table = guard.get_or_insert_with(HashMap::new);
        table.entry(key).or_insert_with(|| {
            Box::leak(Box::new(PercentExpr {
                uses_viewport: expr.uses_viewport_units(),
                expr,
                font_size: ctx.font_size,
                root_font_size: ctx.root_font_size,
            }))
        })
    }

    /// The length for a parent of size `basis` in a window of size `viewport`, as (width,
    /// height).
    pub fn eval(&self, basis: f32, viewport: (f32, f32)) -> f32 {
        let ctx = CalcContext {
            parent_size: basis,
            viewport_width: viewport.0,
            viewport_height: viewport.1,
            font_size: self.font_size,
            root_font_size: self.root_font_size,
            ..CalcContext::default()
        };
        self.expr.eval_with(&ctx, basis)
    }

    /// Whether the length changes with the window size.
    pub fn uses_viewport(&self) -> bool {
        self.uses_viewport
    }
}

/// CSS dimension value (length, auto, or keyword)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleDimension {
    /// Fixed length in pixels
    Length(f32),
    /// Percentage of parent (0.0-1.0)
    Percent(f32),
    /// A `calc()` that holds a percentage, such as `calc(100% - 40px)`
    Calc(PercentCalc),
    /// Auto sizing (shrink to content)
    Auto,
}

impl StyleDimension {
    /// The length in pixels, if this is one.
    pub fn length(self) -> Option<f32> {
        match self {
            StyleDimension::Length(px) => Some(px),
            _ => None,
        }
    }
}

/// One end of a grid track's size range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleTrackBound {
    Auto,
    MinContent,
    MaxContent,
    Length(f32),
    Percent(f32),
    /// A share of the free space (`1fr`).
    Fr(f32),
}

/// A grid track: a single size is `min == max`, `minmax(a, b)` has both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleTrack {
    pub min: StyleTrackBound,
    pub max: StyleTrackBound,
}

/// An entry of `grid-template-columns` or `grid-template-rows`.
#[derive(Clone, Debug, PartialEq)]
pub enum StyleTrackItem {
    Single(StyleTrack),
    /// `repeat(count, tracks...)`
    Repeat(u16, Vec<StyleTrack>),
}

/// One end of a `grid-column` or `grid-row` placement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StyleGridLine {
    #[default]
    Auto,
    /// A line number; negative counts from the end.
    Line(i16),
    Span(u16),
}

/// `grid-column` or `grid-row`: where an item starts and ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StyleGridPlacement {
    pub start: StyleGridLine,
    pub end: StyleGridLine,
}

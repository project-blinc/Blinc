//! `@media` queries.
//!
//! A [`MediaQueryList`] is the text between `@media` and the opening brace. It matches a
//! [`Viewport`] or it does not. The grammar is the size part of Media Queries Level 4:
//!
//! - Media types: `all` and `screen` match. Any other type, such as `print`, does not.
//! - `not`, `only`, `and`, `or`, and groups in parentheses. A query list separated by commas
//!   matches when any query in it matches.
//! - The features `width`, `height` and `aspect-ratio`, with the `min-` and `max-` forms
//!   (`(min-width: 600px)`) and the range forms (`(width >= 600px)`, `(400px <= width <= 700px)`).
//! - The feature `orientation`.
//! - The features of the device, which the platform reports in a [`MediaEnvironment`]: `hover`,
//!   `pointer`, `resolution` with its `min-` and `max-` forms, `prefers-color-scheme` and
//!   `prefers-reduced-motion`. `any-hover` and `any-pointer` read the same values as `hover` and
//!   `pointer`.
//!
//! A query with a feature this engine does not know, or one the platform did not report, does not
//! match, and `not (hover: hover)` does not match either, as in CSS. A query that does not parse
//! is reported and its block is dropped.
//!
//! Lengths take `px`, `em`, `rem`, `pt`, `pc`, `in`, `cm` and `mm`. An `em` or `rem` is 16 px.
//! A resolution takes `dppx`, `x`, `dpi` and `dpcm`.

use std::fmt;

/// The area a stylesheet is resolved for: its size in CSS pixels, and what the device reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    pub environment: MediaEnvironment,
}

impl Viewport {
    /// A size on a device that reports nothing else.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            environment: MediaEnvironment::default(),
        }
    }

    /// The same size with what the device reports.
    pub fn with_environment(mut self, environment: MediaEnvironment) -> Self {
        self.environment = environment;
        self
    }
}

/// What the device and the user's settings say, for the media features beyond the size. A value
/// of `None` is one the platform did not report: a query on it does not match, and neither does
/// its `not`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MediaEnvironment {
    /// Whether the main pointer can hover over an element: a mouse can, a finger cannot.
    pub hover: Option<bool>,
    /// How exact the main pointer is.
    pub pointer: Option<PointerAccuracy>,
    /// Device pixels for each CSS pixel.
    pub resolution: Option<f32>,
    pub color_scheme: Option<SchemePreference>,
    /// Whether the user asked for less motion.
    pub reduced_motion: Option<bool>,
}

/// The `pointer` media feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerAccuracy {
    None,
    /// A finger.
    Coarse,
    /// A mouse or a pen.
    Fine,
}

/// The `prefers-color-scheme` media feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemePreference {
    Light,
    Dark,
}

/// The query of one `@media` block.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaQueryList {
    queries: Vec<MediaQuery>,
    /// The query of the block this one sits in. The list matches only while that one does too.
    within: Option<Box<MediaQueryList>>,
}

/// Why a query did not parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaQueryError(String);

impl fmt::Display for MediaQueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MediaQueryError {}

#[derive(Clone, Debug, PartialEq)]
struct MediaQuery {
    /// `not screen and (...)`.
    negated: bool,
    media_type: MediaType,
    condition: Option<Condition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaType {
    All,
    Screen,
    /// A type such as `print`, which a window never is.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
enum Condition {
    Feature(Feature),
    Not(Box<Condition>),
    And(Vec<Condition>),
    Or(Vec<Condition>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Subject {
    Width,
    Height,
    AspectRatio,
    /// In device pixels for each CSS pixel.
    Resolution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
}

/// The features that take a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Hover,
    Pointer,
    ColorScheme,
    ReducedMotion,
}

impl Choice {
    /// The words the feature takes.
    fn words(self) -> &'static [&'static str] {
        match self {
            Choice::Hover => &["hover", "none"],
            Choice::Pointer => &["none", "coarse", "fine"],
            Choice::ColorScheme => &["light", "dark", "no-preference"],
            Choice::ReducedMotion => &["no-preference", "reduce"],
        }
    }

    /// The word the device reports, if it reports one.
    fn reported(self, environment: &MediaEnvironment) -> Option<&'static str> {
        match self {
            Choice::Hover => environment
                .hover
                .map(|hover| if hover { "hover" } else { "none" }),
            Choice::Pointer => environment.pointer.map(|pointer| match pointer {
                PointerAccuracy::None => "none",
                PointerAccuracy::Coarse => "coarse",
                PointerAccuracy::Fine => "fine",
            }),
            Choice::ColorScheme => environment.color_scheme.map(|scheme| match scheme {
                SchemePreference::Light => "light",
                SchemePreference::Dark => "dark",
            }),
            Choice::ReducedMotion => environment
                .reduced_motion
                .map(|reduce| if reduce { "reduce" } else { "no-preference" }),
        }
    }

    fn named(name: &str) -> Option<Self> {
        match name {
            "hover" | "any-hover" => Some(Choice::Hover),
            "pointer" | "any-pointer" => Some(Choice::Pointer),
            "prefers-color-scheme" => Some(Choice::ColorScheme),
            "prefers-reduced-motion" => Some(Choice::ReducedMotion),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Clone, Debug, PartialEq)]
enum Feature {
    /// `width >= 600px`. A length is in pixels and an aspect ratio is width over height.
    Compare(Subject, Comparison, f32),
    /// A range with two comparisons, `400px <= width <= 700px`: both hold.
    Both(Box<Feature>, Box<Feature>),
    /// `(width)`: the feature has a value other than zero.
    NonZero(Subject),
    Orientation(Orientation),
    /// A feature that takes a word. `None` is the form with no value, `(hover)`, which asks
    /// whether the feature is on.
    Choice(Choice, Option<&'static str>),
    /// A feature this engine does not know. It is neither true nor false.
    Unknown,
}

impl MediaQueryList {
    /// Parses the text between `@media` and `{`.
    pub fn parse(text: &str) -> Result<Self, MediaQueryError> {
        let tokens = tokenize(text)?;
        let mut parser = Parser { tokens, at: 0 };
        let mut queries = vec![parser.query()?];
        while parser.eat(&Token::Comma) {
            queries.push(parser.query()?);
        }
        if parser.at < parser.tokens.len() {
            return Err(error(format!(
                "unexpected `{}` in the media query",
                parser.tokens[parser.at]
            )));
        }
        Ok(Self {
            queries,
            within: None,
        })
    }

    /// Whether the enclosing queries match `viewport` and any query of the list does.
    pub fn matches(&self, viewport: Viewport) -> bool {
        self.within
            .as_ref()
            .is_none_or(|outer| outer.matches(viewport))
            && self.queries.iter().any(|query| query.matches(viewport))
    }

    /// The list for a block written inside the block of `outer`: both must match.
    pub(crate) fn inside(mut self, outer: &MediaQueryList) -> Self {
        self.within = Some(match self.within.take() {
            Some(inner) => Box::new(inner.inside(outer)),
            None => Box::new(outer.clone()),
        });
        self
    }
}

impl MediaQuery {
    fn matches(&self, viewport: Viewport) -> bool {
        let type_matches = match self.media_type {
            MediaType::All | MediaType::Screen => Some(true),
            MediaType::Other => Some(false),
        };
        let condition = match &self.condition {
            Some(condition) => condition.eval(viewport),
            None => Some(true),
        };
        let result = and(type_matches, condition);
        // `not` turns a known answer around and leaves an unknown one unknown, which is false.
        match (self.negated, result) {
            (true, Some(known)) => !known,
            (false, Some(known)) => known,
            (_, None) => false,
        }
    }
}

fn and(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn or(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

impl Condition {
    fn eval(&self, viewport: Viewport) -> Option<bool> {
        match self {
            Condition::Feature(feature) => feature.eval(viewport),
            Condition::Not(inner) => inner.eval(viewport).map(|known| !known),
            Condition::And(all) => {
                let mut result = Some(true);
                for condition in all {
                    result = and(result, condition.eval(viewport));
                    if result == Some(false) {
                        break;
                    }
                }
                result
            }
            Condition::Or(any) => {
                let mut result = Some(false);
                for condition in any {
                    result = or(result, condition.eval(viewport));
                    if result == Some(true) {
                        break;
                    }
                }
                result
            }
        }
    }
}

impl Feature {
    fn eval(&self, viewport: Viewport) -> Option<bool> {
        let value = |subject: Subject| match subject {
            Subject::Width => Some(viewport.width),
            Subject::Height => Some(viewport.height),
            Subject::AspectRatio => Some(viewport.width / viewport.height),
            Subject::Resolution => viewport.environment.resolution,
        };
        match self {
            Feature::Compare(subject, comparison, bound) => {
                let (comparison, bound) = (*comparison, *bound);
                let actual = value(*subject)?;
                Some(match comparison {
                    Comparison::Lt => actual < bound,
                    Comparison::Le => actual <= bound,
                    Comparison::Gt => actual > bound,
                    Comparison::Ge => actual >= bound,
                    Comparison::Eq => actual == bound,
                })
            }
            Feature::Both(low, high) => and(low.eval(viewport), high.eval(viewport)),
            Feature::NonZero(subject) => value(*subject).map(|actual| actual != 0.0),
            Feature::Orientation(wanted) => {
                let wanted = *wanted;
                let actual = if viewport.height >= viewport.width {
                    Orientation::Portrait
                } else {
                    Orientation::Landscape
                };
                Some(actual == wanted)
            }
            Feature::Choice(choice, wanted) => {
                let reported = choice.reported(&viewport.environment)?;
                Some(match wanted {
                    Some(wanted) => reported == *wanted,
                    // `(hover)` is true unless the feature is `none` or has no preference.
                    None => !matches!(reported, "none" | "no-preference"),
                })
            }
            Feature::Unknown => None,
        }
    }
}

fn error(message: impl Into<String>) -> MediaQueryError {
    MediaQueryError(message.into())
}

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Token {
    LParen,
    RParen,
    Comma,
    Colon,
    Slash,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    /// Lower-cased, since keywords and feature names do not depend on case.
    Ident(String),
    /// A number with its unit, which is empty for a bare number.
    Number(f32, String),
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::LParen => f.write_str("("),
            Token::RParen => f.write_str(")"),
            Token::Comma => f.write_str(","),
            Token::Colon => f.write_str(":"),
            Token::Slash => f.write_str("/"),
            Token::Lt => f.write_str("<"),
            Token::Le => f.write_str("<="),
            Token::Gt => f.write_str(">"),
            Token::Ge => f.write_str(">="),
            Token::Eq => f.write_str("="),
            Token::Ident(name) => f.write_str(name),
            Token::Number(value, unit) => write!(f, "{value}{unit}"),
        }
    }
}

fn tokenize(text: &str) -> Result<Vec<Token>, MediaQueryError> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            ':' => {
                tokens.push(Token::Colon);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '=' => {
                tokens.push(Token::Eq);
                i += 1;
            }
            '<' | '>' => {
                let or_equal = chars.get(i + 1) == Some(&'=');
                tokens.push(match (c, or_equal) {
                    ('<', true) => Token::Le,
                    ('<', false) => Token::Lt,
                    (_, true) => Token::Ge,
                    (_, false) => Token::Gt,
                });
                i += if or_equal { 2 } else { 1 };
            }
            c if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' => {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let digits: String = chars[start..i].iter().collect();
                let Ok(value) = digits.parse::<f32>() else {
                    // A `-` that starts a name, as in `-webkit-min-device-pixel-ratio`.
                    if c == '-' || c == '+' {
                        i = start;
                        tokens.push(Token::Ident(ident(&chars, &mut i)));
                        continue;
                    }
                    return Err(error(format!("`{digits}` is not a number")));
                };
                let unit_start = i;
                while i < chars.len() && (chars[i].is_ascii_alphabetic() || chars[i] == '%') {
                    i += 1;
                }
                let unit: String = chars[unit_start..i].iter().collect();
                tokens.push(Token::Number(value, unit.to_ascii_lowercase()));
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                tokens.push(Token::Ident(ident(&chars, &mut i)));
            }
            other => return Err(error(format!("unexpected `{other}` in the media query"))),
        }
    }
    Ok(tokens)
}

fn ident(chars: &[char], i: &mut usize) -> String {
    let start = *i;
    while *i < chars.len() && (chars[*i].is_ascii_alphanumeric() || matches!(chars[*i], '-' | '_'))
    {
        *i += 1;
    }
    chars[start..*i]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase()
}

// ---------------------------------------------------------------------------
// Grammar
// ---------------------------------------------------------------------------

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn peek_ahead(&self, by: usize) -> Option<&Token> {
        self.tokens.get(self.at + by)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        if token.is_some() {
            self.at += 1;
        }
        token
    }

    fn eat(&mut self, token: &Token) -> bool {
        if self.peek() == Some(token) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &Token) -> Result<(), MediaQueryError> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(error(format!("expected `{token}` in the media query")))
        }
    }

    fn at_keyword(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Token::Ident(name)) if name == word)
    }

    fn eat_keyword(&mut self, word: &str) -> bool {
        if self.at_keyword(word) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// One query: `[not|only] type [and condition]`, or a condition.
    fn query(&mut self) -> Result<MediaQuery, MediaQueryError> {
        let leads_with_type = match self.peek() {
            Some(Token::Ident(name)) if name == "not" || name == "only" => {
                matches!(self.peek_ahead(1), Some(Token::Ident(_)))
            }
            Some(Token::Ident(name)) => name != "and" && name != "or",
            _ => false,
        };
        if !leads_with_type {
            return Ok(MediaQuery {
                negated: false,
                media_type: MediaType::All,
                condition: Some(self.condition(true)?),
            });
        }
        let negated = self.eat_keyword("not");
        if !negated {
            self.eat_keyword("only");
        }
        let Some(Token::Ident(name)) = self.next() else {
            return Err(error("expected a media type"));
        };
        let media_type = match name.as_str() {
            "all" => MediaType::All,
            "screen" => MediaType::Screen,
            _ => MediaType::Other,
        };
        let condition = if self.eat_keyword("and") {
            Some(self.condition(false)?)
        } else {
            None
        };
        Ok(MediaQuery {
            negated,
            media_type,
            condition,
        })
    }

    /// `not (...)`, or `(...)` joined by `and`, or `(...)` joined by `or`. The two joins do not
    /// mix without parentheses. After a media type the `or` join is not allowed.
    fn condition(&mut self, allow_or: bool) -> Result<Condition, MediaQueryError> {
        if self.eat_keyword("not") {
            return Ok(Condition::Not(Box::new(self.in_parens()?)));
        }
        let first = self.in_parens()?;
        if self.at_keyword("and") {
            let mut all = vec![first];
            while self.eat_keyword("and") {
                all.push(self.in_parens()?);
            }
            if self.at_keyword("or") {
                return Err(error("`and` and `or` need parentheses between them"));
            }
            Ok(Condition::And(all))
        } else if allow_or && self.at_keyword("or") {
            let mut any = vec![first];
            while self.eat_keyword("or") {
                any.push(self.in_parens()?);
            }
            if self.at_keyword("and") {
                return Err(error("`and` and `or` need parentheses between them"));
            }
            Ok(Condition::Or(any))
        } else {
            Ok(first)
        }
    }

    /// `( condition )` or `( feature )`.
    fn in_parens(&mut self) -> Result<Condition, MediaQueryError> {
        self.expect(&Token::LParen)?;
        let inner = if matches!(self.peek(), Some(Token::LParen)) || self.at_keyword("not") {
            self.condition(true)?
        } else {
            Condition::Feature(self.feature()?)
        };
        self.expect(&Token::RParen)?;
        Ok(inner)
    }

    /// What is inside the parentheses of a feature, up to the `)`, which stays.
    fn feature(&mut self) -> Result<Feature, MediaQueryError> {
        let start = self.at;
        let feature = self.known_feature();
        match feature {
            Ok(Some(feature)) => Ok(feature),
            // A feature that is not one of ours: skip to its `)`.
            Ok(None) => {
                self.at = start;
                self.skip_to_close()?;
                Ok(Feature::Unknown)
            }
            Err(e) => Err(e),
        }
    }

    fn skip_to_close(&mut self) -> Result<(), MediaQueryError> {
        let mut depth = 0usize;
        while let Some(token) = self.peek() {
            match token {
                Token::LParen => depth += 1,
                Token::RParen if depth == 0 => return Ok(()),
                Token::RParen => depth -= 1,
                _ => {}
            }
            self.at += 1;
        }
        Err(error("expected `)` in the media query"))
    }

    /// `Ok(None)` when the feature is not one this engine knows.
    fn known_feature(&mut self) -> Result<Option<Feature>, MediaQueryError> {
        match (self.peek().cloned(), self.peek_ahead(1).cloned()) {
            // `name: value`, `name`
            (Some(Token::Ident(name)), Some(Token::Colon)) => {
                self.at += 2;
                self.plain_feature(&name)
            }
            (Some(Token::Ident(name)), Some(Token::RParen)) => {
                self.at += 1;
                Ok(subject(&name)
                    .map(Feature::NonZero)
                    .or_else(|| Choice::named(&name).map(|choice| Feature::Choice(choice, None))))
            }
            // `name <= value`
            (Some(Token::Ident(name)), Some(op)) if comparison(&op).is_some() => {
                let Some(subject) = subject(&name) else {
                    return Ok(None);
                };
                self.at += 2;
                let value = self.value(subject)?;
                Ok(Some(Feature::Compare(
                    subject,
                    comparison(&op).expect("checked"),
                    value,
                )))
            }
            // `value <= name`, `value <= name <= value`
            (Some(Token::Number(..)), _) => self.range_from_value(),
            _ => Ok(None),
        }
    }

    /// `name: value` for `width`, `min-width`, `orientation` and the like.
    fn plain_feature(&mut self, name: &str) -> Result<Option<Feature>, MediaQueryError> {
        if name == "orientation" {
            return match self.next() {
                Some(Token::Ident(v)) if v == "portrait" => {
                    Ok(Some(Feature::Orientation(Orientation::Portrait)))
                }
                Some(Token::Ident(v)) if v == "landscape" => {
                    Ok(Some(Feature::Orientation(Orientation::Landscape)))
                }
                _ => Err(error("`orientation` takes `portrait` or `landscape`")),
            };
        }
        if let Some(choice) = Choice::named(name) {
            let Some(Token::Ident(word)) = self.next() else {
                return Err(error(format!("`{name}` takes a word")));
            };
            let Some(word) = choice.words().iter().find(|known| **known == word) else {
                return Err(error(format!(
                    "`{name}` takes {}",
                    choice
                        .words()
                        .iter()
                        .map(|word| format!("`{word}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            };
            return Ok(Some(Feature::Choice(choice, Some(word))));
        }
        let (comparison, base) = if let Some(base) = name.strip_prefix("min-") {
            (Comparison::Ge, base)
        } else if let Some(base) = name.strip_prefix("max-") {
            (Comparison::Le, base)
        } else {
            (Comparison::Eq, name)
        };
        let Some(subject) = subject(base) else {
            return Ok(None);
        };
        let value = self.value(subject)?;
        Ok(Some(Feature::Compare(subject, comparison, value)))
    }

    /// `400px <= width`, or `400px <= width <= 700px`.
    fn range_from_value(&mut self) -> Result<Option<Feature>, MediaQueryError> {
        // The value sits before the name, so which kind of value it is follows from the name.
        let name = self.tokens[self.at..]
            .iter()
            .take_while(|token| **token != Token::RParen)
            .find_map(|token| match token {
                Token::Ident(name) => Some(name.clone()),
                _ => None,
            });
        let Some(name) = name else {
            return Err(error("expected a feature name in the range"));
        };
        let Some(subject) = subject(&name) else {
            return Ok(None);
        };
        let first = self.value(subject)?;
        let Some(first_op) = self.next().as_ref().and_then(comparison) else {
            return Err(error("expected a comparison in the range"));
        };
        self.next(); // the name
        // `a < name` reads as `name > a`.
        let lower = Feature::Compare(subject, flip(first_op), first);
        if matches!(self.peek(), Some(Token::RParen)) {
            return Ok(Some(lower));
        }
        let Some(second_op) = self.next().as_ref().and_then(comparison) else {
            return Err(error("expected a comparison in the range"));
        };
        let second = self.value(subject)?;
        if matches!(first_op, Comparison::Eq) || matches!(second_op, Comparison::Eq) {
            return Err(error("a range with two comparisons cannot use `=`"));
        }
        if is_lower_bound(first_op) != is_lower_bound(second_op) {
            return Err(error(
                "the two comparisons of a range must point the same way",
            ));
        }
        let upper = Feature::Compare(subject, second_op, second);
        Ok(Some(Feature::Both(Box::new(lower), Box::new(upper))))
    }

    /// A length for width and height, a ratio for the aspect ratio.
    fn value(&mut self, subject: Subject) -> Result<f32, MediaQueryError> {
        let Some(Token::Number(number, unit)) = self.next() else {
            return Err(error("expected a number in the media query"));
        };
        if subject == Subject::AspectRatio {
            if !unit.is_empty() {
                return Err(error("an aspect ratio has no unit"));
            }
            if self.eat(&Token::Slash) {
                let Some(Token::Number(denominator, unit)) = self.next() else {
                    return Err(error("expected a number after `/`"));
                };
                if !unit.is_empty() || denominator == 0.0 {
                    return Err(error("the aspect ratio is not valid"));
                }
                return Ok(number / denominator);
            }
            return Ok(number);
        }
        if subject == Subject::Resolution {
            return resolution_in_dppx(number, &unit);
        }
        length_in_pixels(number, &unit)
    }
}

/// The feature a name stands for, if it is a size feature.
fn subject(name: &str) -> Option<Subject> {
    match name {
        "width" => Some(Subject::Width),
        "height" => Some(Subject::Height),
        "aspect-ratio" => Some(Subject::AspectRatio),
        "resolution" => Some(Subject::Resolution),
        _ => None,
    }
}

fn comparison(token: &Token) -> Option<Comparison> {
    match token {
        Token::Lt => Some(Comparison::Lt),
        Token::Le => Some(Comparison::Le),
        Token::Gt => Some(Comparison::Gt),
        Token::Ge => Some(Comparison::Ge),
        Token::Eq => Some(Comparison::Eq),
        _ => None,
    }
}

/// `value op name` as `name op' value`.
fn flip(op: Comparison) -> Comparison {
    match op {
        Comparison::Lt => Comparison::Gt,
        Comparison::Le => Comparison::Ge,
        Comparison::Gt => Comparison::Lt,
        Comparison::Ge => Comparison::Le,
        Comparison::Eq => Comparison::Eq,
    }
}

/// Whether `value op name` bounds the name from below.
fn is_lower_bound(op: Comparison) -> bool {
    matches!(op, Comparison::Lt | Comparison::Le)
}

fn length_in_pixels(number: f32, unit: &str) -> Result<f32, MediaQueryError> {
    match unit {
        "px" => Ok(number),
        "em" | "rem" | "pc" => Ok(number * 16.0),
        "pt" => Ok(number * 96.0 / 72.0),
        "in" => Ok(number * 96.0),
        "cm" => Ok(number * 96.0 / 2.54),
        "mm" => Ok(number * 96.0 / 25.4),
        "" if number == 0.0 => Ok(0.0),
        "" => Err(error("a length needs a unit")),
        other => Err(error(format!(
            "`{other}` is not a length unit in a media query"
        ))),
    }
}

/// A resolution in device pixels for each CSS pixel.
fn resolution_in_dppx(number: f32, unit: &str) -> Result<f32, MediaQueryError> {
    match unit {
        "dppx" | "x" => Ok(number),
        "dpi" => Ok(number / 96.0),
        "dpcm" => Ok(number * 2.54 / 96.0),
        "" => Err(error("a resolution needs a unit")),
        other => Err(error(format!(
            "`{other}` is not a resolution unit in a media query"
        ))),
    }
}

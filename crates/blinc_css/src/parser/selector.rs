//! Selector data model.
//!
//! A [`ComplexSelector`] is a chain of [`CompoundSelector`]s joined by
//! [`Combinator`]s, read right to left when matching. Each compound is a
//! set of [`SelectorPart`]s that must all hold on one element, plus an
//! optional [`ElementState`] for `:hover`, `:active` and friends.
//!
//! The grammar that builds these lives in `grammar::selector`.

/// Element state for pseudo-class selectors
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElementState {
    /// :hover pseudo-class
    Hover,
    /// :active pseudo-class (pressed)
    Active,
    /// :focus pseudo-class
    Focus,
    /// :focus-visible pseudo-class (keyboard input)
    FocusVisible,
    /// :focus-within pseudo-class (the element or a descendant has the focus)
    FocusWithin,
    /// :disabled pseudo-class
    Disabled,
    /// :checked pseudo-class (checkboxes, radios)
    Checked,
    /// :indeterminate pseudo-class (a checkbox that is neither on nor off)
    Indeterminate,
}

impl ElementState {
    /// Whether the state follows the pointer or focus and is applied as the
    /// user interacts. `:disabled`, `:checked` and `:indeterminate` describe the
    /// element itself instead: they match the `disabled`, `checked` and
    /// `indeterminate` attributes, so a rule using them is an ordinary rule,
    /// restyled when the attribute changes.
    pub fn is_pointer_driven(self) -> bool {
        !matches!(
            self,
            ElementState::Disabled | ElementState::Checked | ElementState::Indeterminate
        )
    }

    /// Parse a state from a pseudo-class string
    pub fn parse_state(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "hover" => Some(ElementState::Hover),
            "active" => Some(ElementState::Active),
            "focus" => Some(ElementState::Focus),
            "focus-visible" => Some(ElementState::FocusVisible),
            "focus-within" => Some(ElementState::FocusWithin),
            "disabled" => Some(ElementState::Disabled),
            "checked" => Some(ElementState::Checked),
            "indeterminate" => Some(ElementState::Indeterminate),
            _ => None,
        }
    }
}

impl std::fmt::Display for ElementState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ElementState::Hover => write!(f, "hover"),
            ElementState::Active => write!(f, "active"),
            ElementState::Focus => write!(f, "focus"),
            ElementState::FocusVisible => write!(f, "focus-visible"),
            ElementState::FocusWithin => write!(f, "focus-within"),
            ElementState::Disabled => write!(f, "disabled"),
            ElementState::Checked => write!(f, "checked"),
            ElementState::Indeterminate => write!(f, "indeterminate"),
        }
    }
}

/// A parsed CSS selector with optional state modifier
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CssSelector {
    /// The element ID (without #)
    pub id: String,
    /// Optional state modifier (:hover, :active, :focus, :disabled)
    pub state: Option<ElementState>,
}

impl CssSelector {
    /// Create a selector for an ID without state
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            state: None,
        }
    }

    /// Create a selector with a state modifier
    pub fn with_state(id: impl Into<String>, state: ElementState) -> Self {
        Self {
            id: id.into(),
            state: Some(state),
        }
    }

    /// Get the storage key for this selector
    pub(crate) fn key(&self) -> String {
        match &self.state {
            Some(state) => format!("{}:{}", self.id, state),
            None => self.id.clone(),
        }
    }
}

// ============================================================================
// Complex Selector Types (Phase 4: Selector Hierarchy)
// ============================================================================

/// The `An+B` of an `:nth-*` pseudo-class. An element at the 1-based position `p` matches when
/// `p = a * n + b` for some whole `n >= 0`. A plain number `k` is `a = 0, b = k`, `even` is
/// `2n` and `odd` is `2n+1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Nth {
    pub a: i32,
    pub b: i32,
}

impl Nth {
    /// Reads the argument of `:nth-child()` and the other `:nth-*` selectors: `even`, `odd`, a number, or `An+B`
    /// with optional spaces around the sign of `B`. `None` when it is none of these.
    pub fn parse(argument: &str) -> Option<Self> {
        let text = argument.trim().to_ascii_lowercase();
        match text.as_str() {
            "even" => return Some(Self { a: 2, b: 0 }),
            "odd" => return Some(Self { a: 2, b: 1 }),
            _ => {}
        }
        let Some((head, tail)) = text.split_once('n') else {
            return Some(Self {
                a: 0,
                b: signed_integer(&text)?,
            });
        };
        let a = match head {
            "" | "+" => 1,
            "-" => -1,
            digits => signed_integer(digits)?,
        };
        let tail = tail.trim_start();
        if tail.is_empty() {
            return Some(Self { a, b: 0 });
        }
        let (sign, digits) = match (tail.strip_prefix('+'), tail.strip_prefix('-')) {
            (Some(digits), _) => (1, digits),
            (_, Some(digits)) => (-1, digits),
            _ => return None,
        };
        let digits = digits.trim_start();
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        Some(Self {
            a,
            b: sign * signed_integer(digits)?,
        })
    }

    /// Whether an element at the 1-based `position` matches.
    pub fn matches(self, position: usize) -> bool {
        let position = position as i64;
        let (a, b) = (i64::from(self.a), i64::from(self.b));
        if a == 0 {
            return position == b;
        }
        let steps = position - b;
        steps % a == 0 && steps / a >= 0
    }
}

/// A whole number with an optional sign and no spaces or fraction.
fn signed_integer(text: &str) -> Option<i32> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Structural pseudo-class selectors
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StructuralPseudo {
    /// :first-child
    FirstChild,
    /// :last-child
    LastChild,
    /// :nth-child(An+B), counted from the first sibling
    NthChild(Nth),
    /// :nth-last-child(An+B), counted from the last sibling
    NthLastChild(Nth),
    /// :only-child
    OnlyChild,
    /// :empty — no children
    Empty,
    /// :root — root element
    Root,
    /// :first-of-type — equivalent to :first-child in single-type DOM (Blinc)
    FirstOfType,
    /// :last-of-type — equivalent to :last-child in single-type DOM (Blinc)
    LastOfType,
    /// :nth-of-type(An+B) — equivalent to :nth-child(An+B) in single-type DOM (Blinc)
    NthOfType(Nth),
    /// :nth-last-of-type(An+B) — equivalent to :nth-last-child(An+B) in single-type DOM (Blinc)
    NthLastOfType(Nth),
    /// :only-of-type — equivalent to :only-child in single-type DOM (Blinc)
    OnlyOfType,
}

/// How an attribute selector compares its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttrOp {
    /// `[a]`: the attribute is present
    Exists,
    /// `[a=v]`
    Equals,
    /// `[a~=v]`: one of the whitespace-separated words
    Includes,
    /// `[a|=v]`: `v` or `v-` followed by anything
    DashMatch,
    /// `[a^=v]`
    Prefix,
    /// `[a$=v]`
    Suffix,
    /// `[a*=v]`
    Substring,
}

impl AttrOp {
    /// Whether an attribute holding `actual` satisfies `self` against `wanted`.
    pub fn matches(self, actual: &str, wanted: &str) -> bool {
        match self {
            AttrOp::Exists => true,
            AttrOp::Equals => actual == wanted,
            AttrOp::Includes => actual.split_whitespace().any(|w| w == wanted),
            AttrOp::DashMatch => {
                actual == wanted
                    || actual
                        .strip_prefix(wanted)
                        .is_some_and(|rest| rest.starts_with('-'))
            }
            AttrOp::Prefix => !wanted.is_empty() && actual.starts_with(wanted),
            AttrOp::Suffix => !wanted.is_empty() && actual.ends_with(wanted),
            AttrOp::Substring => !wanted.is_empty() && actual.contains(wanted),
        }
    }
}

/// A single part of a compound selector
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SelectorPart {
    /// Element type selector (e.g., button, a, ul, input)
    Type(String),
    /// #id selector
    Id(String),
    /// .class selector
    Class(String),
    /// * universal selector (matches any element)
    Universal,
    /// `[name]`, `[name=value]` and the other attribute forms. An element's
    /// attributes are the `name=value` entries in its class list.
    Attribute {
        name: String,
        op: AttrOp,
        value: String,
    },
    /// :hover, :active, :focus, :disabled
    State(ElementState),
    /// :first-child, :last-child, :nth-child(An+B), :only-child, :empty, :root
    PseudoClass(StructuralPseudo),
    /// :not(selector) — negation pseudo-class
    Not(Box<CompoundSelector>),
    /// :is(selector, ...) / :where(selector, ...) — matches if any inner selector matches
    Is(Vec<CompoundSelector>),
    /// :has(selector, ...) — relational selector. Matches when ANY listed
    /// relative selector matches against the subject's descendants /
    /// children / siblings. Unlike :is, the inner is a full
    /// `ComplexSelector` because :has natively supports combinators
    /// (e.g. `:has(> .child)`, `:has(+ .sibling)`, `:has(.deep .nested)`).
    Has(Vec<ComplexSelector>),
    /// ::placeholder, ::selection, etc. — pseudo-elements
    PseudoElement(String),
}

/// Combinator between compound selectors
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Combinator {
    /// Descendant combinator (space): `#parent .child`
    Descendant,
    /// Child combinator (>): `#parent > .child`
    Child,
    /// Adjacent sibling combinator (+): `#prev + .next`
    AdjacentSibling,
    /// General sibling combinator (~): `#prev ~ .later`
    GeneralSibling,
}

/// A compound selector is a sequence of simple selectors with no combinator.
/// e.g. `#id.class:hover` = [Id("id"), Class("class"), State(Hover)]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CompoundSelector {
    pub parts: Vec<SelectorPart>,
}

impl CompoundSelector {
    /// Check if this compound selector contains any state pseudo-class
    pub fn has_state(&self) -> bool {
        self.parts.iter().any(|p| match p {
            SelectorPart::State(state) => state.is_pointer_driven(),
            _ => false,
        })
    }

    /// Get the state pseudo-class if present
    pub fn get_state(&self) -> Option<&ElementState> {
        self.parts.iter().find_map(|p| match p {
            SelectorPart::State(s) => Some(s),
            _ => None,
        })
    }

    /// Check if this compound selector contains any structural pseudo-class
    pub fn has_structural_pseudo(&self) -> bool {
        self.parts
            .iter()
            .any(|p| matches!(p, SelectorPart::PseudoClass(_)))
    }
}

/// A complex selector is a chain of compound selectors joined by combinators.
/// e.g. `#parent:hover > .child:first-child`
/// segments: [(parent compound, Some(Child)), (child compound, None)]
///
/// The last segment always has `combinator = None` (it's the target element).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComplexSelector {
    pub segments: Vec<(CompoundSelector, Option<Combinator>)>,
}

impl ComplexSelector {
    /// Selector specificity used to order declarations.
    pub fn specificity(&self) -> (u32, u32, u32) {
        let (mut ids, mut classes, mut types) = (0u32, 0u32, 0u32);
        for (compound, _) in &self.segments {
            for part in &compound.parts {
                match part {
                    SelectorPart::Id(_) => ids += 1,
                    SelectorPart::Class(_)
                    | SelectorPart::State(_)
                    | SelectorPart::PseudoClass(_)
                    | SelectorPart::Not(_)
                    | SelectorPart::Is(_)
                    | SelectorPart::Attribute { .. }
                    | SelectorPart::Has(_) => classes += 1,
                    SelectorPart::Type(_) => types += 1,
                    SelectorPart::Universal | SelectorPart::PseudoElement(_) => {}
                }
            }
        }
        (ids, classes, types)
    }

    /// Get the rightmost (target) compound selector
    pub fn target(&self) -> Option<&CompoundSelector> {
        self.segments.last().map(|(compound, _)| compound)
    }

    /// Check if this complex selector has any state pseudo-classes
    pub fn has_state(&self) -> bool {
        self.segments
            .iter()
            .any(|(compound, _)| compound.has_state())
    }

    /// Returns true if this is a simple selector (single compound, no combinators)
    pub fn is_simple(&self) -> bool {
        self.segments.len() == 1
    }

    /// If this is a simple `.class` selector (single segment, single Class part, no state),
    /// returns the class name. Used for O(1) class-based style lookups.
    pub fn simple_class_name(&self) -> Option<&str> {
        if self.segments.len() != 1 {
            return None;
        }
        let parts = &self.segments[0].0.parts;
        if parts.len() == 1
            && let SelectorPart::Class(name) = &parts[0]
        {
            return Some(name.as_str());
        }
        None
    }

    /// Extract the class name from a single-segment selector that may include state parts.
    /// For `.cn-sidebar-item:hover`, returns `Some("cn-sidebar-item")`.
    /// For `.class` (no state), also returns the class name.
    /// Returns None for multi-segment selectors or selectors without a Class part.
    pub fn class_name_with_state(&self) -> Option<&str> {
        if self.segments.len() != 1 {
            return None;
        }
        let parts = &self.segments[0].0.parts;
        for part in parts {
            if let SelectorPart::Class(name) = part {
                return Some(name.as_str());
            }
        }
        None
    }
}

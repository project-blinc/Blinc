//! The index over a stylesheet's complex rules.

use std::collections::HashMap;

use crate::element_style::ElementStyle;
use crate::parser::*;

/// The index over a stylesheet's complex rules, made the first time it is asked for and dropped
/// when the rules change.
#[derive(Clone, Default, Debug)]
pub(super) struct RuleIndexCell(pub(super) std::sync::OnceLock<RuleIndex>);

/// The complex rules of a stylesheet, each filed under the most selective thing its subject
/// (the compound the selector ends in) needs: an id, a class, an attribute name or an element
/// type; a subject that needs none of them, a `*` or a bare pseudo-class, is in every element's
/// candidates. An element's candidates are the rules filed under its id, its classes, the names
/// of its attributes and its type, and the rest, which are a superset of the rules that can match
/// it: a rule not among them asks for something the element does not have.
#[derive(Clone, Default, Debug)]
pub(super) struct RuleIndex {
    pub(super) by_id: HashMap<String, Vec<u32>>,
    pub(super) by_class: HashMap<String, Vec<u32>>,
    pub(super) by_attribute: HashMap<String, Vec<u32>>,
    pub(super) by_type: HashMap<String, Vec<u32>>,
    pub(super) universal: Vec<u32>,
    /// Per rule: whether it sets a layout property and needs no interaction state.
    pub(super) stateless_layout: Vec<bool>,
    /// The rules that set a custom property on the elements they match.
    pub(super) custom_property_rules: Vec<u32>,
    /// The rules with a pointer or focus state that set a value the elements inside inherit.
    pub(super) state_scope_rules: Vec<u32>,
    /// Whether any rule, `#id` rules included, sets a custom property.
    pub(super) sets_custom_properties: bool,
    /// Whether any rule, `#id` rules included, or any keyframe reads `currentColor` in a
    /// property that is read again for each element.
    pub(super) reads_current_color: bool,
    /// Whether any rule, `#id` rules included, or any keyframe reads a length in `em`.
    pub(super) reads_em: bool,
    /// Whether a keyframe reads a value that an element's scope gives: a custom property that a
    /// rule sets, its `color` or its font size.
    pub(super) keyframes_read_scopes: bool,
    /// Whether a stateless layout rule reads where one of its subject's ancestors sits among
    /// its siblings.
    pub(super) layout_reads_ancestor_position: bool,
    /// Whether any rule reads where one of its subject's ancestors sits among its siblings.
    pub(super) reads_ancestor_position: bool,
}

/// What a rule's subject needs of an element, as far as the index is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKey<'a> {
    Id(&'a str),
    Class(&'a str),
    /// The name of an attribute, which an element has as a `name=value` class entry.
    Attribute(&'a str),
    Type(&'a str),
    /// Nothing the index can tell: any element may match.
    Universal,
}

impl RuleKey<'_> {
    pub(super) fn of(selector: &ComplexSelector) -> RuleKey<'_> {
        let Some((subject, _)) = selector.segments.last() else {
            return RuleKey::Universal;
        };
        let find = |want: fn(&SelectorPart) -> Option<&str>| subject.parts.iter().find_map(want);
        if let Some(id) = find(|p| match p {
            SelectorPart::Id(id) => Some(id.as_str()),
            _ => None,
        }) {
            RuleKey::Id(id)
        } else if let Some(class) = find(|p| match p {
            SelectorPart::Class(c) => Some(c.as_str()),
            _ => None,
        }) {
            RuleKey::Class(class)
        } else if let Some(name) = find(|p| match p {
            SelectorPart::Attribute { name, .. } => Some(name.as_str()),
            _ => None,
        }) {
            RuleKey::Attribute(name)
        } else if let Some(element) = find(|p| match p {
            SelectorPart::Type(t) => Some(t.as_str()),
            _ => None,
        }) {
            RuleKey::Type(element)
        } else {
            RuleKey::Universal
        }
    }
}

impl RuleIndex {
    pub(super) fn of(
        rules: &[(ComplexSelector, ElementStyle)],
        ids: &HashMap<String, ElementStyle>,
        keyframes: &HashMap<String, CssKeyframes>,
    ) -> Self {
        let mut index = RuleIndex::default();
        let stops: Vec<&ElementStyle> = keyframes
            .values()
            .flat_map(|keyframes| keyframes.keyframes.iter().map(|stop| &stop.style))
            .collect();
        // A rule that reads `var()` may set a layout property once the variable is read for an
        // element, whatever its declarations give with the variable's fallback.
        index.stateless_layout = rules
            .iter()
            .map(|(selector, style)| {
                (style.has_layout_props()
                    || style
                        .deferred
                        .as_ref()
                        .is_some_and(|deferred| deferred.may_set_layout()))
                    && !selector.has_state()
            })
            .collect();
        index.state_scope_rules = rules
            .iter()
            .enumerate()
            .filter(|(_, (selector, style))| selector.has_state() && style.sets_inherited_values())
            .map(|(i, _)| i as u32)
            .collect();
        index.custom_property_rules = rules
            .iter()
            .enumerate()
            .filter(|(_, (_, style))| style.custom_properties.is_some())
            .map(|(i, _)| i as u32)
            .collect();
        index.sets_custom_properties = !index.custom_property_rules.is_empty()
            || ids.values().any(|style| style.custom_properties.is_some());
        index.reads_em = rules
            .iter()
            .map(|(_, style)| style)
            .chain(ids.values())
            .chain(stops.iter().copied())
            .any(|style| {
                style.deferred.as_ref().is_some_and(|deferred| {
                    deferred
                        .reads()
                        .iter()
                        .any(|name| name == EM || name == PARENT_EM)
                })
            });
        index.reads_current_color = rules
            .iter()
            .map(|(_, style)| style)
            .chain(ids.values())
            .chain(stops.iter().copied())
            .any(|style| {
                style.deferred.as_ref().is_some_and(|deferred| {
                    deferred.reads().iter().any(|name| name == CURRENT_COLOR)
                })
            });
        // A keyframe reads what an element's scope gives when it names a custom property that
        // some rule sets, or the color or the font size.
        let set_somewhere = |name: &String| {
            rules
                .iter()
                .map(|(_, style)| style)
                .chain(ids.values())
                .any(|style| style.custom_properties().iter().any(|(set, _)| set == name))
        };
        index.keyframes_read_scopes = stops.iter().any(|style| {
            style.deferred.as_ref().is_some_and(|deferred| {
                deferred.reads().iter().any(|name| {
                    name == CURRENT_COLOR || name == EM || name == PARENT_EM || set_somewhere(name)
                })
            })
        });
        index.layout_reads_ancestor_position = rules
            .iter()
            .zip(&index.stateless_layout)
            .any(|((selector, _), layout)| *layout && reads_ancestor_position(selector));
        index.reads_ancestor_position = rules
            .iter()
            .any(|(selector, _)| reads_ancestor_position(selector));
        for (i, (selector, _)) in rules.iter().enumerate() {
            let i = i as u32;
            match RuleKey::of(selector) {
                RuleKey::Id(id) => index.by_id.entry(id.to_string()).or_default().push(i),
                RuleKey::Class(class) => {
                    index.by_class.entry(class.to_string()).or_default().push(i)
                }
                RuleKey::Attribute(name) => index
                    .by_attribute
                    .entry(name.to_string())
                    .or_default()
                    .push(i),
                RuleKey::Type(element) => index
                    .by_type
                    .entry(element.to_string())
                    .or_default()
                    .push(i),
                RuleKey::Universal => index.universal.push(i),
            }
        }
        index
    }
}

/// Whether `selector` reads where an ancestor of its subject sits among its siblings: a compound
/// before the subject with a structural pseudo-class (or a `:not`, `:is` or `:has`, which may
/// hold one), or a sibling combinator between two compounds before the subject.
fn reads_ancestor_position(selector: &ComplexSelector) -> bool {
    let n = selector.segments.len();
    selector
        .segments
        .iter()
        .enumerate()
        .any(|(i, (compound, combinator))| {
            let before_subject = i + 1 < n;
            let positional = compound.parts.iter().any(|part| {
                matches!(
                    part,
                    SelectorPart::PseudoClass(_)
                        | SelectorPart::Not(_)
                        | SelectorPart::Is(_)
                        | SelectorPart::Has(_)
                )
            });
            // The combinator after compound `i` joins it to compound `i + 1`.
            let sibling_between_ancestors = i + 2 < n
                && matches!(
                    combinator,
                    Some(Combinator::AdjacentSibling | Combinator::GeneralSibling)
                );
            (before_subject && positional) || sibling_between_ancestors
        })
}

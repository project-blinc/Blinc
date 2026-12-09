//! Custom properties that rules set on elements, read by the rules that use `var()`.
//!
//! A rule can set a custom property such as `--thumb: 14px` on the elements it matches, and the
//! elements below inherit it. A declaration such as `width: var(--thumb, 18px)` then gives a
//! width that depends on the element. The parser keeps such a rule's declarations as written
//! (`ElementStyle::deferred`), and a pass that applies the rule to a node reads them again
//! with the node's custom properties, through [`RenderTree::rule_style`].
//!
//! A `currentColor` in a property such as `background` or `border-color` is read the same way,
//! as the `color` of the node: from the rules that match it, else from its parent. A length in
//! `em` is the font size of the node, found the same way.
//!
//! The custom properties of a node come from the rules that match it and its ancestors, with the
//! nearest value winning, and among the rules that match one node the highest rank winning. A
//! rule with a pointer or focus state sets none: they are read from the stateless rules, as
//! they are for the node's layout.
//!
//! A pass that applies rules to many nodes shares a [`ScopeCache`], so that a node's scope is
//! worked out once and its children build on it.

use std::borrow::Cow;
use std::sync::Arc;

use crate::css_parser::{CustomScope, Stylesheet};
use crate::element_style::ElementStyle;
use crate::tree::{LayoutNodeId, NodeMap, NodeSet};

use super::super::RenderTree;

/// The font size, in pixels, of an element that no rule and no ancestor gives one.
const DEFAULT_FONT_SIZE: f32 = 14.0;

/// The scopes worked out so far in one pass. A cache made with [`ScopeCache::in_state`] reads
/// the rules with a pointer or focus state as well, under that state.
#[derive(Default)]
pub(crate) struct ScopeCache {
    scopes: NodeMap<Arc<CustomScope>>,
    state: Option<Interaction>,
}

/// What the pointer and the focus hold.
struct Interaction {
    hovered: NodeSet,
    pressed: NodeSet,
    focused: Option<LayoutNodeId>,
}

impl ScopeCache {
    /// A cache whose scopes follow the rules that match under this state.
    pub(crate) fn in_state(
        hovered: &NodeSet,
        pressed: &NodeSet,
        focused: Option<LayoutNodeId>,
    ) -> Self {
        Self {
            scopes: NodeMap::default(),
            state: Some(Interaction {
                hovered: hovered.clone(),
                pressed: pressed.clone(),
                focused,
            }),
        }
    }
}

impl RenderTree {
    /// The custom properties of `node`: what the rules that match it set over what its parent
    /// has. The rules with a pointer or focus state count when the cache holds a state.
    pub(crate) fn custom_scope(
        &self,
        stylesheet: &Stylesheet,
        node: LayoutNodeId,
        cache: &mut ScopeCache,
    ) -> Arc<CustomScope> {
        if let Some(scope) = cache.scopes.get(&node) {
            return Arc::clone(scope);
        }
        let parent = match self.element_registry.get_parent(node) {
            Some(parent) => self.custom_scope(stylesheet, parent, cache),
            None => Arc::new(CustomScope::new()),
        };
        let rules = stylesheet.complex_rules();
        let mut matched: Vec<usize> = stylesheet
            .custom_property_rules()
            .iter()
            .map(|&i| i as usize)
            .filter(|&i| self.rule_matches(&rules[i].0, node, cache))
            .collect();
        matched.sort_by_key(|&i| (Self::rule_order(&rules[i].0, &rules[i].1), i));
        let id_rule = self
            .element_registry
            .get_id(node)
            .and_then(|id| stylesheet.id_rule_custom_properties(&id));
        let declared = matched.iter().map(|&i| &rules[i].1).chain(id_rule);
        let mut scope = CustomScope::inside(&parent, declared, stylesheet.variables());
        if stylesheet.reads_current_color() || stylesheet.reads_em() {
            scope = self.with_text_values(stylesheet, node, scope, &parent, cache);
        }
        let scope = Arc::new(scope);
        cache.scopes.insert(node, Arc::clone(&scope));
        scope
    }

    /// The scope of `node` for the keyframes of an animation that starts on it: its custom
    /// properties, `color` and font size, or an empty scope when no keyframe reads one.
    pub(crate) fn keyframe_scope(
        &self,
        stylesheet: &Stylesheet,
        node: LayoutNodeId,
    ) -> CustomScope {
        if !stylesheet.keyframes_read_scopes() {
            return CustomScope::new();
        }
        let mut cache = ScopeCache::default();
        CustomScope::clone(&self.custom_scope(stylesheet, node, &mut cache))
    }

    /// Whether a rule matches `node` as the cache reads it: a rule with a pointer or focus state
    /// only when the cache holds a state, and then under it.
    fn rule_matches(
        &self,
        selector: &crate::css_parser::ComplexSelector,
        node: LayoutNodeId,
        cache: &ScopeCache,
    ) -> bool {
        match &cache.state {
            Some(state) => self.complex_selector_matches(
                selector,
                node,
                &state.hovered,
                &state.pressed,
                state.focused,
            ),
            None => {
                let none = NodeSet::default();
                !selector.has_state()
                    && self.complex_selector_matches(selector, node, &none, &none, None)
            }
        }
    }

    /// `scope` with the `color` and the font size of `node`, which a `currentColor` and a length
    /// in `em` read. Each is the value that the rules that match the node give, the
    /// highest rank winning and, for a color, `!important` over any other. Else it is the value
    /// of the parent.
    fn with_text_values(
        &self,
        stylesheet: &Stylesheet,
        node: LayoutNodeId,
        mut scope: CustomScope,
        parent: &CustomScope,
        cache: &ScopeCache,
    ) -> CustomScope {
        let rules = stylesheet.complex_rules();
        let mut matched: Vec<usize> = self
            .candidate_rules_for(stylesheet, node)
            .into_iter()
            .filter(|&i| self.rule_matches(&rules[i].0, node, cache))
            .collect();
        matched.sort_by_key(|&i| (Self::rule_order(&rules[i].0, &rules[i].1), i));
        let id_rule = self
            .element_registry
            .get_id(node)
            .and_then(|id| stylesheet.get(&id));
        let cascade: Vec<&ElementStyle> = matched
            .iter()
            .map(|&i| &rules[i].1)
            .chain(id_rule)
            .collect();

        if stylesheet.reads_em() {
            // A rule that reads `em` in `font-size` reads the font size of the parent.
            let parent_size = parent.font_size().unwrap_or(DEFAULT_FONT_SIZE);
            let probe = scope.clone().with_font_sizes(parent_size, parent_size);
            let own_size = cascade
                .iter()
                .filter_map(|style| {
                    let read = stylesheet.style_in_scope(style, &probe);
                    read.as_ref().unwrap_or(style).font_size
                })
                .next_back()
                .unwrap_or(parent_size);
            scope = scope.with_font_sizes(parent_size, own_size);
        }

        if stylesheet.reads_current_color() {
            let (mut normal, mut important) = (None, None);
            for style in &cascade {
                let read = stylesheet.style_in_scope(style, &scope);
                let style = read.as_ref().unwrap_or(style);
                normal = style.text_color.or(normal);
                important = style
                    .important_colors
                    .as_ref()
                    .and_then(|colors| colors.color())
                    .or(important);
            }
            let built = || {
                self.render_nodes
                    .get(&node)
                    .and_then(|n| n.props.text_color)
                    .map(|[r, g, b, a]| blinc_core::Color::rgba(r, g, b, a))
            };
            let own = important.or(normal).or_else(built).map(|c| {
                let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round();
                format!("rgba({}, {}, {}, {})", byte(c.r), byte(c.g), byte(c.b), c.a)
            });
            if let Some(color) = own.or_else(|| parent.current_color().map(str::to_owned)) {
                scope = scope.with_current_color(color);
            }
        }
        scope
    }

    /// The style a rule gives `node`. The rule's own `style`, unless it reads a custom property
    /// that a rule sets for the node or an ancestor, and then its declarations read again with
    /// the node's custom properties.
    pub(crate) fn rule_style<'s>(
        &self,
        stylesheet: &Stylesheet,
        style: &'s ElementStyle,
        node: LayoutNodeId,
        cache: &mut ScopeCache,
    ) -> Cow<'s, ElementStyle> {
        if !style.reads_custom_properties() || !stylesheet.needs_custom_scopes() {
            return Cow::Borrowed(style);
        }
        let scope = self.custom_scope(stylesheet, node, cache);
        match stylesheet.style_in_scope(style, &scope) {
            Some(read) => Cow::Owned(read),
            None => Cow::Borrowed(style),
        }
    }
}

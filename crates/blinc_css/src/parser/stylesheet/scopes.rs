//! What a stylesheet says about the custom properties, `currentColor` and `em` its rules use,
//! and how a rule is read again for an element.

use super::*;

impl Stylesheet {
    /// The indices into [`Self::complex_rules`] of the rules that set a custom property on the
    /// elements they match.
    pub fn custom_property_rules(&self) -> &[u32] {
        &self.index().custom_property_rules
    }

    /// The indices into [`Self::complex_rules`] of the rules with a pointer or focus state that
    /// set a custom property, the `color` or the `font-size`. While an element matches one, the
    /// elements inside it read a scope that the stateless rules do not give.
    pub fn state_scope_rules(&self) -> &[u32] {
        &self.index().state_scope_rules
    }

    /// Whether any rule, a `#id` rule too, sets a custom property on the elements it matches.
    /// With none, `var()` reads the same for every element and no element needs a
    /// [`CustomScope`].
    pub fn sets_custom_properties(&self) -> bool {
        self.index().sets_custom_properties
    }

    /// Whether any rule reads `currentColor` in a property whose value is read again for each
    /// element, such as `background` or `border-color`.
    pub fn reads_current_color(&self) -> bool {
        self.index().reads_current_color
    }

    /// Whether any rule reads a length in `em`, which is the font size of the element.
    pub fn reads_em(&self) -> bool {
        self.index().reads_em
    }

    /// Whether an element needs a [`CustomScope`] to read the rules of this sheet: a rule sets a
    /// custom property, or reads `currentColor` or a length in `em`.
    pub fn needs_custom_scopes(&self) -> bool {
        self.sets_custom_properties() || self.reads_current_color() || self.reads_em()
    }

    /// The `#id` rule's custom properties, as the rule of the element with that id.
    pub fn id_rule_custom_properties(&self, id: &str) -> Option<&ElementStyle> {
        self.styles
            .get(id)
            .filter(|style| style.custom_properties.is_some())
    }

    /// The style of a rule that reads `var()`, as `scope` gives it: the declarations are read
    /// again with each custom property that `scope` sets, and the style that results goes over
    /// `style`. `None` when `style` reads none of the custom properties that `scope` sets, since
    /// `style` is then already what the rule gives.
    pub fn style_in_scope(
        &self,
        style: &ElementStyle,
        scope: &CustomScope,
    ) -> Option<ElementStyle> {
        let deferred = style.deferred.as_ref()?;
        if !deferred.reads().iter().any(|name| scope.contains(name)) {
            return None;
        }
        let declarations: Vec<(&str, &str)> = deferred
            .declarations
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let lookup = |name: &str| {
            scope
                .get(name)
                .map(str::to_owned)
                .or_else(|| self.variables.get(name).cloned())
        };
        let mut resolved =
            grammar::style_of_declarations(&declarations, &lookup, "", "", &mut Vec::new());
        resolved.component = style.component;
        resolved.rank_like(style);
        let mut read = style.merge(&resolved);
        read.component = style.component;
        read.deferred = None;
        Some(read)
    }
}

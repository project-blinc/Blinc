//! Textarea component - styled multi-line text input following shadcn/ui patterns
//!
//! A themed wrapper around `blinc_layout::TextArea` with consistent styling,
//! size variants, and optional label/error message support.
//!
//! # Example
//!
//! ```ignore
//! use blinc_cn::prelude::*;
//!
//! // Basic textarea
//! let bio = text_area_state();
//! cn::textarea(&bio)
//!     .placeholder("Enter your bio")
//!
//! // With rows/cols sizing (like HTML textarea)
//! cn::textarea(&content)
//!     .rows(5)
//!     .cols(40)
//!
//! // With label
//! cn::textarea(&description)
//!     .label("Description")
//!     .placeholder("Enter description...")
//!
//! // With error message
//! cn::textarea(&message)
//!     .label("Message")
//!     .error("Message is required")
//!
//! // Disabled state
//! cn::textarea(&notes)
//!     .disabled(true)
//! ```

use super::label::{LabelSize, label, new_label_id};
use super::names::{Names, name_methods};
use blinc_layout::prelude::*;
use blinc_layout::widgets::text_area::{
    SharedTextAreaState, TextArea as LayoutTextArea, text_area,
};
use blinc_theme::{ColorToken, RadiusToken, SpacingToken, ThemeState, TypographyTokens};

/// Textarea size variants (affects default dimensions)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextareaSize {
    /// Small textarea (3 rows, smaller font)
    Small,
    /// Medium/default textarea (4 rows)
    #[default]
    Medium,
    /// Large textarea (6 rows, larger font)
    Large,
}

impl TextareaSize {
    fn default_rows(&self) -> usize {
        match self {
            TextareaSize::Small => 3,
            TextareaSize::Medium => 4,
            TextareaSize::Large => 6,
        }
    }

    fn font_size(&self, typography: &TypographyTokens) -> f32 {
        match self {
            TextareaSize::Small => typography.text_xs,   // 12px
            TextareaSize::Medium => typography.text_sm,  // 14px
            TextareaSize::Large => typography.text_base, // 16px
        }
    }
}

/// Configuration for building a Textarea
#[derive(Clone)]
struct TextareaConfig {
    state: SharedTextAreaState,
    /// Caller's handle onto this field, if bound.
    textarea_ref: Option<blinc_layout::selector::TextareaRef>,
    /// Called after every edit with the new text.
    on_change: Option<blinc_layout::widgets::TextCallback>,
    size: TextareaSize,
    rows: Option<usize>,
    cols: Option<usize>,
    label: Option<blinc_layout::binding::Reactive<String>>,
    description: Option<blinc_layout::binding::Reactive<String>>,
    error: Option<blinc_layout::binding::Reactive<String>>,
    disabled: blinc_layout::binding::Reactive<bool>,
    required: bool,
    placeholder: Option<blinc_layout::binding::Reactive<String>>,
    suggestion: Option<blinc_layout::binding::Reactive<String>>,
    suggestion_keys: Option<Vec<blinc_layout::widgets::suggestion::SuggestionKey>>,
    max_length: Option<usize>,
    wrap: bool,
    width: Option<f32>,
    height: Option<f32>,
    full_width: bool,
    border_width: Option<f32>,
    corner_radius: Option<f32>,
}

impl TextareaConfig {
    fn new(state: SharedTextAreaState) -> Self {
        Self {
            state,
            textarea_ref: None,
            size: TextareaSize::default(),
            rows: None,
            cols: None,
            label: None,
            description: None,
            error: None,
            disabled: blinc_layout::binding::Reactive::Const(false),
            required: false,
            placeholder: None,
            suggestion: None,
            suggestion_keys: None,
            max_length: None,
            wrap: true,
            width: None,
            height: None,
            full_width: true,
            border_width: None,
            corner_radius: None,
            on_change: None,
        }
    }
}

/// Styled Textarea component (final built element)
pub struct Textarea {
    /// Inner element containing the complete structure
    inner: Div,
}

impl Textarea {
    /// Build from config
    fn from_config(config: TextareaConfig) -> Self {
        let theme = ThemeState::get();
        let typography = theme.typography();

        // Build the layout TextArea
        let radius = config
            .corner_radius
            .unwrap_or_else(|| theme.radius(RadiusToken::Md));

        let mut ta = text_area(&config.state);
        if let Some(textarea_ref) = &config.textarea_ref {
            ta = ta.bind(textarea_ref);
        }
        let mut ta = ta
            .font_size(config.size.font_size(&typography))
            .rounded(radius)
            .disabled(config.disabled.clone())
            .wrap(config.wrap);

        if let Some(cb) = config.on_change.clone() {
            ta = ta.on_change(move |text| cb(text));
        }

        // Apply border width if specified
        if let Some(border) = config.border_width {
            ta = ta.border_width(border);
        }

        // Apply rows/cols or use size preset
        if let Some(rows) = config.rows {
            ta = ta.rows(rows);
        } else {
            ta = ta.rows(config.size.default_rows());
        }

        if let Some(cols) = config.cols {
            ta = ta.cols(cols);
        }

        // Apply explicit dimensions if provided
        if let Some(w) = config.width {
            ta = ta.w(w);
        } else if config.full_width {
            ta = ta.w_full();
        }

        if let Some(h) = config.height {
            ta = ta.h(h);
        }

        // Apply placeholder
        if let Some(ref placeholder) = config.placeholder {
            ta = ta.placeholder(placeholder.clone());
        }

        if let Some(ref suggestion) = config.suggestion {
            ta = ta.suggestion(suggestion.clone());
        }
        if let Some(ref keys) = config.suggestion_keys {
            ta = ta.suggestion_keys(keys.iter().copied());
        }

        // Apply max length
        if let Some(max) = config.max_length {
            ta = ta.max_length(max);
        }

        // Add CSS class directly to the TextArea widget (it supports .class())
        let mut ta = ta.class("cn-textarea").class("tabindex=text");
        // The label names the field, so the label itself is hidden from
        // assistive technology.
        let label_id = config.label.is_some().then(new_label_id);
        if let Some(id) = &label_id {
            ta = ta.attr("aria-labelledby", id);
        }
        // An error marks the box `data-invalid` while it is non-empty.
        if let Some(ref error) = config.error {
            ta = ta.invalid(crate::reactive_props::non_empty(error));
        }

        // If no label, description, or error, wrap in a minimal container
        let inner =
            if config.label.is_none() && config.description.is_none() && config.error.is_none() {
                // Apply width to the wrapper div too — without this,
                // a user's `.w(N)` setter constrains the inner ta but
                // the wrapper stretches to fill its flex parent. The
                // layout_style forward on Textarea/TextareaBuilder
                // surfaces the wrapper's style to the parent, so the
                // wrapper must carry the width for it to take effect.
                let mut wrapper = div().child(ta);
                if let Some(w) = config.width {
                    wrapper = wrapper.w(w);
                } else if config.full_width {
                    wrapper = wrapper.w_full();
                }
                wrapper
            } else {
                // Build a container with label, textarea, and description/error
                let spacing = theme.spacing_value(SpacingToken::Space2);
                let mut container = div().flex_col().gap_px(spacing).h_fit();

                // Apply width to container
                if config.full_width {
                    container = container.w_full();
                } else if let Some(w) = config.width {
                    container = container.w(w);
                }

                // Label
                if let Some(label_text) = config.label.clone() {
                    let mut lbl = label(label_text)
                        .size(LabelSize::Medium)
                        .disabled(config.disabled.clone());
                    if let Some(id) = &label_id {
                        lbl = lbl.names_control(id);
                    }
                    if config.required {
                        lbl = lbl.required();
                    }
                    container = container.child(lbl);
                }

                // Textarea (added directly — TextArea has the cn-textarea class)
                container = container.child(ta);

                // The error while it is non-empty, else the description.
                if let Some(message) = crate::reactive_props::field_message(
                    &config.error,
                    &config.description,
                    typography.text_xs,
                ) {
                    container = container.child(message);
                }

                container
            };

        Self { inner }
    }

    /// Add a CSS class for selector matching
    pub fn class(mut self, name: impl AsRef<str>) -> Self {
        self.inner = self.inner.class(name);
        self
    }

    /// Set the element ID for CSS selector matching
    pub fn id(mut self, id: &str) -> Self {
        self.inner = self.inner.id(id);
        self
    }
}

impl ElementBuilder for Textarea {
    fn build(&self, tree: &mut blinc_layout::tree::LayoutTree) -> blinc_layout::tree::LayoutNodeId {
        self.inner.build(tree)
    }

    fn render_props(&self) -> blinc_layout::element::RenderProps {
        self.inner.render_props()
    }

    fn children_builders(&self) -> &[Box<dyn ElementBuilder>] {
        self.inner.children_builders()
    }

    fn element_type_id(&self) -> blinc_layout::div::ElementTypeId {
        self.inner.element_type_id()
    }

    fn layout_style(&self) -> Option<&taffy::Style> {
        self.inner.layout_style()
    }

    fn element_classes(&self) -> &[std::sync::Arc<str>] {
        self.inner.element_classes()
    }

    fn event_handlers(&self) -> Option<&blinc_layout::event_handler::EventHandlers> {
        ElementBuilder::event_handlers(&self.inner)
    }

    fn element_id(&self) -> Option<&str> {
        ElementBuilder::element_id(&self.inner)
    }
}

/// Builder for creating Textarea components with fluent API
pub struct TextareaBuilder {
    config: TextareaConfig,
    /// Cached built Textarea - built lazily on first access
    built: std::cell::OnceCell<Textarea>,
    names: Names,
}

impl TextareaBuilder {
    /// Create a new textarea builder with the given state
    pub fn new(state: &SharedTextAreaState) -> Self {
        Self {
            config: TextareaConfig::new(state.clone()),
            built: std::cell::OnceCell::new(),
            names: Names::default(),
        }
    }

    /// Get or build the inner Textarea
    fn get_or_build(&self) -> &Textarea {
        ::blinc_layout::build_once::build_once(&self.built, || {
            let mut built = Textarea::from_config(self.config.clone());
            self.names.apply_to(&mut built.inner);
            built
        })
    }

    /// Set the textarea size preset
    pub fn size(mut self, size: TextareaSize) -> Self {
        self.config.size = size;
        self
    }

    /// Set number of visible rows (like HTML textarea)
    /// Bind a [`blinc_layout::selector::TextareaRef`] to this field.
    ///
    /// The ref reads and writes the same state the field is built from,
    /// so its value methods work without waiting for a render.
    pub fn bind(mut self, textarea_ref: &blinc_layout::selector::TextareaRef) -> Self {
        self.config.textarea_ref = Some(textarea_ref.clone());
        self
    }

    pub fn rows(mut self, rows: usize) -> Self {
        self.config.rows = Some(rows);
        self
    }

    /// Set number of visible columns (like HTML textarea)
    pub fn cols(mut self, cols: usize) -> Self {
        self.config.cols = Some(cols);
        self
    }

    /// Set a label above the textarea
    pub fn label(mut self, label: impl blinc_layout::binding::IntoReactive<String>) -> Self {
        self.config.label = Some(label.into_reactive());
        self
    }

    /// Set a description/helper text below the textarea. A signal here
    /// replaces the text in place.
    pub fn description(
        mut self,
        description: impl blinc_layout::binding::IntoReactive<String>,
    ) -> Self {
        self.config.description = Some(description.into_reactive());
        self
    }

    /// Set an error message: shown in place of the description, and the box
    /// carries `data-invalid`, while it is non-empty. A signal here is
    /// followed in place, so an empty one clears the error.
    pub fn error(mut self, error: impl blinc_layout::binding::IntoReactive<String>) -> Self {
        self.config.error = Some(error.into_reactive());
        self
    }

    /// Set placeholder text. A signal here replaces the text in place.
    pub fn placeholder(
        mut self,
        placeholder: impl blinc_layout::binding::IntoReactive<String>,
    ) -> Self {
        self.config.placeholder = Some(placeholder.into_reactive());
        self
    }

    /// The text to offer at the caret: a string, Signal or Computed. The text starts where the caret
    /// was when it was set. While the caret is at the end of that line, it shows greyed after the
    /// caret. Typing the start of it shortens it, and any other edit or move hides it. Tab, the right
    /// arrow and End put it in at the caret, and `on_change` then gets the whole text.
    pub fn suggestion(
        mut self,
        suggestion: impl blinc_layout::binding::IntoReactive<String>,
    ) -> Self {
        self.config.suggestion = Some(suggestion.into_reactive());
        self
    }

    /// The keys that accept the suggestion while it shows. The default is Tab, the right arrow and
    /// End. Enter is left out unless set here, and then it accepts instead of starting a new line.
    pub fn suggestion_keys(
        mut self,
        keys: impl IntoIterator<Item = blinc_layout::widgets::suggestion::SuggestionKey>,
    ) -> Self {
        self.config.suggestion_keys = Some(keys.into_iter().collect());
        self
    }

    /// Set maximum character length
    pub fn max_length(mut self, max: usize) -> Self {
        self.config.max_length = Some(max);
        self
    }

    /// Called after every edit with the new text.
    pub fn on_change<F>(mut self, callback: F) -> Self
    where
        F: Fn(&str) + Send + Sync + 'static,
    {
        self.config.on_change = Some(std::sync::Arc::new(callback));
        self
    }

    /// Enable or disable text wrapping (default: true)
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.config.wrap = wrap;
        self
    }

    /// Disable text wrapping
    pub fn no_wrap(mut self) -> Self {
        self.config.wrap = false;
        self
    }

    /// Disable the textarea
    /// Whether it is disabled: a bool, Signal or Computed.
    pub fn disabled(mut self, disabled: impl blinc_layout::binding::IntoReactive<bool>) -> Self {
        self.config.disabled = disabled.into_reactive();
        self
    }

    /// Mark the textarea as required (shows asterisk on label)
    pub fn required(mut self) -> Self {
        self.config.required = true;
        self
    }

    /// Set a fixed width
    pub fn w(mut self, width: f32) -> Self {
        self.config.width = Some(width);
        self.config.full_width = false;
        self
    }

    /// Set a fixed height
    pub fn h(mut self, height: f32) -> Self {
        self.config.height = Some(height);
        self
    }

    /// Make the textarea fill its parent width (default)
    pub fn w_full(mut self) -> Self {
        self.config.full_width = true;
        self.config.width = None;
        self
    }

    /// Set the border width
    pub fn border_width(mut self, width: f32) -> Self {
        self.config.border_width = Some(width);
        self
    }

    /// Set the corner radius
    pub fn rounded(mut self, radius: f32) -> Self {
        self.config.corner_radius = Some(radius);
        self
    }

    /// Build the final Textarea component
    pub fn build_component(self) -> Textarea {
        let mut built = Textarea::from_config(self.config);
        self.names.apply_to(&mut built.inner);
        built
    }

    name_methods!(names);
}

impl ElementBuilder for TextareaBuilder {
    fn build(&self, tree: &mut blinc_layout::tree::LayoutTree) -> blinc_layout::tree::LayoutNodeId {
        self.get_or_build().build(tree)
    }

    fn render_props(&self) -> blinc_layout::element::RenderProps {
        self.get_or_build().render_props()
    }

    fn children_builders(&self) -> &[Box<dyn ElementBuilder>] {
        self.get_or_build().children_builders()
    }

    fn element_type_id(&self) -> blinc_layout::div::ElementTypeId {
        self.get_or_build().element_type_id()
    }

    fn layout_style(&self) -> Option<&taffy::Style> {
        self.get_or_build().layout_style()
    }

    fn element_classes(&self) -> &[std::sync::Arc<str>] {
        self.get_or_build().element_classes()
    }

    fn event_handlers(&self) -> Option<&blinc_layout::event_handler::EventHandlers> {
        ElementBuilder::event_handlers(self.get_or_build())
    }

    fn element_id(&self) -> Option<&str> {
        ElementBuilder::element_id(self.get_or_build())
    }
}

/// Create a styled textarea component
///
/// # Example
///
/// ```ignore
/// use blinc_cn::prelude::*;
///
/// let bio = text_area_state();
/// cn::textarea(&bio)
///     .label("Bio")
///     .placeholder("Tell us about yourself...")
///     .rows(5)
/// ```
pub fn textarea(state: &SharedTextAreaState) -> TextareaBuilder {
    TextareaBuilder::new(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use blinc_theme::TypographyTokens;

    fn init_theme() {
        let _ = ThemeState::try_get().unwrap_or_else(|| {
            ThemeState::init_default();
            ThemeState::get()
        });
    }

    #[test]
    fn test_textarea_size_values() {
        let typography = TypographyTokens::default();

        // Default rows for each size
        assert_eq!(TextareaSize::Small.default_rows(), 3);
        assert_eq!(TextareaSize::Medium.default_rows(), 4);
        assert_eq!(TextareaSize::Large.default_rows(), 6);

        // Font sizes
        assert_eq!(
            TextareaSize::Small.font_size(&typography),
            typography.text_xs
        );
        assert_eq!(
            TextareaSize::Medium.font_size(&typography),
            typography.text_sm
        );
        assert_eq!(
            TextareaSize::Large.font_size(&typography),
            typography.text_base
        );
    }

    #[test]
    fn test_textarea_builder() {
        init_theme();
        let state = blinc_layout::widgets::text_area::text_area_state();
        let ta = TextareaBuilder::new(&state)
            .label("Description")
            .placeholder("Enter description...")
            .rows(5)
            .size(TextareaSize::Large);

        assert_eq!(ta.config.size, TextareaSize::Large);
        assert_eq!(
            ta.config.label.as_ref().and_then(|l| l.now()).as_deref(),
            Some("Description")
        );
        assert_eq!(ta.config.rows, Some(5));
    }

    #[test]
    fn test_textarea_wrap_settings() {
        init_theme();
        let state = blinc_layout::widgets::text_area::text_area_state();

        let ta = TextareaBuilder::new(&state);
        assert!(ta.config.wrap); // Default is wrap enabled

        let ta_no_wrap = TextareaBuilder::new(&state).no_wrap();
        assert!(!ta_no_wrap.config.wrap);
    }
}

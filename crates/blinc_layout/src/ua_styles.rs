//! The default look of blinc_layout's own widgets, as a stylesheet.
//!
//! Rules sit in the `components` layer, so an application's rules override
//! them whatever their specificity, and a fluent value on an element wins over
//! them. Colours come from theme variables, so they follow the theme.

use crate::syntax::TokenType;

/// The colour of each kind of syntax token: its `--blinc-syntax-*` variable, else one made from
/// the theme's colours. The rules for the token classes and the minimap read these.
macro_rules! syntax_ink {
    (keyword) => {
        "var(--blinc-syntax-keyword, color-mix(in srgb, var(--primary) 55%, var(--error)))"
    };
    (string) => {
        "var(--blinc-syntax-string, color-mix(in srgb, var(--success) 75%, var(--text-primary)))"
    };
    (comment) => {
        "var(--blinc-syntax-comment, color-mix(in srgb, var(--text-secondary) 50%, var(--text-tertiary)))"
    };
    (number) => {
        "var(--blinc-syntax-number, color-mix(in srgb, var(--warning) 75%, var(--text-primary)))"
    };
    (type) => {
        concat!(
            "var(--blinc-syntax-type, color-mix(in srgb, ",
            "color-mix(in srgb, var(--info) 50%, var(--success)) 80%, var(--text-primary)))"
        )
    };
    (function) => {
        "var(--blinc-syntax-function, color-mix(in srgb, var(--primary) 80%, var(--text-primary)))"
    };
    (variable) => {
        "var(--blinc-syntax-variable, var(--text-primary))"
    };
    (operator) => {
        "var(--blinc-syntax-operator, var(--text-secondary))"
    };
    (lifetime) => {
        concat!("var(--blinc-syntax-lifetime, ", syntax_ink!(keyword), ")")
    };
    (macro) => {
        concat!("var(--blinc-syntax-macro, ", syntax_ink!(type), ")")
    };
    (property) => {
        concat!("var(--blinc-syntax-property, ", syntax_ink!(function), ")")
    };
    (constant) => {
        concat!("var(--blinc-syntax-constant, ", syntax_ink!(number), ")")
    };
}

/// Default rules for the layout widgets.
pub const UA_STYLES: &str = concat!(
    "@layer components {\n",
    r#"
.blinc-button {
    background: var(--primary);
    color: var(--text-inverse);
    transition:
        background-color var(--duration-fast) var(--ease-state),
        color var(--duration-fast) var(--ease-state),
        border-color var(--duration-fast) var(--ease-state);
}
.blinc-button:hover:not(:disabled) { background: var(--primary-hover); }
.blinc-button:active:not(:disabled) { background: var(--primary-active); }
.blinc-button:disabled {
    background: var(--input-bg-disabled);
    color: var(--text-tertiary);
}

/* The box is the element; fill, border colour, hover and the mark follow its
   `checked` and `disabled` attributes. Border width is set in Rust because it
   varies with the size. */
.blinc-checkbox {
    background: var(--input-bg);
    border-color: var(--border);
    border-radius: var(--radius-sm);
    color: var(--text-inverse);
    cursor: pointer;
    transition:
        background-color var(--duration-fast) var(--ease-state),
        border-color var(--duration-fast) var(--ease-state),
        transform var(--duration-fast) var(--ease-state);
}
.blinc-checkbox:hover:not(:disabled):not(:checked) { border-color: var(--border-hover); }
.blinc-checkbox:hover:not(:disabled) { transform: scale(1.05); }
.blinc-checkbox:checked {
    background: var(--primary);
    border-color: var(--primary);
}
/* A disabled box takes the disabled palette shared with the button, select
   and switch. */
.blinc-checkbox:disabled {
    background: var(--input-bg-disabled);
    border-color: var(--border-secondary);
    opacity: 0.5;
    cursor: not-allowed;
}
.blinc-checkbox-mark {
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease-state);
}
.blinc-checkbox:checked > .blinc-checkbox-mark { opacity: 1; }
.blinc-checkbox-label { color: var(--text-primary); }
.blinc-checkbox-row:disabled > .blinc-checkbox-label { color: var(--text-tertiary); }

/* The ring is the element; its border colour, the dot and the disabled fill
   follow its `checked` and `disabled` attributes. Border width is set in Rust
   because it varies with the size. */
.blinc-radio {
    background: transparent;
    border-color: var(--border-secondary);
    border-radius: var(--radius-full);
    cursor: pointer;
    transition:
        border-color var(--duration-fast) var(--ease-state),
        transform var(--duration-fastest) var(--ease-state);
}
.blinc-radio:hover:not(:disabled) {
    border-color: var(--primary);
    transform: scale(1.05, 1.05);
}
.blinc-radio:checked { border-color: var(--primary); }
.blinc-radio:disabled {
    background: var(--input-bg-disabled);
    border-color: var(--border-secondary);
    opacity: 0.5;
    cursor: not-allowed;
}
.blinc-radio-dot {
    background: var(--primary);
    border-radius: var(--radius-full);
    opacity: 0;
    transition:
        opacity var(--duration-fast) var(--ease-state),
        transform var(--duration-fastest) var(--ease-state);
}
.blinc-radio:checked > .blinc-radio-dot { opacity: 1; }
.blinc-radio-label { color: var(--text-primary); }
.blinc-radio-row:disabled > .blinc-radio-label { color: var(--text-tertiary); }
.blinc-radio-group-label { color: var(--text-secondary); }
.blinc-radio-group:disabled > .blinc-radio-group-label { color: var(--text-tertiary); }
.blinc-radio:active:not(:disabled) .blinc-radio-dot { transform: scale(0.8, 0.8); }

/* A button that stays pressed: clear when off, a faint wash of the text
   colour when on; the outline variant keeps a hairline either way. Sizes and
   variants are attributes, so one set of rules serves a toggle, and the items
   of a group that sets them for its items. */
.blinc-toggle {
    flex-direction: row;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 36px;
    min-width: 36px;
    padding: 0 12px;
    font-size: var(--text-sm);
    font-weight: 500;
    border: 1px solid transparent;
    border-radius: var(--radius-default);
    background: transparent;
    color: var(--text-primary);
    cursor: pointer;
    transition:
        background-color var(--duration-fast) var(--ease-state),
        border-color var(--duration-fast) var(--ease-state),
        transform var(--duration-faster) var(--ease-state);
}
.blinc-toggle:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text-primary) 5%, transparent);
}
.blinc-toggle:active:not(:disabled) {
    background: color-mix(in srgb, var(--text-primary) 10%, transparent);
    transform: scale(0.97);
}
.blinc-toggle[data-state="on"] {
    background: color-mix(in srgb, var(--text-primary) 10%, var(--background));
}
.blinc-toggle[data-state="on"]:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text-primary) 14%, var(--background));
}
.blinc-toggle:disabled { opacity: 0.5; cursor: not-allowed; }
.blinc-toggle[data-variant="outline"],
.blinc-toggle-group[data-variant="outline"] > .blinc-toggle {
    border-color: var(--border-secondary);
}
.blinc-toggle[data-size="sm"],
.blinc-toggle-group[data-size="sm"] > .blinc-toggle {
    height: 32px;
    min-width: 32px;
    padding: 0 8px;
    font-size: var(--text-xs);
    border-radius: var(--radius-sm);
}
.blinc-toggle[data-size="lg"],
.blinc-toggle-group[data-size="lg"] > .blinc-toggle {
    height: 40px;
    min-width: 40px;
    padding: 0 16px;
    font-size: var(--text-base);
}
.blinc-toggle > svg { flex-shrink: 0; }
.blinc-toggle-group {
    flex-direction: row;
    align-items: center;
    gap: 4px;
}

/* The field is the element: hover and focus come from the pointer and the
   router's focus, `disabled` and `data-invalid` are attributes the widget
   keeps in step with its data. An invalid value keeps its error border while
   hovered or focused. */
.blinc-ime-composition { text-decoration: underline; }
.blinc-input-suggestion { color: var(--text-tertiary); }

.blinc-input {
    background: var(--input-bg);
    border-color: var(--border-secondary);
    cursor: text;
    transition:
        background-color var(--duration-fast) var(--ease-state),
        border-color var(--duration-fast) var(--ease-state);
}
.blinc-input:hover:not(:disabled) {
    background: var(--input-bg-hover);
    border-color: var(--border-hover);
}
.blinc-input:focus:not(:disabled) {
    background: var(--input-bg-focus);
    border-color: var(--border-focus);
}
.blinc-input[data-invalid]:not(:disabled) { border-color: var(--border-error); }
.blinc-input:disabled {
    background: var(--input-bg-disabled);
    border-color: var(--border-secondary);
    cursor: not-allowed;
}

/* Text and tables. */
.blinc-link { color: var(--text-link); }
.blinc-link:hover { color: var(--primary-hover); }
.blinc-link:hover .blinc-link-hover-underline { text-decoration: underline; }
.blinc-blockquote {
    background: var(--surface-overlay);
    border-left: 4px solid var(--border);
}
.blinc-hr { background: var(--border); }
.blinc-list-marker { color: var(--text-tertiary); }
.blinc-task-box { border-color: var(--text-tertiary); }
.blinc-task-box[checked] { background: var(--text-tertiary); color: #ffffff; }
.blinc-thead, .blinc-tfoot { background: var(--surface-overlay); }
.blinc-th { color: var(--text-primary); }
.blinc-td { color: var(--text-secondary); }
.blinc-tr-alt { background: var(--accent-subtle); }
.blinc-table-separator { background: var(--border); }

/* Code blocks and the code editor. A highlighter or builder that names a colour
   sets it on the element, over these rules. The caret is drawn in
   `--blinc-code-caret`, the accent when unset, and code is set in
   `--blinc-code-font-family`, the generic monospace face when unset. */
.blinc-code {
    background: var(--surface);
    color: var(--text-primary);
    border-radius: var(--radius-md);
}
"#,
    // Syntax tokens.
    ".blinc-code-token-keyword { color: ",
    syntax_ink!(keyword),
    "; }\n",
    ".blinc-code-token-string { color: ",
    syntax_ink!(string),
    "; }\n",
    ".blinc-code-token-comment { color: ",
    syntax_ink!(comment),
    "; }\n",
    ".blinc-code-token-number { color: ",
    syntax_ink!(number),
    "; }\n",
    ".blinc-code-token-type { color: ",
    syntax_ink!(type),
    "; }\n",
    ".blinc-code-token-function { color: ",
    syntax_ink!(function),
    "; }\n",
    ".blinc-code-token-variable { color: ",
    syntax_ink!(variable),
    "; }\n",
    ".blinc-code-token-macro { color: ",
    syntax_ink!(macro),
    "; }\n",
    ".blinc-code-token-operator { color: ",
    syntax_ink!(operator),
    "; }\n",
    ".blinc-code-token-lifetime { color: ",
    syntax_ink!(lifetime),
    "; }\n",
    ".blinc-code-token-property { color: ",
    syntax_ink!(property),
    "; }\n",
    ".blinc-code-token-constant { color: ",
    syntax_ink!(constant),
    "; }\n",
    r#"
.blinc-code-line-number, .blinc-code-fold, .blinc-code-fold-hint { color: var(--text-tertiary); }
.blinc-code-active-line { background: color-mix(in srgb, var(--primary) 5%, transparent); }
.blinc-code-selection { background: var(--selection); }
.blinc-code-placeholder { color: var(--text-tertiary); }
.blinc-code-guide { background: var(--border); }
.blinc-code-bracket {
    background: color-mix(in srgb, var(--primary) 15%, transparent);
    border: 1px solid color-mix(in srgb, var(--primary) 65%, transparent);
}
.blinc-code-find-match {
    background: color-mix(in srgb, var(--warning) 25%, transparent);
    border: 1px solid var(--warning);
}
.blinc-code-find-match[data-active] { background: color-mix(in srgb, var(--warning) 50%, transparent); }
/* Inline diagnostics: underline, line tint, gutter mark and end-of-line message. */
.blinc-code-underline-error, .blinc-code-mark-error { background: var(--error); }
.blinc-code-underline-warning, .blinc-code-mark-warning { background: var(--warning); }
.blinc-code-underline-info, .blinc-code-mark-info { background: var(--info); }
.blinc-code-underline-hint, .blinc-code-mark-hint { background: var(--text-tertiary); }
.blinc-code-line-error { background: color-mix(in srgb, var(--error) 9%, transparent); }
.blinc-code-line-warning { background: color-mix(in srgb, var(--warning) 7%, transparent); }
.blinc-code-line-info { background: color-mix(in srgb, var(--info) 6%, transparent); }
.blinc-code-lens-error { color: var(--error); }
.blinc-code-lens-warning { color: var(--warning); }
.blinc-code-lens-info { color: var(--info); }
.blinc-code-lens-hint { color: var(--text-tertiary); }
/* The minimap's bars and slider are drawn by a canvas; it reads --blinc-code-minimap-line and
   --blinc-code-minimap-slider, which default to --text-primary at 40% and 8%. */
.blinc-code-minimap { border-left: 1px solid var(--border); }

/* The code editor's find and replace bar. */
.blinc-find {
    background: var(--surface-elevated);
    color: var(--text-primary);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    padding: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
}
.blinc-find-row { gap: 6px; }

/* A solid 1px border: opaque colours, and a whole-pixel width so it stays
   crisp (the plain input default is 1.5px). */
.blinc-find-input {
    height: 28px;
    background: var(--surface-overlay);
    border-width: 1px;
    border-color: var(--border-secondary);
    border-radius: var(--radius-md);
    color: var(--text-primary);
}
.blinc-find-input:hover { border-color: var(--text-secondary); }
.blinc-find-input:focus {
    background: var(--surface-overlay);
    border-color: var(--border-focus);
}

.blinc-find-button {
    border-radius: var(--radius-md);
    transition: background 120ms ease;
}
.blinc-find-button:hover { background: var(--border); }
.blinc-find-button:active { background: var(--border-hover); }

.blinc-find-toggle {
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    transition: background 120ms ease;
}
.blinc-find-toggle:hover { background: var(--border); color: var(--text-primary); }
.blinc-find-toggle--on,
.blinc-find-toggle--on:hover { background: var(--accent-subtle); color: var(--accent); }

.blinc-find-count { color: var(--text-secondary); padding: 0 6px; }
.blinc-find-count--none { color: var(--error); }

/* Media controls. The seek bar, volume level and waveform are drawn in
   `--blinc-media-track`, `--blinc-media-buffered`, `--blinc-media-progress`,
   `--blinc-media-level`, `--blinc-media-level-rest`, `--blinc-waveform-played`
   and `--blinc-waveform-unplayed`, theme colours when unset. */
.blinc-media-play-btn { background: var(--surface-elevated); color: var(--text-primary); }
.blinc-media-time, .blinc-media-volume, .blinc-video-dimensions { color: var(--text-tertiary); }
.blinc-media-mute-btn { color: var(--text-secondary); }
.blinc-media-live-badge { background: var(--error); color: #ffffff; }
"#,
    "}\n"
);

/// The colour the active stylesheet gives `css` (`var(--name, ..)` or a
/// literal), for drawing code; the theme's `fallback` without a stylesheet.
pub fn stylesheet_color(css: &str, fallback: blinc_theme::ColorToken) -> blinc_core::Color {
    crate::css_parser::active_stylesheet()
        .and_then(|sheet| sheet.resolve_color(css))
        .or_else(|| blinc_theme::ThemeState::try_get().map(|theme| theme.color(fallback)))
        .unwrap_or(blinc_core::Color::WHITE)
}

/// The value the active stylesheet gives the custom property `--{name}`, for what code reads
/// rather than draws through a rule.
pub(crate) fn stylesheet_variable(name: &str) -> Option<String> {
    crate::css_parser::active_stylesheet()
        .and_then(|sheet| sheet.get_variable(name).map(|v| v.trim().to_string()))
}

/// The colour expression for a token of `token`'s type, for drawing code. None for a custom
/// type without a rule.
pub(crate) fn token_ink(token: &TokenType) -> Option<&'static str> {
    Some(match token {
        TokenType::Keyword => syntax_ink!(keyword),
        TokenType::String => syntax_ink!(string),
        TokenType::Comment => syntax_ink!(comment),
        TokenType::Number => syntax_ink!(number),
        TokenType::Type => syntax_ink!(type),
        TokenType::Function => syntax_ink!(function),
        TokenType::Variable => syntax_ink!(variable),
        TokenType::Macro => syntax_ink!(macro),
        TokenType::Operator => syntax_ink!(operator),
        TokenType::Lifetime => syntax_ink!(lifetime),
        TokenType::Custom(name) => match name.as_str() {
            "property" => syntax_ink!(property),
            "constant" => syntax_ink!(constant),
            _ => return None,
        },
    })
}

/// Queue [`UA_STYLES`] for the runner to register, once per process. The
/// runners call this at start-up, ahead of the theme's own CSS.
pub fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| blinc_core::context_state::queue_pending_stylesheet(UA_STYLES));
}

#[cfg(test)]
mod tests {
    use super::*;
    use blinc_theme::ColorToken;

    #[test]
    fn every_syntax_token_has_a_rule_and_a_colour_from_the_theme() {
        let theme = ":root { --primary: #0000ff; --success: #00ff00; --warning: #ffaa00; \
                     --error: #ff0000; --info: #00aaff; --text-primary: #000000; \
                     --text-secondary: #333333; --text-tertiary: #666666; }";
        let sheet = crate::css_parser::Stylesheet::parse(theme).unwrap();
        let tokens = [
            TokenType::Keyword,
            TokenType::String,
            TokenType::Comment,
            TokenType::Number,
            TokenType::Type,
            TokenType::Function,
            TokenType::Variable,
            TokenType::Macro,
            TokenType::Operator,
            TokenType::Lifetime,
            TokenType::custom("property"),
            TokenType::custom("constant"),
        ];
        for token in &tokens {
            let ink = token_ink(token).unwrap();
            assert!(sheet.resolve_color(ink).is_some(), "{token:?}: {ink}");
            let rule = format!(".{} {{ color: {ink}; }}", token.css_class());
            assert!(UA_STYLES.contains(&rule), "no rule for {token:?}");
        }
        assert!(token_ink(&TokenType::custom("other")).is_none());
        assert!(crate::css_parser::Stylesheet::parse(UA_STYLES).is_ok());
    }

    #[test]
    fn no_rule_of_the_sheet_is_skipped() {
        let result = crate::css_parser::Stylesheet::parse_with_errors(UA_STYLES);
        let skipped: Vec<_> = result
            .errors
            .iter()
            .filter(|e| e.message.contains("Rule skipped"))
            .map(|e| e.message.as_str())
            .collect();
        assert!(skipped.is_empty(), "{skipped:?}");
    }

    #[test]
    fn drawing_colours_follow_a_variable_the_stylesheet_sets() {
        let css = ":root { --blinc-media-progress: #ff0000; --primary: #0000ff; }";
        let sheet = crate::css_parser::Stylesheet::parse(css).unwrap();
        crate::css_parser::set_active_stylesheet(std::sync::Arc::new(sheet));
        let progress = "var(--blinc-media-progress, var(--primary))";
        let c = stylesheet_color(progress, ColorToken::Primary);
        assert!((c.r - 1.0).abs() < 0.01 && c.b < 0.01, "{c:?}");
        // Unset, it falls back to the theme variable.
        let c = stylesheet_color(
            "var(--blinc-media-track, var(--primary))",
            ColorToken::Primary,
        );
        assert!(c.r < 0.01 && (c.b - 1.0).abs() < 0.01, "{c:?}");
    }
}

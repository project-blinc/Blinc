//! cn's stylesheet reads cleanly: no rule is skipped and no declaration is reported.

use blinc_layout::css_parser::Stylesheet;
use blinc_theme::ThemeState;

fn init() {
    static I: std::sync::Once = std::sync::Once::new();
    I.call_once(|| {
        ThemeState::init(
            blinc_theme::HybridTheme::bundle(),
            blinc_theme::ColorScheme::Dark,
        );
    });
}

#[test]
fn cn_styles_parse_with_no_diagnostic() {
    init();
    let vars = ThemeState::get().to_css_variable_map();
    let result = Stylesheet::parse_with_errors_and_variables(blinc_cn::cn_styles::CN_STYLES, &vars);
    let messages: Vec<&str> = result.errors.iter().map(|e| e.message.as_str()).collect();
    assert!(messages.is_empty(), "{messages:?}");
}

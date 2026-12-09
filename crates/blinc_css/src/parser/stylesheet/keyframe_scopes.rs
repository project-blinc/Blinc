//! `@keyframes` as the element that plays them reads them.
//!
//! A stop of an `@keyframes` rule can read `var()`, `currentColor` and a length in `em`, as a rule
//! can. The parser keeps the declarations of such a stop as written (`ElementStyle::deferred`),
//! and an animation that starts for an element reads them again with the scope of the element.

use std::borrow::Cow;

use super::*;

impl Stylesheet {
    /// Whether a keyframe reads a value that the scope of the element that plays it gives: a
    /// custom property that a rule sets, the `color` or the font size. With none, an animation
    /// reads the same for every element.
    pub fn keyframes_read_scopes(&self) -> bool {
        self.index().keyframes_read_scopes
    }

    /// The keyframes named `name`, as an element with `scope` plays them. Each stop that reads a
    /// value the scope gives is read again with it, and the keyframes themselves are returned
    /// when none does.
    pub fn keyframes_in_scope(
        &self,
        name: &str,
        scope: &CustomScope,
    ) -> Option<Cow<'_, CssKeyframes>> {
        let keyframes = self.get_keyframes(name)?;
        let read: Vec<Option<ElementStyle>> = keyframes
            .keyframes
            .iter()
            .map(|stop| self.style_in_scope(&stop.style, scope))
            .collect();
        if read.iter().all(Option::is_none) {
            return Some(Cow::Borrowed(keyframes));
        }
        let mut owned = keyframes.clone();
        for (stop, style) in owned.keyframes.iter_mut().zip(read) {
            if let Some(style) = style {
                stop.style = style;
            }
        }
        Some(Cow::Owned(owned))
    }

    /// Resolve CSS animation to full MultiKeyframeAnimation with all keyframes preserved
    ///
    /// Unlike `resolve_animation()` which only captures first/last keyframes for simple
    /// enter/exit animations, this method preserves ALL keyframes for complex multi-step
    /// animations like pulse, bounce, etc.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let css = r#"
    ///     @keyframes pulse {
    ///         0%, 100% { opacity: 1; transform: scale(1); }
    ///         50% { opacity: 0.8; transform: scale(1.05); }
    ///     }
    ///     #button { animation: pulse 1000ms ease-in-out infinite; }
    /// "#;
    /// let stylesheet = Stylesheet::parse_with_errors(css).stylesheet;
    /// if let Some(mut anim) = stylesheet.resolve_keyframe_animation("button") {
    ///     anim.start();
    ///     // Animation will interpolate through all 3 keyframes
    /// }
    /// ```
    pub fn resolve_keyframe_animation(
        &self,
        id: &str,
    ) -> Option<blinc_animation::MultiKeyframeAnimation> {
        self.resolve_keyframe_animation_in(id, None, &CustomScope::new())
    }

    /// Resolve keyframe animation for an element considering its current state
    ///
    /// This checks both the base style and state-specific styles for animations,
    /// returning a full MultiKeyframeAnimation with all keyframes preserved.
    pub fn resolve_keyframe_animation_with_state(
        &self,
        id: &str,
        state: ElementState,
    ) -> Option<blinc_animation::MultiKeyframeAnimation> {
        self.resolve_keyframe_animation_in(id, Some(state), &CustomScope::new())
    }

    /// The animation of the element with `id`, as an element with `scope` plays it. The
    /// animation of the rule for `state` comes first when it has one, then that of the base rule.
    pub fn resolve_keyframe_animation_in(
        &self,
        id: &str,
        state: Option<ElementState>,
        scope: &CustomScope,
    ) -> Option<blinc_animation::MultiKeyframeAnimation> {
        fn named<'a>(
            sheet: &Stylesheet,
            style: Option<&'a ElementStyle>,
        ) -> Option<&'a CssAnimation> {
            style
                .and_then(|style| style.animation.as_ref())
                .filter(|animation| sheet.contains_keyframes(&animation.name))
        }
        let anim_config = state
            .and_then(|state| named(self, self.get_with_state(id, state)))
            .or_else(|| named(self, self.get(id)))?;
        let keyframes = self.keyframes_in_scope(&anim_config.name, scope)?;

        let mut anim = keyframes
            .to_multi_keyframe_animation(anim_config.duration_ms, anim_config.timing.to_easing());

        // Apply CssAnimation configuration
        let iterations = if anim_config.iteration_count == 0 {
            -1 // infinite
        } else {
            anim_config.iteration_count as i32
        };
        anim.set_iterations(iterations);
        anim.set_delay(anim_config.delay_ms);
        anim.set_direction(anim_config.direction.to_play_direction());
        anim.set_fill_mode(anim_config.fill_mode.to_fill_mode());

        // Handle AlternateReverse by starting in reverse
        if anim_config.direction.starts_reversed() {
            anim.set_reversed(true);
        }

        Some(anim)
    }
}

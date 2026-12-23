//! Scroll Container Example
//!
//! This example demonstrates the scroll widget with opt-in webkit-style
//! bounce physics, glass clipping, and scroll event handling.
//!
//! Features demonstrated:
//! - `ScrollConfig::bouncy()` for opt-in bounce physics
//! - Glass elements clipping properly inside scroll
//! - Scroll event handling with delta reporting
//! - Spring animation for edge bounce
//! - Toggle between vertical and horizontal scroll directions
//! - Using reactive state system (`ctx.use_state`) for state persistence
//!
//! Run with: cargo run -p blinc_app_examples --example scroll

use blinc_app::prelude::*;
use blinc_app::windowed::WindowedContext;
use blinc_core::State;
use blinc_layout::prelude::{
    ButtonState, NoState, Scroll, ScrollConfig, ScrollPhysics, SharedScrollPhysics,
};
use std::sync::{Arc, Mutex};

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<()> {
    // Initialize tracing for logging
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    // Configure the window
    let config = WindowConfig::new("Blinc Scroll Example")
        .size(800, 600)
        .resizable(true);

    // Run the windowed application - state is managed via ctx.use_state
    blinc_app::windowed::WindowedApp::run(config, build_ui)
}

/// Build the main UI with a scroll container.
///
/// `pub` and the `(&mut WindowedContext) -> Div` signature are part of
/// the cross-target example convention: the same function runs on
/// desktop (via `WindowedApp::run`) and on web (via `WebApp::run_with_setup`
/// in the auto-generated wrapper crate under `examples/_generated/scroll/`).
pub fn build_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {
    // Use reactive state for direction - persists across rebuilds, keyed by string
    let direction_state = ctx.use_state_keyed("scroll_direction", || ScrollDirection::Vertical);
    let current_direction = direction_state.get();

    // Use reactive state for physics - persists across rebuilds
    let physics_state = ctx.use_state_keyed("scroll_physics", || {
        Arc::new(Mutex::new(ScrollPhysics::new(ScrollConfig::bouncy()))) as SharedScrollPhysics
    });
    let physics = physics_state.get();

    // Ensure physics direction matches current direction
    // (handle direction changes)
    {
        let mut p = physics.lock().unwrap();
        if p.config.direction != current_direction {
            p.set_direction(current_direction);
        }
    }

    div()
        .w(ctx.width)
        .h(ctx.height)
        .bg(Color::rgba(0.1, 0.1, 0.15, 1.0))
        .flex_col()
        .items_center()
        .p(8.0)
        .gap(5.0)
        // Title
        .child(
            h2("Scroll Container Demo")
                .weight(FontWeight::Bold)
                .color(Color::WHITE),
        )
        // Instructions
        .child(
            h3("Scroll with mouse wheel or trackpad - bounce physics at edges!")
                .color(Color::rgba(1.0, 1.0, 1.0, 0.7)),
        )
        // Direction toggle button
        .child(build_direction_toggle(ctx, &direction_state))
        // Scroll container with shared physics
        .child(build_scroll_container(ctx, &direction_state, physics))
}

/// Build the direction toggle button
fn build_direction_toggle(
    _ctx: &WindowedContext,
    current: &State<ScrollDirection>,
) -> impl ElementBuilder + use<> {
    // Get the direction state to update it on click
    let direction_signal_id = current.signal_id();
    let direction_for_label = current.clone();
    let direction_state_for_click = current.clone();

    div()
        .flex_row()
        .gap(4.0)
        .items_center()
        .child(span("Direction:").color(Color::rgba(1.0, 1.0, 1.0, 0.8)))
        .child(
            stateful::<ButtonState>()
                .initial(ButtonState::Idle)
                // When direction_state changes, refresh this element's on_state
                .deps([direction_signal_id])
                .on_state(move |ctx| {
                    let bg = match ctx.state() {
                        ButtonState::Idle => Color::rgba(0.3, 0.5, 1.0, 0.8),
                        ButtonState::Hovered => Color::rgba(0.4, 0.6, 1.0, 0.9),
                        ButtonState::Pressed => Color::rgba(0.2, 0.4, 0.9, 1.0),
                        ButtonState::Disabled => Color::rgba(0.3, 0.3, 0.35, 0.5),
                    };

                    // Read label from reactive state - always current value
                    let label = match direction_for_label.get() {
                        ScrollDirection::Vertical => "Vertical",
                        ScrollDirection::Horizontal => "Horizontal",
                        ScrollDirection::Both => "Both",
                    };

                    // Merge changes into the div

                    div()
                        .bg(bg)
                        .px(4.0)
                        .py(2.0)
                        .rounded(8.0)
                        .justify_center()
                        .items_center()
                        .child(
                            text(label)
                                .weight(FontWeight::SemiBold)
                                .color(Color::WHITE)
                                .no_wrap(),
                        )
                })
                .on_click(move |_| {
                    let current = direction_state_for_click.get();
                    let next = match current {
                        ScrollDirection::Vertical => ScrollDirection::Horizontal,
                        ScrollDirection::Horizontal => ScrollDirection::Both,
                        ScrollDirection::Both => ScrollDirection::Vertical,
                    };
                    direction_state_for_click.set(next);
                    tracing::info!("Switched to {:?} scroll", next);
                }),
        )
}

/// Build the scroll container with content
fn build_scroll_container(
    ctx: &WindowedContext,
    direction: &State<ScrollDirection>,
    physics: SharedScrollPhysics,
) -> impl ElementBuilder + use<> {
    // Calculate scroll viewport size
    let viewport_width = ctx.width - 80.0;
    let viewport_height = ctx.height - 100.0;

    // Update viewport dimensions in physics
    {
        let mut p = physics.lock().unwrap();
        p.viewport_width = viewport_width;
        p.viewport_height = viewport_height;
    }

    let direction_clone = direction.clone();
    let direction_signal_id = direction.signal_id();

    stateful::<NoState>()
        .deps([direction_signal_id])
        .on_state(move |_ctx| {
            let direction = direction_clone.get();

            // The scroll container with shared physics for state persistence
            div().child(
                Scroll::with_physics(physics.clone())
                    .w(viewport_width)
                    .h(viewport_height)
                    .rounded(24.0)
                    .bg(Color::rgba(0.15, 0.15, 0.2, 1.0))
                    .direction(direction)
                    .on_scroll(|e| {
                        tracing::info!(
                            "Scroll delta: ({:.1}, {:.1})",
                            e.scroll_delta_x,
                            e.scroll_delta_y
                        );
                    })
                    // Scrollable content - layout differs based on direction
                    .child(build_scroll_content(direction)),
            )
        })
}

/// Build the scrollable content (cards list)
fn build_scroll_content(direction: ScrollDirection) -> impl ElementBuilder + use<> {
    let is_horizontal = matches!(direction, ScrollDirection::Horizontal);

    let container = div().p(20.0).gap(16.0);

    let container = if is_horizontal {
        container.flex_row().h_full()
    } else {
        container.w_full().flex_col()
    };

    // Add many cards to create scrollable content
    container
        .child(content_card(
            "Glass Cards",
            "These glass cards demonstrate that blur effects clip properly inside the scroll container.",
            Color::rgba(0.4, 0.6, 1.0, 0.3),
            is_horizontal,
        ))
        .child(content_card(
            "Bounce Physics",
            "Scroll past the edges to see webkit-style spring bounce animation bring it back.",
            Color::rgba(1.0, 0.4, 0.6, 0.3),
            is_horizontal,
        ))
        .child(content_card(
            "Momentum Scrolling",
            "Release while scrolling to see momentum-based deceleration.",
            Color::rgba(0.4, 1.0, 0.6, 0.3),
            is_horizontal,
        ))
        .child(simple_card("Card 4", "More content to scroll through...", is_horizontal))
        .child(simple_card("Card 5", "Keep scrolling!", is_horizontal))
        .child(content_card(
            "State Machine",
            "The scroll uses a FSM with states: Idle, Scrolling, Decelerating, Bouncing.",
            Color::rgba(0.8, 0.4, 1.0, 0.3),
            is_horizontal,
        ))
        .child(simple_card("Card 7", "Almost there...", is_horizontal))
        .child(simple_card("Card 8", "A bit more content.", is_horizontal))
        .child(content_card(
            "Configurable",
            "Bounce can be disabled, spring stiffness adjusted, and friction tuned.",
            Color::rgba(1.0, 0.8, 0.2, 0.3),
            is_horizontal,
        ))
        .child(simple_card("Card 10", "Getting close to the end!", is_horizontal))
        .child(simple_card("Card 11", "One more card...", is_horizontal))
        .child(content_card(
            "End of Content",
            "You've reached the end! Scroll back or bounce.",
            Color::rgba(0.2, 0.8, 0.8, 0.3),
            is_horizontal,
        ))
}

/// Build a glass content card with title, description, and accent color
fn content_card(
    title: &str,
    description: &str,
    accent: Color,
    is_horizontal: bool,
) -> impl ElementBuilder + use<> {
    let card = div().glass().rounded(16.0).p(20.0).flex_col().gap(8.0);

    let card = if is_horizontal {
        // Fixed width, no shrinking, full height in horizontal mode
        card.w(280.0).h_full().flex_shrink_0()
    } else {
        card.w_full()
    };

    card
        // Accent bar at top
        .child(div().w_full().h(4.0).bg(accent).rounded(2.0))
        // Title
        .child(
            text(title)
                .size(24.0)
                .weight(FontWeight::Bold)
                .color(Color::WHITE),
        )
        // Description
        .child(
            text(description)
                .size(16.0)
                .color(Color::rgba(1.0, 1.0, 1.0, 0.8)),
        )
}

/// Build a simple card without glass effect
fn simple_card(title: &str, description: &str, is_horizontal: bool) -> impl ElementBuilder + use<> {
    let card = div()
        .bg(Color::rgba(0.2, 0.2, 0.25, 1.0))
        .rounded(12.0)
        .p(16.0)
        .flex_col()
        .gap(4.0);

    let card = if is_horizontal {
        // Fixed width, no shrinking, full height in horizontal mode
        card.w(200.0).h_full().flex_shrink_0()
    } else {
        card.w_full()
    };

    card.child(
        text(title)
            .size(20.0)
            .weight(FontWeight::SemiBold)
            .color(Color::WHITE),
    )
    .child(
        text(description)
            .size(14.0)
            .color(Color::rgba(1.0, 1.0, 1.0, 0.6)),
    )
}

#![cfg(feature = "headless")]
//! Rows move a scroll container's content under the clips around the container, which stay:
//! what scrolls into view under a clipping panel is drawn, text inside a clip of its own too.

use blinc_layout::div::div;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_recorder::testing::difference;
use blinc_theme::{ColorScheme, HybridTheme};

#[test]
fn code_scrolled_into_view_under_a_clipping_panel_is_drawn() {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return;
    }
    let source: String = (0..200)
        .map(|i| format!("let value_{i} = some_function({i}) + {i};\n"))
        .collect();
    for rounded in [0.0, 6.0] {
        let mut ui = Headless::new(480, 200).unwrap();
        ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
        let source = source.clone();
        ui.mount(move |_| {
            div().w(480.0).h(200.0).child(
                div()
                    .w_full()
                    .h_full()
                    .rounded(rounded)
                    .overflow_clip()
                    .child(
                        scroll()
                            .w_full()
                            .h_full()
                            .direction(ScrollDirection::Vertical)
                            // A code block clips its lines beside its gutter.
                            .child(
                                code(source.clone())
                                    .font_size(12.0)
                                    .line_numbers(true)
                                    .w_full(),
                            ),
                    ),
            )
        });
        ui.settle();
        ui.move_to(240.0, 100.0);
        for (step, frames) in [(-47.0, 3), (-47.0, 8), (40.0, 4)] {
            ui.invalidate_render_cache("test");
            ui.snapshot().unwrap();
            ui.scroll_start();
            let mut moved = None;
            for _ in 0..frames {
                ui.scroll(0.0, step);
                ui.frame(16);
                moved = Some(ui.snapshot_fast().unwrap());
            }
            ui.invalidate_render_cache("test");
            let painted = ui.snapshot().unwrap();
            let differing = difference(&moved.unwrap(), &painted, 60).differing;
            // A row a fraction of a pixel apart differs along its edges only.
            assert!(
                differing < 100,
                "radius {rounded}, {frames} frames of {step}: {differing} pixels differ"
            );
            ui.scroll_end();
            ui.scroll_momentum_end();
            ui.advance(1500);
        }
    }
}

//! A binding that moves glass moves it in the retained frame, without painting the page again.
use super::super::Headless;
use super::frame_budget::Collector;
use blinc_core::{Color, Transform, reactive::signal};
use blinc_layout::GlassMaterial;
use blinc_layout::div::div;
use blinc_layout::prelude::{NoState, stateful};

#[test]
fn moving_glass_does_not_walk_the_tree() {
    if !Headless::available() {
        return;
    }
    let mut ui = Headless::new(128, 80).unwrap();
    ui.theme(
        blinc_theme::HybridTheme::bundle(),
        blinc_theme::ColorScheme::Dark,
    );
    let at = signal((0.0f32, 0.0f32));
    ui.mount(move |_| {
        let lens = stateful::<NoState>().on_state(move |_| {
            div().w(128.0).h(80.0).child(
                div()
                    .absolute()
                    .left(0.0)
                    .top(0.0)
                    .w(40.0)
                    .h(30.0)
                    .bind_transform_from(at, |(x, y)| Transform::translate(x, y))
                    .effect(GlassMaterial::new()),
            )
        });
        div()
            .w(128.0)
            .h(80.0)
            .overflow_clip()
            .bg(Color::BLACK)
            .relative()
            .child(div().w(64.0).h(80.0).bg(Color::RED))
            .child(div().absolute().left(0.0).top(0.0).child(lens))
    });
    ui.snapshot().unwrap();
    // The first write binds the node, which takes a paint.
    at.set((8.0, 4.0));
    ui.snapshot_fast().unwrap();
    let collector = Collector::default();
    let frames = tracing::subscriber::with_default(collector.clone(), || {
        [(16.0, 8.0), (60.0, 30.0), (108.0, 66.0), (-12.0, -8.0)].map(|to| {
            at.set(to);
            collector.take();
            let moved = ui.snapshot_fast().unwrap();
            (to, collector.take(), moved)
        })
    });
    for (to, captured, moved) in frames {
        assert_eq!(captured.walker, None, "{to:?} walked the tree");
        assert!(captured.path.is_some(), "{to:?} took no fast path");
        at.set(to);
        let painted = ui.snapshot().unwrap();
        assert!(moved.data == painted.data, "{to:?} differs from a paint");
    }
}

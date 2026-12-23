//! A canvas that draws a shader or particle viewport shows it on every frame, whether the frame
//! is a full paint or a replay of the cache.
use super::gpu_pass_group_tests::frame;
use super::*;
use blinc_core::{ParticleSystemData, Sdf3DViewport};

/// A shader that paints every pixel of its viewport opaque orange.
const FLAT: &str = "
    @group(0) @binding(0) var<uniform> u: vec4<f32>;
    @vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
        var q = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
        return vec4<f32>(q[i], 0.0, 1.0);
    }
    @fragment fn fs_main() -> @location(0) vec4<f32> {
        return vec4<f32>(1.0 + u.x * 0.0, 0.5, 0.0, 1.0);
    }";

fn scene(draw: impl Fn(&mut dyn DrawContext, Rect) + Send + Sync + 'static) -> RenderTree {
    let mut tree = RenderTree::from_element(
        &div().w(160.0).h(120.0).bg(Color::BLUE).child(
            canvas(move |ctx, bounds| draw(ctx, Rect::new(0.0, 0.0, bounds.width, bounds.height)))
                .w(80.0)
                .h(60.0),
        ),
    );
    tree.compute_layout(160.0, 120.0);
    tree
}

fn state() -> RenderState {
    RenderState::new(Arc::new(Mutex::new(
        blinc_animation::AnimationScheduler::new(),
    )))
}

#[test]
#[ignore] // Requires GPU
fn a_shader_viewport_in_a_canvas_shows_on_every_frame() {
    let mut context = super::main_text_clip_tests::context(true, 1);
    let tree = scene(|ctx, rect| {
        let viewport = Sdf3DViewport {
            shader_wgsl: FLAT.to_string(),
            ..Default::default()
        };
        ctx.draw_sdf_viewport(rect, &viewport);
    });
    let state = state();
    // Full paint without motion, with motion, and through the compositor, the second frame of
    // which replays the cache.
    for mode in [0, 1, 2, 2] {
        let page = frame(&mut context, &tree, &state, mode);
        let inside = page.get_pixel(40, 30).0;
        assert_eq!(inside, [255, 128, 0, 255], "mode {mode}: inside the canvas");
        let outside = page.get_pixel(120, 100).0;
        assert!(
            outside[2] > 200 && outside[0] < 50,
            "mode {mode}: the page is still there: {outside:?}"
        );
    }
}

#[test]
#[ignore] // Requires GPU
fn a_particle_viewport_in_a_canvas_reaches_the_renderer_on_every_frame() {
    let mut context = super::main_text_clip_tests::context(true, 1);
    let tree = scene(|ctx, rect| {
        let data = {
            let mut value = ParticleSystemData::default();
            value.max_particles = 64;
            value
        };
        ctx.draw_particles(rect, &data);
    });
    let state = state();
    for mode in [0, 1, 2, 2] {
        frame(&mut context, &tree, &state, mode);
    }
    // The canvas is replayed on its own each frame, and its viewport leaves with that output.
    let overlay = context.collect_canvas_overlay(&tree, 160, 120);
    assert_eq!(overlay.particle_viewports.len(), 1);
    assert!(
        overlay.ordered_batches.is_empty() && overlay.primitives.is_empty(),
        "the viewport is the only output"
    );
}

fn scrolled(draw: impl Fn(&mut dyn DrawContext, Rect) + Send + Sync + 'static) -> RenderTree {
    let mut tree = RenderTree::from_element(
        &div().w(160.0).h(120.0).bg(Color::BLUE).child(
            scroll().id("pane").w(160.0).h(120.0).child(
                div().w(160.0).h(300.0).child(
                    canvas(move |ctx, bounds| {
                        draw(ctx, Rect::new(0.0, 0.0, bounds.width, bounds.height))
                    })
                    .w(80.0)
                    .h(60.0),
                ),
            ),
        ),
    );
    tree.compute_layout(160.0, 120.0);
    tree
}

/// Whether the canvas of `tree`, painted on rows by one frame, is replayed in place by the next.
fn replays_in_place(draw: impl Fn(&mut dyn DrawContext, Rect) + Send + Sync + 'static) -> bool {
    let mut context = super::main_text_clip_tests::context(true, 1);
    // Bound and scrolled content is painted once and moved by rows.
    context.set_promote_motion(false);
    let tree = scrolled(draw);
    frame(&mut context, &tree, &state(), 2);
    assert_eq!(
        tree.rows_canvas_paint_records().len(),
        1,
        "the canvas is on rows"
    );
    context.replay_rows_canvases(&tree)
}

#[test]
#[ignore] // Requires GPU
fn a_viewport_canvas_on_rows_is_painted_again_instead_of_replayed() {
    assert!(
        replays_in_place(|ctx, rect| {
            ctx.fill_rect(rect, 0.0.into(), Color::RED.into());
        }),
        "a canvas of rects is replayed in place"
    );
    assert!(
        !replays_in_place(|ctx, rect| {
            let viewport = Sdf3DViewport {
                shader_wgsl: FLAT.to_string(),
                ..Default::default()
            };
            ctx.draw_sdf_viewport(rect, &viewport);
        }),
        "a shader viewport cannot be moved by rows or spliced into the batch"
    );
    assert!(
        !replays_in_place(|ctx, rect| {
            ctx.draw_particles(rect, &ParticleSystemData::default());
        }),
        "a particle system cannot either"
    );
}

/// Whether the canvas of a plain page, painted by one frame, is refreshed in the batch by the next.
fn refreshes_in_place(draw: impl Fn(&mut dyn DrawContext, Rect) + Send + Sync + 'static) -> bool {
    let mut context = super::main_text_clip_tests::context(true, 1);
    let tree = scene(draw);
    frame(&mut context, &tree, &state(), 1);
    assert_eq!(
        tree.canvas_paint_records().len(),
        1,
        "the canvas is recorded"
    );
    context.redraw_canvases(&tree, 160, 120)
}

#[test]
#[ignore] // Requires GPU
fn a_viewport_canvas_is_painted_again_instead_of_refreshed_in_the_batch() {
    assert!(
        refreshes_in_place(|ctx, rect| {
            ctx.fill_rect(rect, 0.0.into(), Color::RED.into());
        }),
        "a canvas of rects is refreshed in place"
    );
    assert!(
        !refreshes_in_place(|ctx, rect| {
            let viewport = Sdf3DViewport {
                shader_wgsl: FLAT.to_string(),
                ..Default::default()
            };
            ctx.draw_sdf_viewport(rect, &viewport);
        }),
        "the frame holds the viewport of the last paint"
    );
}

/// One frame, painted in full.
fn full_paint(context: &mut RenderContext, tree: &RenderTree, state: &RenderState) {
    let (texture, view) = super::gpu_pass_group_tests::target(context, 1);
    context
        .render_tree_with_motion_opt(tree, state, 160, 120, &view, Some(&texture), false)
        .unwrap();
}

#[test]
#[ignore] // Requires GPU
fn a_viewport_canvas_that_scrolled_out_of_view_stops_forcing_paints() {
    let mut context = super::main_text_clip_tests::context(true, 1);
    context.set_promote_motion(false);
    let mut tree = scrolled(|ctx, rect| {
        let viewport = Sdf3DViewport {
            shader_wgsl: FLAT.to_string(),
            ..Default::default()
        };
        ctx.draw_sdf_viewport(rect, &viewport);
    });
    let state = state();
    full_paint(&mut context, &tree, &state);
    assert!(
        !context.replay_rows_canvases(&tree),
        "in view: rows do not move the viewport"
    );

    // The pane scrolls until the canvas, at its top, is out of the window.
    let pane = tree.query_by_id("pane").unwrap();
    tree.dispatch_scroll_chain(pane, &[pane], 50.0, 50.0, 0.0, -100.0);
    assert!(
        !context.replay_rows_canvases(&tree),
        "the frame still holds the viewport, which one paint clears"
    );
    full_paint(&mut context, &tree, &state);
    assert!(
        context.replay_rows_canvases(&tree),
        "out of view, and nothing left to clear"
    );

    // Back in view, it is drawn again.
    tree.dispatch_scroll_chain(pane, &[pane], 50.0, 50.0, 0.0, 100.0);
    assert!(!context.replay_rows_canvases(&tree), "in view again");
}

/// A pane whose content has a background of its own, with a canvas in it.
fn scrolled_on_a_background(
    draw: impl Fn(&mut dyn DrawContext, Rect) + Send + Sync + 'static,
) -> RenderTree {
    let mut tree = RenderTree::from_element(
        &div().w(160.0).h(120.0).bg(Color::BLUE).child(
            scroll().id("pane").w(160.0).h(120.0).child(
                div().w(160.0).h(300.0).bg(Color::GREEN).child(
                    canvas(move |ctx, bounds| {
                        draw(ctx, Rect::new(0.0, 0.0, bounds.width, bounds.height))
                    })
                    .w(80.0)
                    .h(60.0),
                ),
            ),
        ),
    );
    tree.compute_layout(160.0, 120.0);
    tree
}

#[test]
#[ignore] // Requires GPU
fn a_viewport_in_scroll_content_shows_over_the_background_of_its_parent() {
    let mut context = super::main_text_clip_tests::context(true, 1);
    context.set_promote_motion(false);
    let tree = scrolled_on_a_background(|ctx, rect| {
        let viewport = Sdf3DViewport {
            shader_wgsl: FLAT.to_string(),
            ..Default::default()
        };
        ctx.draw_sdf_viewport(rect, &viewport);
    });
    let state = state();
    for mode in [0, 1, 2, 2] {
        let page = frame(&mut context, &tree, &state, mode);
        assert_eq!(
            page.get_pixel(40, 30).0,
            [255, 128, 0, 255],
            "mode {mode}: inside the canvas"
        );
        let beside = page.get_pixel(120, 100).0;
        assert!(
            beside[1] > 200 && beside[0] < 50,
            "mode {mode}: the background is still there: {beside:?}"
        );
    }
}

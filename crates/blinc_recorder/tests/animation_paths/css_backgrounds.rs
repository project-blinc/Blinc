use super::*;

fn hover_fill(moving: bool, text_color: bool) -> Scene {
    hover_fill_with_handoff(moving, text_color, false)
}

fn hover_fill_with_handoff(moving: bool, text_color: bool, handoff: bool) -> Scene {
    Scene {
        name: "retained hover fill",
        steps: 24,
        step_ms: 16,
        build: Box::new(move |ui| {
            let mixed = signal(false);
            let extra = "color: white; transition: background 800ms linear, color 800ms linear;";
            let hover = if text_color { "color: black;" } else { "" };
            ui.css(&format!(
                ".tint {{ background: transparent; {extra} }}
                 .tint:hover {{ background: rgba(230, 70, 60, 0.85); {hover} }}
                 @keyframes drift {{
                 from {{ transform: translateX(-12px); opacity: 0.4; }}
                 to {{ transform: translateX(12px); opacity: 1; }}
                 }}
                 .drift {{ animation: drift 1600ms linear infinite alternate; }}
                 .tint.mix {{ transition: background 800ms linear, color 800ms linear; }}
                 .tint.mix:hover {{ color: black; }}"
            ));
            ui.mount(move |_| {
                stage().child(
                    div()
                        .w(140.0)
                        .h(96.0)
                        .when(moving, |d| d.class("drift"))
                        .child(
                            div()
                                .id("target")
                                .class("tint")
                                .class_when("mix", mixed)
                                .w(120.0)
                                .h(64.0)
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .left(12.0)
                                        .top(12.0)
                                        .w(40.0)
                                        .h(40.0)
                                        .bg(Color::TRANSPARENT),
                                )
                                .child(text("Keep this label").color(Color::WHITE)),
                        ),
                )
            });
            Box::new(move |ui, step| {
                if handoff && step == 8 {
                    mixed.set(true);
                    ui.move_to(2.0, 2.0);
                }
                if step == 0 || (handoff && step == 8) {
                    let node = ui.find("#target").unwrap();
                    let b = ui.tree().get_absolute_bounds(node).unwrap();
                    ui.move_to(b.x + b.width * 0.5, b.y + b.height * 0.5);
                }
                if handoff && step == 9 {
                    let tree = ui.tree();
                    let stable = tree.stable_id(ui.find("#target").unwrap()).unwrap();
                    assert!(
                        tree.css_anim_store()
                            .lock()
                            .unwrap()
                            .transitions
                            .get(&stable)
                            .is_some_and(
                                |t| t.is_playing && t.current_properties.text_color.is_some()
                            ),
                        "the fixture must start a text-colour transition"
                    );
                }
            })
        }),
    }
}

#[test]
fn background_only_hover_keeps_text_children_and_moving_group_retained() {
    for moving in [false, true] {
        let scene = hover_fill(moving, false);
        let Some(reference) = run(&scene, Path::Full) else {
            return;
        };
        for path in [Path::Rows, Path::Table] {
            let (frames, paths) = run_logged(&scene, path).unwrap();
            if let Ok(dir) = std::env::var("BLINC_ANIM_PATHS_OUT") {
                std::fs::create_dir_all(&dir).unwrap();
                ScreenshotExporter::save_png(
                    &sheet(&reference, &frames, &[0, 4, 8, 16, 23]),
                    format!("{dir}/background-{moving}-{path:?}.png"),
                )
                .unwrap();
            }
            let retained = paths.iter().filter(|p| !p.starts_with("full")).count();
            assert!(retained >= scene.steps - 2, "{moving} {path:?}: {paths:?}");
            assert_ne!(frames.first().unwrap().data, frames.last().unwrap().data);
            for (step, (frame, full)) in frames.iter().zip(&reference).enumerate() {
                let d = difference(frame, full, 3);
                assert!(
                    d.differing < 150,
                    "{moving} {path:?} step {step}: {} differing pixels",
                    d.differing
                );
            }
        }
    }
}

#[test]
fn text_color_with_background_keeps_the_full_paint_fallback() {
    let scene = hover_fill(false, true);
    let Some(reference) = run(&scene, Path::Full) else {
        return;
    };
    let (frames, paths) = run_logged(&scene, Path::Rows).unwrap();
    assert!(paths.iter().all(|p| p == "full"), "{paths:?}");
    for (frame, full) in frames.iter().zip(&reference) {
        assert_eq!(difference(frame, full, 3).differing, 0);
    }
}

#[test]
fn a_retained_fill_repaints_when_its_source_adds_text_color() {
    let scene = hover_fill_with_handoff(true, false, true);
    let Some(reference) = run(&scene, Path::Full) else {
        return;
    };
    for path in [Path::Rows, Path::Table] {
        let (frames, paths) = run_logged(&scene, path).unwrap();
        assert!(
            paths[..8].iter().filter(|p| !p.starts_with("full")).count() >= 6,
            "{paths:?}"
        );
        assert!(paths[9..].iter().all(|p| p == "full"), "{paths:?}");
        for (frame, full) in frames.iter().zip(&reference) {
            assert!(difference(frame, full, 3).differing < 150);
        }
    }
}

/// The pointer comes over `#target` at step 0, presses at step 12 and lets go at step 26.
fn press_scene(name: &'static str, css: &'static str, mount: fn(&mut Headless)) -> Scene {
    Scene {
        name,
        steps: 40,
        step_ms: 16,
        build: Box::new(move |ui| {
            *blinc_layout::overlay_state::overlay_stack().lock().unwrap() = Default::default();
            ui.css(css);
            mount(ui);
            Box::new(|ui, step| match step {
                0 => {
                    let node = ui.find("#target").unwrap();
                    let b = ui.tree().get_absolute_bounds(node).unwrap();
                    ui.move_to(b.x + b.width * 0.5, b.y + b.height * 0.5);
                }
                12 => {
                    ui.mouse_down();
                }
                26 => {
                    ui.mouse_up();
                }
                _ => {}
            })
        }),
    }
}

/// A button's label, hidden: a label under a scale is sampled apart from where it is painted.
const NO_LABEL: &str = ".cn-button { color: transparent; }";

const PRESS: &str = "
.press { background: rgb(40, 90, 200); transition: background 150ms linear, transform 100ms linear; }
.press:hover { background: rgb(60, 130, 230); }
.press:active { background: rgb(230, 90, 60); transform: scale(0.8); }
.corner { transform-origin: left top; }
";

fn pressed_card(ui: &mut Headless) {
    ui.mount(|_| {
        stage().child(
            div()
                .id("target")
                .class("press")
                .w(140.0)
                .h(64.0)
                .rounded(8.0)
                .flex_col()
                .child(div().w(40.0).h(20.0).bg(Color::WHITE)),
        )
    });
}

fn pressed_corner(ui: &mut Headless) {
    ui.mount(|_| {
        stage().child(
            div()
                .id("target")
                .class("press")
                .class("corner")
                .w(140.0)
                .h(64.0)
                .child(div().w(40.0).h(20.0).bg(Color::WHITE)),
        )
    });
}

fn cn_press(ui: &mut Headless) {
    ui.mount(|_| cn_stage().child(blinc_cn::cn::button("Press").id("target")));
}

fn cn_press_in_dialog(ui: &mut Headless) {
    ui.mount(|_| cn_stage());
    let _ = blinc_cn::cn::dialog()
        .content(|| div().child(blinc_cn::cn::button("Press").id("target")))
        .show();
}

/// A fill that eases while its box shrinks stays on rows, on the page and in an overlay, about
/// its `transform-origin`: only the frames that start or end a transition are painted in full,
/// and every frame matches CSS painting.
#[test]
fn a_pressed_fill_that_shrinks_stays_on_rows() {
    let mut off = Vec::new();
    for scene in [
        press_scene("a pressed card", PRESS, pressed_card),
        press_scene("a card pressed about its corner", PRESS, pressed_corner),
        press_scene("a pressed cn button", NO_LABEL, cn_press),
        press_scene(
            "a pressed cn button in a dialog",
            NO_LABEL,
            cn_press_in_dialog,
        ),
    ] {
        // `Path::Full` promotes motion, which keeps transitions off bindings.
        let Some(reference) = run(&scene, Path::Full) else {
            return;
        };
        for path in [Path::Rows, Path::Table] {
            let (frames, paths) = run_logged(&scene, path).unwrap();
            if let Ok(dir) = std::env::var("BLINC_ANIM_PATHS_OUT") {
                std::fs::create_dir_all(&dir).unwrap();
                let name = scene.name.replace(' ', "_");
                ScreenshotExporter::save_png(
                    &sheet(&reference, &frames, &[1, 6, 14, 18, 29]),
                    format!("{dir}/{name}-{path:?}.png"),
                )
                .unwrap();
            }
            let moving: Vec<usize> = (1..frames.len())
                .filter(|&i| reference[i].data != reference[i - 1].data)
                .collect();
            let in_full = moving
                .iter()
                .filter(|&&i| paths[i].starts_with("full"))
                .count();
            let worst = frames
                .iter()
                .zip(&reference)
                .map(|(a, b)| difference(a, b, 3).differing)
                .max()
                .unwrap();
            let line = format!(
                "{} on {path:?}: {in_full} of {} moving frames in full, worst {worst} px",
                scene.name,
                moving.len()
            );
            // The hover, the press and the release each start with a full paint and may end with
            // one.
            if moving.len() < 12 || in_full > 6 || worst > 24 {
                off.push(line);
            }
        }
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}

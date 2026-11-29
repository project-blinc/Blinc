//! cn dialogs, sheets, drawers and toasts entering and leaving by their CSS rules.

use super::{H, Path, Scene, W, blob, card, cn_stage, disclosure_on, pixel, run};
use blinc_cn::cn;
use blinc_cn::components::hover_card::HoverCardBuilder;
use blinc_cn::components::popover::PopoverBuilder;
use blinc_cn::components::tooltip::{TooltipBuilder, TooltipSide};
use blinc_core::Color;
use blinc_layout::InstanceKey;
use blinc_layout::div::{Div, div};
use blinc_layout::overlay_state::{overlay_stack, toast_tray};
use blinc_layout::text::text;
use blinc_recorder::Headless;
use blinc_recorder::testing::{CapturedFrame, difference};
use std::sync::atomic::{AtomicUsize, Ordering};

/// What closes the thing a scene opened.
type Close = Box<dyn Fn()>;

/// The dialog's text, hidden.
const NO_DIALOG_TEXT: &str = "
.cn-dialog .cn-dialog-title, .cn-dialog .cn-dialog-description, .cn-dialog .cn-button {
  color: transparent;
}
";

fn dialog() -> Close {
    let handle = cn::dialog()
        .title("Delete file?")
        .description("This cannot be undone.")
        .show();
    Box::new(move || handle.close())
}

fn sheet() -> Close {
    let handle = cn::sheet()
        .title("Settings")
        .description("Saved as you type.")
        .show();
    Box::new(move || handle.close())
}

fn drawer() -> Close {
    let handle = cn::drawer().title("Menu").show();
    Box::new(move || handle.close())
}

fn toast() -> Close {
    let handle = cn::toast("Saved")
        .description("Your changes are saved.")
        .duration_ms(60_000)
        .show();
    Box::new(move || handle.dismiss())
}

/// A page under an overlay that opens at step 0, or that is open already and closes then.
fn overlay_scene(
    name: &'static str,
    css: &'static str,
    open: fn() -> Close,
    closing: bool,
) -> Scene {
    Scene {
        name,
        steps: 30,
        step_ms: 16,
        build: Box::new(move |ui: &mut Headless| {
            // The stack and the tray are the process's, and each session starts without what the
            // one before it left open.
            *overlay_stack().lock().unwrap() = Default::default();
            *toast_tray().lock().unwrap() = Default::default();
            ui.css(css);
            ui.mount(|_| cn_stage().child(card(true)).child(card(true)));
            let close = closing.then(open);
            Box::new(move |_, step| {
                if step == 0 {
                    match &close {
                        Some(close) => close(),
                        None => drop(open()),
                    }
                }
            })
        }),
    }
}

/// The popups' text and icons, hidden.
const NO_POPUP_TEXT: &str = "
.cn-dropdown-menu *, .cn-context-menu *, .cn-popover-content *, .cn-tooltip, .cn-hover-card-content * {
  color: transparent;
}
";

/// A popup that grows from an edge as it enters, opened at step 0 by `open`. A widget keeps its
/// state by its key for the life of the process, so each session's `trigger` takes a key of its
/// own where the widget takes one.
fn popup_scene(
    name: &'static str,
    css: &'static str,
    trigger: fn(&str) -> Div,
    open: fn(&mut Headless),
) -> Scene {
    static SESSIONS: AtomicUsize = AtomicUsize::new(0);
    Scene {
        name,
        steps: 24,
        step_ms: 16,
        build: Box::new(move |ui: &mut Headless| {
            // Closing what the session before left open runs its close callbacks, so a widget
            // with no key of ours knows it is shut.
            overlay_stack().lock().unwrap().close_all();
            blinc_layout::widgets::overlay_stack::drain_close_callbacks();
            *overlay_stack().lock().unwrap() = Default::default();
            ui.css(css);
            let key = format!("popup-{}", SESSIONS.fetch_add(1, Ordering::Relaxed));
            ui.mount(move |_| cn_stage().child(trigger(&key)).child(card(true)));
            Box::new(move |ui, step| {
                if step == 0 {
                    open(ui);
                }
            })
        }),
    }
}

fn dropdown(css: &'static str) -> Scene {
    popup_scene(
        "cn dropdown menu opens",
        css,
        |_| {
            div().child(
                cn::dropdown_menu("Menu")
                    .item("Profile", || {})
                    .item("Settings", || {}),
            )
        },
        |ui| {
            ui.click(".cn-dropdown-trigger");
        },
    )
}

/// A popup of each kind that grows from an edge, its text hidden.
fn popups() -> Vec<Scene> {
    vec![
        dropdown(NO_POPUP_TEXT),
        popup_scene(
            "cn popover opens",
            NO_POPUP_TEXT,
            |key| {
                div().child(
                    PopoverBuilder::with_key(
                        |_| div().class("open-me").w(80.0).h(28.0).bg(Color::GRAY),
                        InstanceKey::explicit(key),
                    )
                    .content(|| div().w(160.0).h(60.0).child(text("Details"))),
                )
            },
            |ui| {
                ui.click(".open-me");
            },
        ),
        popup_scene(
            "cn tooltip opens",
            NO_POPUP_TEXT,
            |key| {
                div().p(20.0).child(
                    TooltipBuilder::with_key(
                        || div().class("tip").w(80.0).h(28.0).bg(Color::GRAY),
                        InstanceKey::explicit(key),
                    )
                    .text("Details")
                    .side(TooltipSide::Bottom)
                    .open_delay_ms(0),
                )
            },
            |ui| {
                ui.hover(".tip");
            },
        ),
        popup_scene(
            "cn hover card opens",
            NO_POPUP_TEXT,
            |key| {
                div().child(
                    HoverCardBuilder::with_key(
                        || div().class("tip").w(80.0).h(28.0).bg(Color::GRAY),
                        InstanceKey::explicit(key),
                    )
                    .content(|| div().w(160.0).h(60.0).child(text("Details")))
                    .open_delay_ms(0),
                )
            },
            |ui| {
                ui.hover(".tip");
            },
        ),
        popup_scene(
            "cn context menu opens",
            NO_POPUP_TEXT,
            |_| div(),
            |_| {
                let _ = cn::context_menu()
                    .at(120.0, 40.0)
                    .item("Cut", || {})
                    .item("Copy", || {})
                    .show();
            },
        ),
    ]
}

/// A popup grows out of the edge its `transform-origin` names, as CSS painting has it: rows draw
/// each frame as a paint that applies the animation to the node's own transform does.
#[test]
fn cn_popups_grow_from_their_origin_on_rows() {
    for scene in popups() {
        // `Path::Full` promotes motion, which keeps CSS animations off bindings.
        let (Some(css), Some(rows)) = (run(&scene, Path::Full), run(&scene, Path::Rows)) else {
            return;
        };
        for (step, (a, b)) in css.iter().zip(&rows).enumerate() {
            let d = difference(a, b, 2);
            assert!(
                d.differing <= 24 && (d.differing == 0 || d.max_channel <= 8),
                "{} step {step}: {} px, channel {}",
                scene.name,
                d.differing,
                d.max_channel
            );
        }
    }
}

/// Popups that grow out of the edge their rules name enter on rows too, and every frame matches
/// a full paint.
#[test]
fn cn_popups_enter_on_rows() {
    let mut off = Vec::new();
    for path in [Path::Rows, Path::Table] {
        for scene in popups() {
            let Some((wrong, moving, in_full)) = disclosure_on(&scene, path) else {
                return;
            };
            // Their enter is shorter than a dialog's.
            if moving < 6 || in_full > 2 || wrong.is_some() {
                off.push(format!(
                    "{} on {path:?}: {in_full} of {moving} moving frames in full, first difference {wrong:?}",
                    scene.name
                ));
            }
        }
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}

/// Overlays and toasts enter and leave on rows: no more than the frame that starts them and one
/// that ends an animation are painted in full, and every frame matches a full paint. A dialog
/// scales as it rises, and rows rasterize its text for the size it is heading to, so its text is
/// hidden here and held to its place below.
#[test]
fn cn_overlays_enter_and_leave_on_rows() {
    let mut off = Vec::new();
    for path in [Path::Rows, Path::Table] {
        for scene in [
            overlay_scene("cn dialog opens", NO_DIALOG_TEXT, dialog, false),
            overlay_scene("cn dialog closes", NO_DIALOG_TEXT, dialog, true),
            overlay_scene("cn sheet opens", "", sheet, false),
            overlay_scene("cn sheet closes", "", sheet, true),
            overlay_scene("cn drawer opens", "", drawer, false),
            overlay_scene("cn drawer closes", "", drawer, true),
            overlay_scene("cn toast enters", "", toast, false),
            overlay_scene("cn toast leaves", "", toast, true),
        ] {
            let Some((wrong, moving, in_full)) = disclosure_on(&scene, path) else {
                return;
            };
            if moving < 10 || in_full > 2 || wrong.is_some() {
                off.push(format!(
                    "{} on {path:?}: {in_full} of {moving} moving frames in full, first difference {wrong:?}",
                    scene.name
                ));
            }
        }
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}

/// The centre of the pixels of the dialog's filled button: a mark on the panel to measure its
/// movement by.
fn button_centre(frame: &CapturedFrame) -> (f32, f32) {
    blob(frame, |x, y| {
        let [r, _, b] = pixel(frame, x, y);
        // Below the page's cards, which are blue too, and showing through the fading panel.
        y > 125 && x > 170 && b > 150 && b - r > 80
    })
    .centre
}

/// While a dialog scales and rises, rows keep its text where its panel carries it: where the
/// resting text lands under the scale and offset the panel shows in that frame.
#[test]
fn a_scaling_dialog_keeps_its_text_on_its_panel() {
    const REST: usize = 29;
    // The dialog scales about its centre, the window's.
    let centre = (W as f32 / 2.0, H as f32 / 2.0);
    for path in [Path::Rows, Path::Table] {
        let Some(text) = run(&overlay_scene("cn dialog opens", "", dialog, false), path) else {
            return;
        };
        let Some(bare) = run(
            &overlay_scene("cn dialog opens", NO_DIALOG_TEXT, dialog, false),
            path,
        ) else {
            return;
        };
        // The title is all that differs in its band. One line, since lines of different
        // contrast stand out of the fade at different times.
        let title = |text: &CapturedFrame, bare: &CapturedFrame| {
            blob(text, |x, y| {
                let (p, q) = (pixel(text, x, y), pixel(bare, x, y));
                y < 90 && (0..3).map(|i| (p[i] - q[i]).abs()).sum::<i32>() > 120
            })
            .centre
        };
        let rest_button = button_centre(&bare[REST]);
        let rest_title = title(&text[REST], &bare[REST]);
        // From the frame the fading text first stands out to past the end of the animation.
        for (step, (text, bare)) in text.iter().zip(&bare).enumerate().take(20).skip(4) {
            let button = button_centre(bare);
            // The button sits to the right of the centre, so its distance gives the scale.
            let scale = (button.0 - centre.0) / (rest_button.0 - centre.0);
            let rise = button.1 - centre.1 - (rest_button.1 - centre.1) * scale;
            let expected = (
                centre.0 + (rest_title.0 - centre.0) * scale,
                centre.1 + (rest_title.1 - centre.1) * scale + rise,
            );
            let at = title(text, bare);
            let apart = (at.0 - expected.0).hypot(at.1 - expected.1);
            assert!(
                apart < 0.75,
                "step {step} on {path:?}: the text is {apart} px from its place on the panel"
            );
        }
    }
}

/// A menu's text is drawn apart from its panel, grouped with its shapes. While the menu grows
/// from its top edge, rows keep that text where CSS painting has it.
#[test]
fn a_menu_keeps_its_text_on_its_panel_on_rows() {
    for path in [Path::Rows, Path::Table] {
        let frames = |css, path| run(&dropdown(css), path);
        let (Some(text), Some(bare), Some(css_text), Some(css_bare)) = (
            frames("", path),
            frames(NO_POPUP_TEXT, path),
            frames("", Path::Full),
            frames(NO_POPUP_TEXT, Path::Full),
        ) else {
            return;
        };
        // The items are all that differs below the trigger.
        let items = |text: &CapturedFrame, bare: &CapturedFrame| {
            blob(text, |x, y| {
                let (p, q) = (pixel(text, x, y), pixel(bare, x, y));
                y > 68 && (0..3).map(|i| (p[i] - q[i]).abs()).sum::<i32>() > 60
            })
            .centre
        };
        // From the frame the fading text stands out from the panel to past the end.
        for step in 3..16 {
            let at = items(&text[step], &bare[step]);
            let wanted = items(&css_text[step], &css_bare[step]);
            // Rows place moving glyphs between pixels and a full paint may snap them, so only the
            // height, where a wrong pivot shows, is held, and to within that rounding.
            let off = (at.1 - wanted.1).abs();
            assert!(
                off < 0.6,
                "step {step} on {path:?}: the text is {off} px from where CSS painting has it"
            );
        }
    }
}

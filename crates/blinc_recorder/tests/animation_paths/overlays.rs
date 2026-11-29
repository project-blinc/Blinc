//! cn dialogs, sheets, drawers and toasts entering and leaving by their CSS rules.

use super::{H, Path, Scene, W, blob, card, cn_stage, disclosure_on, pixel, run};
use blinc_cn::cn;
use blinc_layout::overlay_state::{overlay_stack, toast_tray};
use blinc_recorder::Headless;
use blinc_recorder::testing::CapturedFrame;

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

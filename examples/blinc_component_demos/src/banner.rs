//! Record the fixtures that keep still, for the README banner: each rises into place and
//! leaves again over one loop, so it can repeat.
#[allow(dead_code)]
mod recording_config;

use blinc_component_demos::{
    DEMO_CSS, FONTS, SLUGS,
    demos::{DemoState, build},
    theme_bundle,
};
use blinc_recorder::Headless;
use blinc_theme::ColorScheme;
use std::{
    error::Error,
    fs::{self, File},
    path::{Path, PathBuf},
};

/// Frames in a loop, [`STEP_MS`] apart. `scripts/readme_banner.py` loops over as many.
const FRAMES: u32 = 96;
const STEP_MS: u32 = 60;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let output = PathBuf::from(args.next().ok_or("usage: capture-banner OUTPUT [SLUG]")?);
    if let Some(slug) = args.next() {
        return capture(&output, &slug);
    }
    let executable = std::env::current_exe()?;
    for slug in SLUGS {
        if recording_config::Fixture::load(slug).animated() {
            continue;
        }
        // A fixture owns its reactive graph, overlay stack and GPU session.
        let status = std::process::Command::new(&executable)
            .arg(&output)
            .arg(slug)
            .status()?;
        if !status.success() {
            return Err(format!("recording failed: {slug}").into());
        }
    }
    Ok(())
}

/// The fixture's content fades in and out, and the parts inside it rise one after another.
fn entrance_css() -> String {
    let period = FRAMES * STEP_MS;
    // Both ends of a loop leave the content faintly there, so no tile is ever blank.
    let mut css = format!(
        "@keyframes banner-fade {{ \
           0% {{ opacity: 0.35; transform: translateY(14px); }} \
           10% {{ opacity: 1; transform: translateY(0px); }} \
           92% {{ opacity: 1; transform: translateY(0px); }} \
           100% {{ opacity: 0.35; transform: translateY(0px); }} }} \
         @keyframes banner-rise {{ \
           0% {{ opacity: 0.25; transform: translateY(24px); }} \
           16% {{ opacity: 1; transform: translateY(0px); }} \
           94% {{ opacity: 1; transform: translateY(0px); }} \
           100% {{ opacity: 0.25; transform: translateY(24px); }} }} \
         .catalog-demo > * {{ animation: banner-fade {period}ms ease-out infinite both; }} \
         .catalog-demo > * > * {{ animation: banner-rise {period}ms ease-out infinite both; }}"
    );
    for child in 2..=8 {
        let delay = (child - 1) * 110;
        css.push_str(&format!(
            " .catalog-demo > * > *:nth-child({child}) {{ animation-delay: {delay}ms; }}"
        ));
    }
    css
}

fn capture(output: &Path, slug: &str) -> Result<(), Box<dyn Error>> {
    let dir = output.join(slug);
    fs::create_dir_all(&dir)?;
    let viewport = recording_config::Fixture::load(slug).viewport;
    let (width, height) = (viewport.width, viewport.height);
    let (pixel_width, pixel_height) = (
        (width * viewport.scale) as u16,
        (height * viewport.scale) as u16,
    );
    let mut ui = Headless::with_scale(width, height, viewport.scale as f64)?;
    ui.theme(theme_bundle(), ColorScheme::Dark)
        .css(DEMO_CSS)
        .css(&entrance_css());
    for font in FONTS {
        ui.load_font_data(font.to_vec());
    }
    let state = DemoState::default();
    let name = slug.to_string();
    ui.mount(move |ctx| build(&name, &state, (ctx.width, ctx.height)))
        .settle();
    // The first loop starts the delayed parts late; the ones after it repeat exactly.
    for _ in 0..FRAMES {
        ui.advance(STEP_MS);
        ui.snapshot_fast()?;
    }
    let mut gif = gif::Encoder::new(
        File::create(dir.join("preview.gif"))?,
        pixel_width,
        pixel_height,
        &[],
    )?;
    gif.set_repeat(gif::Repeat::Infinite)?;
    for _ in 0..FRAMES {
        ui.advance(STEP_MS);
        let mut rgba = ui.snapshot()?.data;
        let mut frame = gif::Frame::from_rgba_speed(pixel_width, pixel_height, &mut rgba, 20);
        frame.delay = (STEP_MS / 10) as u16;
        gif.write_frame(&frame)?;
    }
    println!("recorded {slug}: {width}×{height}, {FRAMES} frames");
    Ok(())
}

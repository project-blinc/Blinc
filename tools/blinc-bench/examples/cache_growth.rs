#![allow(deprecated, dead_code)]
//! A page that draws through the GPU caches nothing else trims, scrolled section by section while
//! the process footprint is printed.
//!
//! ```text
//! cargo run --release -p blinc-bench --example cache_growth
//! SCENE=particles cargo run --release -p blinc-bench --example cache_growth
//! MODE=window SCENE=sdf BLINC_BENCH_WHEEL='#sec-sdf' cargo run --release -p blinc-bench --example cache_growth
//! ```
//!
//! - `SCENE`: `all` (default), or one of `masks` (a column of tall tiles, each with its own
//!   `mask-image: url(...)`), `particles` (a particle system on a canvas) and `sdf` (a canvas that
//!   draws a shader viewport).
//! - `MODE`: `headless` (default) renders offscreen, a frame at a time, and scrolls by setting
//!   offsets, so no window is needed; `window` opens a window, which a locked screen starves of
//!   frames.
//! - `MASKS` (default 64) and `MASK_SIZE` (default 1024): how many mask files and how many pixels a
//!   side. The files go to `MASK_DIR`, which defaults to a folder under the temp directory.
//! - `DWELL` (default 300): frames spent in each canvas section, which are the frames that can
//!   add a cache entry. The page is wheeled a few pixels a frame meanwhile, so that each frame is
//!   painted in full; `STILL=1` leaves it where it is.
//! - `MOVE`: `1` (default) moves the particle emitter every frame, `0` leaves it where it is.
//! - `BAKE`: `1` (default) writes a value that changes every frame into the shader text, `0` keeps
//!   one shader.
//! - `SNAP`: a folder. Headless mode saves a PNG of the page there at the end of each section.
//!
//! Headless mode prints one line every 30 frames: the section in view and the footprint in MB.

use blinc_app::prelude::*;
use blinc_app::windowed::WindowedContext;
use blinc_core::{Color, ParticleSystemData, Rect, Sdf3DViewport, Vec3};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const TILE_H: f32 = 240.0;
const CANVAS: f32 = 360.0;

fn number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn flag(name: &str, default: bool) -> bool {
    std::env::var(name).map_or(default, |v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn scene() -> String {
    std::env::var("SCENE").unwrap_or_else(|_| "all".into())
}

/// How many times a canvas has drawn. It stands in for the clock, so two builds see the same
/// values in the same frames.
static DRAWS: AtomicU64 = AtomicU64::new(0);

fn tick() -> f32 {
    DRAWS.fetch_add(1, Ordering::Relaxed) as f32 / 60.0
}

fn mask_dir() -> PathBuf {
    std::env::var_os("MASK_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("blinc-cache-growth"))
}

fn mask_path(i: usize) -> PathBuf {
    mask_dir().join(format!("mask-{i}.png"))
}

/// A white disc whose radius depends on `i`, so no two files are the same.
fn disc(i: usize, size: usize) -> Vec<u8> {
    let radius = size as f32 * (0.25 + 0.2 * ((i % 7) as f32 / 7.0));
    let centre = size as f32 / 2.0;
    let mut pixels = vec![255u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 - centre).powi(2) + (y as f32 - centre).powi(2)).sqrt();
            pixels[(y * size + x) * 4 + 3] = if d < radius { 255 } else { 0 };
        }
    }
    pixels
}

fn png(size: usize, rgba: &[u8]) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((size * 4 + 1) * size);
    for row in rgba.chunks(size * 4) {
        raw.push(0);
        raw.extend(row);
    }
    // zlib with stored blocks, so no compressor is needed.
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        z.push(blocks.peek().is_none() as u8);
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::new();
    header.extend((size as u32).to_be_bytes());
    header.extend((size as u32).to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn write_masks(count: usize, size: usize) {
    std::fs::create_dir_all(mask_dir()).expect("mask directory");
    for i in 0..count {
        let path = mask_path(i);
        if !path.exists() {
            std::fs::write(&path, png(size, &disc(i, size))).expect("mask file");
        }
    }
}

fn stylesheet(count: usize) -> String {
    (0..count)
        .map(|i| {
            format!(
                "#tile-{i} {{ mask-image: url(\"{}\"); }}\n",
                mask_path(i).display()
            )
        })
        .collect()
}

fn marker(id: &str, label: &str) -> Div {
    div()
        .id(id)
        .w_full()
        .p(2.0)
        .child(text(label).size(16.0).color(Color::WHITE))
}

fn masks_grid(count: usize) -> Div {
    let mut grid = div().w_full().flex_col().gap(1.0).p(2.0);
    for i in 0..count {
        let hue = (i % 12) as f32 / 12.0;
        grid = grid.child(
            div()
                .id(format!("tile-{i}"))
                .w_full()
                .h(TILE_H)
                .bg(Color::rgb(
                    0.9 - 0.5 * hue,
                    0.4 + 0.3 * hue,
                    0.3 + 0.6 * hue,
                )),
        );
    }
    grid
}

fn particles_canvas() -> Canvas {
    let moving = flag("MOVE", true);
    canvas(move |ctx, bounds| {
        let t = tick();
        let data = ParticleSystemData {
            max_particles: 2000,
            emitter_position: Vec3::new(if moving { (t * 2.0).sin() } else { 0.0 }, 0.0, 0.0),
            time: t,
            delta_time: 1.0 / 60.0,
            ..Default::default()
        };
        ctx.draw_particles(Rect::new(0.0, 0.0, bounds.width, bounds.height), &data);
    })
    .w_full()
    .h(CANVAS)
}

/// A flat disc whose radius is written into the text, the way a generator would write a value
/// that animates.
fn shader(radius: f32) -> String {
    format!(
        "@group(0) @binding(0) var<uniform> u: vec4<f32>;
         struct V {{ @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> }};
         @vertex fn vs_main(@builtin(vertex_index) i: u32) -> V {{
             var q = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
             var out: V;
             out.p = vec4<f32>(q[i], 0.0, 1.0);
             out.uv = q[i] * 0.5 + vec2(0.5);
             return out;
         }}
         @fragment fn fs_main(v: V) -> @location(0) vec4<f32> {{
             let d = length(v.uv - vec2(0.5)) - {radius:.7};
             let a = select(0.0, 1.0, d < 0.0);
             return vec4<f32>(0.9 + u.x * 0.0, 0.4, 0.3, a);
         }}"
    )
}

fn sdf_canvas() -> Canvas {
    let bake = flag("BAKE", true);
    canvas(move |ctx, bounds| {
        let t = tick();
        let radius = if bake { 0.25 + 0.1 * t.sin() } else { 0.3 };
        let viewport = Sdf3DViewport {
            shader_wgsl: shader(radius),
            time: t,
            ..Default::default()
        };
        ctx.draw_sdf_viewport(Rect::new(0.0, 0.0, bounds.width, bounds.height), &viewport);
    })
    .w_full()
    .h(CANVAS)
}

/// The sections of the page, in order, as (marker id, whether a canvas section).
fn sections() -> Vec<(&'static str, bool)> {
    let all = scene() == "all";
    let mut found = Vec::new();
    if all || scene() == "masks" {
        found.push(("sec-masks", false));
    }
    if all || scene() == "particles" {
        found.push(("sec-particles", true));
    }
    if all || scene() == "sdf" {
        found.push(("sec-sdf", true));
    }
    found
}

pub fn build_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {
    let mut page = div()
        .w_full()
        .flex_col()
        .bg(Color::rgb(0.06, 0.07, 0.09))
        .child(div().w_full().h(200.0));
    for (id, _) in sections() {
        page = match id {
            "sec-masks" => page
                .child(marker(id, "Masks"))
                .child(masks_grid(number("MASKS", 64))),
            "sec-particles" => page
                .child(marker(id, "Particles"))
                .child(particles_canvas()),
            _ => page
                .child(marker(id, "Shader viewport"))
                .child(sdf_canvas()),
        };
    }
    div()
        .w(ctx.width)
        .h(ctx.height)
        .bg(Color::rgb(0.06, 0.07, 0.09))
        .child(
            scroll()
                .w_full()
                .h_full()
                .child(page.child(div().w_full().h(900.0))),
        )
}

fn prepare() {
    if sections().iter().any(|(id, _)| *id == "sec-masks") {
        write_masks(number("MASKS", 64), number("MASK_SIZE", 1024));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();
    prepare();
    if std::env::var("MODE").as_deref() == Ok("window") {
        let config = WindowConfig {
            title: format!("Cache growth: {}", scene()),
            width: 480,
            height: 800,
            ..Default::default()
        };
        return blinc_app::windowed::WindowedApp::run(config, |ctx| {
            if ctx.rebuild_count == 0 {
                ctx.add_css(&stylesheet(number("MASKS", 64)));
            }
            build_ui(ctx)
        });
    }
    headless();
    Ok(())
}

/// MB in one `footprint` column value such as `759 MB` or `4096 KB`.
fn megabytes(value: &str, unit: &str) -> f64 {
    let value: f64 = value.parse().unwrap_or(0.0);
    match unit {
        u if u.starts_with("KB") => value / 1024.0,
        u if u.starts_with("GB") => value * 1024.0,
        u if u.starts_with('B') => value / (1024.0 * 1024.0),
        _ => value,
    }
}

/// The footprint of this process in MB, and the part of it that is graphics memory, from
/// `footprint`.
fn footprint_mb() -> (u64, u64) {
    let out = std::process::Command::new("footprint")
        .args(["-p", &std::process::id().to_string()])
        .output()
        .ok();
    let text = out.map_or_else(String::new, |o| {
        String::from_utf8_lossy(&o.stdout).into_owned()
    });
    let mut total = 0.0;
    let mut graphics = 0.0;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if line.contains("phys_footprint:") {
            let (_, value, unit) = (parts.next(), parts.next(), parts.next());
            total = megabytes(value.unwrap_or("0"), unit.unwrap_or("MB"));
        } else if line.contains("IOAccelerator (graphics)") {
            let (value, unit) = (parts.next(), parts.next());
            graphics = megabytes(value.unwrap_or("0"), unit.unwrap_or("MB"));
        }
    }
    (total as u64, graphics as u64)
}

fn headless() {
    use blinc_recorder::{Headless, MotionPaint};
    if !Headless::available() {
        eprintln!("no GPU adapter");
        return;
    }
    let (w, h) = (480u32, 800u32);
    blinc_theme::ThemeState::init_default();
    let mut ui = Headless::with_motion_paint_at(w, h, 2.0, MotionPaint::Vector).expect("a session");
    if sections().iter().any(|(id, _)| *id == "sec-masks") {
        ui.context().add_css(&stylesheet(number("MASKS", 64)));
    }
    ui.mount(build_ui);
    ui.settle();

    let mut frame = 0u64;
    let mut section = "top";
    let report = |ui: &mut Headless, section: &str, frame: &mut u64, force: bool| {
        ui.advance(16);
        let _ = ui.paint_timed(true);
        *frame += 1;
        if force || (*frame).is_multiple_of(30) {
            let (total, graphics) = footprint_mb();
            println!(
                "frame {:5}  {:14} {:5} MB  graphics {:5} MB",
                *frame, section, total, graphics
            );
        }
    };
    report(&mut ui, section, &mut frame, true);
    ui.move_to(4.0, h as f32 / 2.0);
    let dwell = number("DWELL", 300);
    for (id, canvas_section) in sections() {
        section = id;
        // Wheel the page until the section's marker is in the upper part of the window.
        for _ in 0..400 {
            let y = ui
                .find(&format!("#{id}"))
                .and_then(|n| ui.tree().get_absolute_bounds(n))
                .map_or(f32::MAX, |b| b.y);
            if y > 60.0 && y < h as f32 * 0.4 {
                break;
            }
            ui.scroll(0.0, if y > 60.0 { -90.0 } else { 90.0 });
            report(&mut ui, section, &mut frame, false);
        }
        if id == "sec-masks" {
            // Wheel through the grid a row at a time and past it, hold still, then come back up
            // and go down it again, timing that second pass: what a mask that was dropped costs
            // when the page is scrolled to it again.
            let rows = (number("MASKS", 64) as f32 * (TILE_H + 8.0) / 90.0) as usize + 12;
            for _ in 0..rows {
                ui.scroll(0.0, -90.0);
                report(&mut ui, section, &mut frame, false);
            }
            for _ in 0..dwell {
                report(&mut ui, section, &mut frame, false);
            }
            for _ in 0..rows {
                ui.scroll(0.0, 90.0);
                report(&mut ui, section, &mut frame, false);
            }
            let mut render_ms = Vec::new();
            for _ in 0..rows {
                ui.scroll(0.0, -90.0);
                ui.advance(16);
                render_ms.push(ui.paint_timed(true).map_or(0.0, |(_, render)| render));
            }
            render_ms.sort_by(f64::total_cmp);
            println!(
                "second pass over the grid: render median {:.1} ms, worst {:.1} ms, total {:.0} ms",
                render_ms[render_ms.len() / 2],
                render_ms[render_ms.len() - 1],
                render_ms.iter().sum::<f64>()
            );
            report(&mut ui, section, &mut frame, true);
        }
        if canvas_section {
            // A slow wheel back and forth over the section, which a window paints in full.
            // `STILL=1` leaves the page where it is, and the canvas is not rendered after its
            // first frame.
            let still = flag("STILL", false);
            for i in 0..dwell {
                if !still {
                    ui.scroll(0.0, if (i / 60) % 2 == 0 { -3.0 } else { 3.0 });
                }
                report(&mut ui, section, &mut frame, false);
            }
        }
        report(&mut ui, section, &mut frame, true);
        // `SNAP=<dir>`: save what the window shows at the end of each section.
        if let Ok(dir) = std::env::var("SNAP") {
            let picture = ui.snapshot().expect("a frame");
            blinc_recorder::ScreenshotExporter::save_png(&picture, format!("{dir}/{id}.png"))
                .expect("saved");
        }
    }
    println!("draws {}", DRAWS.load(Ordering::Relaxed));
}

//! A scripted swipe for measuring a window, off unless `BLINC_BENCH_WHEEL` is set.
//!
//! - `BLINC_BENCH_WHEEL=<.class|#id>`: wheel the page down until the first element that matches
//!   is in view, wait for the page to settle, then swipe left over its centre: six horizontal
//!   deltas, a lift, and the end of momentum, once every `BLINC_BENCH_WHEEL_PERIOD` steps (36 by
//!   default).
//! - `BLINC_BENCH_WHEEL_TURNS`: how many swipes before the process exits (40 by default).
//! - `BLINC_BENCH_WHEEL_PHYSICAL=1`: swipe the way a Magic Mouse reports one, with a touch phase,
//!   a lift, a momentum phase of decaying deltas and its end, in 13 steps by default. A shorter
//!   period starts the next touch while the momentum runs, which cuts it short.
//! - `BLINC_BENCH_WHEEL_WANDER=<px>`: while swiping, move the pointer around the element's centre
//!   by up to this many pixels, `BLINC_BENCH_WHEEL_RATE` moves a step, as a hand on the mouse does.
//! - `BLINC_BENCH_WHEEL_RATE=<n>`: with the physical shape, n scroll events a step instead of one,
//!   each with a share of the delta.
//!
//! - `BLINC_BENCH_RESIZE=<px>`: resize the window around its starting size by up to this many
//!   logical pixels a side, once per step, for `BLINC_BENCH_RESIZE_STEPS` steps (300 by default),
//!   then exit. Runs alone, without the swipe.
//!
//! The script takes 60 steps a second of wall time, whatever the window draws in between, and
//! its events go through the same input path as the platform's. Two builds fed the script get
//! the same input over the same time and can be compared by instruction count.

use blinc_layout::prelude::*;
use blinc_platform::{InputEvent, MouseEvent, ScrollPhase};
use std::cell::RefCell;

const STEP: std::time::Duration = std::time::Duration::from_micros(16_667);
const SETTLE_STEPS: u64 = 120;
const REST_STEPS: u64 = 30;
/// How long the page must be still before the element is measured.
const STILL: std::time::Duration = std::time::Duration::from_secs(3);
const SEEK_LIMIT: u64 = 400;

struct Script {
    selector: String,
    period: u64,
    turns: u64,
    physical: bool,
    rate: u64,
    wander: f32,
    centre: (f32, f32),
    step: u64,
    due: Option<std::time::Instant>,
    stage: Stage,
}

#[derive(Clone, Copy)]
enum Stage {
    Settle,
    Seek { tries: u64 },
    Still { since: std::time::Instant },
    Rest { until: u64 },
    Swipe { start: u64 },
}

thread_local! {
    static SCRIPT: RefCell<Option<Script>> = RefCell::new(
        std::env::var("BLINC_BENCH_WHEEL").ok().map(|selector| {
            let physical = number("BLINC_BENCH_WHEEL_PHYSICAL", 0) != 0;
            Script {
                selector,
                period: number("BLINC_BENCH_WHEEL_PERIOD", if physical { 13 } else { 36 })
                    .max(if physical { 4 } else { 12 }),
                turns: number("BLINC_BENCH_WHEEL_TURNS", 40).max(1),
                physical,
                rate: number("BLINC_BENCH_WHEEL_RATE", 1).max(1),
                wander: number("BLINC_BENCH_WHEEL_WANDER", 0) as f32,
                centre: (0.0, 0.0),
                step: 0,
                due: None,
                stage: Stage::Settle,
            }
        }),
    );
}

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Whether a script is running.
pub(super) fn on() -> bool {
    SCRIPT.with(|s| s.borrow().is_some()) || RESIZE.with(|r| r.borrow().is_some())
}

struct Resize {
    amplitude: f32,
    steps: u64,
    step: u64,
    base: Option<(f32, f32)>,
    due: Option<std::time::Instant>,
}

thread_local! {
    static RESIZE: RefCell<Option<Resize>> = RefCell::new(
        std::env::var("BLINC_BENCH_RESIZE")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .map(|amplitude| Resize {
                amplitude,
                steps: number("BLINC_BENCH_RESIZE_STEPS", 300),
                step: 0,
                base: None,
                due: None,
            }),
    );
}

/// The size to ask the window for now, given its logical size, and how long until the next step
/// is due. `None` while it settles and between steps.
pub(super) fn resize_next(logical: (f32, f32)) -> (Option<(u32, u32)>, std::time::Duration) {
    RESIZE.with(|r| {
        let mut guard = r.borrow_mut();
        let Some(resize) = guard.as_mut() else {
            return (None, STEP);
        };
        let now = std::time::Instant::now();
        let due = *resize.due.get_or_insert(now);
        if now < due {
            return (None, due - now);
        }
        resize.due = Some(due + STEP);
        let wait = (due + STEP).saturating_duration_since(now);
        let n = resize.step;
        resize.step += 1;
        if n < SETTLE_STEPS {
            return (None, wait);
        }
        let (w0, h0) = *resize.base.get_or_insert(logical);
        let t = (n - SETTLE_STEPS) as f32;
        if n - SETTLE_STEPS >= resize.steps {
            tracing::info!("bench resize: {} steps", resize.steps);
            std::process::exit(0);
        }
        let w = w0 + resize.amplitude * (t * 0.21).sin();
        let h = h0 + resize.amplitude * 0.6 * (t * 0.13 + 1.0).sin();
        (
            Some((w.round().max(200.0) as u32, h.round().max(200.0) as u32)),
            wait,
        )
    })
}

/// The first node in document order that matches `.class` or `#id`.
fn find(tree: &RenderTree, selector: &str) -> Option<LayoutNodeId> {
    if let Some(id) = selector.strip_prefix('#') {
        return tree.query_by_id(id);
    }
    let class = selector.strip_prefix('.')?;
    let index = tree.element_registry().class_to_nodes_index();
    let matching = index.get(class)?;
    let mut stack = vec![tree.root()?];
    while let Some(node) = stack.pop() {
        if matching.contains(&node) {
            return Some(node);
        }
        stack.extend(tree.layout_tree.children(node).into_iter().rev());
    }
    None
}

/// The events to feed now, given the tree, the window's logical size and its scale, and how long
/// until the next step is due.
pub(super) fn next(
    tree: &RenderTree,
    logical: (f32, f32),
    scale: f32,
) -> (Vec<InputEvent>, std::time::Duration) {
    SCRIPT.with(|s| {
        let mut guard = s.borrow_mut();
        let Some(script) = guard.as_mut() else {
            return (Vec::new(), STEP);
        };
        let now = std::time::Instant::now();
        let due = *script.due.get_or_insert(now);
        if now < due {
            return (Vec::new(), due - now);
        }
        script.due = Some(due + STEP);
        let wait = (due + STEP).saturating_duration_since(now);
        (step(script, tree, logical, scale), wait)
    })
}

fn step(
    script: &mut Script,
    tree: &RenderTree,
    logical: (f32, f32),
    scale: f32,
) -> Vec<InputEvent> {
    {
        let n = script.step;
        script.step += 1;
        let moved = |x: f32, y: f32| {
            InputEvent::Mouse(MouseEvent::Moved {
                x: x * scale,
                y: y * scale,
            })
        };
        let scroll = |dx: f32, dy: f32, phase: ScrollPhase| InputEvent::Scroll {
            delta_x: dx,
            delta_y: dy,
            phase,
        };
        match script.stage {
            Stage::Settle => {
                if n >= SETTLE_STEPS {
                    script.stage = Stage::Seek { tries: 0 };
                }
                Vec::new()
            }
            Stage::Seek { tries } => {
                let bounds =
                    find(tree, &script.selector).and_then(|node| tree.get_absolute_bounds(node));
                if bounds.is_some_and(|b| b.y > 60.0 && b.y + b.height < logical.1 - 20.0) {
                    script.stage = Stage::Still {
                        since: std::time::Instant::now(),
                    };
                    return Vec::new();
                }
                if tries >= SEEK_LIMIT {
                    tracing::error!("bench wheel: {} never came into view", script.selector);
                    std::process::exit(2);
                }
                script.stage = Stage::Seek { tries: tries + 1 };
                vec![
                    moved(4.0, logical.1 / 2.0),
                    scroll(0.0, -120.0, ScrollPhase::Moved),
                ]
            }
            // The page glides on after the last wheel and its scrollbar fades later; measure
            // where the element stops once both are over.
            Stage::Still { since } => {
                if since.elapsed() < STILL
                    || tree.has_animating_scroll_physics()
                    || tree.scroll_off_rows_animating()
                {
                    return Vec::new();
                }
                let bounds =
                    find(tree, &script.selector).and_then(|node| tree.get_absolute_bounds(node));
                if let Some(b) = bounds
                    && b.y > 60.0
                    && b.y + b.height < logical.1 - 20.0
                {
                    let (x, y) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
                    tracing::info!("bench wheel: {} at {b:?}", script.selector);
                    script.centre = (x, y);
                    script.stage = Stage::Rest {
                        until: n + REST_STEPS,
                    };
                    return vec![moved(x, y)];
                }
                script.stage = Stage::Seek { tries: 0 };
                Vec::new()
            }
            Stage::Rest { until } => {
                if n >= until {
                    script.stage = Stage::Swipe { start: n };
                }
                Vec::new()
            }
            Stage::Swipe { start } => {
                let turn = (n - start) / script.period;
                if turn >= script.turns {
                    tracing::info!(
                        "bench wheel: {} swipes in {} steps",
                        script.turns,
                        n - start
                    );
                    std::process::exit(0);
                }
                if script.physical {
                    let mut events =
                        physical((n - start) % script.period, script.period, script.rate);
                    if script.wander > 0.0 {
                        events.extend(wander(script, n, scale));
                    }
                    return events;
                }
                match (n - start) % script.period {
                    0 => vec![scroll(-8.0, 0.0, ScrollPhase::Started)],
                    1..=5 => vec![scroll(-8.0, 0.0, ScrollPhase::Moved)],
                    6 => vec![scroll(0.0, 0.0, ScrollPhase::Ended)],
                    f if f == script.period - 1 => {
                        vec![scroll(0.0, 0.0, ScrollPhase::MomentumEnded)]
                    }
                    _ => Vec::new(),
                }
            }
        }
    }
}

/// One swipe as the platform delivers a Magic Mouse's: the touch, the lift, the momentum phase
/// beginning with a `Started` of its own, and its end. Each `Ended` is followed by the
/// platform's `ScrollEnd`. When the period is shorter than the swipe, the next touch cuts the
/// momentum off with an `Ended` of its own.
fn physical(offset: u64, period: u64, rate: u64) -> Vec<InputEvent> {
    let scroll = |dx: f32, phase: ScrollPhase| InputEvent::Scroll {
        delta_x: dx,
        delta_y: 0.0,
        phase,
    };
    let moved = |dx: f32| {
        (0..rate)
            .map(|_| scroll(dx / rate as f32, ScrollPhase::Moved))
            .collect::<Vec<_>>()
    };
    let end = || vec![scroll(0.0, ScrollPhase::Ended), InputEvent::ScrollEnd];
    match offset {
        0 if period < 13 => [end(), vec![scroll(-8.0, ScrollPhase::Started)]].concat(),
        0 => vec![scroll(-8.0, ScrollPhase::Started)],
        1..=4 => moved(-8.0),
        5 | 12 => end(),
        6 => vec![scroll(-4.0, ScrollPhase::Started)],
        7..=11 => moved(-3.0 + 0.5 * (offset - 7) as f32),
        _ => Vec::new(),
    }
}

/// The pointer drifting around the element's centre: `rate` moves for step `n`, on two
/// incommensurate sines so it crosses the element's cells without repeating.
fn wander(script: &Script, n: u64, scale: f32) -> Vec<InputEvent> {
    let (cx, cy) = script.centre;
    (0..script.rate)
        .map(|k| {
            let t = (n * script.rate + k) as f32;
            InputEvent::Mouse(MouseEvent::Moved {
                x: (cx + script.wander * (t * 0.071).sin()) * scale,
                y: (cy + script.wander * (t * 0.047 + 1.0).sin()) * scale,
            })
        })
        .collect()
}

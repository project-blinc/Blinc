//! Script the pointer over the real page's calendar days, one hover change a frame, without
//! driving a desktop window.
//!
//! `COSTS_HOVER=<moves>` moves the pointer onto the next day in view each frame, and times what
//! the move and the frame after it cost. `COSTS_CSS=<rules>` adds rules to the page, to see what
//! a rule that a hover reaches costs. Both are safe to run with.

use super::{Headless, PathLog, Scene, bring_into_view, rest};
use std::time::Instant;

pub(super) fn run(ui: &mut Headless, log: PathLog, moves: usize) {
    assert!(bring_into_view(ui, ".cn-calendar"), "calendar in view");
    ui.scroll_end().scroll_momentum_end();
    rest(ui);

    // The centre of each day that is in the window, row by row.
    let days: Vec<(f32, f32)> = {
        let tree = ui.tree();
        let index = tree.element_registry().class_to_nodes_index();
        let mut found: Vec<_> = index
            .get("cn-calendar-day")
            .into_iter()
            .flatten()
            .filter_map(|node| tree.get_absolute_bounds(*node))
            .filter(|b| b.y > 0.0 && b.y + b.height < super::height() as f32)
            .map(|b| (b.x + b.width / 2.0, b.y + b.height / 2.0))
            .collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        found
    };
    assert!(days.len() > 8, "days in view: {}", days.len());
    println!("hover over {} days in view, {moves} moves", days.len());

    let mut scene = Scene::new(ui, log);
    let (mut input, mut total) = (Vec::new(), Vec::new());
    for i in 0..moves {
        let (x, y) = days[i % days.len()];
        let start = Instant::now();
        scene.ui.move_to(x, y);
        input.push(start.elapsed().as_secs_f64() * 1000.0);
        scene.step_at(16);
        total.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    scene.report("hover over the calendar days");
    let quantile = |samples: &[f64], p: f64| {
        let mut samples = samples.to_vec();
        samples.sort_by(f64::total_cmp);
        samples[((samples.len() as f64 * p) as usize).min(samples.len() - 1)]
    };
    println!(
        "    {moves} moves, pointer move {:.3} / {:.3} ms, move and frame {:.3} / {:.3} ms (median / p90)",
        quantile(&input, 0.5),
        quantile(&input, 0.9),
        quantile(&total, 0.5),
        quantile(&total, 0.9),
    );
}

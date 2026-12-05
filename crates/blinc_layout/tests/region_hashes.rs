//! A list that updates its rows in place keeps the stored hashes of the nodes above it current,
//! so a build that finds the list as it is now has nothing to update.

use std::sync::Mutex;

use blinc_core::Color;
use blinc_core::reactive::{Signal, signal};
use blinc_layout::binding::with_registry;
use blinc_layout::div::{Div, div};
use blinc_layout::renderer::{RenderTree, UpdateResult};

/// The pending-write queue and the reactive graph are process-wide.
static LOCK: Mutex<()> = Mutex::new(());

/// A box beside a list that sits two levels down.
fn page(items: Signal<Vec<String>>, beside: Color) -> Div {
    div()
        .w(200.0)
        .h(200.0)
        .child(div().id("beside").w(50.0).h(20.0).bg(beside))
        .child(div().flex_col().child(div().flex_col().for_each(
            items,
            |item: &String| item.clone(),
            |_: String| div().w(10.0).h(10.0),
        )))
}

struct Scene {
    tree: RenderTree,
    items: Signal<Vec<String>>,
    _guard: std::sync::MutexGuard<'static, ()>,
}

fn scene() -> Scene {
    let guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _ = blinc_layout::stateful::take_pending_partial_prop_updates();
    let _ = blinc_layout::stateful::take_pending_subtree_rebuilds();
    with_registry(|_| {});

    let items = signal(vec!["a".to_string()]);
    let mut tree = RenderTree::from_element(&page(items, Color::BLUE));
    tree.compute_layout(200.0, 200.0);
    Scene {
        tree,
        items,
        _guard: guard,
    }
}

impl Scene {
    /// What a runner does after a change: the queued writes, which update the list in place.
    fn set(&mut self, items: &[&str]) {
        self.items
            .set(items.iter().map(|s| s.to_string()).collect());
        let updates = blinc_layout::stateful::take_pending_partial_prop_updates();
        self.tree.apply_partial_property_updates(updates);
        self.tree.compute_layout(200.0, 200.0);
    }

    fn row_count(&self) -> usize {
        let root = self.tree.root().unwrap();
        let column = self.tree.layout_tree.children(root)[1];
        let list = self.tree.layout_tree.children(column)[0];
        self.tree.layout_tree.children(list).len()
    }
}

#[test]
fn a_build_that_finds_the_list_as_it_is_has_nothing_to_update() {
    let mut s = scene();
    s.set(&["a", "b", "c", "d"]);
    assert_eq!(s.row_count(), 4, "the list was updated in place");
    let again = page(s.items, Color::BLUE);
    assert_eq!(s.tree.incremental_update(&again), UpdateResult::NoChanges);
}

#[test]
fn the_same_holds_when_rows_go() {
    let mut s = scene();
    s.set(&["a", "b", "c"]);
    s.set(&[]);
    assert_eq!(s.row_count(), 0);
    let again = page(s.items, Color::BLUE);
    assert_eq!(s.tree.incremental_update(&again), UpdateResult::NoChanges);
}

#[test]
fn a_change_beside_the_list_is_still_found() {
    let mut s = scene();
    s.set(&["a", "b", "c"]);
    let again = page(s.items, Color::GREEN);
    assert_eq!(s.tree.incremental_update(&again), UpdateResult::VisualOnly);
}

#[test]
fn rows_changed_again_after_a_build_are_still_followed() {
    let mut s = scene();
    s.set(&["a", "b"]);
    let again = page(s.items, Color::BLUE);
    assert_eq!(s.tree.incremental_update(&again), UpdateResult::NoChanges);
    s.set(&["a", "b", "c", "d", "e"]);
    assert_eq!(s.row_count(), 5);
    let later = page(s.items, Color::BLUE);
    assert_eq!(s.tree.incremental_update(&later), UpdateResult::NoChanges);
}

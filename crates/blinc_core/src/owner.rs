//! Scopes that own what is created inside them.
//!
//! A signal, a computed or an effect made while an [`Owner`] is current (inside
//! [`Owner::run`]) belongs to it. Disposing the owner disposes them, then its
//! child owners, and runs the cleanups registered with [`Owner::on_cleanup`].
//! This is how a row of a list or a branch that is shown only for a while gives
//! back what building it created.
//!
//! Keyed state (`use_state_keyed`) is meant to outlive a rebuild and is never
//! owned.
//!
//! Scopes are per thread: building happens on one thread, and only what that
//! thread creates inside `run` is recorded.

use std::cell::RefCell;
use std::rc::Rc;

use crate::reactive::{
    DerivedId, EffectId, SignalId, dispose_derived, dispose_host_effect, dispose_signal,
};

thread_local! {
    static CURRENT: RefCell<Vec<Rc<RefCell<Owned>>>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct Owned {
    signals: Vec<SignalId>,
    deriveds: Vec<DerivedId>,
    effects: Vec<EffectId>,
    children: Vec<Owner>,
    cleanups: Vec<Box<dyn FnOnce()>>,
    disposed: bool,
}

/// A scope that owns what is created inside [`Owner::run`].
#[derive(Clone, Default)]
pub struct Owner(Rc<RefCell<Owned>>);

/// Keeps a scope current until it is dropped, and pops it then, even if the closure
/// panics or the code between returns early. Made by [`Owner::enter`].
pub struct OwnerGuard(#[allow(dead_code)] Pop);

/// Pops the scope `run` pushed, even if the closure panics.
struct Pop;

impl Drop for Pop {
    fn drop(&mut self) {
        CURRENT.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

impl Owner {
    /// A new scope. If one is current, it is a child of that one and goes
    /// when that one does.
    pub fn new() -> Self {
        let owner = Owner::default();
        if let Some(parent) = Self::current() {
            parent.0.borrow_mut().children.push(owner.clone());
        }
        owner
    }

    /// The scope that is current on this thread.
    pub fn current() -> Option<Owner> {
        CURRENT.with(|stack| stack.borrow().last().cloned().map(Owner))
    }

    /// Run `f` with this scope current: what `f` creates belongs to it.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        CURRENT.with(|stack| stack.borrow_mut().push(Rc::clone(&self.0)));
        let _pop = Pop;
        f()
    }

    /// Run `f` owned by no scope: what it creates is not disposed with the build or the row that
    /// happens to be running it. For what a widget makes once and shares, keyed by something that
    /// outlives a build, such as an effect registered once per signal.
    pub fn detached<R>(f: impl FnOnce() -> R) -> R {
        Owner::default().run(f)
    }

    /// Make this scope current until the returned guard is dropped: what is created meanwhile
    /// belongs to it. [`Self::run`] for code that cannot be wrapped in a closure.
    pub fn enter(&self) -> OwnerGuard {
        CURRENT.with(|stack| stack.borrow_mut().push(Rc::clone(&self.0)));
        OwnerGuard(Pop)
    }

    /// Run `cleanup` when the current scope is disposed. Without one, it
    /// never runs.
    pub fn on_cleanup(cleanup: impl FnOnce() + 'static) {
        if let Some(owner) = Self::current() {
            owner.0.borrow_mut().cleanups.push(Box::new(cleanup));
        }
    }

    /// Dispose everything this scope owns, its child scopes first. Does
    /// nothing the second time.
    pub fn dispose(&self) {
        let owned = {
            let mut owned = self.0.borrow_mut();
            if owned.disposed {
                return;
            }
            owned.disposed = true;
            std::mem::take(&mut *owned)
        };
        for child in &owned.children {
            child.dispose();
        }
        for cleanup in owned.cleanups {
            cleanup();
        }
        for effect in owned.effects {
            dispose_host_effect(effect);
        }
        for derived in owned.deriveds {
            dispose_derived(derived);
        }
        for signal in owned.signals {
            dispose_signal(signal);
        }
        self.0.borrow_mut().disposed = true;
    }

    /// Whether [`Self::dispose`] has run.
    pub fn is_disposed(&self) -> bool {
        self.0.borrow().disposed
    }
}

/// What a runner holds to build its UI under an [`Owner`].
///
/// A build that makes a fresh tree runs in a new scope, and the scopes of the builds before it are
/// disposed once the new tree has replaced the old: what a widget creates while building, the
/// computeds and above all the effects that run on each write, would otherwise live as long as the
/// process. A build whose result is merged into the existing tree is held by what the merge took
/// from it:
///
/// - It built no node and took nothing: [`Self::discard`] disposes it at once.
/// - It built no node, and the tree took its handlers and the like for the nodes that stayed:
///   [`Self::keep_until_next`] holds it until the next merge takes its own.
/// - It built nodes, which use what it made: [`Self::keep`] holds it until the next fresh tree.
///
/// Keyed state is made outside any scope and is never disposed.
#[derive(Default)]
pub struct BuildScope {
    current: Option<Owner>,
    kept: Vec<Owner>,
    supplied: Option<Owner>,
}

/// One build in progress: what is created while it is held belongs to its scope. Hand it back to
/// [`BuildScope::finish`], [`BuildScope::keep`], [`BuildScope::keep_until_next`] or
/// [`BuildScope::discard`] once the build is in place.
pub struct BuildPass {
    owner: Owner,
    enter: OwnerGuard,
}

impl BuildScope {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a build: a new scope is current until the pass is handed back or dropped. The pass is
    /// a root scope, not a child of whatever is current.
    pub fn begin(&mut self) -> BuildPass {
        let owner = Owner::default();
        let enter = owner.enter();
        BuildPass { owner, enter }
    }

    /// The build made a fresh tree, now in place: dispose what the builds before it created, the
    /// kept ones included, and hold this one's.
    pub fn finish(&mut self, pass: BuildPass) {
        let BuildPass { owner, enter } = pass;
        drop(enter);
        if let Some(previous) = self.current.replace(owner) {
            previous.dispose();
        }
        for kept in self.kept.drain(..) {
            kept.dispose();
        }
        if let Some(supplied) = self.supplied.take() {
            supplied.dispose();
        }
    }

    /// The build was merged into the tree that was there, and nodes were built from it: nothing is
    /// disposed but what an earlier merge supplied, which this one supplies again, and this
    /// build's scope goes with the next fresh tree.
    pub fn keep(&mut self, pass: BuildPass) {
        let BuildPass { owner, enter } = pass;
        drop(enter);
        if let Some(supplied) = self.supplied.take() {
            supplied.dispose();
        }
        self.kept.push(owner);
    }

    /// The build was merged into the tree that was there and built no node, but the tree took
    /// what it made for the nodes that stayed: its handlers, say. That is held until the next
    /// merge takes the same from its own build, which is when this one is disposed.
    pub fn keep_until_next(&mut self, pass: BuildPass) {
        let BuildPass { owner, enter } = pass;
        drop(enter);
        if let Some(supplied) = self.supplied.replace(owner) {
            supplied.dispose();
        }
    }

    /// The build was merged into the tree that was there, which took nothing from it: it is
    /// disposed now, and what an earlier merge supplied stays in use.
    pub fn discard(&mut self, pass: BuildPass) {
        let BuildPass { owner, enter } = pass;
        drop(enter);
        owner.dispose();
    }
}

impl Drop for BuildScope {
    /// The runner is gone (its window closed): so is what its builds created.
    fn drop(&mut self) {
        if let Some(current) = self.current.take() {
            current.dispose();
        }
        for kept in self.kept.drain(..) {
            kept.dispose();
        }
        if let Some(supplied) = self.supplied.take() {
            supplied.dispose();
        }
    }
}

fn with_current(f: impl FnOnce(&mut Owned)) {
    CURRENT.with(|stack| {
        if let Some(top) = stack.borrow().last() {
            f(&mut top.borrow_mut());
        }
    });
}

pub(crate) fn record_signal(id: SignalId) {
    with_current(|o| o.signals.push(id));
}

pub(crate) fn record_derived(id: DerivedId) {
    with_current(|o| o.deriveds.push(id));
}

pub(crate) fn record_effect(id: EffectId) {
    with_current(|o| o.effects.push(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reactive::{Signal, computed, effect, signal};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// They share the process-wide graph and each looks at what it made.
    static LOCK: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        LOCK.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn what_is_made_inside_goes_with_the_owner_and_nothing_else() {
        let _g = serial();
        let outside = signal(1_i32);
        let owner = Owner::new();
        let (inside, derived) = owner.run(|| {
            let s = signal(2_i32);
            let d = computed(move |_| s.try_get().unwrap_or(0) + 1);
            assert_eq!(d.try_get(), Some(3));
            (s, d)
        });

        owner.dispose();

        assert!(
            inside.try_get().is_none(),
            "an owned signal outlived its owner"
        );
        assert!(
            derived.try_get().is_none(),
            "an owned computed outlived its owner"
        );
        assert_eq!(
            outside.try_get(),
            Some(1),
            "a signal made outside was disposed"
        );
    }

    #[test]
    fn an_owned_effect_stops_running() {
        let _g = serial();
        let source = signal(0_i32);
        let runs = Arc::new(AtomicUsize::new(0));
        let owner = Owner::new();
        owner.run(|| {
            let runs = Arc::clone(&runs);
            let _ = effect(move |g| {
                let _ = g.get(source);
                runs.fetch_add(1, Ordering::SeqCst);
            });
        });
        let before = runs.load(Ordering::SeqCst);
        source.set(1);
        assert!(
            runs.load(Ordering::SeqCst) > before,
            "the effect did not run"
        );

        owner.dispose();
        let after = runs.load(Ordering::SeqCst);
        source.set(2);
        assert_eq!(runs.load(Ordering::SeqCst), after, "a disposed effect ran");
    }

    #[test]
    fn a_child_owner_goes_with_its_parent_and_not_the_other_way() {
        let _g = serial();
        let parent = Owner::new();
        let (child, in_parent, in_child) = parent.run(|| {
            let in_parent = signal(1_i32);
            let child = Owner::new();
            let in_child = child.run(|| signal(2_i32));
            (child, in_parent, in_child)
        });

        child.dispose();
        assert!(in_child.try_get().is_none());
        assert_eq!(
            in_parent.try_get(),
            Some(1),
            "disposing a child took the parent's"
        );

        parent.dispose();
        assert!(in_parent.try_get().is_none());
        assert!(parent.is_disposed() && child.is_disposed());
    }

    #[test]
    fn disposing_the_parent_disposes_a_child_that_was_not_yet() {
        let _g = serial();
        let parent = Owner::new();
        let (child, in_child) = parent.run(|| {
            let child = Owner::new();
            let in_child = child.run(|| signal(2_i32));
            (child, in_child)
        });

        parent.dispose();

        assert!(child.is_disposed());
        assert!(in_child.try_get().is_none());
    }

    #[test]
    fn cleanups_run_once_when_the_owner_is_disposed() {
        let _g = serial();
        let ran = Rc::new(RefCell::new(Vec::new()));
        let owner = Owner::new();
        owner.run(|| {
            let ran = Rc::clone(&ran);
            Owner::on_cleanup(move || ran.borrow_mut().push("first"));
        });
        owner.run(|| {
            let ran = Rc::clone(&ran);
            Owner::on_cleanup(move || ran.borrow_mut().push("second"));
        });
        assert!(ran.borrow().is_empty());

        owner.dispose();
        owner.dispose();

        assert_eq!(*ran.borrow(), vec!["first", "second"]);
    }

    #[test]
    fn a_scope_ends_when_its_closure_does_even_if_it_panics() {
        let _g = serial();
        let owner = Owner::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            owner.run(|| panic!("boom"));
        }));
        assert!(result.is_err());
        assert!(Owner::current().is_none(), "the scope was left current");
    }

    #[test]
    fn nothing_is_recorded_without_an_owner() {
        let _g = serial();
        assert!(Owner::current().is_none());
        let s = signal(5_i32);
        assert_eq!(s.try_get(), Some(5));
    }

    #[test]
    fn a_build_scope_disposes_the_previous_build_when_the_next_finishes() {
        let _guard = serial();
        let writes = Arc::new(AtomicUsize::new(0));
        let source = signal(0_i32);
        let mut scope = BuildScope::new();
        let build = |scope: &mut BuildScope, writes: &Arc<AtomicUsize>| {
            let pass = scope.begin();
            let counted = Arc::clone(writes);
            effect(move |g| {
                let _ = g.get(source);
                counted.fetch_add(1, Ordering::SeqCst);
            });
            pass
        };

        let first = build(&mut scope, &writes);
        scope.finish(first);
        let second = build(&mut scope, &writes);
        // Both builds' effects are live until the second finishes.
        let before = writes.load(Ordering::SeqCst);
        source.set(1);
        assert_eq!(writes.load(Ordering::SeqCst) - before, 2);

        scope.finish(second);
        let before = writes.load(Ordering::SeqCst);
        source.set(2);
        assert_eq!(
            writes.load(Ordering::SeqCst) - before,
            1,
            "only the last build's effect is left"
        );
    }

    #[test]
    fn dropping_a_build_scope_disposes_its_builds() {
        let _guard = serial();
        let runs = Arc::new(AtomicUsize::new(0));
        let source = signal(0_i32);
        let mut scope = BuildScope::new();
        for keep in [false, true] {
            let pass = scope.begin();
            let counted = Arc::clone(&runs);
            effect(move |g| {
                let _ = g.get(source);
                counted.fetch_add(1, Ordering::SeqCst);
            });
            if keep {
                scope.keep(pass);
            } else {
                scope.finish(pass);
            }
        }
        drop(scope);
        let before = runs.load(Ordering::SeqCst);
        source.set(1);
        assert_eq!(
            runs.load(Ordering::SeqCst),
            before,
            "an effect outlived its scope"
        );
    }

    #[test]
    fn a_pass_is_current_while_held_and_not_after_it_is_dropped() {
        let _guard = serial();
        let mut scope = BuildScope::new();
        let pass = scope.begin();
        assert!(Owner::current().is_some(), "a pass is current while held");
        drop(pass);
        assert!(Owner::current().is_none());
    }

    #[test]
    fn a_kept_build_lives_until_the_next_fresh_tree() {
        let _guard = serial();
        let runs = Arc::new(AtomicUsize::new(0));
        let source = signal(0_i32);
        let mut scope = BuildScope::new();
        let make = |scope: &mut BuildScope| {
            let pass = scope.begin();
            let counted = Arc::clone(&runs);
            effect(move |g| {
                let _ = g.get(source);
                counted.fetch_add(1, Ordering::SeqCst);
            });
            pass
        };
        let first = make(&mut scope);
        scope.finish(first);
        let merged = make(&mut scope);
        scope.keep(merged);

        let before = runs.load(Ordering::SeqCst);
        source.set(1);
        assert_eq!(runs.load(Ordering::SeqCst) - before, 2, "both stay live");

        let fresh = make(&mut scope);
        scope.finish(fresh);
        let before = runs.load(Ordering::SeqCst);
        source.set(2);
        assert_eq!(
            runs.load(Ordering::SeqCst) - before,
            1,
            "only the fresh one"
        );
    }

    /// A build that adds an effect on `source` which counts its runs.
    fn counting_build(
        scope: &mut BuildScope,
        source: Signal<i32>,
        runs: &Arc<AtomicUsize>,
    ) -> BuildPass {
        let pass = scope.begin();
        let counted = Arc::clone(runs);
        effect(move |g| {
            let _ = g.get(source);
            counted.fetch_add(1, Ordering::SeqCst);
        });
        pass
    }

    /// How many of the builds' effects run when `source` is written.
    fn live_effects(source: Signal<i32>, runs: &Arc<AtomicUsize>, value: i32) -> usize {
        let before = runs.load(Ordering::SeqCst);
        source.set(value);
        runs.load(Ordering::SeqCst) - before
    }

    #[test]
    fn a_merge_that_built_no_node_lasts_until_the_next_merge() {
        let _guard = serial();
        let runs = Arc::new(AtomicUsize::new(0));
        let source = signal(0_i32);
        let mut scope = BuildScope::new();
        let first = counting_build(&mut scope, source, &runs);
        scope.finish(first);
        for round in 1..=5 {
            let merged = counting_build(&mut scope, source, &runs);
            scope.keep_until_next(merged);
            // The fresh tree's build and the last merge's, however many merges there were.
            assert_eq!(live_effects(source, &runs, round), 2, "merge {round}");
        }
    }

    #[test]
    fn a_merge_that_took_nothing_is_disposed_and_leaves_the_last_one_in_use() {
        let _guard = serial();
        let runs = Arc::new(AtomicUsize::new(0));
        let source = signal(0_i32);
        let mut scope = BuildScope::new();
        let first = counting_build(&mut scope, source, &runs);
        scope.finish(first);
        let merged = counting_build(&mut scope, source, &runs);
        scope.keep_until_next(merged);
        let unchanged = counting_build(&mut scope, source, &runs);
        scope.discard(unchanged);
        assert_eq!(
            live_effects(source, &runs, 1),
            2,
            "the discarded one is gone"
        );
    }

    #[test]
    fn a_merge_that_built_nodes_outlives_the_merges_after_it() {
        let _guard = serial();
        let runs = Arc::new(AtomicUsize::new(0));
        let source = signal(0_i32);
        let mut scope = BuildScope::new();
        let first = counting_build(&mut scope, source, &runs);
        scope.finish(first);
        let built = counting_build(&mut scope, source, &runs);
        scope.keep(built);
        for round in 1..=3 {
            let merged = counting_build(&mut scope, source, &runs);
            scope.keep_until_next(merged);
            // The fresh tree's, the one that built nodes, and the last merge's.
            assert_eq!(live_effects(source, &runs, round), 3, "merge {round}");
        }
        let fresh = counting_build(&mut scope, source, &runs);
        scope.finish(fresh);
        assert_eq!(live_effects(source, &runs, 9), 1, "only the fresh one");
    }
}

//! A stall watchdog for the event loop, off unless `BLINC_STALL_WATCHDOG=<ms>` is set.
//!
//! The loop records when it hands an event to the app and when it goes back to sleep. A thread
//! watches that record. When the loop stays awake past the limit it logs what it was running
//! (target `blinc_platform_desktop::stall`), and with `BLINC_STALL_SAMPLE=<n>` on macOS it takes
//! up to `n` one second `sample` runs of the process so the stack names where the main thread is
//! blocked. A wake that ends a sleep longer than the limit is logged too. Safe to run with, and
//! free when the variable is unset.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Startup gaps are the OS activating the app, not stalls.
const STARTUP_MS: u64 = 3_000;
/// A `sample` of the process slows it, so none is taken while the app is starting.
const SAMPLE_AFTER_MS: u64 = 15_000;
const CHECK: Duration = Duration::from_millis(5);
const ASLEEP: u8 = 0;
const AWAKE: u8 = 1;

/// What the loop is running, for the log.
#[derive(Clone, Copy)]
pub(crate) enum Work {
    Loop,
    Frame,
    Input,
    Window,
    Lifecycle,
}

impl Work {
    fn name(code: u8) -> &'static str {
        match code {
            1 => "frame",
            2 => "input",
            3 => "window",
            4 => "lifecycle",
            _ => "loop",
        }
    }
}

struct Watch {
    start: Instant,
    limit_ms: u64,
}

static WATCH: OnceLock<Option<Watch>> = OnceLock::new();
static MARK: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU8 = AtomicU8::new(ASLEEP);
static WORK: AtomicU8 = AtomicU8::new(0);

fn watch() -> Option<&'static Watch> {
    WATCH
        .get_or_init(|| {
            let limit_ms: u64 = std::env::var("BLINC_STALL_WATCHDOG")
                .ok()?
                .parse()
                .ok()
                .filter(|&ms| ms > 0)?;
            let samples: u32 = std::env::var("BLINC_STALL_SAMPLE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let watch = Watch {
                start: Instant::now(),
                limit_ms,
            };
            std::thread::Builder::new()
                .name("blinc-stall-watchdog".into())
                .spawn(move || watching(limit_ms, samples))
                .ok()?;
            Some(watch)
        })
        .as_ref()
}

fn now_ms(watch: &Watch) -> u64 {
    watch.start.elapsed().as_millis() as u64
}

fn watching(limit_ms: u64, mut samples: u32) {
    let mut reported = u64::MAX;
    let mut taken = 0;
    loop {
        std::thread::sleep(CHECK);
        let Some(watch) = watch() else { return };
        if STATE.load(Relaxed) != AWAKE {
            continue;
        }
        let mark = MARK.load(Relaxed);
        let now = now_ms(watch);
        if now.saturating_sub(mark) <= limit_ms || mark == reported || now < STARTUP_MS {
            continue;
        }
        reported = mark;
        tracing::warn!(
            target: "blinc_platform_desktop::stall",
            at_ms = now,
            running = Work::name(WORK.load(Relaxed)),
            for_ms = now - mark,
            "the loop has been awake past the limit"
        );
        if samples > 0 && now > SAMPLE_AFTER_MS && cfg!(target_os = "macos") {
            samples -= 1;
            taken += 1;
            sample(taken);
        }
    }
}

/// One second of stacks at 1 ms, written to the temp directory.
fn sample(n: u32) {
    let path = std::env::temp_dir().join(format!("blinc-stall-{}-{n}.txt", std::process::id()));
    let started = std::process::Command::new("/usr/bin/sample")
        .arg(std::process::id().to_string())
        .args(["1", "1", "-file"])
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();
    tracing::warn!(
        target: "blinc_platform_desktop::stall",
        started,
        path = %path.display(),
        "sampling the process"
    );
}

/// A wake began. Logs how long the loop slept if that passed the limit.
pub(crate) fn woke() {
    let Some(watch) = watch() else { return };
    let now = now_ms(watch);
    if STATE.swap(AWAKE, Relaxed) == ASLEEP {
        let slept = now.saturating_sub(MARK.load(Relaxed));
        if slept > watch.limit_ms && now > STARTUP_MS {
            tracing::warn!(
                target: "blinc_platform_desktop::stall",
                at_ms = now,
                slept_ms = slept,
                "the loop slept past the limit before this wake"
            );
        }
    }
    MARK.store(now, Relaxed);
    WORK.store(Work::Loop as u8, Relaxed);
}

/// The app began handling an event.
pub(crate) fn enter(work: Work) {
    let Some(watch) = watch() else { return };
    MARK.store(now_ms(watch), Relaxed);
    WORK.store(work as u8, Relaxed);
}

/// The app finished an event. Logs it if it ran past the limit.
pub(crate) fn leave() {
    let Some(watch) = watch() else { return };
    let now = now_ms(watch);
    let ran = now.saturating_sub(MARK.load(Relaxed));
    if ran > watch.limit_ms && now > STARTUP_MS {
        tracing::warn!(
            target: "blinc_platform_desktop::stall",
            at_ms = now,
            ran = Work::name(WORK.load(Relaxed)),
            ran_ms = ran,
            "an event ran past the limit"
        );
    }
    MARK.store(now, Relaxed);
    WORK.store(Work::Loop as u8, Relaxed);
}

/// The loop is about to sleep until the next wake.
pub(crate) fn sleeping() {
    let Some(watch) = watch() else { return };
    MARK.store(now_ms(watch), Relaxed);
    STATE.store(ASLEEP, Relaxed);
}

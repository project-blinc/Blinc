# Test Bench

A test says pass or fail. The test bench measures cost instead: how long a frame takes and how much
memory a page holds. The bench is the `tools/blinc-bench` crate. It holds scenes. A scene is a
program that draws a page of UI and prints what it costs. Each scene is a Cargo example of the
crate, so `cargo run --example` starts it.

The crate is not published, and it is not part of the gallery that
[Writing Examples](./examples.md) describes. For a check that passes or fails, write a test as the
[Testing](./testing.md) page describes.

## Run a scene

Use a release build. A debug build runs without optimizations, so its costs do not match a shipped
app.

```sh
cargo run --release -p blinc-bench --example scroll_bench
ROWS=250000 SPEED=3000 cargo run --release -p blinc-bench --example scroll_bench
```

`ROWS` sets how many rows the list has, and `SPEED` sets how many pixels a second it scrolls. Each
setting is an environment variable with a default, so a bare run works. The comment at the top of
each file lists its settings, so read it before the first run.

## The scenes

Some scenes open a window. A headless scene has no window: it builds the UI offscreen through the
renderer that a window uses. It feeds itself input and time one frame at a time, as the
[Testing](./testing.md#headless) page describes.

A frame takes one of two paint paths. A full paint draws every element of the page again. The fast
path only moves the elements that animate, and it draws no other element again. The window title of
`scroll_bench`, `flip_window_check` and `css_window_check` names the path in use. The trace that
[Measure a change](#measure-a-change) describes records the path of each frame.

| Scene | Mode | What it shows |
| --- | --- | --- |
| `scroll_bench` | window | What scrolling a long list costs |
| `flip_window_check` | window | What a FLIP slide costs (a tile glides from its old place to its new one after a reorder) |
| `css_window_check` | window | A grid of cards under a CSS keyframe animation, or plain blocks that fade |
| `cn_progress_window` | window | What an indeterminate progress bar (an animation that runs on the clock alone) costs on a large page |
| `node_table_repro` | window | Nine small tiles that flip between two poses on springs, to compare by eye how each paint path draws them |
| `cn_demo_costs` | headless | A frame of the cn demo page (the demo of the `blinc_cn` component library) while a scripted scroll, switch or slider drag runs |
| `cn_demo_widths` | headless | Which elements of the cn demo page stick out past their parent or past the window edge at narrow widths |
| `cache_growth` | headless | How memory grows as a page scrolls through GPU caches that fill as the page draws |

## Headless or window

A headless run needs no display and no live input, so it repeats better than a window run. Use it
to compare two builds. It does not run everything that a window runs. For example, a window decodes
images on a worker thread, and a headless scene whose images are inline data never takes that path.
A headless scene can therefore miss a regression that a window shows.

A headless run can model part of this. Before you call a change done, run the same interaction on a
real page, not only on a small scene. `cn_demo_costs` mounts the cn demo page itself, and
`COSTS_ASYNC=1` makes it load images on a worker thread, as a window does. Then open the same page
in a window:

```sh
cargo run --release -p blinc_app_examples --example cn_demo --features cn
```

A window run has four rules on macOS:

- Make sure that the screen is not locked. A locked screen starves a window of frames. When the
  screen is locked, the command `ioreg -n Root -d1 | grep CGSSessionScreenIsLocked` prints a line
  that ends in `Yes`.
- Keep the window in view. A window that another window covers stops drawing. A scripted run
  advances one step for each frame, so a covered window can make the run take minutes. The
  `BLINC_BENCH_WHEEL` setting below starts a scripted run.
- When you read frame times, skip the first half second after the window opens. The frames in that
  time wait for the system to activate the window.
- Keep your own pointer off the window. Input that you add changes the work that you measure.

On Linux, run the window on the desktop of a logged-in user. A remote session can fall back to a
software renderer. This page has no rules for Windows.

When you start any app that runs in a window, set `BLINC_BENCH_WHEEL=<selector>` to feed it
repeatable input. The selector is a CSS class (`.name`) or an id (`#name`) of an element on the
page. The app sends wheel events until the first element that matches is in view. Then it swipes
sideways over that element, and it exits after `BLINC_BENCH_WHEEL_TURNS` swipes (40 by default). For
example, this command scrolls the cn demo until the first `.cn-chart` is in view, and swipes over
it three times:

```sh
BLINC_BENCH_WHEEL=.cn-chart BLINC_BENCH_WHEEL_TURNS=3 \
  cargo run --release -p blinc_app_examples --example cn_demo --features cn
```

The script only feeds input. Measure the run with the tools in the next section.

`BLINC_BENCH_RESIZE=<px>` starts a different script. It resizes the window around its starting size
by up to that many logical pixels a side, 300 times by default, and then it exits. The app injects
the events of both scripts itself, inside its own process, so a run does not use your mouse or
keyboard. The doc comment of `crates/blinc_app/src/windowed/event_loop/bench.rs` lists the other
settings.

## Measure a change

Compare two builds, and change one thing between them.

- If the scene has an environment switch for the change, use it, so that one binary runs both ways.
  By default, the renderer paints an animated element once as vectors and moves it on the CPU.
  `BLINC_NODE_TABLE=1` moves it on the GPU. `BLINC_MOTION_PROMOTION=1` bakes it to a texture and
  draws the texture. To make sure that a switch took effect, read the window title of
  `scroll_bench`, `flip_window_check` or `css_window_check`.
- Repeat each build at least three times, and alternate the two builds. Frame times and memory vary
  between runs of one build. A difference that is smaller than that spread is noise.
- Do not compare CPU percent. A laptop picks the clock speed and the core by load, so the same work
  reads very differently from run to run. Compare the instructions that the process retired, which
  are the instructions that the CPU finished. On macOS, `/usr/bin/time -l` prints them.
- Count the full paints among the frames while the animation runs, with the trace below. Do not
  count fast-path frames alone, because the idle frames after an animation ends report the fast
  path too.

```sh
cargo build --release -p blinc-bench --example cn_progress_window
SPINNERS=4 EXIT_AFTER=30 /usr/bin/time -l target/release/examples/cn_progress_window
```

`SPINNERS=4` shows four spinners, and `EXIT_AFTER=30` makes the process exit after 30 seconds. The
second command runs the binary and not `cargo run`, so that `time` measures the scene and not Cargo.

`BLINC_MOTION_TRACE=<file>` makes the app append one JSON object for each frame. Three keys tell
the path of a frame. The key `did_rebuild` marks a frame in which the app built the UI tree again. The key
`drawn` marks a frame that the app drew. The key `fast` marks a frame that took the fast path. A
full paint is a frame with `drawn` true and `fast` false. This command counts them:

```sh
jq -s '[.[] | select(.drawn and (.fast | not))] | length' trace.jsonl
```

Delete the trace file between runs, or the runs mix. `RUST_LOG=blinc_app::frame_timing=trace` makes
the app print what each frame cost to its terminal.

To compare two commits, build the old commit in a worktree:

1. Add a worktree of the old commit outside your checkout: `git worktree add --detach ../blinc-base <sha>`.
2. In the worktree, build with the target folder of your main checkout, so that the dependencies
   from crates.io build once: `CARGO_TARGET_DIR=<main checkout>/target cargo build --release -p blinc-bench --example <name>`.
3. Copy the binary from `target/release/examples/<name>` to a folder of your own, such as
   `~/bench/old`. The next build overwrites it.
4. In your own checkout, run the same build command, and copy that binary to `~/bench/new`.
5. Run the two binaries one after the other: old, new, old, new.
6. Remove the worktree: `git worktree remove ../blinc-base`.

## The cache growth scene

Some GPU caches fill as a page draws: mask images, compiled GPU pipelines for custom shaders, and
particle systems. The renderer limits each of them. The `cache_growth` scene checks that the limits
hold. The page of the scene has three sections, one for each cache, and the scene scrolls through
them in turn. The footprint of a process is the total memory that it holds, and its graphics part is
the memory that is graphics memory. Every 30 frames the scene prints the section in view, the
footprint and its graphics part. It reads them with the `footprint` tool of macOS, so it reports
memory on macOS only. To read the same numbers yourself, run `footprint -p <pid>`, where `<pid>` is
the process id of the running scene.

`SCENE` picks the sections to run. The default, `all`, runs the three in turn. The other values
are:

- `masks`: a tall column of tiles, and each tile has its own `mask-image`. This section fills the
  mask image cache.
- `particles`: a particle system on a canvas. It fills the particle system cache.
- `sdf`: a shader viewport (a canvas area that a custom shader draws). Each new shader text makes
  the renderer compile a new GPU pipeline.

```sh
MASKS=48 MASK_SIZE=2048 SCENE=masks cargo run --release -p blinc-bench --example cache_growth
```

`MASKS` is how many mask files and tiles the page has, and `MASK_SIZE` is the width and height of
each file in pixels. The scene wheels down the column, holds for `DWELL` frames (300 by default),
and wheels back up. Then it makes a second pass over the column and prints the median and the worst
render time of that pass, and its total time. A short run prints lines like these:

```text
frame    30  sec-masks        361 MB  graphics   247 MB
frame    60  sec-masks        363 MB  graphics   261 MB
second pass over the grid: render median 0.5 ms, worst 12.2 ms, total 37 ms
```

The numbers come from one short run (`MASKS=8 MASK_SIZE=1024 DWELL=60`) on one machine. They show the
shape of the output, not a result to compare against. Read a real result in two parts:

- During the hold, the footprint must stop rising. The mask image cache holds at most a quarter of
  the GPU memory budget. The budget is 128 MB by default, so the quarter is 32 MB. The
  [GPU Memory Budget](../advanced/3d-rendering.md#gpu-memory-budget) section explains the budget,
  and `BLINC_GPU_MEMORY_BUDGET_MB` changes it.
- In the second pass, the render time shows what it costs to load evicted masks again. To evict a
  mask is to drop it from the cache to make room for a new one. A smaller budget saves memory and
  costs time here.

Use large masks, such as 2048 pixels, so that the masks are the larger part of the footprint. With
many small masks on screen, the footprint of one build varies a lot between runs.

In a headless run, a canvas of particles or a shader viewport reaches the renderer once, not on
every frame. Only `SCENE=masks` therefore shows growth in a headless run. Use it for a regression
check.

## A phone

`tools/blinc-bench/mobile` is a separate project outside the workspace. It builds scenes for a phone
into the library that the phone app in `mobile/example` loads. The library is an iOS static library
or an Android shared library. [Mobile Development](../mobile/overview.md) describes that app.
`BLINC_BENCH` picks the scene, and `cards_plain` is the default:

- `cards` and `cards_plain`: a grid of small cards that ease their transform and opacity. The cards
  of `cards` have a text label. `BLINC_BENCH_CARDS` sets how many cards (200 by default).
- `list`: 2,000 rows in a scroll view.
- `spinners`: three spinners on an otherwise idle screen.
- `flow`: a flow shader that reads time, in a canvas.

The file `tools/blinc-bench/mobile/src/lib.rs` documents the build and launch commands for iOS and
for Android. The Android build needs `cargo ndk`, and the scripts need `adb`. On iOS,
`BLINC_BENCH_STATS=1` prints frame statistics once for each window of frames. When you finish, build
the library of `mobile/example` again, because the bench replaces the library of the example on the
phone.

To compare builds on an Android phone, build one APK for each variant. Then run the script with the
scene, the card count and the APKs. The command `adb devices` lists the serial of the phone.

```sh
ANDROID_SERIAL=<serial> tools/blinc-bench/mobile/android_ab.py cards 200 old.apk new.apk
```

The script installs each APK in turn, runs the scene, and prints the frame rate, the CPU use and
the memory. Name an APK twice to repeat it.

## Add a scene

Put the file in `tools/blinc-bench/examples/`. Do not put it in `blinc_app_examples`, because every
file there is a candidate for the gallery of examples. The crate finds the file by itself, so it
needs no `[[example]]` entry.

1. Write the doc comment first: one line on what the scene shows, the run commands, and each
   setting with its default.
2. Read each setting from an environment variable with a default, so that a bare run works.
3. If the scene can run without a window, use `Headless` from `blinc_recorder`, as the
   [Testing](./testing.md#headless) page describes. If the machine has no GPU
   adapter, `Headless::available()` returns false. Then return early with a message.
4. Drive animation from a counter or from the clock of `Headless`, so that two builds see the same
   values in the same frames. The call `advance(ms)` moves that clock by a set time, and `settle`
   runs frames until nothing animates.
5. Print numbers that a person can compare. Do not assert on them.
6. Add the name to `description` in `tools/blinc-bench/Cargo.toml`, and add a row to the table in
   [The scenes](#the-scenes).

Put measurements in the pull request description or in an issue, not in the file. A number is true
of one machine and one commit. CI builds every example of the workspace, so a scene must keep
compiling, but CI does not run it. Before you push, run `cargo clippy -p blinc-bench --examples`.

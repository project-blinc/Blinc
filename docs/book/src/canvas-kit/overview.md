# Overview

Use `blinc_canvas_kit` to add animation or interaction to a
[`canvas()`](../widgets/canvas.md) element.

| API | When to reach for it |
|-----|----------------------|
| [**Sketches**](./sketches.md) | Per-frame immediate-mode drawing with persistent state — particle systems, generative art, live visualisations. |
| [**Players**](./players.md) | Time-based animation sources (Lottie, Rive, custom scene formats) driven by an external `t`. |
| [**CanvasKit**](./interactive.md) | Interactive 2D canvases: pan, zoom, hit-testing, pointer / drag / selection callbacks. |
| [**SceneKit3D**](./scenekit-3d.md) | 3D scene authoring: orbit camera, lights, environment maps, mesh draw, gizmos. |

The kit runs the per-frame drawing loop and stores state with
`use_state_keyed`. With a stable key, a canvas can keep its animation state
or camera position when the UI rebuilds. Implement `Sketch` or `Player` to
provide drawing or playback logic. Use `CanvasKit` or `SceneKit3D` to add
an interactive canvas to the element tree.

For a static drawing such as a chart, you can pass a drawing closure
directly to [`canvas()`](../widgets/canvas.md).

## Import surface

Everything in this chapter lives under the `prelude`:

```rust
use blinc_canvas_kit::prelude::*;
```

The prelude re-exports `Sketch`, `SketchContext`, `Painter2D`, `Player`, `sketch`, `CanvasKit`, `SceneKit3D`, `OrbitCamera`, and the relevant event types. Explicit imports work too — everything is in `blinc_canvas_kit` or `blinc_canvas_kit::sketch`.

## Animation cadence

Every kit runs its draw callback at the host's redraw cadence (typically vsync: 60 / 120 Hz) by requesting another frame at the end of each render. There is no opt-out from inside a `Sketch` — if you want static output, use plain `canvas()` directly. For deterministic playback (recording frames, scrubbing), drive a [`Player`](./players.md) from outside a sketch and pass synthesised `t` values.

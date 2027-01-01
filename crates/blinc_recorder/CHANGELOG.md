# Changelog

## [Unreleased]

## [0.7.0] - 2027-01-01

### Changed

- A headless session runs `RenderTree::restyle_after_update` after each update, as the window does. Before, it ran the rules over the whole tree after a layout change or a children change, and it ran nothing after a visual change.

### Added

- The crate is published to crates.io with the `headless` feature, which docs.rs builds. The crate README shows a `Headless` test, and the testing chapter of the book shows the dev-dependency line.
- `Headless::wait_for_image_decode(limit)` waits until every image that the decode worker started has finished, so a test makes an image arrive at a chosen frame without sleeping.
- A test paints gradients offscreen and reads the pixels along them to make sure that each stop is painted where it sits. It covers rect, path, radial path, stroke, circle and notch fills, a rect with a side border drawn by CSS and one drawn by the native per-side border call, and a path fill under opacity. The motion scenes add a path fill with three stops.
- `Headless::set_media_environment` sets what the surface reports to the media features beyond the size. A surface reports nothing until it is set. A block on the pointer, the scheme or the pixel density does not match until then. When a change flips a block, the session builds the page again.
- `Headless::rebuild_on_resize(false)` makes `Headless::resize` lay the page out without running the build, as a window with `WindowConfig::rebuild_on_resize` set to `false` does. A flipped `@media` block, an open overlay or a toast on screen still builds.
- A headless session follows `@media` queries as a window does. `Headless::resize` builds a new tree when the new size flips a query, and a new tree takes the rules of its size.
- `Headless::resize` resizes the surface as a window does: the build runs again at the new size and is merged into the tree that is there, which is laid out for it.
- `BLINC_RECORD_WITHOUT_ANNOTATIONS=1` leaves the annotation out of `Headless::snapshot_with_overlay` frames, for recordings without a pointer.
- `Headless::key_with_modifiers` presses a key with Shift, Control, Alt and Command held as given.
- `Headless::scroll_physics` advances scroll momentum, edge springs, animated scrolls and scrollbar fades each frame, as a window does. It is off by default.
- Headless sessions expose `accessibility_action` to test assistive activation, editing and focus through the shared semantic routing.

### Changed
- Continuous Calendar checks verify that retired month pages and day cells leave the selector index after their exit animations.
- Pixel and retention regressions cover rapid Calendar swipes and hover ownership, settled-month slides, overlapping CSS groups and later occluders, background-only hover colours and unsupported source handoffs on CPU and GPU rows.
- Frame-path probes distinguish a cached geometry repaint from a full tree walk.

### Fixed
- Focus and accessibility headless tests check for a GPU before creating a session. The textarea selection capture keeps GPU readback outside the double-click pair, so slow runners still exercise word selection.
- Animation parity checks use the renderer's existing rounding budget: at most 24 pixels above two levels, with no channel difference above eight.
- Animation geometry and sharpness tests no longer depend on the host's system font; they use the bundled Noto Sans reference face.
- Headless reapplies CSS layout after property-driven region changes, matching the native runner. Ancestor `:has()`, sibling and structural layout selectors follow row insertion and removal.
- Headless consumes native redraw requests and distinguishes explicit repaints from property-only wakeups, so its retained-paint probes exercise the same input invalidation contract as a desktop window.
- Cached headless paints follow the windowed runner’s property invalidation: eligible translations retain their paint, while other property writes invalidate it. Changed transforms and other visual properties appear in cached snapshots and frame-cost probes.

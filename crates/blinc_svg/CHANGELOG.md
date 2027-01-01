# Changelog

All notable changes to `blinc_svg` will be documented in this file.

## [Unreleased]

## [0.7.0] - 2027-01-01

### Breaking
- `blinc_svg` depends on `usvg` 0.51, `resvg` 0.51 and `tiny-skia` 0.12. It used 0.44, 0.44 and 0.11. `RasterizedSvg::from_tree` takes a `Tree` from `usvg` 0.51, so a tree that code builds with `usvg` 0.44 does not compile.

### Changed
- SVG text is shaped with HarfRust, because `usvg` 0.51 no longer uses `rustybuzz`. That crate is unmaintained (RUSTSEC-2026-0206), and no copy of it remains in the dependency tree.
- The system font database reaches `usvg` through a `FontdbResolver`. A document with a `<text>` element still builds the database. A document without one does not.

## [0.4.0] - 2026-04-05

### Changed
- Version bump to align with workspace 0.4.0 release

## [0.1.13] - 2026-02-18

### Added

#### CSS Animations for SVG Elements
- CSS animations for `fill`, `stroke`, `stroke-width`, `stroke-dasharray`, `stroke-dashoffset`
- SVG path morphing via `d` attribute animation in @keyframes
- Tag-name selectors (`path`, `circle`, `rect`, etc.) for targeting SVG sub-elements
- CSS transform inheritance for SVGs from parent divs

### Fixed
- SVG clipping corrections

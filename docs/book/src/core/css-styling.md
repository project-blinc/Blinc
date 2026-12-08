# CSS Styling

Blinc includes a full-featured CSS engine that lets you style your UI with familiar CSS syntax. Write stylesheets with selectors, animations, transitions, filters, 3D transforms, and more — then apply them with a single `ctx.add_css()` call.

## Quick Start

```rust
use blinc::app::prelude::*;
use blinc::app::windowed::{WindowedApp, WindowedContext};

fn main() -> Result<()> {
    let mut css_loaded = false;

    WindowedApp::run(WindowConfig::default(), move |ctx| {
        if !css_loaded {
            ctx.add_css(r#"
                #card {
                    background: linear-gradient(135deg, #667eea, #764ba2);
                    border-radius: 16px;
                    box-shadow: 0 8px 32px rgba(0, 0, 0, 0.3);
                    padding: 24px;
                    transition: transform 0.3s ease, box-shadow 0.3s ease;
                }
                #card:hover {
                    transform: scale(1.03);
                    box-shadow: 0 12px 48px rgba(102, 126, 234, 0.5);
                }
            "#);
            css_loaded = true;
        }
        build_ui(ctx)
    })
}

fn build_ui(_ctx: &WindowedContext) -> impl ElementBuilder {
    div().id("card").child(text("Hello, CSS!").size(20.0).color(Color::WHITE))
}
```

Rust code defines **structure**. CSS defines **style**.

For replaceable sources, `ctx.set_css("app", css)` replaces one named
stylesheet instead of appending rules. With the opt-in `css-hot-reload`
feature, `ctx.watch_css("app", path)` reloads a file in debug desktop builds.
See [CSS hot reloading](../advanced/hot-reload.md#css-files) for setup and
embedded release styles.

---

## Table of Contents

- [Selectors](#selectors)
- [Visual Properties](#visual-properties)
- [Layout Properties](#layout-properties)
- [Text & Typography](#text--typography)
- [Transforms](#transforms)
- [Transitions](#transitions)
- [Animations](#animations)
- [Filters](#filters)
- [Backdrop Filters & Glass Effects](#backdrop-filters--glass-effects)
- [Clip Path](#clip-path)
- [Mask Image](#mask-image)
- [SVG Styling](#svg-styling)
- [3D Shapes & Lighting](#3d-shapes--lighting)
- [CSS Variables](#css-variables)
- [Theme Integration](#theme-integration)
- [Form Styling](#form-styling)
- [Media Queries](#media-queries)
- [Length Units](#length-units)
- [Error Handling](#error-handling)
- [Scoped Style Macros](#scoped-style-macros)
- [How It Works](#how-it-works)
- [Property Comparison](#property-comparison)

---

## Selectors

Blinc supports a wide range of CSS selectors — from simple IDs to complex combinators.

### ID Selectors

The most common way to target elements. Attach an `id` in Rust, then style it in CSS:

```rust
div().id("card")        // Rust
```

```css
#card { background: #3b82f6; }
```

### Class Selectors

Assign CSS classes with `.class()` in Rust:

```rust
div().class("icon-wrapper")
```

```css
.icon-wrapper {
    border-radius: 24px;
    backdrop-filter: blur(12px);
    transition: transform 0.2s ease;
}
.icon-wrapper:hover {
    transform: scale(1.12);
}
```

### Type / Tag Selectors

Target elements by tag name (primarily used for SVG sub-elements):

```css
svg { stroke: #ffffff; fill: none; stroke-width: 2.5; }
path { stroke: #8b5cf6; stroke-width: 5; }
circle { fill: #f3e8ff; stroke: #a78bfa; }
rect { fill: #fef3c7; stroke: #f59e0b; }
```

### Universal Selector

```css
* { opacity: 1.0; }
```

### Pseudo-Classes (States)

Interactive states are matched automatically based on user input:

```css
#button:hover   { transform: scale(1.02); }
#button:active  { transform: scale(0.98); }
#button:focus   { box-shadow: 0 0 0 3px #3b82f6; }
#button:disabled { opacity: 0.5; }
#checkbox:checked { background: #3b82f6; }
```

### Structural Pseudo-Classes

```css
.item:first-child     { border-radius: 12px 12px 0 0; }
.item:last-child      { border-radius: 0 0 12px 12px; }
.item:only-child      { border-radius: 12px; }
.item:nth-child(2)    { background: #f0f0f0; }
.item:nth-last-child(1) { font-weight: bold; }
.item:first-of-type   { color: red; }
.item:last-of-type    { color: blue; }
.item:nth-of-type(3)  { opacity: 0.5; }
.item:only-of-type    { border: 2px solid green; }
:empty                { display: none; }
:root                 { --primary: #3b82f6; }
```

### Functional Pseudo-Classes

```css
:not(.hidden) { opacity: 1; }
:is(#card, .panel) { border-radius: 12px; }
:where(.btn, .link) { cursor: pointer; }
```

### Pseudo-Elements

```css
#input::placeholder { color: #64748b; }
#text::selection    { background: #3b82f6; }
```

### Combinators

Chain selectors for precise targeting:

```css
/* Child combinator — direct children only */
#parent > .child { padding: 8px; }

/* Descendant combinator — any depth */
#list .item { margin: 4px; }

/* Adjacent sibling — next element */
.trigger:hover + .target { opacity: 1; }

/* General sibling — any following sibling */
.trigger:hover ~ .item { background: #e0e0e0; }
```

### Complex Selectors

Combine any of the above:

```css
#card:hover > .title { color: #ffffff; }
#list .item:last-child { border-bottom: none; }
.icon-wrapper:hover #pause { fill: rgba(0, 0, 0, 0.7); }
#progress:hover #time-left { opacity: 1; }
```

---

## Visual Properties

### Background

Supports solid colors, gradients, and image URLs. A colour is a hex value in 3, 4, 6 or 8 digits,
`rgb()` or `rgba()`, `hsl()` or `hsla()` (the comma form, or the space form with `/ alpha`), one of
CSS's named colours, or `color-mix(in srgb, …)`. `rgb()` components are 0 to 255, so `rgb(1, 1, 1)`
is nearly black, not white; percentages are read as percentages.

```css
/* Solid colors */
#el { background: #3b82f6; }
#el { background: rgb(59, 130, 246); }
#el { background: rgba(255, 255, 255, 0.15); }
#el { background: rgb(59 130 246 / 15%); }
#el { background: hsl(217 91% 60%); }
#el { background: rebeccapurple; }

/* Linear gradient */
#el { background: linear-gradient(135deg, #667eea 0%, #764ba2 100%); }
#el { background: linear-gradient(to right, red, blue); }
#el { background: linear-gradient(to bottom right, #fff, #000); }

/* Radial gradient */
#el { background: radial-gradient(circle, red, blue); }
#el { background: radial-gradient(circle at 25% 75%, red, blue); }

/* Conic gradient */
#el { background: conic-gradient(from 45deg, red, yellow, green, blue, red); }

/* Background image */
#el { background: url("path/to/image.jpg"); }
```

### Border Radius

```css
#card { border-radius: 12px; }
#avatar { border-radius: 50px; }          /* Circle */
#card { border-radius: var(--radius-lg); } /* Theme token */
#tab { border-radius: 8px; border-bottom-left-radius: 0; } /* One corner square */
```

`border-top-left-radius`, `border-top-right-radius`, `border-bottom-right-radius` and `border-bottom-left-radius` each set one corner, as one length or percentage. A `border-radius` declared after them replaces all four corners.

### Corner Shape

Controls the shape of rounded corners using superellipse exponents. Instead of the standard circular arc, you can create beveled, squircle, scooped, or notched corners.

```css
/* Uniform shape for all corners */
#card { corner-shape: 2; }                /* Squircle (smoother than circular) */
#card { corner-shape: 0; }                /* Bevel (straight diagonal cut) */
#card { corner-shape: -1; }               /* Scoop (concave inward curve) */

/* Functional syntax */
#card { corner-shape: superellipse(2); }   /* Same as corner-shape: 2 */
```

**Value reference:**

| Value  | Shape    | Description                         |
| ------ | -------- | ----------------------------------- |
| `1`    | Round    | Standard circular arc (default)     |
| `0`    | Bevel    | Straight diagonal cut               |
| `2`    | Squircle | Smoother than circular (iOS-style)  |
| `-1`   | Scoop    | Concave inward curve                |
| `100`  | Square   | Sharp corner (ignores border-radius)|
| `-100` | Notch    | Sharp 90-degree inward notch        |

**Rust builder equivalents:**

```rust
div().corner_shape(2.0)                                   // Uniform squircle
div().corner_shapes(0.0, 2.0, 2.0, 0.0)                  // Per-corner: bevel TL, squircle others
div().corner_squircle()                                    // Preset: squircle
div().corner_bevel()                                       // Preset: bevel
div().corner_scoop()                                       // Preset: scoop
```

A theme can smooth corners. For example, the Hybrid theme draws large corners as squircles. This
applies only to an element that sets no corner shape. A shape that you set, round included, stays.

Corner shape is animatable via transitions and keyframes:

```css
#card {
    border-radius: 20px;
    corner-shape: 1;
    transition: corner-shape 0.3s ease;
}
#card:hover {
    corner-shape: 2;   /* Morph from round to squircle on hover */
}
```

An animation draws each shape that it gives, round included. If an element sets no corner shape,
a transition starts at the corners that the theme draws, and it ends at them.

### Border

```css
#el { border-width: 2px; border-color: #3b82f6; }
#el { border-width: 1.5px; border-color: rgba(255, 255, 255, 0.5); }
```

### Box Shadow

```css
#card { box-shadow: 0 4px 16px rgba(0, 0, 0, 0.3); }
#glow { box-shadow: 0 0 40px rgba(139, 92, 246, 0.7); }
#well { box-shadow: inset 0 2px 6px rgba(0, 0, 0, 0.25); }
#card { box-shadow: 0 4px 16px rgba(0, 0, 0, 0.3), inset 0 0 0 1px #ffffff33; }
#card { box-shadow: none; }
```

A layer is two offsets, then an optional blur radius and an optional spread, with an optional color
and an optional `inset`. The color and `inset` can come before or after the lengths. If a layer has no
color, or its color is `currentColor`, it takes the text color of the element, as in a browser. The
same applies to `text-shadow` and `drop-shadow()`. If one layer is not valid, Blinc ignores the whole
declaration.

The blur is a Gaussian blur with a standard deviation of half the blur radius, as in a browser. An
`inset` layer paints inside the padding box, over the background and under the border. A
`box-shadow` declaration replaces every layer, outer and inset, so a `:hover` rule with only
outer layers removes an inset set by the base rule.

### Text Shadow

```css
#heading { text-shadow: 3px 3px 0px rgba(255, 68, 68, 1.0); }
```

### Outline

```css
#el { outline: 3px solid #f59e0b; }
#el { outline-offset: 6px; }
#el { outline-width: 2px; outline-color: #ef4444; }
```

### Opacity

```css
#el { opacity: 0.75; }
```

### Visibility

```css
#el { visibility: hidden; }
```

### Z-Index & Render Layer

```css
#overlay { z-index: 10; }
#el { render-layer: foreground; }  /* foreground | background | glass */
```

---

## Layout Properties

All standard flexbox layout properties can be set from CSS:

### Sizing

```css
#card {
    width: 380px;
    height: 200px;
    min-width: 100px;
    max-width: 600px;
}

/* Percentage values */
#full { width: 100%; }

/* Auto sizing */
#auto { width: auto; }
```

### Spacing

```css
#card {
    padding: 24px;
    padding: 6px 8px;          /* vertical horizontal */
    padding: 8px 12px 16px;    /* top horizontal bottom */
    padding: 8px 12px 16px 4px; /* top right bottom left */
    margin: 16px;
    gap: 20px;
}
```

### Flexbox

```css
#container {
    display: flex;
    flex-direction: row;        /* row | column | row-reverse | column-reverse */
    flex-wrap: wrap;            /* wrap | nowrap */
    align-items: center;        /* center | start | end | stretch | baseline */
    justify-content: space-between; /* center | start | end | space-between | space-around | space-evenly */
    gap: 16px;
}

#item {
    flex-grow: 1;
    flex-shrink: 0;
    align-self: center;
}
```

### Positioning

```css
#el {
    position: absolute;  /* static | relative | absolute | fixed | sticky */
    top: 10px;
    right: 0;
    bottom: 0;
    left: 10px;
    inset: 0;           /* shorthand for all four */
}
```

### Overflow

```css
#scroll { overflow: scroll; }
#clip   { overflow: clip; }
#el     { overflow-x: scroll; overflow-y: hidden; }
```

### Overflow Fade

Replaces the hard clip at overflow boundaries with a smooth fade-to-transparent ramp. Each edge can have an independent fade distance in pixels.

```css
/* Uniform: all 4 edges fade over 24px */
#scroll { overflow-fade: 24px; }

/* Vertical + horizontal: top/bottom 32px, left/right 0 */
#scroll { overflow-fade: 32px 0px; }

/* Per-edge: top, right, bottom, left */
#scroll { overflow-fade: 24px 0px 24px 0px; }
```

**Rust builder equivalents:**

```rust
div().overflow_fade(24.0)                              // Uniform
div().overflow_fade_y(32.0)                            // Vertical only (top + bottom)
div().overflow_fade_x(16.0)                            // Horizontal only (left + right)
div().overflow_fade_edges(24.0, 0.0, 24.0, 0.0)       // Per-edge: top, right, bottom, left
```

Overflow fade is animatable — combine with transitions for hover-triggered soft edges:

```css
#container {
    overflow: clip;
    overflow-fade: 0px;
    transition: overflow-fade 0.3s ease;
}
#container:hover {
    overflow-fade: 32px;
}
```

### Display

```css
#hidden { display: none; }
#flex   { display: flex; }
#block  { display: block; }
```

---

## Text & Typography

```css
#text {
    color: #ffffff;
    font-size: 20px;
    font-weight: 700;               /* 100-900 or thin/light/normal/bold/black */
    line-height: 1.5;
    letter-spacing: 0.5px;
    word-spacing: 4px;               /* normal | px | em */
    text-align: center;              /* left | center | right */
    text-decoration: underline;      /* none | underline | line-through */
    text-decoration-color: #ff0000;
    text-decoration-thickness: 2px;
    text-overflow: ellipsis;         /* clip | ellipsis */
    white-space: nowrap;             /* normal | nowrap | pre | pre-wrap */
}
```

Text takes `letter-spacing` and `word-spacing` from its own rule or from a container around it. A `.letter_spacing(..)` or `.word_spacing(..)` call on the text wins over a container. `rich_text` does not follow these properties yet.

---

## Transforms

### 2D Transforms

```css
#el { transform: rotate(15deg); }
#el { transform: scale(1.15); }
#el { transform: scale(1.5, 0.8); }        /* non-uniform */
#el { transform: translate(10px, 20px); }
#el { transform: translateX(10px); }
#el { transform: translateY(20px); }
#el { transform: skewX(-8deg); }
#el { transform: skewY(12deg); }
#el { transform: skew(10deg, 5deg); }
```

### Compound Transforms

Chain multiple transforms in a single property:

```css
#el { transform: rotate(15deg) scale(1.15); }
#el { transform: scale(0.9) translateY(20px); }
```

### Transform Origin

```css
#el { transform-origin: center; }
#el { transform-origin: left top; }
#el { transform-origin: right bottom; }
#el { transform-origin: 50% 50%; }
```

---

## Transitions

Smoothly animate property changes on state transitions (e.g., hover):

```css
#card {
    background: #1e293b;
    transform: scale(1.0);
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.3);
    transition: transform 0.3s ease, box-shadow 0.3s ease, background 0.3s ease;
}
#card:hover {
    transform: scale(1.05);
    box-shadow: 0 8px 32px rgba(59, 130, 246, 0.5);
    background: #334155;
}
```

### Transition Syntax

```css
/* Shorthand */
transition: property duration timing-function delay;

/* Multiple properties */
transition: transform 0.3s ease, opacity 0.3s ease, box-shadow 0.25s ease;

/* All properties */
transition: all 0.3s ease;

/* Individual properties; each takes a comma list and they can come in any order */
transition-property: transform, opacity;
transition-duration: 300ms, 150ms;
transition-timing-function: ease-in-out;
transition-delay: 100ms;
```

Behaves as it does on the web:

- With no property named, `transition: 200ms` means `all`.
- Each property runs over its own duration, delay and timing function.
- The last entry that names a property governs it, so `all 100ms, opacity 400ms` gives `opacity` 400ms.
- A shorthand or per-side name covers what it animates: `background-color`, `border-top-color`, `padding-left`, `translate`, `inset`, `outline`.
- A transition that is running keeps going when a different property changes.
- A layout property bound to a signal (`.w(..)`, `.h(..)`, `.flex_grow_value(..)`) eases to each new value by the element's `transition`, as a change of rule does. Without one it lands at once.

### Animatable Properties

Almost every visual and layout property can be transitioned:

- **Visual**: `opacity`, `background`, `border-color`, `border-width`, `border-radius`, `corner-shape`, `box-shadow`, `text-shadow`, `outline-color`, `outline-width`
- **Transform**: `transform` (rotate, scale, translate, skew)
- **Layout**: `width`, `height`, `padding`, `margin`, `gap`, `min-width`, `max-width`, `min-height`, `max-height`, `top`, `left`, `flex-grow`
- **Filters**: `filter`, `backdrop-filter`
- **Clip & Overflow**: `clip-path`, `overflow-fade`
- **SVG**: `fill`, `stroke`, `stroke-width`, `stroke-dashoffset`
- **Mask**: `mask-image`
- **3D**: `rotate-x`, `rotate-y`, `perspective`, `translate-z`

### Timing Functions

| Function | Description |
|----------|-------------|
| `ease` | Slow start and end (default) |
| `linear` | Constant speed |
| `ease-in` | Slow start |
| `ease-out` | Slow end |
| `ease-in-out` | Slow start and end |

### Layout Transitions

Layout properties animate with automatic layout recalculation:

```css
#panel {
    width: 120px;
    height: 60px;
    padding: 8px;
    transition: width 0.4s ease, height 0.4s ease, padding 0.3s ease;
}
#panel:hover {
    width: 280px;
    height: 120px;
    padding: 24px;
}
```

---

## Animations

### @keyframes

Define multi-step animations:

```css
@keyframes fade-in {
    from { opacity: 0; transform: translateY(20px); }
    to   { opacity: 1; transform: translateY(0); }
}

@keyframes pulse {
    0%, 100% { opacity: 1; transform: scale(1); }
    50%      { opacity: 0.7; transform: scale(1.05); }
}

@keyframes gradient-cycle {
    0%   { background: linear-gradient(90deg, #d0d0d0, #e0e0e0, #ffffff); }
    33%  { background: linear-gradient(90deg, #d0d0d0, #ffffff, #d0d0d0); }
    66%  { background: linear-gradient(90deg, #ffffff, #e0e0e0, #d0d0d0); }
    100% { background: linear-gradient(90deg, #d0d0d0, #e0e0e0, #ffffff); }
}
```

### Animation Property

```css
/* Shorthand */
#el { animation: pulse 2s ease-in-out infinite; }

/* Full shorthand */
#el { animation: slide-in 300ms ease-out 100ms 1 normal forwards; }
/*               name     duration timing  delay count direction fill-mode */

/* Individual properties */
#el {
    animation-name: pulse;
    animation-duration: 2s;
    animation-timing-function: ease-in-out;
    animation-delay: 100ms;
    animation-iteration-count: infinite;    /* or a number */
    animation-direction: alternate;         /* normal | reverse | alternate | alternate-reverse */
    animation-fill-mode: forwards;          /* none | forwards | backwards | both */
}
```

### Animatable Keyframe Properties

All these properties can be used inside `@keyframes`. A longhand such as `padding-left`, `margin-top` or `border-top-left-radius` animates only the side or corner that it names.

- `opacity`, `transform`, `background`, `border-color`, `border-width`, `border-radius`
- `box-shadow`, `text-shadow`, `outline`, `color`, `font-size`
- `width`, `height`, `padding`, `margin`, `gap`, `min-width`, `max-width`
- `filter` (blur, brightness, contrast, etc.)
- `backdrop-filter`
- `clip-path`
- `fill`, `stroke`, `stroke-width`, `stroke-dasharray`, `stroke-dashoffset`
- `d` (SVG path morphing)
- `rotate-x`, `rotate-y`, `perspective`, `translate-z`
- `light-direction`, `light-intensity`, `ambient`, `specular`

### Automatic Animation

Elements with an `animation` property in the stylesheet start animating automatically:

```css
@keyframes card-enter {
    from { opacity: 0; transform: scale(0.95); }
    to   { opacity: 1; transform: scale(1); }
}

#card { animation: card-enter 300ms ease-out; }
```

```rust
div().id("card").child(content())  // Animates on first render!
```

---

## Filters

Apply visual effects to elements:

```css
#el { filter: grayscale(100%); }
#el { filter: sepia(100%); }
#el { filter: invert(100%); }
#el { filter: brightness(150%); }
#el { filter: contrast(200%); }
#el { filter: saturate(300%); }
#el { filter: hue-rotate(90deg); }
#el { filter: blur(4px); }

/* Combined filters */
#el { filter: grayscale(50%) brightness(120%) contrast(110%); }

/* Filter transitions */
#el {
    filter: blur(0px);
    transition: filter 0.4s ease;
}
#el:hover {
    filter: blur(8px);
}
```

`blur(r)` is a Gaussian blur with a standard deviation of `r` pixels, as in a
browser. In Rust, `.blur_with_quality(r, quality)` picks a `BlurQuality`. `Low`
costs less for a wide blur and is less exact. `Medium`, the default, is what CSS
uses. `High` is the closest to an exact blur and costs the most.

### Filter Animation

```css
@keyframes blur-pulse {
    0%   { filter: blur(0px); }
    50%  { filter: blur(6px); }
    100% { filter: blur(0px); }
}
#el { animation: blur-pulse 3s ease-in-out infinite; }
```

---

## Backdrop Filters & Glass Effects

Apply effects to the area behind an element — essential for glassmorphism:

```css
/* Simple blur: a Gaussian of 12 px, as for `filter` */
#panel { backdrop-filter: blur(12px); }

/* Combined */
#panel { backdrop-filter: blur(12px) saturate(180%) brightness(80%); }

/* Named materials */
#glass { backdrop-filter: glass; }
#metal { backdrop-filter: metallic; }
#chrome { backdrop-filter: chrome; }
#gold  { backdrop-filter: gold; }
#wood  { backdrop-filter: wood; }

/* Liquid glass (refracted bevel borders) */
#card {
    backdrop-filter: liquid-glass(
        blur(18px)
        saturate(180%)
        brightness(120%)
        border(4.0)
        tint(rgba(255, 255, 255, 1.0))
    );
}
```

In Rust, `.backdrop_blur_style(BlurStyle::with_radius(12.0).quality(...))` picks
a `BlurQuality` for a backdrop. CSS rules use `Medium`.

### Liquid Glass Rim

The rim of liquid glass bends what is behind it. Three values shape the rim. You
can set them in `liquid-glass()` or as properties of their own.

| In `liquid-glass()` | Property | Values | Default |
|---------------------|----------|--------|---------|
| `aberration()` | `glass-aberration` | 0 to 1, or 0% to 100%. How far red and blue part at the rim. | 0 |
| `bevel()` | `glass-bevel` | The width and strength of the rim: 0 to 1, or 0% to 100%. 0 removes the rim. | 1 |
| a negative `bevel()` | `glass-curvature` | `outset` or `inset`. `inset` curves the rim inward. | `outset` |

`bevel()` takes -1 to 1, because the sign gives the curve.

```css
#lens {
    backdrop-filter: liquid-glass(blur(0px) aberration(60%) bevel(-0.5));
}

#card {
    backdrop-filter: liquid-glass(blur(8px));
    glass-aberration: 0.25;
    transition: glass-aberration 0.3s ease;
}
#card:hover {
    glass-aberration: 100%;
}
```

The properties change the glass that the element already has. A
`backdrop-filter: blur()` has no liquid rim, so they do not show on it. You can
animate `glass-aberration` and `glass-bevel` with a transition or with
`@keyframes`. A `transition` of `backdrop-filter` also covers them.

### Backdrop Filter Transitions

```css
#panel {
    backdrop-filter: blur(4px);
    transition: backdrop-filter 0.4s ease;
}
#panel:hover {
    backdrop-filter: blur(20px) saturate(180%);
}
```

---

## Clip Path

Clip elements to geometric shapes:

```css
/* Circle */
#el { clip-path: circle(50% at 50% 50%); }
#el { clip-path: circle(40px at center); }

/* Ellipse */
#el { clip-path: ellipse(50% 35% at 50% 50%); }

/* Inset rectangle */
#el { clip-path: inset(10% 10% 10% 10% round 12px); }

/* Rect / XYWH */
#el { clip-path: rect(10px 90px 90px 10px round 8px); }
#el { clip-path: xywh(10px 10px 80px 80px round 8px); }

/* Polygon */
#hexagon {
    clip-path: polygon(50% 0%, 100% 25%, 100% 75%, 50% 100%, 0% 75%, 0% 25%);
}
#star {
    clip-path: polygon(
        50% 0%, 61% 35%, 98% 35%, 68% 57%, 79% 91%,
        50% 70%, 21% 91%, 32% 57%, 2% 35%, 39% 35%
    );
}

/* SVG Path */
#el { clip-path: path("M 10 80 C 40 10, 65 10, 95 80 S 150 150, 180 80"); }
```

### Clip Path Animation

```css
@keyframes clip-reveal {
    from { clip-path: inset(0% 50% 100% 50%); }
    to   { clip-path: inset(0% 0% 0% 0%); }
}
#el { animation: clip-reveal 400ms ease-out; }
```

---

## Mask Image

Apply gradient masks to fade or reveal parts of an element:

```css
/* Linear gradient masks */
#el { mask-image: linear-gradient(to bottom, black, transparent); }
#el { mask-image: linear-gradient(to right, black, transparent); }
#el { mask-image: linear-gradient(135deg, black 0%, transparent 100%); }

/* Radial gradient masks */
#el { mask-image: radial-gradient(circle, black, transparent); }

/* URL-based masks (image texture) */
#el { mask-image: url("mask.png"); }

/* Mask mode */
#el { mask-mode: alpha; }      /* default */
#el { mask-mode: luminance; }
```

### Mask Transitions

```css
#reveal {
    mask-image: linear-gradient(to bottom, black, transparent);
    transition: mask-image 0.6s ease;
}
#reveal:hover {
    mask-image: linear-gradient(to bottom, black, black);
}

#radial {
    mask-image: radial-gradient(circle, black, transparent);
    transition: mask-image 0.5s ease;
}
#radial:hover {
    mask-image: radial-gradient(circle, black, black);
}
```

---

## SVG Styling

Style SVG elements using CSS — including fills, strokes, and path animations.

### SVG Properties

```css
svg { stroke: #ffffff; fill: none; stroke-width: 2.5; }

#icon {
    fill: #6366f1;
    stroke: #ffffff;
    stroke-width: 2;
    stroke-dasharray: 251;
    stroke-dashoffset: 0;
}
```

### SVG Tag-Name Selectors

Target specific SVG sub-element types within a parent:

```css
#my-svg path   { stroke: #8b5cf6; stroke-width: 5; }
#my-svg circle { fill: #f3e8ff; stroke: #a78bfa; }
#my-svg rect   { fill: #fef3c7; stroke: #f59e0b; }
```

Supported tags: `path`, `circle`, `rect`, `ellipse`, `line`, `polygon`, `polyline`, `g`.

### SVG Fill & Stroke Animation

```css
@keyframes color-cycle {
    0%   { fill: #ef4444; stroke: #dc2626; }
    33%  { fill: #3b82f6; stroke: #2563eb; }
    66%  { fill: #10b981; stroke: #059669; }
    100% { fill: #ef4444; stroke: #dc2626; }
}
#icon { animation: color-cycle 4s ease-in-out infinite; }

@keyframes glow-stroke {
    0%   { stroke: #fbbf24; stroke-width: 2; }
    50%  { stroke: #f43f5e; stroke-width: 5; }
    100% { stroke: #fbbf24; stroke-width: 2; }
}
#icon { animation: glow-stroke 2s ease-in-out infinite; }
```

### SVG Hover Transitions

```css
#icon {
    fill: #6366f1;
    transition: fill 0.3s ease;
}
#icon:hover { fill: #f43f5e; }

#icon2 {
    stroke: #64748b;
    stroke-width: 2;
    transition: stroke 0.3s ease, stroke-width 0.3s ease;
}
#icon2:hover { stroke: #f59e0b; stroke-width: 5; }
```

### Line Drawing Effect

Animate `stroke-dashoffset` to create a "drawing" effect:

```css
#draw-svg {
    stroke-dasharray: 251;
    animation: draw 3s ease-in-out infinite alternate;
}
@keyframes draw {
    from { stroke-dashoffset: 251; }
    to   { stroke-dashoffset: 0; }
}
```

### SVG Path Morphing

Animate the `d` property to morph between shapes. Both shapes must have the **same number of path segments**:

```css
@keyframes morph {
    0%   { d: path("M20,20 L80,20 L80,80 L50,80 L20,80 Z"); }
    50%  { d: path("M50,10 L90,40 L75,85 L25,85 L10,40 Z"); }
    100% { d: path("M20,20 L80,20 L80,80 L50,80 L20,80 Z"); }
}
#morph-svg { animation: morph 3s ease-in-out infinite; }
```

This enables complex effects like hamburger-to-X menu icon animations:

```css
@keyframes hamburger-to-x {
    0%   { d: path("M20,30 L80,30 M20,50 L80,50 M20,70 L80,70"); }
    100% { d: path("M26,26 L74,74 M50,50 L50,50 M26,74 L74,26"); }
}
#menu-icon { animation: hamburger-to-x 1.5s ease-in-out infinite alternate; }
```

---

## 3D Shapes & Lighting

Blinc can render 3D SDF shapes directly via CSS — no mesh files needed.

### 3D Shape Properties

```css
#sphere {
    shape-3d: sphere;       /* box | sphere | cylinder | torus | capsule */
    depth: 120px;
    perspective: 800px;
    rotate-x: 30deg;
    rotate-y: 45deg;
    background: linear-gradient(45deg, #4488ff, #ff4488);  /* UV-mapped onto surface */
}
```

### 3D Lighting

```css
#lit-shape {
    shape-3d: box;
    depth: 80px;
    perspective: 800px;
    light-direction: (0.0, -1.0, 0.5);  /* x, y, z */
    light-intensity: 1.5;
    ambient: 0.3;
    specular: 64.0;
    translate-z: 20px;
}
```

### 3D Boolean Operations (Group Composition)

Combine multiple 3D shapes with boolean operations:

```css
/* Parent must be a group */
#compound { shape-3d: group; perspective: 800px; depth: 80px; }

/* Children contribute shapes */
#base-shape {
    shape-3d: box;
    depth: 80px;
    3d-op: union;
}
#hole {
    shape-3d: cylinder;
    depth: 120px;
    3d-op: subtract;
    3d-blend: 30px;     /* Smooth blend radius */
}
```

Available operations: `union`, `subtract`, `intersect`, `smooth-union`, `smooth-subtract`, `smooth-intersect`.

### 3D Animation

```css
@keyframes spin-y {
    from { rotate-y: 0deg; }
    to   { rotate-y: 360deg; }
}
#rotating-shape {
    shape-3d: sphere;
    depth: 120px;
    perspective: 800px;
    animation: spin-y 4s linear infinite;
}
```

---

## CSS Variables

Define reusable values with custom properties:

```css
:root {
    --brand-color: #3b82f6;
    --card-radius: 12px;
    --hover-opacity: 0.85;
}

#card {
    background: var(--brand-color);
    border-radius: var(--card-radius);
}

#card:hover {
    opacity: var(--hover-opacity);
}
```

### Fallback Values

```css
#el { background: var(--undefined-color, #333); }
```

### Accessing Variables in Rust

```rust
if let Some(value) = stylesheet.get_variable("brand-color") {
    println!("Brand color: {}", value);
}
```

---

## Theme Integration

The theme's design tokens are `:root` variables, so a rule reads them with `var()` and they follow
the current app theme and colour scheme:

```css
#card {
    background: var(--surface);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    color: var(--text-primary);
    border-color: var(--border);
}

#button {
    background: var(--primary);
}
#button:hover {
    background: var(--primary-hover);
}
```

The variables are published by the app's theme (`ThemeState::to_css_variable_map()`) and by the
user-agent stylesheet, and a `--shadow-*` variable is the real `box-shadow` list, so it can be
used anywhere a shadow can. The `theme()` function that earlier versions had is gone.

### Available Theme Tokens

Each is the variable of that name, `--primary`, `--radius-lg`, `--shadow-md`.

**Colors:**

| Token | Description |
|-------|-------------|
| `primary`, `primary-hover`, `primary-active` | Primary brand colors |
| `secondary`, `secondary-hover`, `secondary-active` | Secondary colors |
| `success`, `success-bg` | Success states |
| `warning`, `warning-bg` | Warning states |
| `error`, `error-bg` | Error states |
| `info`, `info-bg` | Info states |
| `background`, `surface`, `surface-elevated`, `surface-overlay` | Background surfaces |
| `text-primary`, `text-secondary`, `text-tertiary`, `text-inverse`, `text-link` | Text colors |
| `border`, `border-secondary`, `border-hover`, `border-focus`, `border-error` | Borders |

**Radii:** `radius-none`, `radius-sm`, `radius-default`, `radius-md`, `radius-lg`, `radius-xl`, `radius-2xl`, `radius-3xl`, `radius-full`

**Shadows:** `shadow-none`, `shadow-sm`, `shadow-default`, `shadow-md`, `shadow-lg`, `shadow-xl`, `shadow-2xl`, `shadow-inner`

---

## Form Styling

Inputs, checkboxes, radio buttons, and textareas are all styleable via CSS:

### Text Input

```css
#my-input {
    border-color: #3b82f6;
    border-width: 2px;
    border-radius: 8px;
    color: #ffffff;
    caret-color: #60a5fa;
}
#my-input::placeholder {
    color: #64748b;
}
#my-input:hover {
    border-color: #60a5fa;
}
#my-input:focus {
    border-color: #93c5fd;
    box-shadow: 0 0 0 3px rgba(59, 130, 246, 0.3);
}
```

### Checkbox & Radio

```css
#my-checkbox {
    accent-color: #3b82f6;        /* Checkmark / dot color */
    border-color: #475569;
    border-radius: 4px;
}
#my-checkbox:hover {
    border-color: #3b82f6;
}
#my-checkbox:checked {
    background: #3b82f6;
    border-color: #3b82f6;
}
```

### Scrollbar

```css
#scrollable {
    scrollbar-color: #888 #333;   /* thumb-color track-color */
    scrollbar-width: thin;         /* auto | thin | none */
}
```

---

## Object Fit & Position

Control how images fill their container:

```css
#image-container img {
    object-fit: cover;             /* cover | contain | fill | scale-down | none */
    object-position: 60% 40%;     /* x% y% */
}
```

---

## Interaction Properties

```css
#overlay { pointer-events: none; }  /* auto | none */
#link    { cursor: pointer; }       /* default | pointer | text | move | not-allowed | grab | ... */
#blend   { mix-blend-mode: overlay; } /* normal | multiply | screen | overlay | ... */
```

---

## Media Queries

`@media` applies rules while the window matches a query. A query tests the width and height of the window in logical pixels, which are CSS pixels. On a high-density screen one logical pixel covers more than one device pixel. A query can also test the device, for example the pointer and the color scheme.

```css
.row { flex-direction: column; }

@media (min-width: 700px) {
    .row { flex-direction: row; }
}

@media (min-width: 1000px) and (orientation: landscape) {
    .page { padding: 32px; }
}
```

Without `@media`, the build (the function that returns the page) reads `ctx.width` and chooses the layout in Rust, and every resize runs the build again. A page that uses `@media` does not have to read the width, and its window can skip the build on a resize (see [Resizing](#resizing)). The `media_queries_demo` example is a page that uses `@media` and never reads the width:

```bash
cargo run -p blinc_app_examples --example media_queries_demo --release
```

`@media` works in any stylesheet Blinc parses, such as one passed to `ctx.add_css`.

### Queries

Blinc supports these parts:

- Media types: `all` and `screen` match. Any other type, such as `print`, never matches. `only` is accepted and does nothing.
- Features: `width`, `height`, `aspect-ratio` and `orientation`. The first three also take `min-` and `max-`, as in `(min-width: 600px)`. An aspect ratio is a number or a fraction such as `16/9`. `min-` and `max-` both include the bound they name, so `(min-width: 600px)` matches a width of exactly 600px.
- Comparison syntax: `(width >= 600px)` and `(400px <= width <= 700px)`.
- Logic: `and`, `or`, `not`, groups in parentheses, and a comma between queries, which means `or`.
- Device features: `hover`, `pointer`, `resolution`, `prefers-color-scheme` and `prefers-reduced-motion`. [The device](#the-device) says where each value comes from. `resolution` also takes `min-` and `max-`. `any-hover` and `any-pointer` give the same answer as `hover` and `pointer`.
- Lengths in `px`, `em`, `rem`, `pt`, `pc`, `in`, `cm` and `mm`. One `em` or `rem` is 16px. A resolution takes `dppx`, `x`, `dpi` and `dpcm`. The values `1dppx`, `1x` and `96dpi` are the same resolution.

A query with a feature Blinc does not know, such as `(color-gamut: p3)`, never matches. `not (color-gamut: p3)` never matches either, because the answer for an unknown feature is neither true nor false. When the device does not report a feature, a query on it never matches. A query that does not parse gives a warning with the other parse diagnostics, and its block is dropped. The rest of the stylesheet stays.

### The device

A device feature tests a value that the device reports. The list shows where each value comes from:

- `hover` and `pointer`: a desktop has a mouse, so `(hover: hover)` and `(pointer: fine)` match. A phone or a tablet has a finger, so `(hover: none)` and `(pointer: coarse)` match. In a browser, the browser supplies both.
- `resolution`: the number of device pixels for each logical pixel. A screen with a scale factor of 2 is `2dppx`.
- `prefers-color-scheme`: the color scheme of the theme of the app. The theme follows the system until the app sets a scheme.
- `prefers-reduced-motion`: the system setting, read once when the app starts. A change while the app runs is not seen. Blinc reads it on macOS, on Linux with GNOME settings and in a browser. On Windows, iOS and Android the device reports nothing, so `(prefers-reduced-motion: reduce)` never matches.

```css
.card { background: #ffffff; }
@media (prefers-color-scheme: dark) { .card { background: #23253a; } }
@media (pointer: coarse) { .button { min-height: 48px; } }
@media (prefers-reduced-motion: reduce) { .card { transition: none; } }
```

When the theme changes its color scheme, the window builds the page again with the rules of the new scheme.

### Blocks in blocks

An `@media` block can sit inside another `@media` block, or inside `@layer`. A block inside another block applies while both queries match.

```css
@media (min-width: 700px) {
    .row { flex-direction: row; }
    @media (pointer: coarse) { .button { min-height: 48px; } }
}
```

An `@layer` block holds the rules of a component, such as one from a component library. The rules of the application are the rules outside any `@layer`. They win over the rules in a layer, whatever their specificity. The rules of a block inside `@layer` belong to the layer, so the rules of the application win over them too.

```css
.card { padding: 4px; }   /* The application's rule wins over both paddings below */
@layer card {
    .card { padding: 8px; }
    @media (min-width: 700px) { .card { padding: 16px; } }
}
```

### Variables

A block can set `:root` variables. While the block matches, every rule that uses `var()` takes the new value, whether the rule is in the block or outside it. When two matching blocks set the same variable, the later block wins.

```css
:root { --gap: 8px; }
.card { padding: var(--gap); }
@media (min-width: 700px) { :root { --gap: 24px; } }
```

A block changes only its own stylesheet. If you add more than one stylesheet with `add_css`, a block in one does not change the rules of another.

### Order

A block adds no specificity to the rules in it. A rule in a block takes part in the cascade like any other rule. When two rules have the same specificity, the one written later wins, whether or not either one is in a block.

```css
.card { padding: 8px; }
@media (min-width: 700px) { .card { padding: 16px; } }
.card { padding: 4px; }   /* wins at every width */
```

### Resizing

A breakpoint is a size where a query starts or stops matching. A change in the device, such as the color scheme, can also change which blocks match. The window then builds the page again, as it does at a breakpoint. A resize is one of two cases:

- The size crosses a breakpoint. The window builds the page again, with the rules of the new size. Rules are applied to the nodes as they are built, so a rule that stops matching cannot be taken back in place. Scroll positions are kept.
- The size crosses no breakpoint. The window runs the build and merges the result into the page that is there.

If the build does not read `ctx.width` or `ctx.height`, you can skip the build in the second case. The default is to run it. Set `rebuild_on_resize` to `false` in the `WindowConfig` that you pass when you start the app:

```rust
let config = WindowConfig {
    rebuild_on_resize: false,
    ..Default::default()
};
```

A resize that crosses no breakpoint then gives the root of the page the new size and lays the page out, with no build. Percent sizes, flex layout and `@media` carry the rest of the page. A part of the page that the build sized from `ctx.width` or `ctx.height` keeps the size it was built for, so set this option only for a build that does not read them. The build still runs while an overlay or a toast is on screen, because their layers are built for the size of the window.

### Embedding

This part is for people who embed Blinc in their own host. If you write an app, you can skip it.

A runner that draws a `RenderTree` must call `RenderTree::set_viewport` with the size of its window before the tree styles itself. The desktop window, the web runner, iOS and Android all call it. The call returns `true` when the blocks that match are not the ones that matched before. The runner then builds the tree again. Until a size is set, no `@media` block matches.

A runner whose build does not read the size can call `RenderTree::resize_in_place(width, height)` instead of building. It returns `true` when it handled the resize: it set the size and laid the tree out. It returns `false` when the size crosses a breakpoint. It then records the new size and does not lay the tree out, and the runner builds the tree again. The result is the opposite of `set_viewport`, where `true` means that the runner builds.

A runner also tells the tree what the device reports, with `RenderTree::set_media_environment`. It takes a `MediaEnvironment`, which holds the pointer, the pixel density, the color scheme and the motion setting. Each field is optional, and a missing field means that the device did not report it. The call returns `true` when the blocks that match are not the ones that matched before, as `set_viewport` does.

The function `blinc_app::media_environment(scale_factor)` builds the value that the windows use. The `scale_factor` is the number of device pixels for each logical pixel. In a test, `Headless::set_media_environment` from `blinc_recorder` does the same. A headless test surface reports nothing until you set it, so a block that tests the device does not match on it.

### Limits

- A change in the matching blocks builds a new tree. See [Resizing](#resizing).
- When Blinc does not know a feature, such as `color-gamut` or `prefers-contrast`, a query on it never matches, and neither does its `not`.

---

## Length Units

| Unit | Description | Example |
|------|-------------|---------|
| `px` | Pixels (default) | `12px` |
| `%` | Percentage of parent | `50%` |
| `sp` | Spacing units (1sp = 4px) | `4sp` = 16px |
| `deg` | Degrees (angles) | `45deg` |
| `turn` | Full turns (angles) | `0.25turn` = 90deg |
| `rad` | Radians (angles) | `1.5708rad` ≈ 90deg |
| `ms` | Milliseconds (time) | `300ms` |
| `s` | Seconds (time) | `0.3s` |

---

## Calc Expressions & Math Functions

Blinc supports CSS `calc()` with full arithmetic, standard CSS math functions, and shader-inspired extensions. Any property that accepts a numeric value can use `calc()`. A `%` inside it has limits, which [Percentage Values](#percentage-values) lists.

### Basic Arithmetic

Standard `+`, `-`, `*`, `/` with mixed units:

```css
#panel {
    width: calc(100% - 40px);
    padding: calc(2 * 8px);
    max-width: calc(100% / 3);
    height: calc(50vh - 20px);
}
```

### Units in Calc

All length units from the table above work inside `calc()`:

```css
width: calc(100vw - 300px);
height: calc(50vh - 2em);
rotate: calc(45deg + 0.25turn);
transition-duration: calc(200ms + 0.1s);
```

A `vw` or `vh` length is a share of the window size. For example, `1vw` is 1% of the window width.

These properties change when you resize the window: `width`, `height`, `min-width`, `max-width`, `min-height`, `max-height`, `flex-basis`, `padding`, `margin`, `gap`, `top`, `right`, `bottom` and `left`. Blinc lays the page out again after a resize, and the length takes the new window size. You can use these lengths in a style sheet that Blinc reads before the window exists.

In other properties, such as `font-size`, `border-radius`, `letter-spacing` and `border-width`, Blinc computes the length once, when it reads the style sheet, with the window size at that time. A resize does not change it. If the window does not exist yet, there is no size to use. Blinc then drops the declaration and reports an error.

Multiply unitless values by a unit literal to produce a dimension:

```css
/* Unitless env var → px */
border-radius: calc(mix(4, 48, 0.5) * 1px);

/* Unitless → degrees */
rotate: calc(env(pointer-x) * 25deg);
```

### CSS Standard Functions

| Function | Syntax | Description |
| --- | --- | --- |
| `min` | `min(a, b, ...)` | Smallest of one or more values |
| `max` | `max(a, b, ...)` | Largest of one or more values |
| `clamp` | `clamp(min, val, max)` | Constrain value to range |

You can use a math function directly as a property value, or inside `calc()`. If the `min` of `clamp()` is above its `max`, the `min` wins, as in CSS.

```css
#card {
    width: clamp(200px, 50%, 600px);
    font-size: max(14px, 1rem);
    padding: max(8px, 2%);
}
```

A `%` inside these functions means what it means elsewhere: the property decides which size it is a share of, as [Percentage Values](#percentage-values) describes.

### Blinc Extension Functions

These shader-inspired functions are available inside `calc()` for expressive, animation-friendly math:

#### `mix(a, b, t)` — Linear Interpolation

Returns `a + (b - a) * t`. When `t = 0` returns `a`, when `t = 1` returns `b`.

```css
/* Opacity: 30% at t=0, 100% at t=1 */
opacity: calc(mix(0.3, 1.0, env(pointer-inside)));

/* Border-radius between 4px and 48px */
border-radius: calc(mix(4, 48, env(pointer-inside)) * 1px);
```

#### `smoothstep(edge0, edge1, x)` — Hermite Interpolation

Returns a smooth 0→1 S-curve. Result is 0 when `x <= edge0`, 1 when `x >= edge1`, and smoothly interpolated between. Uses the Hermite formula: `t*t*(3 - 2*t)`.

When `edge0 > edge1`, the curve inverts — useful for proximity effects (1 when close, 0 when far):

```css
/* Fade in as pointer approaches (distance 1.8→0 maps to opacity 0→1) */
opacity: calc(smoothstep(1.8, 0.0, env(pointer-distance)));

/* Sharp threshold at 0.5 (smoother than step) */
opacity: calc(smoothstep(0.4, 0.6, env(pointer-inside)));
```

#### `step(edge, x)` — Hard Threshold

Returns 0 if `x < edge`, 1 otherwise. Binary on/off switch:

```css
/* Fully visible or fully hidden */
opacity: calc(step(0.5, env(pointer-inside)));
```

#### `remap(val, in_lo, in_hi, out_lo, out_hi)` — Range Mapping

Linearly maps `val` from one range to another:

```css
/* Map pointer-x from [-1, 1] to [10, 50] for border-radius */
border-radius: calc(remap(env(pointer-x), -1, 1, 10, 50) * 1px);
```

### Environment Variables

`env()` references resolve to per-frame dynamic values. Currently used by the [pointer query](../advanced/pointer-query.md) system:

```css
#card {
    pointer-space: self;
    rotate-y: calc(env(pointer-x) * 25deg);
    opacity: calc(mix(0.3, 1.0, env(pointer-inside)));
}
```

See the [Pointer Query](../advanced/pointer-query.md) chapter for the full list of `env(pointer-*)` variables.

### Percentage Values

A percentage is a share of another size, and `calc()` can add a length to it. The property decides which size:

- `width`, `min-width` and `max-width`: the width of the parent.
- `height`, `min-height` and `max-height`: the height of the parent.
- `flex-basis`: the size of the parent along the flex direction, which is its width for a row and its height for a column.
- `padding` and `margin`, on every side including top and bottom: the width of the parent, as in CSS.
- `left` and `right`: the width of the parent. `top` and `bottom`: its height. A sticky element is an exception, described at the end of this section.
- `column-gap`: the content width of the container that sets the gap, which is its width without padding. `row-gap`: its content height. `gap` sets both.

Blinc works out a percentage each time it lays out the page. For example, a box with `width: 50%` stays half as wide as its parent when the window is resized.

A percentage in `row-gap` is a share of the height of the container. Give the container a height of its own, such as `height: 200px`. Without a height, there is no size to take a share of, so the gap comes out as a value that you cannot rely on. Blinc reports no error.

```css
.panel {
    width: calc(50% - 20px);
    padding: 5%;
    margin-left: calc(10% + 4px);
    display: flex;
    column-gap: 2%;
}

.card {
    position: relative;
}

.badge {
    position: absolute;  /* a child of .card */
    top: 50%;
    left: calc(100% - 8px);
}
```

A `calc()` or a math function can hold a percentage in the ways CSS allows. You can add and subtract, and you can multiply or divide by a number that has no unit. You can also choose between values with `min()`, `max()` and `clamp()`. These all work:

```css
width: calc(100% - 40px);
width: min(50%, 300px);
width: clamp(200px, 50%, 600px);
padding: max(8px, 2%);
```

Blinc reports an error in these cases:

- A `%` multiplies or divides by another `%`.
- A `%` is inside one of Blinc's own functions: `mix()`, `smoothstep()`, `step()` or `remap()`. [Blinc Extension Functions](#blinc-extension-functions) describes them.
- A `%` is in the same `calc()` as an [`env()`](../advanced/pointer-query.md) pointer variable.

For example:

```css
width: calc(50% * 50%);        /* error */
width: calc(100px / 50%);      /* error */
width: calc(mix(0, 1, 50%) * 100px);  /* error */
```

An error drops the declaration. `Stylesheet::parse_with_errors` returns it in its list of errors, as [Error Handling](#error-handling) describes, and the rest of the rule still applies.

`border-width` takes no percentage, as in CSS, so a `%` in it is an error too.

A percentage has no effect, and gives no error, in these two places:

- Keyframes and transitions animate pixel lengths only. A percentage in a keyframe is not animated.
- On a `position: sticky` element, `top` is a distance in pixels from the top of the scroll container. The element scrolls until it reaches that distance and then stays there. When `top` is a percentage, it does not set a distance, so the element scrolls away like any other. `bottom`, `left` and `right` have no effect, with any value.

---

## Error Handling

The CSS parser is resilient — it collects errors without stopping:

```rust
let result = Stylesheet::parse_with_errors(css);

if result.has_errors() {
    result.print_colored_diagnostics();  // Pretty-printed terminal output
    result.print_summary();
}

// Valid properties are still parsed!
let style = result.stylesheet.get("card").unwrap();
```

Individual errors include line/column information:

```rust
for error in &result.errors {
    println!("Line {}, Col {}: {} (property: {:?})",
        error.line, error.column, error.message, error.property);
}
```

---

## Scoped Style Macros

Blinc provides three macros for styling in Rust. `css_style!` and `style!` build a single `ElementStyle` value, which is ideal for programmatic, scoped styling where you need dynamic values or conditional logic. `css!` builds a whole `Stylesheet` of class rules, described in the next section.

`css_style!` and `style!` produce the same `ElementStyle` type and support all the same properties. The difference is syntax:

| | `css_style!` | `style!` |
|---|---|---|
| **Naming** | CSS hyphens (`border-radius`) | Rust underscores (`rounded`) |
| **Separator** | Semicolons | Commas |
| **Enum values** | Literal keywords (`position: absolute;`) | Rust expressions (`position: StylePosition::Absolute`) |
| **Best for** | Developers from CSS/web | Rust-native code |

### Stylesheets in Rust: `css!`

`css!` takes CSS text and returns a `Stylesheet`, so one declaration can define several classes, with pseudo-classes, like a `.css` file:

```rust
let sheet = css!(r#"
    .card       { background: #1a2b3c; border-radius: 8px; }
    .card:hover { background: #24384d; }
    .card-title { font-size: 14px; }
"#);
```

The argument is a string literal because CSS is not Rust token syntax: a hex colour such as `#1a2b3c` does not survive the Rust lexer, so use a raw string. A stylesheet that fails to parse panics when it is first built. `css!` is the macro form of `Stylesheet::parse`.

Applying a single `ElementStyle` with `Div::style(&style)` makes it the element's local stylesheet. It is recorded as the element's default tier: an application stylesheet rule overrides it, and a later fluent call such as `.bg()` takes the property over. `Div::set_style` is the element's own write.

> `css!` used to return a single `ElementStyle`. That form is now `css_style!`; the syntax inside the braces is unchanged.

### Component layers: `@layer`

Rules inside `@layer components { ... }` are a component's own defaults. They sit below every unlayered rule, whatever the specificity or the order the sheets were added in, so an application stylesheet themes a component without matching its selectors. blinc_cn's `CN_STYLES` is such a layer.

```css
@layer components {
    .card       { background: var(--surface); border-radius: 8px; }
    .card:hover { background: var(--surface-hover); }
}
.card { border-radius: 0; }   /* wins */
```

Only the block form is supported, and it is a single level: `@layer a, b;` ordering statements are skipped. Normal Id rules inside a layer are not layered; their important colours retain layer precedence.

### Selected component colours

Selected, active and checked component colours use `!important` declarations
to keep their contrast when an application colours ordinary items. A Calendar
event can be red normally and use the selected day's foreground colour when
its day is selected. Deselecting restores the application's colour.

Importance is per declaration: protecting `color` leaves properties such as
padding, corner radius and font size available to ordinary application rules.
For `background` / `background-color`, `color` and `border-color`, an important
component-layer declaration wins over unlayered declarations, including
unlayered important declarations. Within that tier, specificity and source
order decide. Importance on other properties reports an unsupported-property
error.

Theme variables provide shared selection colours:

```css
:root {
    --cn-calendar-selected-bg: var(--success);
    --cn-calendar-selected-color: var(--text-inverse);
    --cn-checkbox-checked-bg: var(--success);
    --cn-checkbox-checked-border: var(--success);
    --cn-toggle-selected-bg: var(--accent-subtle);
}
```

For a component variant, place its protected colours in the component layer
after the default stylesheet:

```css
@layer components {
    .approval:checked {
        background: var(--success) !important;
        border-color: var(--success) !important;
    }
}
```

Disabled checked controls retain their disabled palette. Colour transitions
still interpolate to their resolved target.

### Quick Example

```rust
use blinc::layout::prelude::*;
use blinc::core::Color;

// CSS-style syntax
let card = css_style! {
    background: Color::WHITE;
    border-radius: 12.0;
    box-shadow: lg;
    opacity: 0.95;
    padding: 24.0;
};

// Equivalent Rust-style syntax
let card = style! {
    bg: Color::WHITE,
    rounded: 12.0,
    shadow_lg,
    opacity: 0.95,
    p: 24.0,
};
```

Apply a macro style to a `Div` with `.style()`:

```rust
div().style(css_style! {
    background: Color::rgb(0.1, 0.1, 0.15);
    border-radius: 16.0;
    padding: 20.0;
})
```

### Visual Properties

```rust
// css_style! macro
let s = css_style! {
    background: Color::BLUE;
    border-radius: 8.0;
    box-shadow: md;                    // Presets: sm, md, lg, xl, none
    box-shadow: my_shadow;             // Or a Shadow value
    opacity: 0.8;
    clip-path: my_clip_path;           // ClipPath value
    filter: my_filter;                 // CssFilter value
    mask-image: my_mask;               // MaskImage value
    mask-mode: blinc::core::MaskMode::Alpha;
    mix-blend-mode: blinc::core::BlendMode::Overlay;
};

// style! macro
let s = style! {
    bg: Color::BLUE,
    rounded: 8.0,
    shadow_md,                         // Presets as bare keywords
    opacity: 0.8,
    clip_path: my_clip_path,
    filter: my_filter,
    mask_image: my_mask,
    mask_gradient: my_gradient,        // Gradient mask shorthand
    mask_mode: blinc::core::MaskMode::Alpha,
    mix_blend_mode: blinc::core::BlendMode::Overlay,
};
```

#### Corner Radius Presets (style! only)

```rust
let s = style! {
    rounded_sm,     // 2.0
    rounded_md,     // 6.0
    rounded_lg,     // 8.0
    rounded_xl,     // 12.0
    rounded_2xl,    // 16.0
    rounded_full,   // 9999.0 (pill shape)
    rounded_none,   // 0.0
};

// Per-corner control
let s = style! {
    rounded_corners: (12.0, 12.0, 0.0, 0.0),  // top-left, top-right, bottom-right, bottom-left
};
```

#### Shadow Presets (style! only)

```rust
let s = style! { shadow_sm };   // Small, subtle shadow
let s = style! { shadow_md };   // Medium (default card shadow)
let s = style! { shadow_lg };   // Large, elevated
let s = style! { shadow_xl };   // Extra large, floating
let s = style! { shadow_none }; // Remove shadow
```

#### Opacity Presets (style! only)

```rust
let s = style! { opaque };      // 1.0
let s = style! { translucent }; // 0.5
let s = style! { transparent }; // 0.0
```

### Text Properties

```rust
// css_style! macro
let s = css_style! {
    color: Color::WHITE;
    font-size: 16.0;
    font-weight: FontWeight::Bold;
    text-decoration: TextDecoration::Underline;
    text-decoration-color: Color::RED;
    text-decoration-thickness: 2.0;
    line-height: 1.5;
    text-align: center;                // Keywords: left, center, right
    letter-spacing: 0.5;
    text-shadow: my_shadow;
    text-overflow: ellipsis;           // Keywords: clip, ellipsis
    white-space: nowrap;               // Keywords: normal, nowrap, pre
};

// style! macro
let s = style! {
    text_color: Color::WHITE,
    font_size: 16.0,
    font_weight: FontWeight::Bold,
    text_decoration: TextDecoration::Underline,
    text_decoration_color: Color::RED,
    text_decoration_thickness: 2.0,
    line_height: 1.5,
    text_align: TextAlign::Center,
    letter_spacing: 0.5,
    text_shadow: my_shadow,
    text_overflow: TextOverflow::Ellipsis,
    white_space: WhiteSpace::Nowrap,
};
```

### Transforms

```rust
// css_style! macro — function syntax
let s = css_style! {
    transform: scale(1.05);
    transform: scale(1.5, 0.8);       // Non-uniform
    transform: translate(10.0, 20.0);
    transform: rotate(45.0);
    transform: skewX(15.0);
    transform: skewY(10.0);
    transform-origin: (50.0, 50.0);   // Percentages
};

// css_style! macro — expression syntax
let s = css_style! {
    transform: my_transform;          // A Transform value
};

// style! macro — dedicated properties
let s = style! {
    scale: 1.05,
    scale_xy: (1.5, 0.8),
    translate: (10.0, 20.0),
    rotate_deg: 45.0,
    skew_x: 15.0,
    skew_y: 10.0,
    transform_origin: (50.0, 50.0),
};
```

### 3D Properties

```rust
// css_style! macro
let s = css_style! {
    rotate-x: 30.0;
    rotate-y: 45.0;
    perspective: 800.0;
    translate-z: 20.0;
    shape-3d: "sphere";
    depth: 120.0;
    light-direction: (0.0, -1.0, 0.5);
    light-intensity: 1.5;
    ambient: 0.3;
    specular: 64.0;
    3d-op: "subtract";
    3d-blend: 30.0;
};

// style! macro
let s = style! {
    rotate_x: 30.0,
    rotate_y: 45.0,
    perspective: 800.0,
    translate_z: 20.0,
    shape_3d: "sphere",
    depth: 120.0,
    light_direction: (0.0, -1.0, 0.5),
    light_intensity: 1.5,
    ambient: 0.3,
    specular: 64.0,
    op_3d: "subtract",
    blend_3d: 30.0,
};
```

### Layout Properties

```rust
// css_style! macro
let s = css_style! {
    width: 300.0;
    height: 200.0;
    min-width: 100.0;
    max-width: 600.0;
    padding: 24.0;
    margin: 16.0;
    gap: 12.0;
    display: flex;                     // flex | block | none
    flex-direction: column;            // row | column | row-reverse | column-reverse
    flex-wrap: wrap;
    flex-grow: 1.0;
    flex-shrink: 0.0;
    align-items: center;              // center | start | end | stretch | baseline
    justify-content: space-between;   // center | start | end | space-between | space-around | space-evenly
    align-self: end;                  // center | start | end | stretch | baseline
    overflow: clip;                    // clip | hidden | visible | scroll
    overflow-x: scroll;
    overflow-y: hidden;
};

// style! macro
let s = style! {
    w: 300.0,
    h: 200.0,
    min_w: 100.0,
    max_w: 600.0,
    p: 24.0,
    p_xy: (16.0, 24.0),               // Horizontal, vertical
    m: 16.0,
    m_xy: (8.0, 16.0),
    gap: 12.0,
    flex_col,                          // Bare keyword presets
    flex_wrap,
    flex_grow,                         // Default = 1.0
    flex_grow_value: 2.0,              // Specific value
    flex_shrink_0,                     // flex-shrink: 0
    flex_shrink: 0.5,                  // Specific value
    items_center,
    justify_between,
    self_end,
    overflow_clip,
    overflow_x: StyleOverflow::Scroll,
    overflow_y: StyleOverflow::Clip,
    display_none,
    display_block,
};
```

### Position & Inset

```rust
// css_style! macro — keyword values
let s = css_style! {
    position: absolute;               // static | relative | absolute | fixed | sticky
    top: 10.0;
    right: 0.0;
    bottom: 0.0;
    left: 10.0;
    inset: 0.0;                       // Sets all four sides
    z-index: 5;
    visibility: hidden;               // visible | hidden
};

// style! macro — expression values
let s = style! {
    position: StylePosition::Absolute,
    top: 10.0,
    inset: 0.0,
    z_index: 5,
    visibility: StyleVisibility::Hidden,
};
```

### Border & Outline

```rust
// css_style! macro
let s = css_style! {
    border: (2.0, Color::RED);        // Shorthand (width, color)
    border-width: 2.0;
    border-color: Color::RED;
    outline: (3.0, Color::BLUE);
    outline-width: 3.0;
    outline-color: Color::BLUE;
    outline-offset: 4.0;
};

// style! macro
let s = style! {
    border: (2.0, Color::RED),
    border_width: 2.0,
    border_color: Color::RED,
    outline: (3.0, Color::BLUE),
    outline_width: 3.0,
    outline_color: Color::BLUE,
    outline_offset: 4.0,
};
```

### Materials & Layers

```rust
// css_style! macro — keyword presets
let s = css_style! {
    backdrop-filter: glass;           // glass | metallic | chrome | gold | wood
    render-layer: foreground;         // foreground | background
};

// style! macro — bare keyword presets
let s = style! {
    glass,                            // Also: metallic, chrome, gold, wood
    foreground,
};

// Custom material via expression
let s = style! {
    material: my_material,
    layer: my_layer,
};
```

### Animation & Transition

```rust
// css_style! macro
let s = css_style! {
    animation: my_animation;           // CssAnimation value
    animation-name: "pulse";
    animation-duration: 2000;          // milliseconds
    animation-delay: 100;
    animation-timing-function: AnimationTiming::EaseInOut;
    animation-iteration-count: 0;      // 0 = infinite
    animation-direction: AnimationDirection::Alternate;
    animation-fill-mode: AnimationFillMode::Forwards;
    transition: my_transition;         // CssTransitionSet value
};

// style! macro
let s = style! {
    animation: my_animation,
    animation_name: "pulse",
    animation_duration: 2000,
    transition: my_transition,
};
```

### SVG Properties

```rust
// css_style! macro
let s = css_style! {
    fill: Color::RED;
    stroke: Color::BLUE;
    stroke-width: 2.0;
    stroke-dasharray: vec![5.0, 3.0];
    stroke-dashoffset: 10.0;
};

// style! macro
let s = style! {
    fill: Color::RED,
    stroke: Color::BLUE,
    stroke_width: 2.0,
    stroke_dasharray: vec![5.0, 3.0],
    stroke_dashoffset: 10.0,
    svg_path_data: "M10,80 L50,20 L90,80",
};
```

### Form & Interaction Properties

```rust
// css_style! macro
let s = css_style! {
    caret-color: Color::rgb(0.4, 0.6, 1.0);
    selection-color: Color::BLUE;
    placeholder-color: Color::rgba(1.0, 1.0, 1.0, 0.5);
    accent-color: Color::GREEN;
    scrollbar-color: (Color::rgb(0.5, 0.5, 0.5), Color::rgb(0.2, 0.2, 0.2));
    scrollbar-width: thin;            // auto | thin | none
    pointer-events: none;             // auto | none
    cursor: CursorStyle::Pointer;
};

// style! macro
let s = style! {
    caret_color: Color::rgb(0.4, 0.6, 1.0),
    accent_color: Color::GREEN,
    scrollbar_color: (Color::rgb(0.5, 0.5, 0.5), Color::rgb(0.2, 0.2, 0.2)),
    scrollbar_width: ScrollbarWidth::Thin,
    pointer_events_none,              // Preset keyword
    cursor: CursorStyle::Pointer,
};
```

### Image Properties

```rust
// css_style! macro (0=cover, 1=contain, 2=fill, 3=scale-down, 4=none)
let s = css_style! {
    object-fit: 1;
    object-position: (0.5, 0.0);     // x, y in 0.0-1.0 range
};

// style! macro
let s = style! {
    object_fit: 1,
    object_position: (0.5, 0.0),
};
```

### Conditional & Dynamic Styling

The macros shine when combined with Rust control flow:

```rust
fn card_style(is_selected: bool, scale: f32) -> ElementStyle {
    let mut s = css_style! {
        background: Color::WHITE;
        border-radius: 12.0;
        padding: 16.0;
    };

    if is_selected {
        s = s.merge(&css_style! {
            border: (2.0, Color::BLUE);
            box-shadow: lg;
        });
    }

    // Dynamic transform
    s = s.scale(scale);
    s
}
```

A class can also follow a signal. `.class_when(name, signal)` adds the
class while the signal holds; the stylesheet's rules for it apply and stop
applying in place, with no rebuild:

```rust
let selected = signal(false);

div()
    .class("card")
    .class_when("card--selected", selected)
    .on_click(move |_| selected.update(|v| !v))
```

```css
.card { border: 1px solid #333; }
.card--selected { border: 2px solid #4a7dff; box-shadow: 0 8px 24px rgba(0,0,0,0.4); }
```

### When to Use Each Approach

| Approach | Best For |
|----------|----------|
| **Global CSS** (`ctx.add_css()`) | Shared styles, hover/focus states, animations, selectors |
| **`css_style!` / `style!` macros** | Scoped styles, dynamic values, conditional logic |
| **`css!` macro** | A local stylesheet of several classes, written in Rust source |
| **Builder API** (`.w()`, `.bg()`) | One-off overrides, inline on `Div` builders |

The three approaches compose naturally — CSS provides base styles, macros add scoped overrides, and builder methods fine-tune individual elements.

---

## How It Works

Understanding the CSS pipeline helps debug styling issues.

### The Three Styling Approaches

Blinc offers three ways to style elements, in increasing specificity:

1. **Global stylesheet** — `ctx.add_css()` + CSS selectors (recommended for most styling)
2. **Scoped macros** — `css_style!` / `style!` macros for inline ElementStyle
3. **Builder API** — `.w()`, `.h()`, `.bg()` etc. for direct property setting

All three can be combined. CSS provides base styles; builder methods add dynamic values.

### CSS Pipeline

```text
CSS Text
  ↓  ctx.add_css() / Stylesheet::parse_with_errors()
Stylesheet (parsed selectors + ElementStyle rules)
  ↓  apply_stylesheet_base_styles()
RenderProps (GPU-ready properties on each element)
  ↓  State changes (hover, focus, checked)
  ↓  apply_stylesheet_state_styles()
  ↓  Transition/animation detection & interpolation
  ↓  apply_animated_layout_props() + compute_layout()
GPU Rendering (SDF shader, image shader, text pipeline)
```

### Frame Loop Order

Each frame, CSS processing happens in this order:

1. **Tree build** — Elements are created, `RenderProps` initialized
2. **Base styles** — Non-state CSS rules applied (complex selectors first, then ID selectors for higher specificity)
3. **Layout overrides** — CSS layout properties (width, padding, gap, etc.) modify the flexbox tree
4. **Layout computation** — Flexbox layout calculated via Taffy
5. **State styles** — Hover/focus/checked states matched, transitions detected
6. **Animation tick** — CSS `@keyframes` animations advance
7. **Transition tick** — CSS transitions interpolate toward target
8. **Layout animation** — If animated properties affect layout, re-compute flexbox
9. **Render** — Final RenderProps sent to GPU

### Specificity

Rules follow CSS specificity:

1. A rule with more ID selectors wins. If the rules have the same number, the rule with more classes,
   attributes and pseudo-classes wins. Element types decide last.
2. If two rules have the same specificity, the later rule wins.
3. `:hover`, `:active` and `:focus` count as pseudo-classes. They give a rule no other priority. If
   `.box:checked` comes after `.box:hover`, a checked box under the pointer takes the `:checked` value.
4. Rules in `@layer components` rank below all other rules.

---

## Property Comparison

The same property expressed across all three approaches:

| Global CSS | `css_style!` macro | `style!` macro | Builder API |
| --- | --- | --- | --- |
| `background: #3498db;` | `background: Color::hex(0x3498db);` | `bg: Color::hex(0x3498db),` | `.bg(Color::hex(0x3498db))` |
| `border-radius: 8px;` | `border-radius: 8.0;` | `rounded: 8.0,` | `.rounded(8.0)` |
| `transform: scale(1.02);` | `transform: scale(1.02);` | `scale: 1.02,` | `.scale(1.02)` |
| `opacity: 0.8;` | `opacity: 0.8;` | `opacity: 0.8,` | `.opacity(0.8)` |
| `width: 200px;` | `width: 200.0;` | `w: 200.0,` | `.w(200.0)` |
| `padding: 16px;` | `padding: 16.0;` | `p: 16.0,` | `.p(16.0)` |
| `gap: 12px;` | `gap: 12.0;` | `gap: 12.0,` | `.gap(12.0)` |
| `flex-direction: column;` | `flex-direction: column;` | `flex_col,` | `.flex_col()` |
| `color: #fff;` | `color: Color::WHITE;` | `text_color: Color::WHITE,` | `.text_color(Color::WHITE)` |
| `font-size: 16px;` | `font-size: 16.0;` | `font_size: 16.0,` | `.font_size(16.0)` |
| `position: absolute;` | `position: absolute;` | `position: StylePosition::Absolute,` | `.position(StylePosition::Absolute)` |
| `fill: red;` | `fill: Color::RED;` | `fill: Color::RED,` | `.fill(Color::RED)` |
| `pointer-events: none;` | `pointer-events: none;` | `pointer_events_none,` | `.pointer_events_none()` |

All three approaches can be combined — CSS provides base styles, macros add scoped overrides, and builder methods fine-tune individual elements.

# Changelog

## [Unreleased]

### Changed
- Breaking: `StructuralPseudo::NthChild`, `NthLastChild`, `NthOfType` and `NthLastOfType` hold an `Nth` where they held a `usize`.
- Breaking: `SideLength` has a new variant, `Auto`. A `match` on it needs an arm for it.
- Breaking: `ElementState` has a new variant, `Indeterminate`. A `match` on it needs an arm for it.
- A selector with a pseudo-class that the parser does not know, such as `:focus-within` or `:user-invalid`, is invalid. The parser skips the rule with a warning. It ignored the pseudo-class before, so `input:user-invalid` applied to every input.
- `:nth-child` and the other `:nth-*` selectors skip the rule, with a warning, when the argument is missing or is not `An+B`. A missing argument was ignored before, so the rule matched without it.
- Breaking: the sides of `SpacingRect` and the fields `ElementStyle::gap`, `row_gap`, `column_gap`, `top`, `right`, `bottom` and `left` are `Option<SideLength>`, which is pixels or a share of the parent plus pixels, where they were `Option<f32>`. `SpacingRect::uniform`, `xy` and `new` still take pixels, `SpacingRect::of` takes sides, and `SideLength::px` gives the pixels of a plain length. The builder methods that take pixels are unchanged.
- Breaking: `Viewport` has a field `environment`, a `MediaEnvironment`. `Viewport::new(width, height)` reports nothing in it, and a struct literal needs the field. `Viewport::with_environment` sets it.
- `ElementStyle` gains `word_spacing`. Exhaustive struct literals need the field.
- `ElementStyle` gains `corner_radius_longhands`, the corners that a longhand sets. Exhaustive struct literals need the field. `ElementStyle::corner_radius_over` and `declared_corners` read it together with `corner_radius`.
- `ElementStyle` gains `skew_in_transform`, which says that `transform` already holds the skew, as a parsed `transform` does. Exhaustive struct literals need the field.
- Breaking: the sides of `SpacingRect` are `Option<f32>`, and `None` means that the style does not declare that side. `uniform`, `xy` and `new` set all four. `SpacingRect::merge` and `SpacingRect::sides` are new.

### Added
- `Nth` is the `An+B` of `:nth-child`, `:nth-last-child`, `:nth-of-type` and `:nth-last-of-type`. `Nth::parse` reads `even`, `odd`, a number, and forms such as `2n+1` and `-n+3`. `Nth::matches` takes a position that counts from 1.
- `top`, `right`, `bottom`, `left` and `inset` take `auto`, which `SideLength::Auto` holds. A rule with `auto` replaces an offset that an earlier rule set.
- `inset` takes one to four values and expands them as `margin` does. It took one value before.
- `:indeterminate` parses as `ElementState::Indeterminate`. Like `:checked`, it matches an attribute of the element, here `indeterminate`, so a rule that uses it is an ordinary rule.
- An `@media` block can hold another `@media` block, and it applies while both queries match. `MediaQueryList::matches` tests the queries of the enclosing blocks too. When blocks sit between other rules of a sheet, they keep the order they were written in.
- An `@media` block can sit inside `@layer`. Its rules belong to the layer, so the rules of the application win over them.
- When an `@media` block sets `:root` variables, every rule that reads them takes the block's value, in the block or outside it. While the block matches, `Stylesheet::resolve_media` reads the sheet again with the variables, and a later matching block wins over an earlier one. A sheet keeps its text and its external variables for this, but only if one of its blocks sets a variable. After a merge, a block still changes only the rules of its own sheet.
- `MediaEnvironment` holds what a device reports: `hover`, `pointer`, `resolution`, `color_scheme` and `reduced_motion`. The media features `hover`, `pointer`, `resolution`, `prefers-color-scheme` and `prefers-reduced-motion` test it. `resolution` takes the `min-` and `max-` forms. `any-hover` and `any-pointer` read the same values as `hover` and `pointer`. A resolution takes `dppx`, `x`, `dpi` and `dpcm`. When the device does not report a value, a query on it never matches, and neither does its `not`. `PointerAccuracy` and `SchemePreference` hold the values of `pointer` and `color_scheme`.
- A stylesheet takes `@media` blocks. A query tests the width, height, aspect ratio or orientation of the window. It takes `min-` and `max-` forms, range syntax such as `(400px <= width <= 700px)`, and `and`, `or`, `not` and commas. `MediaQueryList` parses a query and `Viewport` is the size it is tested against.
- The rules in an `@media` block are not in the sheet until `Stylesheet::resolve_media` puts them in. It puts them in the order they were written among the rules around the block. `Stylesheet::has_media_queries` and `Stylesheet::media_matches` support it, and `Stylesheet::merge` and `Stylesheet::into_component` keep the blocks. When a query does not parse, its block is skipped with a warning.
- `Stylesheet::reads_ancestor_position` tells whether any rule depends on where an ancestor of its subject sits among that ancestor's siblings. `layout_reads_ancestor_position` does the same for layout rules only.
- `liquid-glass()` takes `aberration()` and `bevel()`, and the properties `glass-aberration`, `glass-bevel` and `glass-curvature` set the rim of liquid glass on their own.
- `GlassMaterial` gains `aberration` and `bevel`, and `ElementStyle` gains `glass_aberration`, `glass_bevel` and `glass_inset`. Exhaustive struct literals need the fields.
- `Stylesheet::layout_reads_ancestor_position()` says whether a stateless layout rule reads where an ancestor of its subject sits among its siblings, as `.row:last-child .cell` or `.a + .b .c` do.
- `Stylesheet::stateless_layout_rules()` says, for each complex rule, whether it sets a layout property and needs no interaction state. It is worked out with the rule index, once per set of rules.
- `RuleKey` and `Stylesheet::rule_key(index)`: what a complex rule's subject needs of the elements it matches (an id, a class, an attribute name, a type, or nothing), the key the rule is indexed under.
- `Stylesheet::candidate_rules(id, classes, element_type)` lists, in the order they were written, the complex rules that can match an element with that id, those classes (an entry `name=value` is also the attribute `name`) and that type. Each rule is filed under the most selective thing its subject compound needs (an id, a class, an attribute name or a type; a subject that needs none is in every element's candidates), and the index is made on first use and dropped when stylesheets are merged.
- Declaration-level `!important` support for background, text and uniform border colours, with component-layer precedence, specificity and source order. Unsupported importance properties report an error.
- `ElementStyle` gains `aspect_ratio` and optional colour-priority metadata (`important_colors`). Exhaustive struct literals must initialize both; builder and `..Default::default()` construction remain valid.
- CSS `aspect-ratio` accepts positive numbers, fractions and `auto`, and participates in layout-style merging.
- `ElementStyle::inset_shadow`, `inset_shadow_stack` and `shadow_inner` set inset shadows, and `shadow_none` clears them.

### Fixed
- A `:root` rule with custom properties beside other declarations no longer warns about them. It warned about each as an unknown property.
- A color stop in a gradient keeps a position below 0% or above 100%. It was clamped to that range, so `linear-gradient(90deg, red -60%, blue -30%, red 0%)` put every stop at the start.
- Gradient stops take their positions as CSS gives them. The first stop starts at 0% and the last at 100% unless they name a position. A stop placed before an earlier stop takes the earlier position. Stops with no position share the gap between the stops that have one.
- A `calc()` that holds a percentage, such as `width: calc(100% - 40px)`, is a size that depends on the parent. It was a length with the percentage taken as 0. `StyleDimension::Calc` holds it as a `PercentCalc`: `Linear` for a share of the parent plus pixels, and `Expr` for a percentage under `min`, `max` or `clamp`. A `calc()` with a percentage in `border-width` is an error, where it was 0 px. `calc()` in `width` and `height` reads viewport units against the window, as the other lengths do.
- `min()`, `max()` and `clamp()` are values wherever `calc()` is, with a percentage or without one, so `width: clamp(200px, 50%, 600px)`, `padding: max(8px, 2%)` and `font-size: max(14px, 1rem)` parse. They were reported as invalid unless they sat inside `calc()`, and a percentage under them was an error. A percentage that multiplies or divides by another percentage, or sits in `mix()`, `smoothstep()`, `step()` or `remap()`, is still an error.
- A `calc()`, `min()`, `max()` or `clamp()` with a `vw` or `vh` length is an error, in the properties that read a plain length, when the style sheet is parsed before the window exists, as a bare `100vw` already was. It was accepted and used a window size of 0, so `border-width: calc(100vw - 300px)` gave -300px.
- A `vw` or `vh` length in `width`, `height`, `min-*`, `max-*`, `flex-basis`, `padding`, `margin`, `gap` and the insets follows the window. It was turned into pixels when the style sheet was parsed, so a resize did not change it and a sheet parsed before the window exists could not use it. `StyleDimension::Calc` holds it as a `PercentCalc::Expr`, and `PercentCalc::resolve` and `PercentExpr::eval` take the window size as a second argument, as (width, height). `PercentCalc::uses_viewport` tells whether a length follows the window.
- `font-size`, `border-radius`, `letter-spacing`, `word-spacing`, `line-height`, `stroke-width`, `text-decoration-thickness` and the lengths in `box-shadow` take a bare `vw` or `vh`, as `border-width` does. They reported it as an invalid value. The length is fixed when the style sheet is parsed, and with no window size it is an error.
- `min()` and `max()` take one or more values, as in CSS. They took exactly two, so `min(10px, 20px, 30px)` and `max(5px)` were reported as invalid.
- `font-size`, `line-height`, `stroke-width` and the other properties that read a plain length take `calc()` and the math functions. They took neither.
- `clamp()` whose lower bound is above its upper bound gives the lower bound, as in CSS. It panicked.
- `padding`, `margin`, `gap`, `row-gap`, `column-gap`, `top`, `right`, `bottom`, `left` and `inset` take a percentage, or a `calc()` with one. They were pixels only, and rejected `padding: 5%` and `top: 50%`.
- A `padding` or `margin` with two to four values keeps a `calc()` that holds spaces as one value. `padding: 0 calc(4px * 4)` set no padding, and `margin` with such a value was reported as invalid.
- `word-spacing` is read, as `normal`, a length or an `em`.
- `border-top-left-radius`, `border-top-right-radius`, `border-bottom-right-radius` and `border-bottom-left-radius` set their corner. They were reported as unknown properties, and left an empty border side behind.
- A `padding` or `margin` longhand in `@keyframes` no longer animates the other sides to zero.
- `gap`, `overflow`, `border`, `border-width` and `border-color` drop what an earlier declaration or a lower rule set for the parts they cover, so `row-gap`, `overflow-x` or `border-top` no longer outlive a later shorthand.
- `border: none` and `border: hidden` remove the border.
- `border` and the per-side border properties read colors written with spaces, such as `rgb(0 0 255)` and `color-mix()`. A `border` value with a part that does not parse is rejected and reported.
- A padding or margin longhand declares only its own side. `padding-right: 6px` no longer sets the other three sides to zero, in one rule or across rules. A later length replaces an earlier `auto` margin on the sides it sets.
- `ElementStyle::merge` treats `shadow` and `inner_shadow` as the one `box-shadow` value: a style that sets either replaces both. `ElementStyle::sets_box_shadow` reports whether a style sets it.
- `font-family` keeps every named family before the first generic keyword, in order (`StyleFontFamily::name` is the stack joined with `, `), and the generic keyword ends the list as in CSS. A quoted name may hold a comma and a quoted `serif` is a family called serif, not the generic. Before, only the first name was kept, so `font-family: "Inter", "Helvetica Neue", Arial, sans-serif` went from Inter straight to the generic sans.
- Root variables apply to rules declared earlier, including rules in component layers.
- Incomplete blocks, strings and comments report syntax errors so live editors can retain the last valid stylesheet.
- `box-shadow` and `text-shadow` accept every order CSS allows: two to four lengths, the colour before or after them or left out (black), and `inset` on either side. As in CSS, a layer that does not parse, or a negative blur, rejects the whole value.
- A shadow with no colour, or `currentColor`, takes its element's text colour, in `box-shadow`, `text-shadow` and `drop-shadow()`. It is carried as `Shadow::CURRENT_COLOR`. `drop-shadow()` also takes its colour before or after the lengths, and a blur is optional.

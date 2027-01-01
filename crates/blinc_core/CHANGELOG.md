# Changelog

All notable changes to `blinc_core` will be documented in this file.

## [Unreleased]

## [0.7.0] - 2027-01-01

- Breaking: `GlassStyle` and `ParticleSystemData` are `#[non_exhaustive]`, so a later release can add fields without a break. A struct literal does not compile outside `blinc_core`, with or without `..Default::default()`. Use `default()` and assign the fields.

- Focus requests enter a queue for the runtime to apply after layout. Resolved focus updates do not create another request.

### Changed
- `GradientStop::offset` can lie below 0 or above 1 when a struct literal sets it, as a CSS gradient allows. The stop then sits before the start or past the end of the gradient line. `GradientStop::new` still clamps.
- `BlurQuality` levels are all Gaussians of the blur's radius, trading cost for accuracy: `Low` shrinks the content early, `Medium` (the default, used by CSS) and `High` later.

### Added
- `ParticleSystemData::id` names a particle system across frames. The GPU keeps one simulation for each id. A system whose emitter moves keeps its particles. The default is 0. If a frame draws more than one system, give each its own id. Exhaustive struct literals need the new field.
- `BuildScope::keep_until_next` holds a merged build that built no node until the next merge takes its own handlers, and `BuildScope::discard` disposes a merged build the tree took nothing from. `keep` is for a merge that built nodes, as before. A run of merges, a live window resize above all, no longer holds every build until the next fresh tree.
- `DrawContext::bg_aux_len` and `motion_node_ordinal`. Contexts that do not track them return zero.
- `GlassStyle` gains `aberration` and `bevel`, which shape the rim of liquid glass, with builder methods of the same names. Exhaustive struct literals need both fields.
- `DrawContext::begin_uncut_below` and `end_uncut_below` leave the bottoms of the clips in force off what is drawn between them, for content that a renderer moves and cuts itself. Contexts that do not support it return `false`.
- `draw::is_word_separator` says whether CSS `word-spacing` applies after a character.
- `DrawContext::allows_moving_glass` and `push_moving_glass_subtree`, for glass that a renderer moves without painting it again. Contexts that do not support them keep the defaults.
- `DrawContext::tag_background_color` optionally identifies an owning solid fill and reports its baked opacity for retained colour updates. Contexts that do not support it keep the full-paint path.
- `DrawContext::begin_row_clips`, `end_row_clips` and `current_row_clip_aabb`: mark the clips pushed inside content that rows move, and read the clip around that content.
- `DrawContext::current_path_clip`: the path clip pointer a primitive emitted now would carry, zero by default.
- `FrameClock`: one monotonic time per frame. A runner sets it with `begin_frame` (or `begin_frame_at` when it keeps its own time) before it ticks anything, and consumers read `now`, `now_secs`, `delta` and `frame` instead of taking a time of their own. The SDF uniforms carry it to the shaders; the animation integrators still use their own time.
- `system_fonts::LINUX_SANS`: the Linux desktop UI sans families, best first, shared by the text registry and the Linux theme.
- `DrawContext::set_motion_node_ordinal` and `set_moving_groups_dynamic` tell a context which bound node is being painted and whether its shared groups go to the dynamic batch. Both default to doing nothing and return the previous setting to restore.
- `Shadow::CURRENT_COLOR` stands for CSS `currentColor`, and `Shadow::with_current_color` puts a colour in its place.

### Fixed
- `LayerConfig::new` and `LayerConfig::default` have an opacity of 1. It was 0, so a layer built from them drew nothing.
- `TextureData::cache_key` is never given to a second texture. It was the address of the pixel buffer, which a later texture could get.
- Dropping a `BuildScope` disposes the builds it holds, so a closed window's effects and computeds stop.
- Keyed initializers can create nested signals and keyed values without holding the graph or hook locks. Nested reactive values retain the persistent key’s lifetime across fresh builds.

## [0.6.0] - 2026-11-04

### Added
- `owner::BuildScope` is what a runner holds to build its UI under an `Owner`: `begin` a pass, then `finish` it when the build made a fresh tree (the scopes of the builds before it are disposed) or `keep` it when the build was merged into the tree that was there. `Owner::enter` makes a scope current until its guard drops, and `Owner::detached` runs code owned by no scope, for what a widget registers once for a signal that outlives builds.
- `DrawContext::draw_shader(shader, rect, inputs)` draws a flow shader over a rect in the current transform and clip, and `ShaderInputs` holds what it reads besides `uv`: `pointer`, `time` and `corner_radius`. Contexts without a GPU ignore it.
- `FlowShader` and `FlowBuffer`: a flow compiled to WGSL with what a pipeline binds for it (target, scene sampling, whether it reads `time`, dynamic uniform fields, storage buffers). `flow!` builds one at compile time as a constant.

### Changed
- `DrawContext::set_clip_fill_rule` documents path clips as well as polygons when supported by the drawing context.
- `ClipShape::RoundedRect` now carries a `CornerShape` (per-corner superellipse `n`) so clips can follow squircle / scoop / bevel outlines instead of always rounding. Constructors default to the existing `CornerShape::ROUND` so untouched callers behave identically.

### Added
- Optional glass-layer hooks let a panel and compatible native content share one visual group; unsupported contexts retain the existing path.
- Optional deferred image hooks reserve loaded textures or placeholders at native group paint positions.
- Optional deferred SVG hooks reserve collected raster content at native group paint positions while unsupported contexts retain fallback.
- Optional deferred text hooks let native group consumers reserve collected text at its paint position while contexts without a resolver keep collection fallback.
- `DrawContext::push_cross_stream_layer` optionally captures one native layer across background and foreground passes; unsupported contexts return false without pushing.
- `DrawContext::can_promote_composite_layer` lets an open ancestor group retain descendant draws in its batch instead of allowing independent texture promotion.
- `DrawContext::composite_layer_bounds` reports a scratch footprint including paths and group effects; contexts without scratch fall back to primitive-range bounds.
- `DrawContext::bg_batch_is_composite` identifies per-node scratch ownership of primitive ranges and layer indices. Other contexts default to false.
- `DrawContext::bg_batch_is_dynamic` identifies whether recorded primitive ranges and layer indices belong to the separately dispatched motion batch. Contexts without that split default to false.
- `FillRule` (`NonZero`, `EvenOdd`) and `DrawContext::set_clip_fill_rule`, which sets the rule the next polygon `push_clip` uses. The default is nonzero and a context that does not draw polygon clips ignores it.
- `blinc_core::intern` module with process-wide `Arc<str>` pool. `intern(s: &str) -> Arc<str>` deduplicates repeated identifier strings (CSS class names, type names, stable keys). Pool is append-only; only feed bounded sources into it.

## [0.4.0] - 2026-04-05

### Added

#### 3D Mesh Rendering Data Model
- `Vertex` struct extended with `tangent: [f32; 4]` (normal mapping), `joints: [u32; 4]` and `weights: [f32; 4]` (skeletal animation)
- `Vertex` builder: `.with_tangent()`, `.with_joints()`
- `Material` extended: `normal_map`, `normal_scale`, `displacement_map`, `displacement_scale`, `receives_shadows`, `casts_shadows`
- `TextureData` struct for material textures (RGBA pixels + dimensions)
- `AlphaMode` enum: `Opaque`, `Blend`, `Mask`

#### Skeletal Animation
- `Bone` struct: name, parent index, inverse bind matrix
- `Skeleton` struct: bone hierarchy
- `SkinningData` struct: per-frame joint matrices (max 256 joints)
- `MeshData.skin: Option<SkinningData>` for attaching skinning to meshes

#### Flow Shader 3D Extensions
- `FlowTarget::Vertex` — vertex shader for 3D mesh rendering
- `FlowTarget::Material` — material/surface shader with PBR output
- `FlowType::Mat4` — 4x4 matrix type for transforms and projections
- 3D vertex builtins: `vertex_position`, `vertex_normal`, `vertex_tangent`, `vertex_color`, `joints`, `weights`, `vertex_index`, `model_matrix`, `view_proj`
- 3D material builtins: `world_position`, `world_normal`, `world_tangent`, `tangent_handedness`, `camera_position`, `light_direction`, `light_intensity`
- Matrix functions: `Mat4MulVec4`, `Mat4Mul`, `Mat4Inverse`, `Mat4Transpose`, `TransformNormal`, `TranslationMatrix`, `RotationMatrix`, `ScaleMatrix`, `PerspectiveMatrix`, `LookAtMatrix`, `SampleTexture`
- 3D output targets: `Position`, `WorldNormalOut`, `WorldPositionOut`, `Albedo`, `Metallic`, `Roughness`, `Emissive`, `SurfaceNormal`, `AlphaOut`

#### Exports
- All mesh/material/skeleton types exported from `blinc_core`: `Vertex`, `MeshData`, `Material`, `TextureData`, `AlphaMode`, `Bone`, `Skeleton`, `SkinningData`

#### Media Types
- `draw_rgba_pixels()` on DrawContext for video/camera frame rendering
- `draw_mesh_data()` on DrawContext for 3D mesh rendering

## [0.1.15] - 2026-03-22

### Added
- Native bridge API: `native_call()`, `native_register()`, `native_stream()`
- `PlatformAdapter` trait for cross-platform native bridge transport

## [0.1.1] - Initial Release

- Initial public release with DrawContext, layer system, and reactive primitives

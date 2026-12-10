//! Glass that a binding moves: kept in the cached dynamic batch, moved there, and drawn over the
//! cached page, which it samples.
use super::{CanvasOverlay, RenderContext, RenderTree};
use blinc_layout::motion::SharedAnimatedValue;
use slotmap::Key as _;

impl RenderContext {
    /// Whether the cached dynamic batch holds glass that moves in it.
    pub(super) fn cached_has_moving_glass(&self) -> bool {
        self.cached_dynamic_batch
            .as_ref()
            .is_some_and(|batch| batch.has_moving_glass())
    }

    /// Draw the static foreground into the static layer once, instead of over it each frame,
    /// when moving glass is all that comes between them: nothing the foreground holds is under
    /// that glass, so neither has to be drawn after the other.
    pub(super) fn bake_static_foreground(
        &mut self,
        static_view: &wgpu::TextureView,
        canvases: [&CanvasOverlay; 2],
    ) {
        let alone = self
            .cached_dynamic_batch
            .as_ref()
            .is_some_and(|batch| batch.draws_only_moving_glass())
            && canvases.into_iter().all(draws_nothing)
            && self.css_composited_textures.is_empty()
            && self.motion_subtree_textures.is_empty()
            && self
                .cached_motion_subtree_text_prims
                .as_ref()
                .is_none_or(|text| text.is_empty())
            && self
                .cached_motion_subtree_svgs
                .as_ref()
                .is_none_or(Vec::is_empty)
            && self
                .cached_motion_subtree_images
                .as_ref()
                .is_none_or(Vec::is_empty);
        if alone {
            self.render_foreground_overlay(static_view, &[]);
            self.static_foreground_baked = true;
        }
    }

    /// The cached page under the dynamic batch, which glass that moves in it samples.
    pub(super) fn moving_glass_backdrop(&self) -> Option<wgpu::TextureView> {
        self.cached_has_moving_glass()
            .then(|| self.renderer.static_layer_view().cloned())
            .flatten()
    }

    /// Move the moving glass of the cached batch to where its bindings put it. `None` when the
    /// batch holds none. False, which asks for a paint, when a binding changed anything else.
    pub(super) fn move_cached_glass(&mut self, tree: &RenderTree, scale: f32) -> Option<bool> {
        let batch = self
            .cached_dynamic_batch
            .as_mut()
            .filter(|batch| batch.has_moving_glass())?;
        if tree.scroll_rows_moved() || tree.has_visual_rows() {
            return Some(false);
        }
        let bindings = tree.motion_bindings_map();
        let mut active = false;
        for (node, painted) in tree.composite_bindings_mut().iter_mut() {
            let Some(binding) = bindings.get(node) else {
                continue;
            };
            active |= binding.is_any_animating();
            let read = |value: &Option<SharedAnimatedValue>| {
                value.as_ref().and_then(|v| v.lock().ok().map(|v| v.get()))
            };
            let differs = |a: f32, b: f32| (a - b).abs() > f32::EPSILON;
            let both = read(&binding.scale).unwrap_or(1.0);
            let scaled =
                (binding.scale.is_some() || binding.scale_x.is_some() || binding.scale_y.is_some())
                    && (differs(
                        read(&binding.scale_x).unwrap_or(1.0) * both,
                        painted.last_scale.0,
                    ) || differs(
                        read(&binding.scale_y).unwrap_or(1.0) * both,
                        painted.last_scale.1,
                    ));
            let turned = binding
                .get_rotation()
                .is_some_and(|degrees| differs(degrees.to_radians(), painted.last_rotation_rad));
            let faded = read(&binding.opacity)
                .is_some_and(|opacity| differs(opacity, painted.last_opacity));
            if scaled || turned || faded {
                return Some(false);
            }
            let at = tree.property_row_translation(*node).unwrap_or_else(|| {
                (
                    read(&binding.translate_x).unwrap_or(0.0),
                    read(&binding.translate_y).unwrap_or(0.0),
                )
            });
            let (dx, dy) = (
                at.0 - painted.last_translate.0,
                at.1 - painted.last_translate.1,
            );
            if differs(dx, 0.0) || differs(dy, 0.0) {
                if !batch.move_glass(node.data().as_ffi(), dx * scale, dy * scale) {
                    return Some(false);
                }
                painted.last_translate = at;
                active = true;
            }
        }
        self.last_binding_damage_rects.clear();
        tree.set_visible_anim_active(active);
        Some(true)
    }
}

fn draws_nothing(canvases: &CanvasOverlay) -> bool {
    canvases.ordered_batches.is_empty()
        && canvases.foreground_batches.is_empty()
        && canvases.primitives.is_empty()
        && canvases.foreground_primitives.is_empty()
        && canvases.dynamic_images.is_empty()
        && canvases.meshes.is_empty()
        && canvases.gpu_passes.is_empty()
        && canvases.viewports_3d.is_empty()
        && canvases.particle_viewports.is_empty()
}

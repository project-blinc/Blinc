//! Moving the glass of a retained batch without painting it again.
use super::{LayerCommand, LayerCommandEntry, PrimitiveBatch};
use crate::paint::GroupGlass;
use blinc_core::LayerId;

impl PrimitiveBatch {
    pub(crate) fn add_moving_glass(&mut self, node: u64, layer: LayerId) {
        self.cross_stream_groups.moving_glass.push((node, layer));
    }

    /// Whether the batch holds glass that [`Self::move_glass`] may move. Such glass samples the
    /// frame under the batch, not the backdrop the frame's other glass samples.
    pub fn has_moving_glass(&self) -> bool {
        !self.cross_stream_groups.moving_glass.is_empty()
    }

    /// Whether all the batch draws is glass that [`Self::move_glass`] may move.
    pub fn draws_only_moving_glass(&self) -> bool {
        let moving = &self.cross_stream_groups.moving_glass;
        let only_glass = |commands: &[LayerCommandEntry]| {
            // Whether each open group is a moving glass's.
            let mut open = Vec::new();
            commands.iter().all(|entry| match &entry.command {
                LayerCommand::Push { config } => {
                    open.push(moving.iter().any(|(_, layer)| config.id == Some(*layer)));
                    true
                }
                LayerCommand::Pop => open.pop().is_some(),
                LayerCommand::Glass(_) => open.last() == Some(&true),
                _ => false,
            })
        };
        self.has_moving_glass()
            && self.primitives.is_empty()
            && self.foreground_primitives.is_empty()
            && self.glass_primitives.is_empty()
            && self.nested_glass_primitives.is_empty()
            && self.glyphs.is_empty()
            && self.paths.vertices.is_empty()
            && self.foreground_paths.vertices.is_empty()
            && self.viewports_3d.is_empty()
            && self.particle_viewports.is_empty()
            && self.dynamic_images.is_empty()
            && self.foreground_dynamic_images.is_empty()
            && only_glass(&self.layer_commands)
            && only_glass(&self.foreground_layer_commands)
    }

    /// Move the glass of `node` by `(dx, dy)` pixels, in a batch whose streams are resolved. The
    /// clips around it stay. False, with the batch unchanged, when only a paint can show the
    /// move: `node` has no moving glass here, its group holds something besides glass, or the
    /// glass leaves the frame.
    pub fn move_glass(&mut self, node: u64, dx: f32, dy: f32) -> bool {
        let Some(&(_, layer)) = self
            .cross_stream_groups
            .moving_glass
            .iter()
            .find(|(moving, _)| *moving == node)
        else {
            return false;
        };
        for commands in [
            &mut self.layer_commands,
            &mut self.foreground_layer_commands,
        ] {
            let push = commands.iter().position(|entry| {
                matches!(&entry.command, LayerCommand::Push { config } if config.id == Some(layer))
            });
            if let Some(push) = push {
                return move_group(&mut commands[push..], dx, dy);
            }
        }
        false
    }
}

/// Move the glass of the group whose push starts `commands`.
fn move_group(commands: &mut [LayerCommandEntry], dx: f32, dy: f32) -> bool {
    let mut moved = Vec::new();
    for (at, entry) in commands.iter().enumerate().skip(1) {
        match &entry.command {
            LayerCommand::Glass(glass) => {
                let mut primitive = glass.primitive;
                primitive.bounds[0] += dx;
                primitive.bounds[1] += dy;
                let Some(placed) = GroupGlass::placed(
                    primitive,
                    glass.nested,
                    glass.paint.clone(),
                    glass.frame_size,
                ) else {
                    return false;
                };
                moved.push((at, placed));
            }
            // A primitive or path painted inside the group would stay where it is.
            LayerCommand::Pop if drawn(entry) == drawn(&commands[0]) => break,
            _ => return false,
        }
    }
    if moved.is_empty() {
        return false;
    }
    for (at, placed) in moved {
        if let LayerCommand::Glass(glass) = &mut commands[at].command {
            **glass = placed;
        }
    }
    true
}

/// How much had been painted when `entry` was recorded.
fn drawn(entry: &LayerCommandEntry) -> [usize; 4] {
    [
        entry.primitive_index,
        entry.foreground_primitive_index,
        entry.path_vertex_index,
        entry.foreground_path_vertex_index,
    ]
}

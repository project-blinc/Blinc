//! Rows for visual (`animate_bounds`) animations: a node that moves has a row for its offset, and
//! a node that changes height also resizes its own box and cuts what is under it at its edge.
//!
//! Nothing above a visual node scales or turns, and visual offsets are vertical, so a clip keeps
//! its sides and only its top and bottom can move.

use blinc_gpu::GpuPrimitive;
use blinc_gpu::node_table::NodeRow;
use blinc_layout::renderer::{UNCUT, VisualRow};

use super::{Follow, NodeRows, Slot, same_clip};

/// What a slot of a visual animation was painted with.
#[derive(Clone, Copy, Debug)]
pub(super) struct VisualSlot {
    pub(super) painted: VisualRow,
    /// Where the clip of a node that changes height ended below, in device pixels.
    pub(super) edge: Option<f32>,
    /// The radius of the bottom corners of that clip.
    pub(super) radius: f32,
    /// The radius of the bottom corners of the clip in force above the node.
    pub(super) ambient_radius: f32,
    /// Whether the slot is the node's own box, which the change of height resizes.
    pub(super) is_box: bool,
}

/// Clip edges closer than this are one edge.
const SAME_EDGE: f32 = 0.5;

/// Whether `clip` covers all of `ambient`, the clip in force at some point, or both are none.
fn holds(clip: [f32; 4], ambient: Option<[f32; 4]>) -> bool {
    let Some([x, y, w, h]) = ambient else {
        return same_clip(clip, None);
    };
    let [cx, cy, cw, ch] = clip;
    cx <= x + SAME_EDGE
        && cy <= y + SAME_EDGE
        && cx + cw >= x + w - SAME_EDGE
        && cy + ch >= y + h - SAME_EDGE
}

impl Slot {
    pub(super) fn is_box(&self) -> bool {
        self.visual.is_some_and(|v| v.is_box)
    }

    /// Whether the rows of this slot can move it vertically over time.
    fn translates(&self) -> bool {
        self.visual
            .is_none_or(|v| !v.painted.resizes && !v.painted.still)
    }
}

impl NodeRows {
    /// Whether a node of a visual animation is at or above `slot`.
    pub(super) fn chain_has_visual(&self, slot: u32) -> bool {
        self.chain(slot)
            .any(|s| self.slots[s as usize].visual.is_some())
    }

    /// `slot` and each slot above it.
    fn chain(&self, slot: u32) -> impl Iterator<Item = u32> + '_ {
        std::iter::successors(Some(slot), |s| self.slots[*s as usize].parent)
    }

    /// [`clip_from`](Self::clip_from) where visual nodes are in the chain. Their clips are cut at
    /// their moving edges by the rows, so what matters is which node introduced the top of the
    /// clip: it moves with that node and those above it.
    pub(super) fn visual_clip_from(&self, slot: u32, prim: &GpuPrimitive) -> Result<Follow, ()> {
        // A rect that holds the clip in force above every row was in force there too.
        if prim.type_info[2] == 0 || self.holds_top_ambient(slot, prim.clip_bounds) {
            return Ok(Follow::Stays);
        }
        let [_, top, _, height] = prim.clip_bounds;
        for (depth, s) in self.chain(slot).enumerate() {
            let node = &self.slots[s as usize];
            if node.visual.is_none() {
                // A node moved some other way under a visual one may not cut its content
                // tighter than what was in force when it began.
                if !holds(prim.clip_bounds, node.ambient_clip) {
                    return Err(());
                }
            } else if node
                .ambient_clip
                .is_none_or(|[_, y, _, _]| top - y > SAME_EDGE)
            {
                if !self.bottom_follows(s, top + height) {
                    return Err(());
                }
                return Ok(Follow::Moves(depth as u32));
            }
        }
        Ok(Follow::Stays)
    }

    /// Whether a clip ending at `bottom` may move with the rows from `from` up: one that ends
    /// where a clip in force above a moving row ends must stay there instead. Where nothing cuts
    /// it short, the rows cut it at the moving edges.
    fn bottom_follows(&self, from: u32, bottom: f32) -> bool {
        bottom >= UNCUT * 0.5
            || !self
                .chain(from)
                .map(|s| &self.slots[s as usize])
                .filter(|slot| slot.translates())
                .any(|slot| {
                    slot.ambient_clip
                        .is_some_and(|[_, y, _, h]| (y + h - bottom).abs() < SAME_EDGE)
                })
    }

    /// `clip`, the one rows moved from `row`, kept past a bottom edge that `stays`, the clip drawn
    /// beside it, cuts at too, so that the edge is softened once.
    pub(super) fn once(&self, row: u32, clip: [f32; 4], stays: Option<[f32; 4]>) -> [f32; 4] {
        let [x, y, w, h] = clip;
        match stays {
            Some([_, top, _, height])
                if self.chain_has_visual(row / 2) && (y + h - (top + height)).abs() < SAME_EDGE =>
            {
                [x, y, w, h + 2.0]
            }
            _ => clip,
        }
    }

    /// Say, on each row, where what is under it is cut and how much its own box grows. `grows`
    /// holds the height change now of each slot's node, from layout.
    pub(super) fn set_extents(&self, rows: &mut [NodeRow], grows: &[f32], dpi: f32) {
        if self.slots.iter().all(|s| s.visual.is_none()) {
            return;
        }
        for (index, slot) in self.slots.iter().enumerate() {
            // The clips above the topmost node of a visual animation, which the paint left the
            // bottom edges off, cut at those edges still.
            let outer = self
                .chain(index as u32)
                .last()
                .map(|top| &self.slots[top as usize])
                .and_then(|top| {
                    let [_, y, _, h] = top.ambient_clip?;
                    Some((y + h, top.visual?.ambient_radius))
                })
                .filter(|(bottom, _)| *bottom < UNCUT * 0.5);
            // A node's own edge does not cut its own box.
            let start = if slot.is_box() {
                slot.parent
            } else {
                Some(index as u32)
            };
            // The highest edge cutting what is under the node, and the highest any rounded edge
            // reaches with its corners.
            let (bottom, reach) = start
                .into_iter()
                .flat_map(|start| self.chain(start))
                .filter_map(|s| {
                    let visual = self.slots[s as usize].visual?;
                    let edge = visual.edge?;
                    let moved: f32 = self.chain(s).map(|a| rows[a as usize * 2].motion[1]).sum();
                    let grown = (grows[s as usize] - visual.painted.grow) * dpi;
                    Some((edge + grown + moved, visual.radius))
                })
                .chain(outer)
                .fold(
                    (f32::INFINITY, f32::INFINITY),
                    |(bottom, reach), (edge, radius)| (bottom.min(edge), reach.min(edge - radius)),
                );
            let rounded = reach < bottom;
            let bottom = (bottom < f32::INFINITY).then_some(bottom);
            let grow = slot
                .visual
                .filter(|v| v.is_box)
                .map_or(0.0, |v| (grows[index] - v.painted.grow) * dpi);
            rows[index * 2] = rows[index * 2].with_extent(bottom, rounded, grow);
            rows[index * 2 + 1] = rows[index * 2 + 1].with_extent(bottom, rounded, 0.0);
        }
    }
}

//! Where a pass's primitives sit in the primitive buffer, and which of them the buffer already holds.
//!
//! Within a frame each pass takes the next free span of the buffer, so a frame made of the same
//! passes as the one before lays its spans out the same way. [`PrimitiveStage::place`] compares
//! the primitives of a pass with a copy of what the buffer holds in its span and returns only the
//! byte ranges that differ. A frame that moves its primitives with node rows and changes none of
//! them writes nothing.
//!
//! The copy starts as zeros, which is what a new buffer holds. It covers the first
//! [`TRACKED_PRIMITIVES`] primitives of the buffer, and a span past that is always written.
//! Every write to the buffer must go through here or through [`PrimitiveStage::overwrite`], or
//! the copy stops matching the buffer.

use std::ops::Range;

/// Primitives of the buffer the copy covers.
const TRACKED_PRIMITIVES: usize = 4096;
/// Unchanged primitives between two changed ones that are written along with them, so a run of
/// edits is one write.
const MERGE_GAP: usize = 8;

/// Where a pass's primitives go and what to write for them.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Placement {
    /// Index of the pass's first primitive in the buffer.
    pub base: usize,
    /// Byte ranges of the pass's primitives to write, each at `base * stride + range.start`.
    pub writes: Vec<Range<usize>>,
}

pub(super) struct PrimitiveStage {
    /// Bytes in one primitive.
    stride: usize,
    /// Primitives the buffer holds.
    capacity: usize,
    /// What the buffer holds from byte 0, as of the writes placed so far. Shorter than the
    /// tracked span until a write reaches that far; the rest is zeros.
    held: Vec<u8>,
    /// Index of the first free primitive of the frame.
    next: usize,
    in_frame: bool,
    /// Bytes [`Self::place`] has returned to write.
    written: u64,
}

impl PrimitiveStage {
    pub(super) fn new(stride: usize, capacity: usize) -> Self {
        Self {
            stride,
            capacity,
            held: Vec::new(),
            next: 0,
            in_frame: false,
            written: 0,
        }
    }

    /// The frame's passes take spans from the start of the buffer.
    pub(super) fn begin_frame(&mut self) {
        self.next = 0;
        self.in_frame = true;
    }

    pub(super) fn end_frame(&mut self) {
        self.in_frame = false;
    }

    #[cfg(test)]
    pub(super) fn written(&self) -> u64 {
        self.written
    }

    fn tracked_bytes(&self) -> usize {
        TRACKED_PRIMITIVES.min(self.capacity) * self.stride
    }

    /// Records `bytes` as written at `at` in the buffer, for a write made outside [`Self::place`].
    pub(super) fn overwrite(&mut self, at: usize, bytes: &[u8]) {
        let end = (at + bytes.len()).min(self.tracked_bytes());
        if at >= end {
            return;
        }
        if self.held.len() < end {
            self.held.resize(end, 0);
        }
        self.held[at..end].copy_from_slice(&bytes[..end - at]);
    }

    /// The span for a pass whose primitives are `bytes`, and the parts of it to write. Outside a
    /// frame every pass takes the start of the buffer, as there is nothing to say a later pass
    /// leaves an earlier one's span alone. A pass that does not fit after the others takes the
    /// start of the buffer again, which the order of the frame's passes allows.
    pub(super) fn place(&mut self, bytes: &[u8]) -> Placement {
        let count = bytes.len() / self.stride;
        if !self.in_frame || self.next + count > self.capacity {
            self.next = 0;
        }
        let base = self.next;
        self.next += count;

        let first = base * self.stride;
        let covered = (first + bytes.len())
            .min(self.tracked_bytes())
            .saturating_sub(first);
        if covered > 0 && self.held.len() < first + covered {
            self.held.resize(first + covered, 0);
        }
        let mut writes: Vec<Range<usize>> = Vec::new();
        for element in 0..count {
            let range = element * self.stride..(element + 1) * self.stride;
            // A primitive past the copy is written whole.
            let held = range.end <= covered
                && self.held[first + range.start..first + range.end] == bytes[range.clone()];
            if !held {
                match writes.last_mut() {
                    Some(last) if range.start <= last.end + MERGE_GAP * self.stride => {
                        last.end = range.end;
                    }
                    _ => writes.push(range),
                }
            }
        }
        if covered > 0 {
            self.held[first..first + covered].copy_from_slice(&bytes[..covered]);
        }
        self.written += writes.iter().map(|w| w.len() as u64).sum::<u64>();
        Placement { base, writes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRIDE: usize = 8;

    fn pass(values: &[u8]) -> Vec<u8> {
        values.iter().flat_map(|v| [*v; STRIDE]).collect()
    }

    fn stage() -> PrimitiveStage {
        PrimitiveStage::new(STRIDE, 64)
    }

    /// Plays `placement` onto `buffer` as the GPU would see it.
    fn apply(buffer: &mut [u8], placement: &Placement, bytes: &[u8]) {
        for range in &placement.writes {
            let at = placement.base * STRIDE + range.start;
            buffer[at..at + range.len()].copy_from_slice(&bytes[range.clone()]);
        }
    }

    #[test]
    fn the_passes_of_a_frame_take_one_span_after_another() {
        let mut s = stage();
        s.begin_frame();
        assert_eq!(s.place(&pass(&[1, 2, 3])).base, 0);
        assert_eq!(s.place(&pass(&[4, 5])).base, 3);
        assert_eq!(s.place(&pass(&[6])).base, 5);
        s.end_frame();
        s.begin_frame();
        assert_eq!(s.place(&pass(&[1, 2, 3])).base, 0, "a frame starts again");
    }

    #[test]
    fn a_pass_the_buffer_holds_is_not_written() {
        let mut s = stage();
        let (a, b) = (pass(&[1, 2, 3]), pass(&[7, 8]));
        s.begin_frame();
        assert_eq!(s.place(&a).writes, vec![0..3 * STRIDE]);
        assert_eq!(s.place(&b).writes, vec![0..2 * STRIDE]);
        s.end_frame();
        s.begin_frame();
        assert!(s.place(&a).writes.is_empty());
        assert!(s.place(&b).writes.is_empty());
    }

    #[test]
    fn only_the_changed_primitives_are_written() {
        let mut s = stage();
        s.begin_frame();
        s.place(&pass(&[1, 2, 3, 4, 5]));
        s.end_frame();
        s.begin_frame();
        let changed = pass(&[1, 2, 9, 4, 5]);
        let placement = s.place(&changed);
        assert_eq!(placement.writes, vec![2 * STRIDE..3 * STRIDE]);
    }

    #[test]
    fn nearby_changes_are_one_write_and_far_ones_are_two() {
        let mut s = stage();
        let base: Vec<u8> = (1..=40).collect();
        s.begin_frame();
        s.place(&pass(&base));
        s.end_frame();
        s.begin_frame();
        let mut next = base.clone();
        next[2] = 100;
        next[5] = 101;
        next[35] = 102;
        let placement = s.place(&pass(&next));
        assert_eq!(
            placement.writes,
            vec![2 * STRIDE..6 * STRIDE, 35 * STRIDE..36 * STRIDE]
        );
    }

    #[test]
    fn a_new_buffer_holds_zeros() {
        let mut s = stage();
        s.begin_frame();
        let placement = s.place(&pass(&[0, 0, 5]));
        assert_eq!(placement.writes, vec![2 * STRIDE..3 * STRIDE]);
    }

    /// The buffer, played forward from every placement, holds each pass's bytes at its base, over
    /// frames that keep some passes and change or drop others.
    #[test]
    fn the_buffer_matches_every_pass_over_changing_frames() {
        let mut s = stage();
        let mut buffer = vec![0u8; 64 * STRIDE];
        let frames: Vec<Vec<Vec<u8>>> = vec![
            vec![pass(&[1, 2, 3, 4]), pass(&[9, 9])],
            vec![pass(&[1, 2, 3, 4]), pass(&[9, 9])],
            vec![pass(&[1, 2, 7, 4]), pass(&[9, 9]), pass(&[5])],
            vec![pass(&[9, 9]), pass(&[1, 2, 7, 4])],
            vec![pass(&[1, 2, 7, 4, 4, 4, 4, 4]), pass(&[9])],
            vec![],
            vec![pass(&[3, 3, 3])],
        ];
        for passes in frames {
            s.begin_frame();
            for bytes in &passes {
                let placement = s.place(bytes);
                apply(&mut buffer, &placement, bytes);
                let at = placement.base * STRIDE;
                assert_eq!(&buffer[at..at + bytes.len()], bytes.as_slice());
            }
            s.end_frame();
        }
    }

    #[test]
    fn a_pass_that_does_not_fit_takes_the_start() {
        let mut s = PrimitiveStage::new(STRIDE, 10);
        s.begin_frame();
        assert_eq!(s.place(&pass(&[1; 6])).base, 0);
        assert_eq!(s.place(&pass(&[2; 6])).base, 0);
        assert_eq!(s.place(&pass(&[3; 3])).base, 6);
    }

    #[test]
    fn outside_a_frame_every_pass_takes_the_start() {
        let mut s = stage();
        assert_eq!(s.place(&pass(&[1, 2])).base, 0);
        assert_eq!(s.place(&pass(&[3])).base, 0);
        // The second pass overwrote the first primitive of the first pass's span.
        assert_eq!(s.place(&pass(&[1, 2])).writes, vec![0..STRIDE]);
    }

    #[test]
    fn a_span_past_the_copy_is_always_written() {
        let mut s = PrimitiveStage::new(STRIDE, TRACKED_PRIMITIVES + 10);
        s.begin_frame();
        s.place(&pass(&vec![1; TRACKED_PRIMITIVES - 2]));
        let tail = pass(&[2, 2, 2, 2]);
        let placement = s.place(&tail);
        // Two of its primitives are inside the copy and zeros there, two are past it.
        assert_eq!(placement.writes, vec![0..4 * STRIDE]);
        s.end_frame();
        s.begin_frame();
        s.place(&pass(&vec![1; TRACKED_PRIMITIVES - 2]));
        assert_eq!(s.place(&tail).writes, vec![2 * STRIDE..4 * STRIDE]);
    }

    #[test]
    fn a_write_made_outside_is_recorded() {
        let mut s = stage();
        s.begin_frame();
        s.place(&pass(&[1, 2, 3]));
        s.overwrite(STRIDE, &pass(&[8]));
        s.end_frame();
        s.begin_frame();
        assert_eq!(
            s.place(&pass(&[1, 2, 3])).writes,
            vec![STRIDE..2 * STRIDE],
            "the primitive the outside write replaced is written again"
        );
    }
}

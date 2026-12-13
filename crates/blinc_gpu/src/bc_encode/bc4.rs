//! One BC4 plane: eight bytes for the sixteen values of a 4x4 block.
//!
//! BC3's alpha and each half of a BC5 block are the same thing. A plane holds two 8-bit
//! endpoints and a 3-bit index per value. With `a0 > a1` the eight palette values are the
//! endpoints and six steps between them. Otherwise they are the endpoints, four steps, and an
//! explicit 0 and 255.

/// The eight values the endpoints can reproduce, rounded to nearest.
pub(super) fn palette(a0: u8, a1: u8) -> [u8; 8] {
    let (f0, f1) = (u32::from(a0), u32::from(a1));
    let mut p = [a0, a1, 0, 0, 0, 0, 0, 0];
    if a0 > a1 {
        for k in 1..=6u32 {
            p[1 + k as usize] = (((7 - k) * f0 + k * f1 + 3) / 7) as u8;
        }
    } else {
        for k in 1..=4u32 {
            p[1 + k as usize] = (((5 - k) * f0 + k * f1 + 2) / 5) as u8;
        }
        p[6] = 0;
        p[7] = 255;
    }
    p
}

/// Index of the palette entry nearest `v`; the lowest index on a tie.
fn nearest(palette: &[u8; 8], v: u8) -> u8 {
    let mut best = 0u8;
    let mut best_err = u8::abs_diff(palette[0], v);
    for (i, &c) in palette.iter().enumerate().skip(1) {
        let err = u8::abs_diff(c, v);
        if err < best_err {
            best = i as u8;
            best_err = err;
        }
    }
    best
}

/// A choice of endpoints with the indices it gives and the squared error of the result.
#[derive(Clone, Copy)]
struct Fit {
    a0: u8,
    a1: u8,
    /// Sixteen 3-bit indices, the first value in the lowest bits.
    bits: u64,
    err: u32,
}

/// The best indices for the endpoints.
fn fit(a0: u8, a1: u8, src: &[u8; 16]) -> Fit {
    let pal = palette(a0, a1);
    let mut bits = 0u64;
    let mut err = 0u32;
    for (p, &v) in src.iter().enumerate() {
        let i = nearest(&pal, v);
        bits |= u64::from(i) << (3 * p);
        let d = u32::from(u8::abs_diff(pal[usize::from(i)], v));
        err += d * d;
    }
    Fit { a0, a1, bits, err }
}

/// The weights of the two endpoints in palette entry `i`, in units of `1 / div`. An entry that
/// does not depend on the endpoints, the explicit 0 and 255, has none.
fn weights(i: u32, eight_step: bool) -> Option<(f32, f32, f32)> {
    match (i, eight_step) {
        (0, true) => Some((7.0, 0.0, 7.0)),
        (1, true) => Some((0.0, 7.0, 7.0)),
        (0, false) => Some((5.0, 0.0, 5.0)),
        (1, false) => Some((0.0, 5.0, 5.0)),
        (i, true) => Some(((8 - i) as f32, (i - 1) as f32, 7.0)),
        (i, false) if i < 6 => Some(((6 - i) as f32, (i - 1) as f32, 5.0)),
        _ => None,
    }
}

/// The endpoints that best reproduce the values with the indices of `from`, by least squares,
/// rounded and kept in the same palette form. `None` when the indices fix no endpoints, or
/// the form would change.
fn refined(from: &Fit, src: &[u8; 16]) -> Option<Fit> {
    let eight_step = from.a0 > from.a1;
    let (mut aa, mut ab, mut bb, mut ra, mut rb) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for (p, &v) in src.iter().enumerate() {
        let i = ((from.bits >> (3 * p)) & 7) as u32;
        let Some((wa, wb, div)) = weights(i, eight_step) else {
            continue;
        };
        let (wa, wb, v) = (wa / div, wb / div, f32::from(v));
        aa += wa * wa;
        ab += wa * wb;
        bb += wb * wb;
        ra += wa * v;
        rb += wb * v;
    }
    let det = aa * bb - ab * ab;
    if det < 1e-3 {
        return None;
    }
    let x0 = (bb * ra - ab * rb) / det;
    let x1 = (aa * rb - ab * ra) / det;
    let (a0, a1) = (
        x0.round().clamp(0.0, 255.0) as u8,
        x1.round().clamp(0.0, 255.0) as u8,
    );
    if (a0 > a1) != eight_step {
        return None;
    }
    Some(fit(a0, a1, src))
}

/// Improve a fit by a few rounds of least squares on its endpoints.
fn improved(mut best: Fit, src: &[u8; 16]) -> Fit {
    for _ in 0..3 {
        match refined(&best, src) {
            Some(next) if next.err < best.err => best = next,
            _ => break,
        }
    }
    best
}

/// The eight bytes of the block that reproduces `src` best: the endpoints with the least error
/// of the two palette forms, then the nearest palette entry for every value.
pub(super) fn encode_block(src: &[u8; 16]) -> [u8; 8] {
    let (lo, hi) = src
        .iter()
        .fold((255u8, 0u8), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    let mut best = if hi > lo {
        improved(fit(hi, lo, src), src)
    } else {
        fit(lo, lo, src)
    };
    // The explicit 0 and 255 of the six-step form are worth having when the block holds them.
    if best.err > 0 && (lo == 0 || hi == 255) {
        let (mut inner_lo, mut inner_hi) = (255u8, 0u8);
        for &v in src.iter().filter(|&&v| v != 0 && v != 255) {
            inner_lo = inner_lo.min(v);
            inner_hi = inner_hi.max(v);
        }
        let (a0, a1) = if inner_lo > inner_hi {
            (0, 0)
        } else {
            (inner_lo, inner_hi)
        };
        let alt = improved(fit(a0, a1, src), src);
        if alt.err < best.err {
            best = alt;
        }
    }
    let mut out = [0u8; 8];
    out[0] = best.a0;
    out[1] = best.a1;
    // Six bytes hold the indices, least significant first.
    out[2..].copy_from_slice(&best.bits.to_le_bytes()[..6]);
    out
}

#[cfg(test)]
mod tests {
    use super::{encode_block, palette};

    fn indices(block: &[u8; 8]) -> [u8; 16] {
        let bits = block[2..]
            .iter()
            .enumerate()
            .fold(0u64, |acc, (i, &b)| acc | u64::from(b) << (8 * i));
        std::array::from_fn(|p| ((bits >> (3 * p)) & 7) as u8)
    }

    fn decoded(block: &[u8; 8]) -> [u8; 16] {
        let pal = palette(block[0], block[1]);
        indices(block).map(|i| pal[usize::from(i)])
    }

    fn error(block: &[u8; 8], src: &[u8; 16]) -> u32 {
        decoded(block)
            .iter()
            .zip(src)
            .map(|(&a, &b)| u32::from(a.abs_diff(b)).pow(2))
            .sum()
    }

    /// Blocks from a fixed generator: noise, ramps, edges and runs of 0 and 255.
    fn blocks() -> Vec<[u8; 16]> {
        let mut state = 0x9e37_79b9u32;
        let mut next = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        let mut out = Vec::new();
        for n in 0..400u32 {
            let kind = n % 5;
            let (base, spread) = (next(), next() / 4);
            out.push(std::array::from_fn(|p| match kind {
                0 => next(),
                1 => (u32::from(base) + p as u32 * u32::from(spread) / 16).min(255) as u8,
                2 => {
                    if p % 4 < 2 {
                        base
                    } else {
                        base.saturating_add(spread)
                    }
                }
                3 => [0, 255, base][(next() % 3) as usize],
                _ => [0, base, 255, 255][(next() % 4) as usize],
            }));
        }
        out
    }

    #[test]
    fn every_value_takes_the_nearest_palette_entry() {
        for src in blocks() {
            let block = encode_block(&src);
            let pal = palette(block[0], block[1]);
            for (p, &idx) in indices(&block).iter().enumerate() {
                let best = pal.iter().map(|c| c.abs_diff(src[p])).min().unwrap();
                assert_eq!(pal[usize::from(idx)].abs_diff(src[p]), best, "{src:?}");
            }
        }
    }

    /// The block is never worse than the plain fit of the lowest and highest value.
    #[test]
    fn the_block_is_never_worse_than_the_minimum_and_maximum() {
        for src in blocks() {
            let (lo, hi) = (*src.iter().min().unwrap(), *src.iter().max().unwrap());
            let plain = if hi > lo {
                super::fit(hi, lo, &src).err
            } else {
                0
            };
            assert!(error(&encode_block(&src), &src) <= plain, "{src:?}");
        }
    }

    #[test]
    fn a_flat_block_is_exact() {
        for v in [0u8, 1, 90, 254, 255] {
            let block = encode_block(&[v; 16]);
            assert_eq!(decoded(&block), [v; 16], "{v}");
        }
    }

    /// A block of only 0 and 255 is exact, which the six-step form allows.
    #[test]
    fn a_block_of_only_black_and_white_is_exact() {
        let src: [u8; 16] = std::array::from_fn(|p| if p % 3 == 0 { 255 } else { 0 });
        assert_eq!(decoded(&encode_block(&src)), src);
    }

    /// With four distinct values among 0 and 255 the six-step form reproduces them where the
    /// eight-step form cannot.
    #[test]
    fn the_six_step_form_is_used_when_it_is_better() {
        let src: [u8; 16] = std::array::from_fn(|p| [0, 100, 150, 255][p % 4]);
        let block = encode_block(&src);
        assert!(block[0] <= block[1], "{block:?}");
        assert!(error(&block, &src) <= 4 * 4, "{block:?}");
    }

    /// A ramp of eight evenly spaced values lands on the palette exactly.
    #[test]
    fn an_even_ramp_is_exact() {
        let src: [u8; 16] = std::array::from_fn(|p| 20 + (p as u8 / 2) * 25);
        assert_eq!(decoded(&encode_block(&src)), src);
    }
}

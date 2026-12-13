//! One BC1 colour block: eight bytes for the sixteen colours of a 4x4 block.
//!
//! A block holds two 5:6:5 endpoint colours and a 2-bit index per colour. With `c0 > c1` the
//! four palette colours are the endpoints and the two thirds between them. This encoder always
//! writes that form, so the block has no transparent entry, and BC3 can use it for its colour
//! half.

type Rgb = [u8; 3];

/// A 5:6:5 colour as eight bits a channel, by repeating the high bits, as the decoder does.
fn expand(c: u16) -> [i32; 3] {
    let (r, g, b) = (
        i32::from(c >> 11) & 31,
        i32::from(c >> 5) & 63,
        i32::from(c) & 31,
    );
    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

/// The nearest 5:6:5 colour to the channel values.
fn quantize(c: [f32; 3]) -> u16 {
    let level = |v: f32, top: f32| (v.clamp(0.0, 255.0) * top / 255.0).round() as u16;
    level(c[0], 31.0) << 11 | level(c[1], 63.0) << 5 | level(c[2], 31.0)
}

/// The four colours the endpoints give, `c0 > c1`.
fn palette(c0: u16, c1: u16) -> [[i32; 3]; 4] {
    let (e0, e1) = (expand(c0), expand(c1));
    let mix = |wa: i32, wb: i32| std::array::from_fn(|c| (e0[c] * wa + e1[c] * wb) / 3);
    [e0, e1, mix(2, 1), mix(1, 2)]
}

fn distance(a: [i32; 3], b: Rgb) -> u32 {
    (0..3)
        .map(|c| (a[c] - i32::from(b[c])).unsigned_abs().pow(2))
        .sum()
}

/// A choice of endpoints with the indices it gives and the squared error of the result.
#[derive(Clone, Copy)]
struct Fit {
    c0: u16,
    c1: u16,
    /// Sixteen 2-bit indices, the first colour in the lowest bits.
    bits: u32,
    err: u32,
}

/// The best indices for the endpoints, which are put in the order the four-colour form needs.
/// Equal endpoints give only index 0, since the fourth entry of the other form is transparent.
fn fit(c0: u16, c1: u16, px: &[Rgb; 16]) -> Fit {
    let (c0, c1) = if c0 < c1 { (c1, c0) } else { (c0, c1) };
    let pal = palette(c0, c1);
    let mut bits = 0u32;
    let mut err = 0u32;
    for (p, &c) in px.iter().enumerate() {
        let (mut best, mut best_err) = (0u32, distance(pal[0], c));
        for (i, &entry) in pal.iter().enumerate().skip(1) {
            let d = distance(entry, c);
            if d < best_err {
                best = i as u32;
                best_err = d;
            }
        }
        bits |= best << (2 * p);
        err += best_err;
    }
    Fit { c0, c1, bits, err }
}

/// The endpoints that best reproduce the colours with the indices of `from`, by least squares.
/// `None` when the indices fix no endpoints.
fn refined(from: &Fit, px: &[Rgb; 16]) -> Option<Fit> {
    let (mut aa, mut ab, mut bb) = (0f32, 0f32, 0f32);
    let (mut ra, mut rb) = ([0f32; 3], [0f32; 3]);
    for (p, c) in px.iter().enumerate() {
        let (wa, wb) = match (from.bits >> (2 * p)) & 3 {
            0 => (1.0, 0.0),
            1 => (0.0, 1.0),
            2 => (2.0 / 3.0, 1.0 / 3.0),
            _ => (1.0 / 3.0, 2.0 / 3.0),
        };
        aa += wa * wa;
        ab += wa * wb;
        bb += wb * wb;
        for k in 0..3 {
            ra[k] += wa * f32::from(c[k]);
            rb[k] += wb * f32::from(c[k]);
        }
    }
    let det = aa * bb - ab * ab;
    if det < 1e-3 {
        return None;
    }
    let solve = |first: bool| {
        std::array::from_fn(|k| {
            if first {
                (bb * ra[k] - ab * rb[k]) / det
            } else {
                (aa * rb[k] - ab * ra[k]) / det
            }
        })
    };
    Some(fit(quantize(solve(true)), quantize(solve(false)), px))
}

/// The colours at the two ends of the block's main axis of variation, the line that
/// the colours lie along.
fn axis_ends(px: &[Rgb; 16]) -> (Rgb, Rgb) {
    let mut mean = [0f32; 3];
    for c in px {
        for k in 0..3 {
            mean[k] += f32::from(c[k]) / 16.0;
        }
    }
    // Covariance of the colours, as the six distinct entries of a symmetric matrix.
    let mut cov = [0f32; 6];
    for c in px {
        let d: [f32; 3] = std::array::from_fn(|k| f32::from(c[k]) - mean[k]);
        cov[0] += d[0] * d[0];
        cov[1] += d[0] * d[1];
        cov[2] += d[0] * d[2];
        cov[3] += d[1] * d[1];
        cov[4] += d[1] * d[2];
        cov[5] += d[2] * d[2];
    }
    // Power iteration for the main axis, from the covariance column with the most weight. That
    // column has a part along the axis whatever the colours are, which a fixed start does not.
    let columns = [
        [cov[0], cov[1], cov[2]],
        [cov[1], cov[3], cov[4]],
        [cov[2], cov[4], cov[5]],
    ];
    let weight = |c: &[f32; 3]| c.iter().map(|x| x * x).sum::<f32>();
    let mut v = columns[0];
    for c in &columns[1..] {
        if weight(c) > weight(&v) {
            v = *c;
        }
    }
    for _ in 0..4 {
        let top = v.iter().fold(0f32, |m, x| m.max(x.abs()));
        if top < 1e-6 {
            break;
        }
        v = v.map(|x| x / top);
        v = [
            cov[0] * v[0] + cov[1] * v[1] + cov[2] * v[2],
            cov[1] * v[0] + cov[3] * v[1] + cov[4] * v[2],
            cov[2] * v[0] + cov[4] * v[1] + cov[5] * v[2],
        ];
    }
    let along = |c: &Rgb| {
        (0..3)
            .map(|k| (f32::from(c[k]) - mean[k]) * v[k])
            .sum::<f32>()
    };
    let (mut first, mut last) = (px[0], px[0]);
    let (mut min_d, mut max_d) = (along(&px[0]), along(&px[0]));
    for c in px {
        let d = along(c);
        if d < min_d {
            min_d = d;
            first = *c;
        }
        if d > max_d {
            max_d = d;
            last = *c;
        }
    }
    (last, first)
}

/// Rounds of least squares on the endpoints after the first fit. Later rounds change little.
const ROUNDS: usize = 2;

/// The eight bytes of the block that reproduces `px` best.
pub(super) fn encode_block(px: &[Rgb; 16]) -> [u8; 8] {
    if px.iter().all(|&c| c == px[0]) {
        let c = quantize(px[0].map(f32::from));
        let mut out = [0u8; 8];
        out[..2].copy_from_slice(&c.to_le_bytes());
        out[2..4].copy_from_slice(&c.to_le_bytes());
        return out;
    }
    let (hi, lo) = axis_ends(px);
    let as_float = |c: Rgb| c.map(f32::from);
    let mut best = fit(quantize(as_float(hi)), quantize(as_float(lo)), px);
    for _ in 0..ROUNDS {
        match refined(&best, px) {
            Some(next) if next.err < best.err => best = next,
            _ => break,
        }
    }
    let mut out = [0u8; 8];
    out[..2].copy_from_slice(&best.c0.to_le_bytes());
    out[2..4].copy_from_slice(&best.c1.to_le_bytes());
    out[4..].copy_from_slice(&best.bits.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::{Rgb, distance, encode_block, palette};

    /// The block as a decoder reads it: four opaque colours when `c0 > c1`, and otherwise
    /// the entries a punch-through decoder would use.
    fn decoded(block: &[u8; 8]) -> [[i32; 3]; 16] {
        let c0 = u16::from_le_bytes([block[0], block[1]]);
        let c1 = u16::from_le_bytes([block[2], block[3]]);
        let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
        let pal = palette(c0.max(c1), c0.min(c1));
        std::array::from_fn(|p| pal[((bits >> (2 * p)) & 3) as usize])
    }

    fn error(block: &[u8; 8], px: &[Rgb; 16]) -> u32 {
        decoded(block)
            .iter()
            .zip(px)
            .map(|(&a, &b)| distance(a, b))
            .sum()
    }

    fn blocks() -> Vec<[Rgb; 16]> {
        let mut state = 0x1234_5678u32;
        let mut next = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        let mut out = Vec::new();
        for n in 0..300u32 {
            let base: Rgb = [next(), next(), next()];
            let other: Rgb = [next(), next(), next()];
            out.push(std::array::from_fn(|p| match n % 4 {
                0 => [next(), next(), next()],
                // A line between two colours.
                1 => std::array::from_fn(|k| {
                    ((u32::from(base[k]) * (15 - p as u32) + u32::from(other[k]) * p as u32) / 15)
                        as u8
                }),
                // Two flat colours.
                2 => {
                    if p < 8 {
                        base
                    } else {
                        other
                    }
                }
                // A colour and some noise.
                _ => std::array::from_fn(|k| base[k].saturating_add(next() / 16)),
            }));
        }
        out
    }

    /// The blocks use the four-colour form, and never the transparent fourth entry.
    #[test]
    fn a_block_has_no_transparent_entry() {
        for px in blocks() {
            let b = encode_block(&px);
            let c0 = u16::from_le_bytes([b[0], b[1]]);
            let c1 = u16::from_le_bytes([b[2], b[3]]);
            let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            if c0 == c1 {
                assert_eq!(bits, 0, "equal endpoints use only index 0");
            } else {
                assert!(c0 > c1, "{px:?}");
            }
        }
    }

    #[test]
    fn a_flat_block_is_as_near_as_the_endpoints_allow() {
        for c in [[0u8, 0, 0], [255, 255, 255], [255, 0, 0], [123, 45, 67]] {
            let block = encode_block(&[c; 16]);
            let got = decoded(&block)[0];
            for k in 0..3 {
                // A 5:6:5 channel is within 4 of any value.
                assert!((got[k] - i32::from(c[k])).abs() <= 4, "{c:?} gave {got:?}");
            }
        }
    }

    /// Two colours that the endpoints can hold come back as those two colours.
    #[test]
    fn a_block_of_two_representable_colours_is_exact() {
        let red: Rgb = [255, 0, 0];
        let blue: Rgb = [0, 0, 255];
        let px: [Rgb; 16] = std::array::from_fn(|p| if p % 2 == 0 { red } else { blue });
        assert_eq!(error(&encode_block(&px), &px), 0);
    }

    /// Colours along a line are reproduced to within the spacing of the palette.
    #[test]
    fn a_line_between_two_colours_is_close() {
        let (from, to) = ([200i32, 60, 20], [20i32, 140, 220]);
        let px: [Rgb; 16] = std::array::from_fn(|p| {
            std::array::from_fn(|k| (from[k] + (to[k] - from[k]) * p as i32 / 15) as u8)
        });
        let block = encode_block(&px);
        // Each channel spans at most 200 over four entries, so about 34 between neighbours.
        assert!(
            error(&block, &px) < 16 * 3 * 17 * 17,
            "{}",
            error(&block, &px)
        );
    }

    #[test]
    fn the_endpoints_are_never_worse_than_a_single_colour() {
        for px in blocks() {
            let block = encode_block(&px);
            let mean: [i32; 3] =
                std::array::from_fn(|k| px.iter().map(|c| i32::from(c[k])).sum::<i32>() / 16);
            let single: u32 = px.iter().map(|&c| distance(mean, c)).sum();
            assert!(error(&block, &px) <= single, "{px:?}");
        }
    }
}

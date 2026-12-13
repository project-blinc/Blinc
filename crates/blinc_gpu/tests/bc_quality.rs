//! How close Blinc's BC encoders come to the best output their endpoints allow.
//!
//! BC4 stores two endpoints per 4x4 block plus a 3-bit index per pixel.
//! With a0 > a1 the palette is a0, a1, then six interpolated steps
//! ((7-k)*a0 + k*a1)/7 for k in 1..=6. Given endpoints, the best index
//! for a pixel is simply the nearest palette entry, so an encoder cannot
//! do better than that and should not do worse. BC3's alpha block and each
//! half of a BC5 block are the same plane.
//!
//! The images are built here so each check stands alone.

#![cfg(feature = "bc-encode")]

/// Decode one BC4 block's palette from its two endpoints.
fn palette(a0: u8, a1: u8) -> [u8; 8] {
    let (f0, f1) = (a0 as f32, a1 as f32);
    let mut p = [0u8; 8];
    p[0] = a0;
    p[1] = a1;
    if a0 > a1 {
        for k in 1..=6u32 {
            p[1 + k as usize] = (((7 - k) as f32 * f0 + k as f32 * f1) / 7.0).round() as u8;
        }
    } else {
        for k in 1..=4u32 {
            p[1 + k as usize] = (((5 - k) as f32 * f0 + k as f32 * f1) / 5.0).round() as u8;
        }
        p[6] = 0;
        p[7] = 255;
    }
    p
}

/// A deterministic image with smooth gradients and some structure, the
/// shape an occlusion or normal channel actually has.
fn source(w: usize, h: usize) -> Vec<u8> {
    let mut v = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let grad = (fx * 180.0 + fy * 60.0) as i32;
            let ripple = ((fx * 24.0).sin() * (fy * 18.0).cos() * 20.0) as i32;
            v[y * w + x] = (grad + ripple).clamp(0, 255) as u8;
        }
    }
    v
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let mse: f64 = a
        .iter()
        .zip(b)
        .map(|(p, q)| {
            let d = *p as f64 - *q as f64;
            d * d
        })
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 {
        return f64::INFINITY;
    }
    10.0 * (255.0f64 * 255.0 / mse).log10()
}

/// Decode one BC4-style plane (eight bytes at `offset` in each `stride`-byte
/// block) and also build the best possible output for its endpoints.
fn decode_plane(
    encoded: &[u8],
    stride: usize,
    offset: usize,
    w: usize,
    h: usize,
    src: &[u8],
) -> (Vec<u8>, Vec<u8>) {
    let mut got = vec![0u8; w * h];
    let mut best = vec![0u8; w * h];
    let blocks_x = w / 4;
    for (bi, block) in encoded.chunks_exact(stride).enumerate() {
        let (bx, by) = (bi % blocks_x, bi / blocks_x);
        let b = &block[offset..offset + 8];
        let pal = palette(b[0], b[1]);
        let bits = (0..6).fold(0u64, |acc, i| acc | u64::from(b[2 + i]) << (8 * i));
        for p in 0..16 {
            let (px, py) = (bx * 4 + p % 4, by * 4 + p / 4);
            let idx = ((bits >> (3 * p)) & 0x7) as usize;
            got[py * w + px] = pal[idx];
            let want = src[py * w + px];
            best[py * w + px] = *pal
                .iter()
                .min_by_key(|c| (**c as i32 - want as i32).abs())
                .unwrap();
        }
    }
    (got, best)
}

const LIVE_W: usize = 256;
const LIVE_H: usize = 256;

fn live_bytes(texture: &blinc_core::draw::TextureData) -> Vec<u8> {
    texture
        .with_bytes(|b| b.to_vec())
        .expect("CPU bytes are present until the first upload")
}

/// Blinc's BC4 must be within a decibel of the best possible for the
/// endpoints it uses, and well above 60 dB on this image.
#[test]
fn blinc_bc4_is_within_a_decibel_of_the_best_possible() {
    let src = source(LIVE_W, LIVE_H);
    let rgba: Vec<u8> = src.iter().flat_map(|&r| [r, 0, 0, 255]).collect();
    let enc = live_bytes(&blinc_gpu::bc_encode::encode_bc4_red(
        &rgba,
        LIVE_W as u32,
        LIVE_H as u32,
    ));

    let (got, best) = decode_plane(&enc, 8, 0, LIVE_W, LIVE_H, &src);
    let (q, ceiling) = (psnr(&src, &got), psnr(&src, &best));
    eprintln!("blinc BC4: {q:.2}dB, ceiling for its endpoints {ceiling:.2}dB");
    assert!(q >= ceiling - 1.0, "{q:.2} vs {ceiling:.2}");
    assert!(q > 60.0, "BC4 came out at {q:.2}dB");
}

/// Same for BC3's alpha block, which is laid out as BC4 and carries the
/// transparency of every image Blinc encodes as BC3.
#[test]
fn blinc_bc3_alpha_is_within_a_decibel_of_the_best_possible() {
    let alpha = source(LIVE_W, LIVE_H);
    let rgba: Vec<u8> = alpha.iter().flat_map(|&a| [120u8, 80, 40, a]).collect();
    let enc = live_bytes(&blinc_gpu::bc_encode::encode_bc3(
        &rgba,
        LIVE_W as u32,
        LIVE_H as u32,
    ));

    let (got, best) = decode_plane(&enc, 16, 0, LIVE_W, LIVE_H, &alpha);
    let (q, ceiling) = (psnr(&alpha, &got), psnr(&alpha, &best));
    eprintln!("blinc BC3 alpha: {q:.2}dB, ceiling for its endpoints {ceiling:.2}dB");
    assert!(q >= ceiling - 1.0, "{q:.2} vs {ceiling:.2}");
    assert!(q > 60.0, "BC3 alpha came out at {q:.2}dB");
}

/// BC5 is two BC4 planes, red then green, and both must be right.
#[test]
fn blinc_bc5_gets_both_planes_right() {
    let r = source(LIVE_W, LIVE_H);
    // A different, still smooth, green so a swapped plane would show.
    let g: Vec<u8> = r.iter().map(|&v| 255 - v / 2).collect();
    let rgba: Vec<u8> = r
        .iter()
        .zip(&g)
        .flat_map(|(&r, &g)| [r, g, 0, 255])
        .collect();
    let enc = live_bytes(&blinc_gpu::bc_encode::encode_bc5_rg(
        &rgba,
        LIVE_W as u32,
        LIVE_H as u32,
    ));

    let (got_r, best_r) = decode_plane(&enc, 16, 0, LIVE_W, LIVE_H, &r);
    let (got_g, best_g) = decode_plane(&enc, 16, 8, LIVE_W, LIVE_H, &g);
    let (qr, qg) = (psnr(&r, &got_r), psnr(&g, &got_g));
    eprintln!("blinc BC5: red {qr:.2}dB, green {qg:.2}dB");
    // Written as q >= ceiling - 1 because a plane that reproduces exactly has
    // an infinite PSNR, and inf - inf is NaN, which fails every comparison.
    assert!(qr >= psnr(&r, &best_r) - 1.0, "red below its ceiling");
    assert!(qg >= psnr(&g, &best_g) - 1.0, "green below its ceiling");
    assert!(qr > 60.0 && qg > 60.0, "red {qr:.2}dB, green {qg:.2}dB");
}

/// Not specific to smooth data. On noise with hard edges, the encoder must
/// still never be worse than the plain fit: the lowest and highest value of
/// the block as endpoints, and the nearest palette entry for each value.
#[test]
fn blinc_bc4_is_never_worse_than_the_plain_fit_on_noisy_data() {
    // A fixed linear congruential generator, so the data is the same every
    // run, with a checkerboard laid over it for hard edges.
    let mut state = 0x2545_f491u32;
    let mut next = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as u8
    };
    let src: Vec<u8> = (0..LIVE_W * LIVE_H)
        .map(|i| {
            let (x, y) = (i % LIVE_W, i / LIVE_W);
            let edge = if (x / 16 + y / 16) % 2 == 0 {
                40u8
            } else {
                200
            };
            edge.saturating_add(next() / 6)
        })
        .collect();

    let mut plain = vec![0u8; LIVE_W * LIVE_H];
    for by in (0..LIVE_H).step_by(4) {
        for bx in (0..LIVE_W).step_by(4) {
            let at = |p: usize| (by + p / 4) * LIVE_W + bx + p % 4;
            let lo = (0..16).map(|p| src[at(p)]).min().unwrap();
            let hi = (0..16).map(|p| src[at(p)]).max().unwrap();
            let pal = palette(hi.max(lo + 1), lo);
            for p in 0..16 {
                let want = src[at(p)] as i32;
                plain[at(p)] = *pal
                    .iter()
                    .min_by_key(|c| (**c as i32 - want).abs())
                    .unwrap();
            }
        }
    }

    let rgba: Vec<u8> = src.iter().flat_map(|&r| [r, 0, 0, 255]).collect();
    let ours = live_bytes(&blinc_gpu::bc_encode::encode_bc4_red(
        &rgba,
        LIVE_W as u32,
        LIVE_H as u32,
    ));
    let (our_got, _) = decode_plane(&ours, 8, 0, LIVE_W, LIVE_H, &src);

    let (q_plain, q_ours) = (psnr(&src, &plain), psnr(&src, &our_got));
    eprintln!("noisy + edges: plain fit {q_plain:.2}dB, blinc {q_ours:.2}dB");
    assert!(
        q_ours >= q_plain,
        "worse than the plain fit: {q_plain:.2} against {q_ours:.2}"
    );
}

// ---------------------------------------------------------------------------
// Colour: BC1, and BC3's colour half, read back through the decoder.
// ---------------------------------------------------------------------------

use blinc_core::draw::TexturePixelFormat;

/// PSNR over the channels `channels` of two packed RGBA8 images.
fn psnr_rgba(a: &[u8], b: &[u8], channels: &[usize]) -> f64 {
    let pick = |img: &[u8]| -> Vec<u8> {
        img.chunks_exact(4)
            .flat_map(|p| channels.iter().map(|&c| p[c]).collect::<Vec<_>>())
            .collect()
    };
    psnr(&pick(a), &pick(b))
}

/// Smooth colour with ripples, the way a photograph or a gradient fill varies.
fn smooth_colour(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let ripple = (fx * 20.0).sin() * (fy * 14.0).cos() * 12.0;
            v.extend([
                (fx * 220.0 + ripple + 10.0).clamp(0.0, 255.0) as u8,
                (fy * 200.0 - ripple + 20.0).clamp(0.0, 255.0) as u8,
                ((fx + fy) * 110.0 + 30.0).clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
    v
}

/// Flat panels with hard edges and one-pixel lines, the way a user interface looks.
fn flat_panels(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let c: [u8; 3] = if x % 61 == 0 || y % 53 == 0 {
                [250, 250, 250]
            } else {
                match (x / 32 + y / 32) % 3 {
                    0 => [32, 36, 44],
                    1 => [200, 205, 210],
                    _ => [30, 120, 220],
                }
            };
            v.extend([c[0], c[1], c[2], 255]);
        }
    }
    v
}

fn decoded(
    texture: &blinc_core::draw::TextureData,
    format: TexturePixelFormat,
    w: usize,
    h: usize,
) -> Vec<u8> {
    blinc_gpu::bc_decode::decode_to_rgba8(&live_bytes(texture), format, w as u32, h as u32)
        .expect("a decodable texture")
}

#[test]
fn blinc_bc1_reproduces_smooth_colour_closely() {
    let src = smooth_colour(LIVE_W, LIVE_H);
    let enc = blinc_gpu::bc_encode::encode_bc1(&src, LIVE_W as u32, LIVE_H as u32);
    let q = psnr_rgba(
        &src,
        &decoded(&enc, TexturePixelFormat::Bc1, LIVE_W, LIVE_H),
        &[0, 1, 2],
    );
    eprintln!("blinc BC1, smooth colour: {q:.2}dB");
    assert!(q > 40.0, "BC1 came out at {q:.2}dB");
}

#[test]
fn blinc_bc1_keeps_flat_panels_and_their_edges() {
    let src = flat_panels(LIVE_W, LIVE_H);
    let enc = blinc_gpu::bc_encode::encode_bc1(&src, LIVE_W as u32, LIVE_H as u32);
    let q = psnr_rgba(
        &src,
        &decoded(&enc, TexturePixelFormat::Bc1, LIVE_W, LIVE_H),
        &[0, 1, 2],
    );
    eprintln!("blinc BC1, flat panels: {q:.2}dB");
    assert!(q > 40.0, "BC1 came out at {q:.2}dB");
}

/// BC1 reads a block whose first endpoint is not above its second as having a
/// transparent fourth entry, so such a block must not use index 3.
#[test]
fn blinc_bc1_never_uses_the_transparent_entry() {
    for src in [smooth_colour(LIVE_W, LIVE_H), flat_panels(LIVE_W, LIVE_H)] {
        let enc = live_bytes(&blinc_gpu::bc_encode::encode_bc1(
            &src,
            LIVE_W as u32,
            LIVE_H as u32,
        ));
        for (i, block) in enc.chunks_exact(8).enumerate() {
            let c0 = u16::from_le_bytes([block[0], block[1]]);
            let c1 = u16::from_le_bytes([block[2], block[3]]);
            let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
            if c0 <= c1 {
                assert!(
                    (0..16).all(|p| (bits >> (2 * p)) & 3 != 3),
                    "block {i} has index 3 with c0 <= c1"
                );
            }
        }
    }
}

/// BC3 carries colour through a BC1 block and alpha through a BC4 plane, and both must
/// come back.
#[test]
fn blinc_bc3_gets_colour_and_alpha_right() {
    let mut src = smooth_colour(LIVE_W, LIVE_H);
    for (i, px) in src.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % LIVE_W, i / LIVE_W);
        px[3] = ((x * 3 + y * 2) % 256) as u8;
    }
    let enc = blinc_gpu::bc_encode::encode_bc3(&src, LIVE_W as u32, LIVE_H as u32);
    let back = decoded(&enc, TexturePixelFormat::Bc3, LIVE_W, LIVE_H);
    let (colour, alpha) = (
        psnr_rgba(&src, &back, &[0, 1, 2]),
        psnr_rgba(&src, &back, &[3]),
    );
    eprintln!("blinc BC3: colour {colour:.2}dB, alpha {alpha:.2}dB");
    assert!(colour > 40.0, "BC3 colour came out at {colour:.2}dB");
    assert!(alpha > 40.0, "BC3 alpha came out at {alpha:.2}dB");
}

//! A Gaussian blur taken on a copy of the input shrunk by halvings. `fs_halve` halves,
//! `fs_premultiply` premultiplies straight colour at full size, `fs_blur` blurs along one axis
//! and `fs_enlarge` draws a shrunk result back at full size. Every read stays inside `bounds`.

russl::russl! {
    use super::layer_quad::{LayerQuadOut, layer_quad_vertex};

    struct BlurUniforms {
        // The texel centres of the input that reads stay inside: min x, min y, max x, max y.
        bounds: Vec4,
        // One texel along the axis `fs_blur` blurs: (1, 0) or (0, 1).
        axis: Vec2,
        // How many output pixels one input texel covers, for `fs_enlarge`.
        scale: f32,
        // 1: the input holds straight colour.
        premultiply: u32,
        // 1: write straight colour.
        unpremultiply: u32,
        // How many pairs of taps `fs_blur` takes.
        pairs: u32,
        _pad0: u32,
        _pad1: u32,
        // The Gaussian as pairs of an offset in texels and a weight, two to a vector.
        taps: [Vec4; 37],
    }

    #[group(0)] #[binding(0)] static UNIFORMS: Uniform<BlurUniforms>;
    #[group(0)] #[binding(1)] static INPUT_TEXTURE: Texture2D<f32>;
    #[group(0)] #[binding(2)] static INPUT_SAMPLER: Sampler;

    #[vertex]
    fn vs_main(#[builtin(vertex_index)] vertex_index: u32) -> LayerQuadOut {
        return layer_quad_vertex(vertex_index);
    }

    // The texel at `at`, held inside the bounds, premultiplied.
    fn texel(at: Vec2) -> Vec4 {
        let held = clamp(at, UNIFORMS.bounds.xy, UNIFORMS.bounds.zw);
        let colour = INPUT_TEXTURE.load(held.as_ivec2(), 0);
        if UNIFORMS.premultiply == 1u32 {
            return Vec4::new(colour.xyz * colour.w, colour.w);
        }
        return colour;
    }

    // Premultiplied `colour` as the pass writes it.
    fn written(colour: Vec4) -> Vec4 {
        if UNIFORMS.unpremultiply == 1u32 {
            if colour.w < 0.0001 {
                return Vec4::new(0.0, 0.0, 0.0, 0.0);
            }
            return Vec4::new(colour.xyz / colour.w, colour.w);
        }
        return colour;
    }

    // Half the size, each texel the mean of the four it covers.
    #[fragment]
    #[location(0)]
    fn fs_halve(input: LayerQuadOut) -> Vec4 {
        let first = floor(input.position.xy) * 2.0 + Vec2::splat(0.5);
        let sum = texel(first)
            + texel(first + Vec2::new(1.0, 0.0))
            + texel(first + Vec2::new(0.0, 1.0))
            + texel(first + Vec2::new(1.0, 1.0));
        return sum * 0.25;
    }

    #[fragment]
    #[location(0)]
    fn fs_premultiply(input: LayerQuadOut) -> Vec4 {
        return texel(input.position.xy);
    }

    // The blur along one axis, of premultiplied colour. Each fetch lies between two texels and
    // takes both.
    #[fragment]
    #[location(0)]
    fn fs_blur(input: LayerQuadOut) -> Vec4 {
        let size = INPUT_TEXTURE.dimensions().as_vec2();
        let mut sum = Vec4::splat(0.0);
        for p in 0u32..UNIFORMS.pairs {
            let two = UNIFORMS.taps[p / 2u32];
            let mut tap = two.xy;
            if (p % 2u32) == 1u32 {
                tap = two.zw;
            }
            let at = clamp(input.position.xy + UNIFORMS.axis * tap.x, UNIFORMS.bounds.xy, UNIFORMS.bounds.zw);
            sum += INPUT_TEXTURE.sample_level(INPUT_SAMPLER, at / size, 0.0) * tap.y;
        }
        return written(sum);
    }

    // A shrunk result drawn at full size.
    #[fragment]
    #[location(0)]
    fn fs_enlarge(input: LayerQuadOut) -> Vec4 {
        let size = INPUT_TEXTURE.dimensions().as_vec2();
        let at = clamp(input.position.xy / UNIFORMS.scale, UNIFORMS.bounds.xy, UNIFORMS.bounds.zw);
        return written(INPUT_TEXTURE.sample_level(INPUT_SAMPLER, at / size, 0.0));
    }
}

//! The copy of a painted frame into a surface texel for texel, for a surface that takes only
//! render attachments.

russl::russl! {
    use super::fullscreen::{FullscreenOut, fullscreen_vertex};

    #[group(0)] #[binding(0)] static SOURCE: Texture2D<f32>;

    #[vertex]
    fn vs_main(#[builtin(vertex_index)] vertex_index: u32) -> FullscreenOut {
        return fullscreen_vertex(vertex_index, 0.0);
    }

    #[fragment]
    #[location(0)]
    fn fs_main(input: FullscreenOut) -> Vec4 {
        let texel = IVec2::new(input.position.x as i32, input.position.y as i32);
        return SOURCE.load(texel, 0);
    }
}

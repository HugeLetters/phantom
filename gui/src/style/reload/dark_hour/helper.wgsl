// Dark Hour's helper (shading.wgsl): for each square of the scene's pixels, what may be in it (night.wgsl).
//
// params, as floats: 0 how far through the loop it is, 0 to 1; 1 how far down the window the scene's strip begins, in
// points; 2 and 3 the window's size.

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    set_clock(rune_param(0u));
    window = vec2<f32>(rune_param(2u), rune_param(3u));
    let square = floor(in.uv * u_rune.pixel_size);
    let s = set_night(vec2<f32>(0.0, rune_param(1u)) + (square + 0.5) * f32(COARSE) / u_rune.scale);
    return vec4<f32>(f32(near_square(s)) / 15.0, 0.0, 0.0, 1.0);
}
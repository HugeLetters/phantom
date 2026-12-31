// Full Moon's helper (shading.wgsl): what the scene needn't work out for every pixel. water.wgsl says what's where in it.
//
// params: the scene's, without its colors (scene.wgsl); then, from HELPED on, the window's size, in points.

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    set_clock(rune_param(0u));
    quick = rune_param(3u) > 0.5;
    window = vec2<f32>(rune_param(HELPED), rune_param(HELPED + 1u));
    set_scene(vec2<f32>(0.0));
    if (!roomy(u_rune.pixel_size.x)) { return vec4<f32>(0.0); }
    let px = vec2<i32>(in.uv * u_rune.pixel_size);
    let top = rune_param(5u);
    let squares = squares_wide();
    if (px.x < squares) {
        let at = vec2<f32>(0.0, top) + (vec2<f32>(px) + 0.5) * f32(COARSE) / u_rune.scale;
        let s = set_scene(at);
        return vec4<f32>(f32(afloat_near(s, at, 0.5 * f32(COARSE) / u_rune.scale)), columns_further(), THERE, 1.0);
    }
    var s = set_scene(vec2<f32>(0.0, top + (f32(px.y) + 0.5) / u_rune.scale));
    let column = px.x - squares - columns_wide();
    if (column < 0) {
        s.x = column_at(column + columns_wide());
        return vec4<f32>(waves(s, -1e9).slope, train_at(s), 0.0);
    }
    let further = i32(columns_further());
    // The rest of the picture is spare.
    if (column >= columns_wide() + further) { return vec4<f32>(0.0); }
    s.x = column_at(column - further);
    var inside = vec2<f32>(-1.0);
    if (s.y < ENDS) { inside = patches(s); }
    var fine_slope = vec2<f32>(0.0);
    // A curve near the end of where it's looked at passes through columns a little further.
    if (length(s - MOON.xy) < MOON.z * WHOLE + 3.0 * pitch()) { fine_slope = waves(s, 3.0 * pitch()).fine_slope; }
    return vec4<f32>(fine_slope, inside);
}
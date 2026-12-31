// Dark Hour's scene, laid together from the back to the front (night.wgsl, moon.wgsl).
//
// params, as floats: 0 how far through the loop it is, 0 to 1; 1 whether a list lies on it, 1 or 0; 2 the most light
// (relative luminance) anything under the list may have; 3 whether it's by day, 1 or 0: then it's the least; 4 and 5
// which strip of the window it is (`placed`). Then the colors.

fn above_water(s: vec2<f32>) -> vec3<f32> {
    let c = strip(high_cloud(sky(s), s), s);
    let up = max(shore - s.y, 0.0);
    return mix(c, haze(s), 0.50 * exp(-up / 22.0) + 0.30 * exp(-up / 95.0));
}

fn scene(s: vec2<f32>) -> vec3<f32> {
    let wet = cover(shore - s.y);
    var c = vec3<f32>(0.0);
    if (wet < 1.0) { c = above_water(s); }
    if (wet > 0.0) { c = mix(c, water(s), wet); }
    return mix(c, color(BLOWN), blown(s) * 0.95);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let at = placed(in.uv, rune_param(4u), rune_param(5u));
    let s = set_night(at);
    here = vec2<i32>(in.uv * u_rune.pixel_size);
    near = near_here();
    set_clock(rune_param(0u));
    // Set in any case: not every graphics chip starts it at 0.
    under = 0.0;
    if (rune_param(1u) > 0.5) { under = veil(at); }
    var c = clamp(scene(s), vec3<f32>(0.0), vec3<f32>(1.0));
    if (under > 0.0) {
        if (by_day()) {
            c = mix(c, raised(faded(c), rune_param(2u), 0.5), under);
        } else {
            c = mix(c, sunk(c), under);
            c = mix(c, held(c, rune_param(2u), 0.45), under);
        }
    }
    return rune_from_srgb(vec4<f32>(c, 1.0));
}

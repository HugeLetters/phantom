// Full Moon's scene, laid together from the back to the front (water.wgsl, surface.wgsl, afloat.wgsl).
//
// params, as floats: 0 how far through the loop it is, 0 to 1; 1 whether a list lies on it, 1 or 0; 2 the most light
// (relative luminance) anything under the list may have; 3 whether the water is quick, 1 or 0; 4
// whether it's by day, 1 or 0: then nothing there has less light than that; 5 and 6 which strip of the window it is
// (`placed`). Then where what floats is (afloat.rs), then the colors.

fn scene(s: vec2<f32>, at: vec2<f32>) -> vec3<f32> {
    let q = s - MOON.xy;
    let near_moon = q.x > -REACH;
    let top = s.y < ENDS;
    var w = Waves(vec2<f32>(0.0), vec2<f32>(0.0));
    var to = Seen(q, q, q);
    var inside = vec2<f32>(-1.0);
    // What the helper has is enough but on an edge or near one: there it's worked out in full. The two below are called from
    // one place each: Windows' compiler goes through a function again for every place that calls it.
    var full_top = top;
    var full_moon = near_moon;
    if (aided) {
        // Further from the moon than this the fine slope isn't looked at.
        let close = near_moon && length(q) < MOON.z * WHOLE;
        let f = fields(s, near_moon, close || top);
        if (top) {
            inside = f.rest.zw;
            full_top = edge_near(inside);
        }
        if (near_moon) {
            w.slope = f.waves.xy;
            if (close) { w.fine_slope = f.rest.xy; }
            to = seen(s, w, f.waves.z);
            // All that's on the moon and its loose pieces, and near their edges, is worked out here: the train too, which
            // moves an edge more than it seems.
            let from_edge = length(to.outline) - MOON.z;
            full_moon = from_edge < 2.0 * max(fwidth(from_edge), 1.0 / fine) + MOON_NEAR;
        }
    }
    if (full_top) { inside = patches(s); }
    if (full_moon) {
        w = waves(s, 0.0);
        to = seen(s, w, train_at(s));
    }
    let r = length(q);
    let radius = MOON.z;
    let d = length(to.outline) - radius;
    let rim = flat_edge(length(to.markings) - radius * 0.925);
    let soft = max(fwidth(d), 1.0 / fine) * 0.75;
    let moon = ease(soft, -soft, d);

    // In a low window it's as dark at the foot as in any.
    var c = water_color(s.y / min(window.y / unit, 600.0));
    // The moon's glow, and light the water scatters in front of it, which stays round whatever the surface does.
    let off = max(length(to.glow) - radius, 0.0) / radius;
    c = mix(c, tone(GLOW), 0.6 * (0.55 * exp(-off / 0.55) + 0.30 * exp(-off / 1.7)));
    c = mix(c, tone(HAZE), 0.372 * ease(radius * 1.10, radius * 0.80, r));

    // Light on the waves round the moon: slopes that lean to it are lit, those that lean away are dark. It fades where the
    // waves aren't worked out, and at the top, which is the surface's.
    let near = 0.75 * exp(-max(r - radius, 0.0) / 120.0) * ease(40.0, 130.0, s.y) * ease(-REACH, 100.0 - REACH, q.x);
    let lean = dot(w.slope, normalize(vec2<f32>(-q.x * 0.12, 0.01 - q.y)));
    c = mix(c, tone(LIT), ease(0.18, 1.05, lean) * near * 0.58);
    c = mix(c, tone(UNLIT), ease(0.18, 1.05, -lean) * near * 0.42);

    c = surface(c, s, inside);

    let far = ease(radius * 1.2, radius * 3.4, r);
    if (moon > 0.0) { c = mix(c, face(to.markings, rim, far), moon * (1.0 - 0.35 * far)); }
    return afloat(c, s, at, 1.0 - moon);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let at = placed(in.uv, rune_param(5u), rune_param(6u));
    let s = set_scene(at);
    here = vec2<i32>(in.uv * u_rune.pixel_size);
    let found = helped(here / COARSE);
    aided = found.w == 1.0 && found.z == THERE;
    further = i32(found.y);
    floats = !aided || found.x > 0.0;
    set_clock(rune_param(0u));
    quick = rune_param(3u) > 0.5;
    // Set in any case: not every graphics chip starts it at 0.
    under = 0.0;
    if (rune_param(1u) > 0.5) { under = below_line(at); }
    var c = clamp(scene(s, at), vec3<f32>(0.0), vec3<f32>(1.0));
    if (under > 0.0) {
        if (rune_param(4u) > 0.5) { c = mix(c, raised(c, rune_param(2u), 0.5), under); } else { c = mix(c, held(c, rune_param(2u), 0.8), under); }
    }
    // Half a step of grain, so the long gradients show no bands: each pixel of the window has its own, whatever strip it's in.
    let down = i32(round(rune_param(5u) * u_rune.scale));
    c += (dice(here + vec2<i32>(0, down), 97u) - 0.5) / 255.0;
    return rune_from_srgb(vec4<f32>(c, 1.0));
}

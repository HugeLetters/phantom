// What's soft in Jose's night (sky.rs), under its stars, from the back to the front: bands of blue, the clouds, what's under this
// shader (the nebulae and the light round the small stars), and the bright stars' halos.
//
// params, as floats: 0 how far through its loop it is, 0 to 1; 1 how many times smaller it's shaded than it shows; 2 and 3 how
// large the window is, in points; from 4 the clouds' fifteen balls, each its middle and its size.

fn bands(p: vec2<f32>) -> vec3<f32> {
    let at = (p.y / window.y + 0.2 + 0.05 * (p.x / window.x * 0.8 + 0.1)) / 0.2;
    var c = hex(0x00031au);
    c = mix(c, hex(0x010a2au), ease(0.5, 1.5, at));
    c = mix(c, hex(0x02123au), ease(1.5, 2.5, at));
    c = mix(c, hex(0x031a4au), ease(2.5, 3.5, at));
    c = mix(c, hex(0x05225au), ease(3.5, 4.5, at));
    c = mix(c, hex(0x082a66u), ease(4.5, 5.5, at));
    return mix(c, hex(0x0c3474u), ease(5.5, 6.5, at));
}

fn cloud_color(n: u32) -> vec3<f32> {
    if (n == 1u) { return hex(0x4a6fd0u); }
    if (n == 2u) { return hex(0x2f62b0u); }
    if (n == 4u) { return hex(0x2a74b8u); }
    return hex(0x3a5fc0u);
}

// The light where the balls' pull, `f`, is over `over`, of a cloud about `r` large.
fn body(f: f32, over: f32, r: f32, soft: f32) -> f32 {
    return blurred((1.0 / sqrt(max(f, 0.0001)) - 1.0 / sqrt(over)) * r, soft);
}

fn clouds(under: vec3<f32>, p: vec2<f32>) -> vec3<f32> {
    let soft = 30.0 * sqrt(window.x * window.y / 576000.0);
    var pulls: array<f32, 5>;
    var sizes: array<f32, 5>;
    var all = 0.0;
    var mean = 0.0;
    for (var n = 0; n < 5; n++) {
        var f = 0.0;
        for (var j = 0; j < 3; j++) {
            let at = u32(4 + 3 * (3 * n + j));
            let d = p - vec2<f32>(rune_param(at), rune_param(at + 1u));
            let r = rune_param(at + 2u);
            f += r * r / (dot(d, d) + 1.0);
            if (j == 0) { sizes[n] = r; }
        }
        pulls[n] = f;
        all += f;
        mean += sizes[n] * 0.2;
    }
    var c = mix(under, hex(0x2a5aaeu), 0.132 * body(all, 1.3, mean, soft));
    for (var n = 0; n < 5; n++) {
        c = mix(c, cloud_color(u32(n)), 0.493 * body(pulls[n], 0.975, sizes[n], soft));
        c = mix(c, hex(0x7fb4ffu), 0.216 * body(pulls[n], 1.95, sizes[n], soft));
    }
    return c;
}

// ---- the light round the few bright stars, which sky.rs draws

const BRIGHT: f32 = 110.0;

fn halos(under: vec3<f32>, p: vec2<f32>) -> vec3<f32> {
    var c = under;
    let first = vec2<i32>(floor(p / BRIGHT - 0.5));
    for (var k = 0; k < 4; k++) {
        let cell = first + vec2<i32>(k & 1, k >> 1u);
        let n = u32(cell.y + 64) * 977u + u32(cell.x + 64) + 50000u;
        let d = distance(p, (vec2<f32>(cell) + vec2<f32>(noise(n * 3u + 1u), noise(n * 3u + 2u))) * BRIGHT);
        if (d > 36.0) { continue; }
        let bright = 0.3 + 0.7 * pow(noise(n * 7u + 15u), 3.0);
        let twinkle = (0.65 + 0.35 * sin(round_at(0.3 + 0.7 * noise(n * 3u + 3u)) + f32(n % 1000u) * 1.7)) * bright;
        let halo = 9.0 + 2.0 * twinkle;
        c = mix(c, hex(0xd8f6ffu), 0.234 * twinkle * halo * halo / 121.0 * exp(-d * d / 222.0));
    }
    return c;
}
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    clock = rune_param(0u);
    window = vec2<f32>(rune_param(2u), rune_param(3u));
    let p = place(in.uv, rune_param(1u));
    let under = rune_sample_srgb(in.uv);
    return rune_from_srgb(vec4<f32>(halos(mix(clouds(bands(p), p), under.rgb, under.a), p), 1.0));
}

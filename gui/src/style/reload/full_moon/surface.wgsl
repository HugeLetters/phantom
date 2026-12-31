// The water's surface in Full Moon, seen from below at the window's top: patches of three flat tones that change shape where
// they are and drift slowly to the left. Further down the picture is further away, so they get smaller and much flatter
// until they end in a sagging, torn border.

// How far down the window it ends, and below which it isn't worked out: it has faded there.
const ENDS: f32 = 170.0;
// The size of a patch of each kind, in units of the surface: the largest, those between, the ragged bits.
const LARGE: vec2<f32> = vec2<f32>(207.0, 41.4);
const MIDDLE: vec2<f32> = vec2<f32>(93.6, 18.9);
const RAGGED: vec2<f32> = vec2<f32>(42.3, 9.45);
// How often each kind changes shape in the loop, and how far they all drift in it, in windows of the noise: in calm water
// and in quick.
const CALM: vec4<f32> = vec4<f32>(17.5, 50.0, 75.0, 1.0);
const QUICK: vec4<f32> = vec4<f32>(56.0, 160.0, 560.0, 2.0);

// What the corner `i` adds to the noise, `f` from it: a slope whose direction turns, about `turns` times in the loop, a
// whole number, either way.
fn turning_corner(i: vec2<i32>, f: vec2<f32>, n: u32, turns: f32) -> f32 {
    let h = dice2(i, n);
    let round = turn * floor(turns * (0.55 + 0.9 * h.y));
    let a = TAU * (h.x + fract(select(round, -round, fract(h.x * 37.0) < 0.5)));
    return dot(vec2<f32>(cos(a), sin(a)), f);
}

// Smooth noise, about -1 to 1, that changes where it is.
fn turning_noise(p: vec2<f32>, n: u32, turns: f32) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let top = mix(turning_corner(i, f, n, turns), turning_corner(i + vec2<i32>(1, 0), f - vec2<f32>(1.0, 0.0), n, turns), u.x);
    let foot = mix(turning_corner(i + vec2<i32>(0, 1), f - vec2<f32>(0.0, 1.0), n, turns),
        turning_corner(i + vec2<i32>(1, 1), f - vec2<f32>(1.0, 1.0), n, turns), u.x);
    return 1.5 * mix(top, foot, u.y);
}

// How far inside a patch of the middle tone `s` is, and of the pale tone; below 0 outside.
fn patches(s: vec2<f32>) -> vec2<f32> {
    let y = s.y / 600.0;
    let from_moon = s.x - MOON.x;
    // On the water's plane, bent like a bowl round the light.
    let away = 0.36 / max(0.36 - y, 0.05);
    var p = vec2<f32>(from_moon * away, 216.0 * away);
    p.y += 0.07 * (length(vec2<f32>(from_moon, 200.0)) - 200.0);
    let pace = select(CALM, QUICK, quick);
    let drift = 32.0 * turn * pace.w;
    let large = turning_noise(p / LARGE + vec2<f32>(drift, 0.3), 61u, pace.x);
    let middle = turning_noise(p / MIDDLE + vec2<f32>(2.0 * drift, 7.0 + 0.5 * large), 62u, pace.y);
    // No crumbs far away.
    let ragged = turning_noise(p / RAGGED + vec2<f32>(4.0 * drift, 0.7 * middle), 63u, pace.z) * min(1.0, 1.6 / away);
    let border = y - 0.075 * large - 0.02 * middle;
    // The middle tone is all over the top; the pale one an island in the light, round the moon and to its left.
    let q = vec2<f32>((from_moon + 70.0) / 330.0, y / 0.20);
    return vec2<f32>(
        0.62 - 5.6 * y + 1.05 * large + 0.50 * middle + 0.224 * ragged - 1.6 * ease(0.12, 0.21, border),
        0.58 - 1.05 * dot(q, q) + 0.55 * large + 0.80 * middle + 0.476 * ragged - 1.6 * ease(0.12, 0.20, border),
    );
}

// Whether an edge of a patch is so near that `inside`, read off the helper's curve, won't do for it.
fn edge_near(inside: vec2<f32>) -> bool {
    let soft = vec2<f32>(length(vec2<f32>(dpdx(inside.x), dpdy(inside.x))), length(vec2<f32>(dpdx(inside.y), dpdy(inside.y))));
    return any(abs(inside) < 2.0 * soft + EDGE_NEAR);
}

// Lays the surface over `c`, `inside` its patches as `patches` has it. Under a list it's quieter, behind the names of its
// columns.
fn surface(under_it: vec3<f32>, s: vec2<f32>, inside: vec2<f32>) -> vec3<f32> {
    let patch_here = vec2<f32>(flat_edge(inside.x), flat_edge(inside.y)) * 0.86 * mix(1.0, 0.5, under);
    // One flat blue between the patches.
    var c = mix(under_it, tone(SURFACE), 0.85 * ease(110.0, 0.0, s.y));
    c = mix(c, tone(PATCH), patch_here.x * ease(150.0, 60.0, s.y));
    return mix(c, tone(PALE), patch_here.y * ease(ENDS, 70.0, s.y));
}

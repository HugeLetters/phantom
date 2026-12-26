// The stars on the poster's black shard (stars.rs), worked out per pixel, so a frame costs the CPU one number.
// Each star is a small solid star inside nested outlines, laid over its neighbours, whose lines end at its edge.
//
// The field is endless and fixed: a star's place, size, turn, brightness and way come from its cell's number,
// counted from the window's top right corner, so a resize uncovers stars and moves none.
//
// params, as floats: 0 how far through their cycle the outlines are, below 0 for the still
// picture, every star at its start; 1, 2 how far from the window's right side
// the shard's edge is at the top and at the foot, in points; 3..14 the four line colours, from the
// darkest; 15..32 SPREAD, eight cells to a float; 33, 34 where the element's top left is from the window's top
// right corner, and 35 the window's height, in points.

const TAU: f32 = 6.28318530718;
const TILT: f32 = -0.16;
const CORE: f32 = 26.0 / 34.0;
const LINE: f32 = 13.0 / 34.0;
const RIM: f32 = 0.25;
const OPEN: f32 = 0.45;
const N: i32 = 12;
// The most rows, and stars in a row, that reach a pixel: the small ones, 113 points either way, and the biggest, 119.
// Every loop here ends at a number, whatever the pixel's place comes to: a shader that never ends hangs the machine's
// graphics.
const NEAR: i32 = 6;
const NEAR_BIG: i32 = 3;
const BLACK: vec3<f32> = vec3<f32>(11.0 / 255.0);
// The gauge of a star of radius 1: 1 on its outline, along the normal (1, SIDE) of the edge from a point.
const SIDE: f32 = 1.66174;
const SLANT: f32 = 1.93943;

fn p(k: i32) -> f32 { return u_rune.params[k >> 2u][k & 3]; }

fn dice(i: i32, j: i32, n: u32) -> f32 {
    var x = (u32(i + 4096) * 8209u + u32(j + 4096) * 131u + n * 7919u + 4293889u) * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    x = (x >> 22u) ^ x;
    return f32(x & 0xffffu) / 65535.0;
}

fn spread(i: i32, j: i32) -> u32 {
    let cell = ((j % N + N) % N) * N + (i % N + N) % N;
    return (u32(p(15 + cell / 8)) >> u32(3 * (cell % 8))) & 7u;
}

struct Star {
    over: f32,
    cover: f32,
    // How far out the pixel is, in the star's pitch.
    out: f32,
    pitch: f32,
    rings: f32,
    way: u32,
    level: u32,
    phase: f32,
}

var<private> top: Star;
var<private> under: Star;

fn meet(d: vec2<f32>, pitch: f32, rings: f32, turn: f32, over: f32, i: i32, j: i32, big: bool) {
    let r = length(d);
    let reach = pitch * (rings + 2.0 - LINE + CORE - 1.0);
    if (r > reach + 1.0 || over < under.over) { return; }
    let a = (atan2(d.y, d.x) - turn) / (TAU / 5.0);
    let f = abs(fract(a + 0.5) - 0.5) * (TAU / 5.0);
    let gauge = r * (cos(f) + SIDE * sin(f));
    let cover = clamp((reach - gauge) / SLANT * u_rune.scale + 0.5, 0.0, 1.0);
    if (cover <= 0.0) { return; }
    var s = Star(over, cover, gauge / pitch, pitch, rings, 0u, 0u, 0.0);
    if (big) {
        s.way = spread(i + 5, j + 2) & 1u;
        s.phase = dice(i, j, 27u);
    } else {
        let v = spread(i, j);
        s.way = v & 1u;
        s.level = v >> 1u;
        s.phase = dice(i, j, 7u);
    }
    if (over > top.over) {
        // What's under a pixel the top star covers whole never shows.
        if (cover < 1.0) { under = top; } else { under = s; }
        top = s;
    } else {
        under = s;
    }
}

fn band(out: f32, lo: f32, hi: f32, k: f32) -> f32 {
    return max(clamp((hi - out) * k + 0.5, 0.0, 1.0) - clamp((lo - out) * k + 0.5, 0.0, 1.0), 0.0);
}

fn shade(s: Star) -> vec3<f32> {
    if (s.cover <= 0.0) { return BLACK; }
    var at = 0.0;
    if (p(0) >= 0.0) {
        at = fract(p(0) + s.phase);
        if (s.way == 1u) { at = fract(1.0 - at); }
    }
    let k = s.pitch * u_rune.scale / SLANT;
    let far = s.rings + 2.0 - LINE + CORE - 1.0 - RIM;
    let n = ceil(s.out - CORE - at);
    var ink = 0.0;
    for (var line = 0; line < 2; line++) {
        let q = n - f32(line);
        if (q < -1.0) { continue; }
        let hi = min(CORE + q + at, far);
        var lo = CORE + q + at - LINE;
        if (q < 0.0) { lo = -9.0; }
        if (q == 0.0 && at < OPEN) {
            let e = at / OPEN;
            let end = CORE - LINE + OPEN;
            lo = e * (2.0 * end - OPEN) + e * e * (OPEN - end);
            if (at <= 0.0) { lo = -9.0; }
        }
        if (hi > max(lo, 0.0)) { ink += band(s.out, lo, hi, k); }
    }
    let c = 3 + 3 * i32(s.level);
    return mix(BLACK, vec3<f32>(p(c), p(c + 1), p(c + 2)), min(ink, 1.0));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    // The pixel's middle, in points from the window's right top corner: worked out in whole pixels, so it's the same
    // whichever strip the pixel is in.
    let scale = max(u_rune.scale, 0.01);
    let corner = floor(vec2<f32>(p(33), p(34)) * scale + 0.5);
    let at = (floor(in.uv * u_rune.size * scale) + 0.5 + corner) / scale;
    let black = rune_from_srgb(vec4<f32>(BLACK, 1.0));
    // The black along the off-white shard, which no line runs into.
    if (at.x < 5.0 - mix(p(1), p(2), at.y / p(35))) { return black; }
    top.over = -99.0;
    under.over = -99.0;
    let c = cos(TILT);
    let s = sin(TILT);
    let l = vec2<f32>(at.x * c + at.y * s, at.y * c - at.x * s);
    // The small stars, each within 113 points of its cell.
    let first = i32(ceil((l.y - 113.0) / 38.0));
    for (var row = 0; row < NEAR; row++) {
        let j = first + row;
        let y = f32(j) * 38.0;
        if (y > l.y + 113.0) { break; }
        let half = f32(j & 1) * 0.5;
        let wide = sqrt(max(113.0 * 113.0 - (l.y - y) * (l.y - y), 0.0));
        let left = i32(ceil((l.x - wide) / 44.0 - half));
        for (var along = 0; along < NEAR; along++) {
            let i = left + along;
            let x = (f32(i) + half) * 44.0;
            if (x > l.x + wide) { break; }
            let away = distance(l, vec2<f32>(x, y));
            let kind = dice(i, j, 0u);
            var rings = 5.0;
            if (kind < 0.50) { rings = 2.0; } else if (kind < 0.82) { rings = 3.0; }
            if ((rings == 2.0 && away > 43.0) || (rings == 3.0 && away > 64.0)) { continue; }
            let size = dice(i, j, 1u);
            var pitch = 14.0 + 2.0 * size;
            if (rings == 2.0) { pitch = 8.0 + 1.5 * size; } else if (rings == 3.0) { pitch = 10.0 + 2.0 * size; }
            let o = vec2<f32>(x * c - y * s + (dice(i, j, 2u) - 0.5) * 14.0, x * s + y * c + (dice(i, j, 3u) - 0.5) * 12.0);
            meet(at - o, pitch, rings, dice(i, j, 4u) * TAU / 5.0, dice(i, j, 6u) - rings, i, j, false);
        }
    }
    // The biggest, under them all, where they still show.
    if (under.over < -90.0 && top.cover < 1.0) {
        let first_big = i32(ceil((l.y - 119.0) / 90.0));
        for (var row = 0; row < NEAR_BIG; row++) {
            let j = first_big + row;
            let y = f32(j) * 90.0;
            if (y > l.y + 119.0) { break; }
            let half = f32(j & 1) * 0.5;
            let wide = sqrt(max(119.0 * 119.0 - (l.y - y) * (l.y - y), 0.0));
            let left = i32(ceil((l.x - wide) / 105.0 - half));
            for (var along = 0; along < NEAR_BIG; along++) {
                let i = left + along;
                let x = (f32(i) + half) * 105.0;
                if (x > l.x + wide) { break; }
                let o = vec2<f32>(x * c - y * s, x * s + y * c);
                meet(at - o, 14.0 + 2.0 * dice(i, j, 21u), 6.0, dice(i, j, 24u) * TAU / 5.0, dice(i, j, 26u) - 20.0, i, j, true);
            }
        }
    }
    let below = mix(BLACK, shade(under), under.cover);
    return rune_from_srgb(vec4<f32>(mix(below, shade(top), top.cover), 1.0));
}

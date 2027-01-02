// What floats in Full Moon's water: flat bubbles that climb, and shards of glass that hang in it. scene.wgsl calls only
// `afloat`. Both tables are in units of the scene (shading.wgsl).
//
// A shape's place across is a part of the water left of the moon's light, or of OPEN where that's less, or, below 0, that many
// units from the window's right edge.

// How wide the moon and its light are, from the window's right edge.
const LIGHT: f32 = 400.0;
// How wide the water is at least that the others are spread over: in a narrow window that's under the moon too.
const OPEN: f32 = 320.0;
// How strong the bubbles are, by layer, the far ones and the near ones.
const AIR: vec2<f32> = vec2<f32>(0.25, 0.38);

// Of each bubble: its place across, its radius, its kind (0 for a round one or, for a lump of a few run together, the number its
// shape comes from), and its layer, 1 or 2, below 0 if it sways the other way. Where it has climbed to is given (afloat.rs).
const RISING: i32 = 11;
const BUBBLE: array<vec4<f32>, 11> = array<vec4<f32>, 11>(
    vec4<f32>(0.21, 17.0, 5.2, 2.0),
    vec4<f32>(0.255, 7.0, 0.0, 2.0),
    vec4<f32>(0.185, 4.0, 0.0, 2.0),
    vec4<f32>(0.7, 12.0, 7.9, -2.0),
    vec4<f32>(0.735, 5.0, 0.0, -2.0),
    vec4<f32>(-27.0, 10.0, 9.4, -2.0),
    vec4<f32>(-38.0, 4.5, 0.0, -2.0),
    vec4<f32>(0.46, 23.0, 12.3, 1.0),
    vec4<f32>(0.03, 9.0, 15.0, 2.0),
    vec4<f32>(0.56, 10.0, 6.6, 2.0),
    vec4<f32>(0.595, 4.0, 0.0, 2.0),
);

// Three to a shard:
// - its place across, its radius, its strength (how high it hangs is given: afloat.rs);
// - how it's turned at the start, how often it turns round in the loop, how wide it looks, and how much of that comes and
//   goes as it tumbles, with the first wave or, below 0, the second;
// - how far it sways on the first wave and on the second, and the number its shape comes from.
const SHARDS: i32 = 7;
const SHARD: array<vec4<f32>, 21> = array<vec4<f32>, 21>(
    vec4<f32>(0.075, 27.0, 0.62, 0.0), vec4<f32>(2.5, -1.0, 0.82, -0.09), vec4<f32>(-3.0, 3.0, 27.0, 0.0),
    vec4<f32>(0.35, 10.0, 0.62, 0.0), vec4<f32>(2.2, 1.0, 0.82, 0.09), vec4<f32>(4.0, -3.0, 11.37, 0.0),
    vec4<f32>(0.31, 14.0, 0.58, 0.0), vec4<f32>(3.5, -1.0, 0.82, -0.09), vec4<f32>(-3.0, -3.0, 16.74, 0.0),
    vec4<f32>(0.66, 7.0, 0.5, 0.0), vec4<f32>(1.1, 1.0, 0.82, 0.09), vec4<f32>(4.0, 3.0, 11.11, 0.0),
    vec4<f32>(-31.0, 16.0, 0.58, 0.0), vec4<f32>(1.2, -1.0, 0.82, -0.09), vec4<f32>(-3.0, -3.0, 21.48, 0.0),
    vec4<f32>(-78.0, 8.0, 0.5, 0.0), vec4<f32>(5.2, 1.0, 0.82, 0.09), vec4<f32>(4.0, -3.0, 14.85, 0.0),
    vec4<f32>(0.12, 9.0, 0.5, 0.0), vec4<f32>(4.4, -1.0, 0.82, -0.09), vec4<f32>(-3.0, 3.0, 17.22, 0.0),
);

fn across(place: f32, wide: f32) -> f32 {
    return select(place * max(wide - LIGHT, OPEN), wide + place, place < 0.0);
}

// Two shapes, by their distances, run together over `soft`.
fn joined(a: f32, b: f32, soft: f32) -> f32 {
    let h = max(soft - abs(a - b), 0.0) / soft;
    return min(a, b) - h * h * soft * 0.25;
}

// The distance to an uneven round, its outline bent by two waves that start at `a` and `b`.
fn uneven(p: vec2<f32>, r: f32, a: f32, b: f32) -> f32 {
    let t = atan2(p.y, p.x);
    return length(p) - r * (1.0 + 0.085 * sin(2.0 * t + a) + 0.05 * sin(3.0 * t + b));
}

// How much of the pixel a lump of air covers, `p` from its middle: two or three uneven rounds run together, their outline
// swimming with `swims`.
fn lump(p: vec2<f32>, r: f32, kind: f32, swims: f32) -> f32 {
    let e = turned(p, -kind * 2.4);
    let v = fract(kind * 0.618);
    var d = joined(uneven(e, r, kind + swims, kind * 2.0 - swims),
        uneven(e - vec2<f32>(0.98 + 0.18 * v, 0.30) * r, r * (0.52 + 0.16 * v), kind * 3.0 + swims, kind - swims), r * 0.45);
    if (v > 0.55) { d = joined(d, uneven(e - vec2<f32>(-0.62, 0.74) * r, r * 0.52, kind - swims, kind * 1.7 + swims), r * 0.4); }
    return cover(d);
}

// Lays a shard over `c`, `p` from its middle: flat glass broken off a pane, four uneven sides, some with a bite out.
// Its color runs into another across it.
fn shard(c: vec3<f32>, p: vec2<f32>, angle: f32, r: f32, wide: f32, kind: f32, strength: f32) -> vec3<f32> {
    var e = turned(p, -angle);
    e.y /= wide;
    e /= r;
    let v = fract(kind * vec4<f32>(0.618, 0.381, 0.755, 0.529) + 0.13);
    let long = min(0.42 + 0.16 * v.y - dot(e, normalize(vec2<f32>(0.55 * v.x - 0.2, 1.0))),
        0.40 + 0.18 * v.z - dot(e, normalize(vec2<f32>(0.5 - 0.75 * v.y, -1.0))));
    let ends = min(0.85 + 0.25 * v.w - dot(e, normalize(vec2<f32>(1.0, 0.7 * v.z - 0.45))),
        0.80 + 0.3 * v.x - dot(e, normalize(vec2<f32>(-1.0, 0.35 - 0.9 * v.w))));
    var inside = min(long, ends);
    if (v.x > 0.55) {
        let bite = e - vec2<f32>(0.1, 0.12);
        inside = min(inside, max(dot(bite, normalize(vec2<f32>(-1.0, -0.5))), dot(bite, normalize(vec2<f32>(0.85, -0.9)))));
    }
    return mix(c, mix(tone(GLASS), tone(GLASS_END), ease(-0.45, 1.05, e.x + 0.35 * e.y)), strength * cover(-inside * r * wide));
}

// Lays all of it over `c`, at `s` in units and `at` in points; `open` is how much of the moon isn't here: nothing floats
// across it.
fn afloat(under_it: vec3<f32>, s: vec2<f32>, at: vec2<f32>, open: f32) -> vec3<f32> {
    if (open <= 0.0 || !floats) { return under_it; }
    var c = under_it;
    let wide = window.x / unit;
    let x = at.x / unit;
    let round_trip = TAU * turn;
    // Quieter under a list, and more so behind its columns of numbers.
    let strength = 1.25 * open * mix(1.0, 0.55 * (1.0 - 0.45 * ease(520.0, 600.0, at.x * 960.0 / window.x)), under);

    var layers = vec2<f32>(0.0);
    for (var i = 0; i < RISING; i++) {
        let b = BUBBLE[i];
        let down = s.y - rune_param(RISEN + u32(i));
        if (abs(down) > 3.0 * b.y + 2.0) { continue; }
        let layer = u32(abs(b.w)) - 1u;
        let p = vec2<f32>(x - across(b.x, wide) - sign(b.w) * rune_param(SWAYS + layer), down);
        if (abs(p.x) > 3.0 * b.y + 2.0) { continue; }
        var air = 0.0;
        if (b.z == 0.0) {
            air = cover(length(p) - b.y);
        } else {
            air = lump(p, b.y, b.z, round_trip * f32(12 + 3 * i % 5));
        }
        // By name: Windows' shader compiler takes no part of a vector by its number, to write to.
        let shows = air * fits_under(b.y);
        if (layer == 0u) { layers.x = max(layers.x, shows); } else { layers.y = max(layers.y, shows); }
    }
    // They're gone before the surface.
    layers *= ease(45.0, 120.0, s.y);
    c = mix(c, tone(BUBBLES), strength * AIR.x * layers.x);
    c = mix(c, tone(BUBBLES), strength * AIR.y * layers.y);

    let two = vec2<f32>(sin(round_trip * 5.0), cos(round_trip * 7.0));
    for (var i = 0; i < SHARDS; i++) {
        let g = SHARD[3 * i];
        let sways = SHARD[3 * i + 2];
        let p = vec2<f32>(x - across(g.x, wide) - dot(sways.xy, two), s.y - rune_param(HANGS + u32(i)));
        if (dot(p, p) > 5.0 * g.y * g.y) { continue; }
        let how = SHARD[3 * i + 1];
        let looks = how.z + max(how.w, 0.0) * two.x + max(-how.w, 0.0) * two.y;
        c = shard(c, p, how.x + how.y * round_trip, g.y, looks, sways.z, g.z * strength * fits_under(g.y));
    }
    return c;
}

// How much of a shape of radius `r` shows: nothing the size of a letter lies under a list.
fn fits_under(r: f32) -> f32 { return 1.0 - under * ease(13.0, 8.0, r); }

// Whether anything is afloat here: what the helper found for this pixel's square, or yes if there's no helper.
var<private> floats: bool;

// Whether anything afloat may be within `half` points of `at`, either way: the helper asks for each square of pixels.
fn afloat_near(s: vec2<f32>, at: vec2<f32>, half: f32) -> bool {
    let wide = window.x / unit;
    let x = at.x / unit;
    let h = half / unit + 0.01;
    let round_trip = TAU * turn;
    var any = false;
    for (var i = 0; i < RISING; i++) {
        let b = BUBBLE[i];
        let layer = u32(abs(b.w)) - 1u;
        let p = vec2<f32>(x - across(b.x, wide) - sign(b.w) * rune_param(SWAYS + layer), s.y - rune_param(RISEN + u32(i)));
        if (max(abs(p.x), abs(p.y)) <= 3.0 * b.y + 2.0 + h) { any = true; }
    }
    let two = vec2<f32>(sin(round_trip * 5.0), cos(round_trip * 7.0));
    for (var i = 0; i < SHARDS; i++) {
        let g = SHARD[3 * i];
        let sways = SHARD[3 * i + 2];
        let p = vec2<f32>(x - across(g.x, wide) - dot(sways.xy, two), s.y - rune_param(HANGS + u32(i)));
        // A corner of the square is that much further than its side.
        if (length(p) <= 2.2361 * g.y + 1.4143 * h) { any = true; }
    }
    return any;
}
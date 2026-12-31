// Persona 3 Reload's Full Moon (full_moon/mod.rs): the moon seen from under water. scene.wgsl lays it together, with
// the surface at the top (surface.wgsl) and what floats in the water (afloat.wgsl); shading.wgsl is before this and has the
// names used here.
//
// The moon is never drawn bent. A field of small waves gives every pixel a slope; the pixel looks up through it and sees
// whatever hangs where the bent ray lands. Weak slopes only stir the moon's edge. Steep ones, further down, throw loose
// flecks of it across the water, which close up again by themselves.

// Points from the window's top to the waterline the list hangs under.
const LINE: f32 = 46.0;

// A wave of the widest kind: long across and short down, as water seen at a low angle is.
const WAVE: vec2<f32> = vec2<f32>(111.54, 32.11);
// How far a slope of one bends what's seen through it.
const BEND: vec2<f32> = vec2<f32>(76.8, 105.6);
// How much of that the water does (the user, 2026-12-28: 30%): to the moon's outline, to its markings, to the light under
// it, and to loose pieces above and beside it.
const OUTLINE: f32 = 0.30;
const MARKINGS: f32 = 0.453;
const BELOW: f32 = 0.912;
const BESIDE: f32 = 0.276;
// How much the widest wave takes part in bending the moon, which pushes whole sides in and out, and the finest one; and how
// much more some stretches of its edge stir than others, so its teeth aren't as regular as a saw's.
const WIDEST: f32 = 1.363;
const FINEST: f32 = 0.5;
const PATCHY: f32 = 0.75;
// Further than this from its middle, in its radii, the moon is bent by the whole slope alone.
const WHOLE: f32 = 1.9;
// Further to the moon's left than this no fleck of it is ever seen (494 at most, sampled every second of the loop), so the
// waves aren't worked out there.
const REACH: f32 = 560.0;

// Whether the water is lively, or calm.
var<private> quick: bool;

// ---- noise

// Smooth noise, about -1 to 1, and its slope: the value in x, the slope in yz.
fn sloped_noise(p: vec2<f32>, n: u32) -> vec3<f32> {
    let i = vec2<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    // Which way each corner of the cell slopes.
    let ways = TAU * dice4(i, n);
    let x = cos(ways);
    let y = sin(ways);
    let a = vec2<f32>(x.x, y.x);
    let b = vec2<f32>(x.y, y.y);
    let c = vec2<f32>(x.z, y.z);
    let d = vec2<f32>(x.w, y.w);
    let av = dot(a, f);
    let bv = dot(b, f - vec2<f32>(1.0, 0.0));
    let cv = dot(c, f - vec2<f32>(0.0, 1.0));
    let dv = dot(d, f - vec2<f32>(1.0, 1.0));
    let twist = av - bv - cv + dv;
    let slope = a + u.x * (b - a) + u.y * (c - a) + u.x * u.y * (a - b - c + d) + du * (u.yx * twist + vec2<f32>(bv, cv) - av);
    return 1.5 * vec3<f32>(av + u.x * (bv - av) + u.y * (cv - av) + u.x * u.y * twist, slope);
}

// ---- the helper's picture (helper.wgsl, shading.wgsl)
//
// The waves and the surface's patches change slowly from left to right. The helper works them out for every pixel down and
// only every few units across, in columns, and the scene draws a smooth curve through the four nearest. That's good enough
// for the light on the water, and not for where an edge is: near the moon's outline, a loose piece of it or a patch's edge
// the scene works them out itself, as it does everywhere if it has no helper.
//
// From its left the helper's picture has: a pixel for each square of the scene's, which says whether anything floats there
// (afloat.wgsl), how many columns `further` is, and THERE; COLUMNS pixels of columns, from just left of where the waves
// begin to the window's right edge, with the waves' slope and the train; then columns of the same kind from the window's
// left edge, with the waves' fine slope and how far inside a patch of each tone the pixel is. The columns are as many
// whatever a point is in pixels, so they're as near each other in the scene. Where the picture hasn't room for them all
// (`roomy`) it isn't THERE.

// How many pixels wide the first columns are (mod.rs has the same, in points).
const COLUMNS: f32 = 256.0;
// What the helper says where it's there and holds numbers as they are: a picture of 8 bits a color can't.
const THERE: f32 = 1.5;
// How near an edge may be, as the curve has it, for the pixel to be worked out in full: the moon's or a loose piece's, in
// units, and a patch's, in its own measure.
const MOON_NEAR: f32 = 6.0;
const EDGE_NEAR: f32 = 0.1;

// Whether there's a helper to read.
var<private> aided: bool;
// How many columns left of the first kind the second begins: at the window's left edge.
var<private> further: i32;

// Units from one column to the next.
fn pitch() -> f32 { return (REACH - MOON.x) / (COLUMNS - 4.0); }

// How many pixels wide the squares are in the helper's picture, and the first columns.
fn squares_wide() -> i32 { return i32((ceil(window.x / f32(COARSE)) + 1.0) * u_rune.scale); }
fn columns_wide() -> i32 { return i32(COLUMNS); }

// How many columns left of the first kind the second begins, as the helper works it out.
fn columns_further() -> f32 { return max(ceil((window.x / unit + MOON.x - REACH) / pitch()), 0.0); }

// Whether a helper's picture `wide` pixels wide has room for all its columns. It hasn't where a point is less than a pixel,
// nor in a window so small that the picture would be wider than it, and cut.
fn roomy(wide: f32) -> bool {
    return f32(squares_wide() + 2 * columns_wide()) + columns_further() + 1.0 <= min(wide, window.x * u_rune.scale);
}

// How far across the column `i` is, in units.
fn column_at(i: i32) -> f32 { return MOON.x - REACH + f32(i - 1) * pitch(); }

// A curve through the four columns from `px` on, weighed by `w`.
fn curve(px: vec2<i32>, w: vec4<f32>) -> vec4<f32> {
    return w.x * helped(px) + w.y * helped(px + vec2<i32>(1, 0)) + w.z * helped(px + vec2<i32>(2, 0)) + w.w * helped(px + vec2<i32>(3, 0));
}

struct Fields {
    // The waves' slope, and the train.
    waves: vec4<f32>,
    // Their fine slope, and how far inside a patch of each tone it is.
    rest: vec4<f32>,
}

// What the helper has for the pixel at `s`: the waves if it's `near_moon`, the rest if `more`.
fn fields(s: vec2<f32>, near_moon: bool, more: bool) -> Fields {
    let x = (s.x - MOON.x + REACH) / pitch() + 1.0;
    let column = floor(x);
    let t = x - column;
    let w = vec4<f32>(((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t);
    let first = vec2<i32>(squares_wide() + i32(column) - 1, here.y);
    var f: Fields;
    if (near_moon) { f.waves = curve(first, w); }
    if (more) { f.rest = curve(first + vec2<i32>(columns_wide() + further, 0), w); }
    return f;
}

// How far the ripples that pass over the moon in trains have come, 0 to 1: calm between them.
fn train_at(s: vec2<f32>) -> f32 {
    return 0.5 + 0.5 * sloped_noise(s / vec2<f32>(420.0, 150.0) + gone(vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0)), 33u).x;
}

// ---- the waves

struct Waves {
    slope: vec2<f32>,
    // The slope with little of the widest wave, which would push half the moon aside at once; none far from the moon.
    fine_slope: vec2<f32>,
}

// How far a wave has gone, in its cells: as far as given in 16 seconds, in calm water or in quick. A whole number, so the
// loop has no seam.
fn gone(calm: vec2<f32>, lively: vec2<f32>) -> vec2<f32> { return select(calm, lively, quick) * seconds / 16.0; }

// The waves at `s`: three sizes of them, each going its own way. Their fine slope is worked out as far as it's looked at,
// and `beyond` units further.
fn waves(s: vec2<f32>, beyond: f32) -> Waves {
    let t = seconds / 16.0;
    var p = s / WAVE;
    // A slow bend first, so no wave runs straight.
    p += sloped_noise(p * vec2<f32>(0.31, 0.27) + vec2<f32>(t, -t), 11u).yz * 0.34;
    let a = sloped_noise(p + gone(vec2<f32>(1.0, -1.0), vec2<f32>(1.0, -2.0)), 21u);
    let turn_b = mat2x2<f32>(0.88, 0.47, -0.47, 0.88);
    let b = sloped_noise(turn_b * p * 1.9 + gone(vec2<f32>(-2.0, -1.0), vec2<f32>(-3.0, -2.0)), 22u);
    let turn_c = mat2x2<f32>(0.94, -0.34, 0.34, 0.94);
    let c = sloped_noise(turn_c * p * 3.7 + gone(vec2<f32>(2.0, -2.0), vec2<f32>(4.0, -3.0)), 23u);
    let b_slope = b.yz * turn_b;
    let c_slope = c.yz * turn_c;
    var w: Waves;
    w.slope = a.yz + 0.42 * b_slope + 0.11 * c_slope;
    if (length(s - MOON.xy) < MOON.z * WHOLE + beyond) {
        let stirs = 2.0 * ease(-0.32, 0.32, sloped_noise(p * vec2<f32>(0.43, 0.40) + gone(vec2<f32>(1.0, -1.0), vec2<f32>(2.0, -1.0)), 24u).x) - 1.0;
        w.fine_slope = 0.20 * WIDEST * a.yz + (0.55 * b_slope + 0.13 * FINEST * c_slope) * (1.0 + PATCHY * stirs);
    }
    return w;
}

// Where the list hangs under the waterline, a slow wave under the toolbar; 0 or 1, and in between on its edge.
fn below_line(at: vec2<f32>) -> f32 {
    if (abs(at.y - LINE) > 9.0) { return step(LINE, at.y); }
    let wave = sloped_noise(vec2<f32>(at.x / 210.0 + seconds / 16.0, 1.3), 31u).x * 3.4
        + sloped_noise(vec2<f32>(at.x / 83.0 - seconds / 16.0, 2.6), 32u).x * 1.3;
    return clamp((at.y - LINE - wave) * u_rune.scale + 0.5, 0.0, 1.0);
}

// ---- the colors, which it's given (shades.rs)

// A color as it is here: each has another under the list.
fn tone(at: u32) -> vec3<f32> {
    // Most of a window is wholly one or the other.
    if (under >= 1.0) { return color(at + 1u); }
    if (under <= 0.0) { return color(at); }
    return mix(color(at), color(at + 1u), under);
}

fn water_color(y: f32) -> vec3<f32> {
    var c = vec3<f32>(0.0);
    if (under < 1.0) {
        c = mix(color(WATER), color(WATER + 1u), ease(0.0, 0.17, y));
        c = mix(c, color(WATER + 2u), ease(0.13, 0.32, y));
        c = mix(c, color(WATER + 3u), ease(0.28, 0.58, y));
        c = mix(c, color(WATER + 4u), ease(0.55, 1.0, y));
        if (under <= 0.0) { return c; }
    }
    let listed = mix(color(WATER_LISTED), color(WATER_LISTED + 1u), ease(0.06, 0.40, y));
    return mix(c, mix(listed, color(WATER_LISTED + 2u), ease(0.36, 1.0, y)), under);
}

// ---- the moon

// Where the pixel's ray lands, from the moon's middle: for its outline, and for its markings. `train` is `train_at` here.
struct Seen {
    outline: vec2<f32>,
    markings: vec2<f32>,
    // For its glow, which is bent only a little.
    glow: vec2<f32>,
}

fn seen(s: vec2<f32>, w: Waves, train: f32) -> Seen {
    let q = s - MOON.xy;
    let r = length(q);
    let radius = MOON.z;
    let slope = mix(w.fine_slope, w.slope, ease(radius * (1.0 - 0.2 * OUTLINE), radius * WHOLE, r));
    let much = mix(0.26, 0.55, ease(0.15, 0.85, train));
    let loose = mix(BESIDE, BELOW, ease(-radius * 0.2, radius * 0.95, q.y));
    let off = ease(radius * 1.02, radius * 1.7, r);
    let trail = 1.1 * ease(radius * 0.5, radius * 3.2, r) * mix(OUTLINE, loose, ease(radius * 0.97, radius * 1.30, r));
    let outline = slope * BEND * (much * mix(OUTLINE, loose, off) + trail);
    var out: Seen;
    out.outline = q + outline;
    out.markings = q + slope * BEND * (much * mix(MARKINGS, loose, off) + trail);
    // Straight where the rays aren't worked out, and up to there little by little.
    out.glow = q + outline * 0.45 * ease(-REACH, 100.0 - REACH, q.x);
    return out;
}

// 1 where `x` is above 0, with an edge a pixel soft.
fn flat_edge(x: f32) -> f32 {
    let w = 0.7 * length(vec2<f32>(dpdx(x), dpdy(x))) + 1e-4;
    return ease(-w, w, x);
}

fn blot(p: vec2<f32>, middle: vec2<f32>, half_size: vec2<f32>) -> f32 {
    let d = (p - middle) / half_size;
    return exp(-dot(d, d) * 0.72);
}

// The moon's face in two flat tones, `z` from its middle; `rim` is how much of its pale rim is here.
fn face(z: vec2<f32>, rim: f32, far: f32) -> vec3<f32> {
    let p = z / MOON.z;
    let fray = sloped_noise(p / 0.34 + vec2<f32>(1.2, 8.1), 52u).x;
    let v = p + vec2<f32>(0.05, 0.04) * fray;
    let n = blot(v, vec2<f32>(0.34, -0.44), vec2<f32>(0.24, 0.26)) + blot(v, vec2<f32>(0.06, -0.06), vec2<f32>(0.28, 0.15))
        + blot(v, vec2<f32>(-0.48, 0.24), vec2<f32>(0.30, 0.24)) + 0.8 * blot(v, vec2<f32>(-0.42, -0.36), vec2<f32>(0.17, 0.14))
        + 0.7 * blot(v, vec2<f32>(0.50, 0.36), vec2<f32>(0.17, 0.11));
    let seas = 0.65 * ease(0.45, 0.59, n);
    var open = mix(mix(color(FACE), color(SEAS), seas * 0.8), color(RIM), rim * 0.75);
    var listed = mix(color(FACE + 1u), color(SEAS + 1u), seas * 0.9);
    listed = mix(listed, color(RIM + 1u), ease(-MOON.z * 0.45, 0.0, length(z) - MOON.z) * 0.6);
    // Flecks far from the moon carry less of its light.
    open = mix(open, color(FLECKS), far * 0.8);
    listed = mix(listed, color(FLECKS + 1u), far * 0.8);
    return mix(open, listed, under);
}

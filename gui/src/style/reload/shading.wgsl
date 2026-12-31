// What the scenes of both looks have in common (dark_hour, full_moon): the clock, a window's place in units of its scene,
// the moon, noise, and what keeps the light down under a list. It's put before each of their shaders.
//
// `at` is in points from the window's top left. `s` is in units of the scene, from the window's top RIGHT corner: one is
// `unit` points; a wider window shows more of it on the left, and a higher one more at its foot. A signed
// distance is in units too, below 0 inside.
//
// Everything that moves goes round a whole number of times in LOOP seconds, and noise repeats every 32 cells, so the loop
// has no seam. Every loop in the code ends at a number: a shader that never ends hangs the machine's graphics.

const TAU: f32 = 6.2831853;
const LOOP: f32 = 512.0;
// The scene is GROWN times its drawn size in any window with room for it, so the moon is the same in all of them. In one that
// shows less of the scene than FITS, which the moon needs round it, it's as much smaller.
const GROWN: f32 = 1.5;
const FITS: vec2<f32> = vec2<f32>(384.0, 420.0);
// The moon's middle, and its radius.
const MOON: vec3<f32> = vec3<f32>(-192.0, 146.0, 132.0);

// The window's size in points: what's shaded may be only a strip of it (scenery.rs).
var<private> window: vec2<f32>;
var<private> unit: f32;
// Pixels in one unit.
var<private> fine: f32;
var<private> turn: f32;
var<private> seconds: f32;
// How much of the list's veil lies here, 0 to 1.
var<private> under: f32;

// Sets the clock to `at`, 0 to 1 through the loop.
fn set_clock(at: f32) {
    turn = at;
    seconds = turn * LOOP;
}

// Sets the window's size, and says where in it a pixel is: `uv` in a strip that begins `top` points down a window `high`
// points high, or in the whole window if that's 0.
fn placed(uv: vec2<f32>, top: f32, high: f32) -> vec2<f32> {
    window = vec2<f32>(u_rune.size.x, select(u_rune.size.y, high, high > 0.0));
    return uv * u_rune.size + vec2<f32>(0.0, top);
}

// Sets up the scene for the window; the pixel at `at` in units of it.
fn set_scene(at: vec2<f32>) -> vec2<f32> {
    unit = min(GROWN, min(window.x / FITS.x, window.y / FITS.y));
    fine = unit * u_rune.scale;
    return vec2<f32>(at.x - window.x, at.y) / unit;
}

// ---- the helper: a small picture a scene's shader has under its own, from its top left corner, worked out just before it
// by a shader of its own (scenery.rs). A pixel of it is for a square of the scene's pixels.

// Pixels along such a square's side (scenery.rs has the same).
const COARSE: i32 = 16;
// The scene's pixel this is, from its top left.
var<private> here: vec2<i32>;

// The helper's pixel `px`; nothing where there's no helper.
fn helped(px: vec2<i32>) -> vec4<f32> { return textureLoad(t_src, px - vec2<i32>(floor(u_rune.layer_offset)), 0); }

fn hex(c: u32) -> vec3<f32> {
    return vec3<f32>(f32((c >> 16u) & 255u), f32((c >> 8u) & 255u), f32(c & 255u)) / 255.0;
}

// A color it's given, by its place.
fn color(at: u32) -> vec3<f32> { return hex(u32(rune_param(at))); }

fn sq(x: f32) -> f32 { return x * x; }

// 0 at `a`, 1 at `b`, eased, with `a` on either side of `b` (`smoothstep` promises that only for a < b).
fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn turned(p: vec2<f32>, by: f32) -> vec2<f32> {
    let c = cos(by);
    let s = sin(by);
    return vec2<f32>(c * p.x - s * p.y, s * p.x + c * p.y);
}

// How much of the pixel a shape covers.
fn cover(d: f32) -> f32 { return clamp(0.5 - d * fine, 0.0, 1.0); }

fn hash(p: vec2<i32>, n: u32) -> u32 {
    var x = (u32(p.x & 31) * 8209u + u32(p.y & 31) * 131u + n * 7919u + 4293889u) * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return (x >> 22u) ^ x;
}

fn dice(p: vec2<i32>, n: u32) -> f32 { return f32(hash(p, n) & 0xffffu) / 65535.0; }

// `dice` of the four corners of a cell of noise at once: `p`, the one right of it, the one under it, and the one across.
// It's `hash` with its sum multiplied out (8209 and 131 times 747796405, in 32 bits), so most of it is worked out once.
fn dice4(p: vec2<i32>, n: u32) -> vec4<f32> {
    let x = vec2<u32>(vec2<i32>(p.x, p.x + 1) & vec2<i32>(31)) * 1152422661u;
    let y = vec2<u32>(vec2<i32>(p.y, p.y + 1) & vec2<i32>(31)) * 3472048543u;
    var h = vec4<u32>(x + y.x, x + y.y) + (n * 7919u + 4293889u) * 747796405u + 2891336453u;
    h = ((h >> ((h >> vec4<u32>(28u)) + 4u)) ^ h) * 277803737u;
    return vec4<f32>(((h >> vec4<u32>(22u)) ^ h) & vec4<u32>(0xffffu)) / 65535.0;
}

fn dice2(p: vec2<i32>, n: u32) -> vec2<f32> {
    let x = hash(p, n);
    return vec2<f32>(f32(x & 0xffffu), f32((x >> 16u) & 0xffffu)) / 65535.0;
}

fn light(linear: vec3<f32>) -> f32 { return dot(linear, vec3<f32>(0.2126, 0.7152, 0.0722)); }

// Nothing is brighter than `most`: tones darker than the part `stays` of it stay as they are, light ones press up against it.
fn held(c: vec3<f32>, most: f32, stays: f32) -> vec3<f32> {
    let free = most * stays;
    // A square is a little more than the light it stands for, or 0.002 less at worst: enough to tell most tones are free.
    if (light(c * c) + 0.002 <= free) { return c; }
    let linear = rune_srgb_to_linear(c);
    let l = light(linear);
    if (l <= free) { return c; }
    let rest = most - free;
    return rune_linear_to_srgb(linear * (free + rest * (1.0 - exp(-(l - free) / rest))) / l);
}

// The other way round, by day: nothing is darker than `least`. Light tones stay as they are, dark ones press down against it.
fn raised(c: vec3<f32>, least: f32, stays: f32) -> vec3<f32> {
    let most = 1.0 - least;
    let free = most * stays;
    let linear = rune_srgb_to_linear(c);
    let l = 1.0 - light(linear);
    if (l <= free) { return c; }
    let rest = most - free;
    return rune_linear_to_srgb(1.0 - (1.0 - linear) * (free + rest * (1.0 - exp(-(l - free) / rest))) / l);
}

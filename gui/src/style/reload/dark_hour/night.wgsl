// What's in Persona 3 Reload's Dark Hour (mod.rs): the sky with its stars and clouds, still water under it, what the wind
// carries, and the list's veil. The moon's face is moon.wgsl, and scene.wgsl lays it all together.
//
// shading.wgsl is before all of them, and says what the names used here are.

// How far down the window the horizon is.
const HORIZON: f32 = 0.78;
// Points from the window's top to where the list's veil begins. It's whole 9 further, just before the column titles.
const LIST: f32 = 41.0;

// The window's foot and the horizon, in units.
var<private> foot: f32;
var<private> shore: f32;
// Where a unit is more than a point stars and ripples grow only as the root of the scene: so many times smaller they are than
// all else in it. What the wind carries is as the root of that.
var<private> smaller: f32;
var<private> blown_smaller: f32;

// Sets up the scene for the window; the pixel at `at` in units of it.
fn set_night(at: vec2<f32>) -> vec2<f32> {
    let s = set_scene(at);
    foot = window.y / unit;
    shore = HORIZON * foot;
    smaller = sqrt(max(unit, 1.0));
    blown_smaller = sqrt(smaller);
    return s;
}

// ---- helpers

fn by_day() -> bool { return rune_param(3u) > 0.5; }

// 1 at `middle`, gone by about twice `wide` from it.
fn bump(x: f32, middle: f32, wide: f32) -> f32 { return exp(-sq((x - middle) / wide)); }

// Smooth noise, 0 to 1.
fn noise(p: vec2<f32>, n: u32) -> f32 {
    let i = vec2<i32>(floor(p));
    var f = p - floor(p);
    f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let corners = dice4(i, n);
    let sides = mix(corners.xz, corners.yw, f.x);
    return mix(sides.x, sides.y, f.y);
}

// Each finer layer of a cloud's noise is turned and grown by whole numbers, so no grid shows and the loop still closes.
fn finer(p: vec2<f32>) -> vec2<f32> { return vec2<f32>(2.0 * p.x - p.y, p.x + 2.0 * p.y); }

fn wisp(p: vec2<f32>, n: u32) -> f32 {
    let p2 = finer(p);
    let p3 = finer(p2);
    return noise(p, n) * 0.50 + noise(p2, n + 1u) * 0.27 + noise(p3, n + 2u) * 0.15 + noise(finer(p3), n + 3u) * 0.08;
}

// The same, or 0 as soon as it can't be more than `least`: most of a clear sky ends after two layers.
fn wisp_above(p: vec2<f32>, n: u32, least: f32) -> f32 {
    var d = noise(p, n) * 0.50;
    if (d + 0.50 <= least) { return 0.0; }
    let p2 = finer(p);
    d += noise(p2, n + 1u) * 0.27;
    if (d + 0.23 <= least) { return 0.0; }
    let p3 = finer(p2);
    d += noise(p3, n + 2u) * 0.15;
    if (d + 0.08 <= least) { return 0.0; }
    return d + noise(finer(p3), n + 3u) * 0.08;
}

// The same as `wisp` with its two finest layers left out.
fn soft_wisp(p: vec2<f32>, n: u32) -> f32 { return noise(p, n) * 0.50 + noise(finer(p), n + 1u) * 0.27 + 0.115; }

// ---- the sky

// The dice repeat every 32 cells: other dice for each such square of them, or a large window has the same sky twice.
fn star_dice(id: vec2<i32>) -> u32 { return u32(((id.x >> 5u) & 7) * 3 + ((id.y >> 5u) & 7) * 29) * 8u; }

fn stars(p: vec2<f32>) -> f32 {
    let g = p / 17.0;
    let id = vec2<i32>(floor(g));
    let n = star_dice(id);
    if (dice2(id, 71u + n).x > 0.34) { return 0.0; }
    let z = dice2(id, 72u + n);
    let bright = (0.35 + 0.65 * z.x * z.x) * (0.7 + 0.3 * sin(TAU * (turn * 2.0 * floor(40.0 + 60.0 * z.y) + z.x)));
    let r = (0.35 + 0.75 * z.x * z.x) / 17.0;
    return bright * ease(r + 0.045, r * 0.6, length(g - vec2<f32>(id) - 0.2 - 0.6 * dice2(id, 73u + n)));
}

// The sky with its stars and the moon.
fn sky(s: vec2<f32>) -> vec3<f32> {
    let y = s.y / foot;
    let d = length(s - MOON.xy) - MOON.z;
    let disc = cover(d);
    var c = vec3<f32>(0.0);
    if (disc < 1.0) {
        c = mix(color(SKY), color(SKY + 1u), ease(0.0, 0.45, y));
        c = mix(c, color(SKY + 2u), ease(0.35, 1.0, y));
        let clear = ease(0.0, 60.0, d) * (1.0 - ease(0.50, 0.80, y));
        if (clear > 0.0 && (near & STARS_NEAR) != 0u) { c += color(STARS) * (255.0 / 200.0) * stars(s * smaller) * clear * 0.85; }
        let away = max(d, 0.0);
        c = mix(c, color(GLOW), 0.50 * exp(-away / 26.0) + 0.26 * exp(-away / 90.0) + 0.14 * exp(-away / 260.0));
    }
    if (disc > 0.0) { c = mix(c, moon((s - MOON.xy) / MOON.z), disc); }
    return c;
}

// ---- clouds

// Which way the moon is from a place, and how strongly it lights a cloud there, 0 to 1.
fn moonward(s: vec2<f32>) -> vec3<f32> {
    let to = MOON.xy - s;
    let away = length(to);
    return vec3<f32>(to / max(away, 1.0), exp(-max(away - MOON.z, 0.0) / 210.0));
}

// A flat layer of cloud high above: broad and slow overhead, ever thinner and flatter further off, gone before the horizon.
fn high_cloud(c: vec3<f32>, s: vec2<f32>) -> vec3<f32> {
    // Up from the horizon, as if that were 468 units down.
    let up = (1.0 - s.y / shore) * 468.0;
    if (up < 40.0) { return c; }
    let z = 100.0 / (up + 14.0);
    var p = vec2<f32>((s.x + 430.0) * z / 66.0 + seconds / 16.0, z * 11.0);
    p += (vec2<f32>(noise(p * 2.0 + 3.0, 351u), noise(p * 2.0 + 17.0, 352u)) - 0.5) * vec2<f32>(0.55, 0.30);
    let d = wisp_above(p, 353u, 0.605) - 0.605;
    let a = ease(0.0, 0.30, d) * ease(40.0, 150.0, up) * ease(470.0, 300.0, up);
    if (a <= 0.003) { return c; }
    // Thinner towards the moon is brighter.
    let to = moonward(s);
    let thinner = d - soft_wisp(p + to.xy * vec2<f32>(0.20, 0.26), 353u) + 0.605;
    let f = 0.36 + thinner * 1.9 + 0.34 * to.z - 0.4 * ease(0.2, 0.5, d);
    var b = mix(color(CLOUD), color(CLOUD + 1u), ease(0.08, 0.46, f));
    b = mix(b, color(CLOUD + 2u), ease(0.42, 0.90, f));
    b = mix(b, color(CLOUD + 3u), to.z * ease(0.62, 1.05, f));
    return mix(c, b, a * 0.62);
}

// A long thin strip before the moon.
fn strip(c: vec3<f32>, s: vec2<f32>) -> vec3<f32> {
    let much = 0.80 * bump(s.y, 226.0 + 0.07 * (s.x - MOON.x), 20.0);
    if (much <= 0.02) { return c; }
    let thin = 0.62 * much - 0.62;
    var p = vec2<f32>(s.x / 4.6, s.y) / 60.0 + vec2<f32>(seconds / 4.0, 0.0);
    p += (vec2<f32>(noise(p * 2.0 + 3.0, 336u), noise(p * 2.0 + 17.0, 337u)) - 0.5) * vec2<f32>(0.50, 0.38);
    let d = wisp_above(p, 331u, 0.20 - thin) + thin;
    let a = ease(0.20, 0.52, d);
    if (a <= 0.003) { return c; }
    let to = moonward(s);
    let thinner = d - soft_wisp(p + to.xy * vec2<f32>(0.16, 0.22), 331u) - thin;
    let f = 0.42 + thinner * 2.1 + 0.30 * to.z - 0.5 * ease(0.38, 0.72, d) * (1.0 - 0.4 * to.z);
    var b = mix(color(STRIP), color(STRIP + 1u), ease(0.08, 0.46, f));
    b = mix(b, color(STRIP + 2u), ease(0.42, 0.86, f));
    b = mix(b, color(STRIP + 3u), to.z * ease(0.60, 1.05, f + 0.12 * (1.0 - a)));
    return mix(c, b, a * 0.45);
}

// The haze over the horizon, lighter under the moon.
fn haze(s: vec2<f32>) -> vec3<f32> {
    return mix(color(HAZE), color(HAZE + 1u), 0.62 * exp(-abs(s.x - MOON.x) / 260.0));
}

// ---- the water

// Still water, with the moon's light on it.
fn water(s: vec2<f32>) -> vec3<f32> {
    let d = max(s.y - shore, 0.0);
    var c = mix(haze(s) * select(0.80, 0.94, by_day()), color(SEA), ease(0.0, 26.0, d));
    c = mix(c, color(SEA + 1u), ease(10.0, 125.0, d));
    // Ripples, smaller and closer the further off.
    let x = s.x * smaller / (1.0 + d * 0.045);
    let y = log(1.0 + d * 0.05) * smaller;
    let n = noise(vec2<f32>(x / 40.0 + seconds / 8.0, y * 17.0 - seconds / 4.0), 231u) * 0.66
        + noise(vec2<f32>(x / 15.0 - seconds / 8.0, y * 33.0 + seconds / 4.0), 233u) * 0.34;
    let path = 0.38 * bump(s.x, MOON.x, 64.0 + d * 0.55);
    c = mix(c, color(RIPPLE), ease(0.0, 0.02, n - 0.66) * 0.85);
    c = mix(c, color(RIPPLE + 1u), ease(0.0, 0.02, n - 0.90 + path));
    return mix(c, color(RIPPLE + 2u), ease(0.0, 0.02, n - 0.98 + path));
}

// ---- what the wind carries

// One size of it: how large a cell is, how far it drifts in quarters of a cell a second, the share of cells with one in
// them, and how far the whole layer is shifted.
struct Wind {
    cell: f32,
    drift: vec2<f32>,
    n: u32,
    keep: f32,
    shift: f32,
}

// Functions and not constants: Rune writes a constant before the structure it's of, and Metal turns that down.
fn large_feathers() -> Wind { return Wind(112.0, vec2<f32>(1.0, 0.5), 131u, 0.34, 0.0); }
fn small_feathers() -> Wind { return Wind(64.0, vec2<f32>(2.0, 1.0), 141u, 0.16, 31.0); }
fn few_flakes() -> Wind { return Wind(54.0, vec2<f32>(2.0, 0.5), 215u, 0.16, 13.0); }

fn in_cells(p: vec2<f32>, w: Wind) -> vec2<f32> { return (p + w.shift) / w.cell + w.drift * seconds / 4.0; }

// Whether a pixel `from` the middle of something `size` large is too far away to be in it, though it swings by `swing`.
fn clear_of(from: vec2<f32>, size: f32, swing: f32) -> bool { return length(from) > size * 1.6 + swing + 1.5 / fine; }

// Feathers: a bent vane on a shaft, tumbling.
fn feathers(p: vec2<f32>, w: Wind) -> f32 {
    var most = 0.0;
    let g = in_cells(p, w);
    let b = vec2<i32>(floor(g - 0.5));
    let thrown = dice4(b, w.n);
    if (all(thrown > vec4<f32>(w.keep))) { return 0.0; }
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let id = b + vec2<i32>(i, j);
            if (thrown[2 * j + i] > w.keep) { continue; }
            let o = dice2(id, w.n + 1u);
            let z = dice2(id, w.n + 2u);
            let size = w.cell * (0.075 + 0.10 * z.x * z.x);
            let middle = vec2<f32>(id) + 0.08 + 0.84 * o;
            if (clear_of((g - middle) * w.cell, size, 0.121 * w.cell)) { continue; }
            let phase = TAU * (turn * 2.0 * floor(18.0 + 14.0 * z.y) + z.x);
            let from = (g - middle - vec2<f32>(0.11 * sin(phase), 0.05 * sin(2.0 * phase))) * w.cell;
            if (clear_of(from, size, 0.0)) { continue; }
            let spin = o.y * TAU + 0.8 * sin(phase + 1.0) + TAU * turn * 4.0 * floor(4.0 * z.y - 1.5);
            let q = turned(from, -spin) / size;
            let u = q.x;
            if (abs(u) > 1.35) { continue; }
            let v = q.y - (0.18 + 0.45 * o.x) * select(-1.0, 1.0, z.y > 0.5) * (u * u - 0.35);
            let open = 0.35 + 0.65 * abs(cos(phase * 0.5 + o.x * 3.0));
            var wide = select(0.24, 0.36, v > 0.0) * open * pow(max(0.0, 1.0 - u * u), 0.55) * (0.75 + 0.35 * u);
            // Barbs that have parted.
            let slit = ease(0.16, 0.0, abs(fract(u * 2.1 + abs(v) * 1.5 + o.x) - 0.5)) * ease(0.05, 0.2, abs(v));
            wide *= 1.0 - 0.55 * slit * step(-0.6, u);
            var d = abs(v) - wide;
            if (u < -0.8) { d = select(9.0, abs(v) - 0.03, u > -1.3); }
            if (u > 1.0) { d = 9.0; }
            most = max(most, cover(d * size));
        }
    }
    return most;
}

// Black flakes, thicker along one long ribbon.
fn flakes(p: vec2<f32>, w: Wind) -> f32 {
    var most = 0.0;
    let g = in_cells(p, w);
    let b = vec2<i32>(floor(g - 0.5));
    let thrown = dice4(b, w.n) / w.keep;
    if (all(thrown > vec4<f32>(1.13))) { return 0.0; }
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let id = b + vec2<i32>(i, j);
            let kept = thrown[2 * j + i];
            if (kept > 1.13) { continue; }
            let o = dice2(id, w.n + 1u);
            let z = dice2(id, w.n + 2u);
            let size = w.cell * (0.035 + 0.075 * z.x * z.x);
            let middle = vec2<f32>(id) + 0.05 + 0.90 * o;
            if (clear_of((g - middle) * w.cell, size, 0.13 * w.cell)) { continue; }
            // The ribbon goes with the scene's own size.
            let place = (vec2<f32>(id) + 0.5 - w.drift * seconds / 4.0) * w.cell / blown_smaller;
            let ribbon = 175.0 + 95.0 * sin(place.x / 230.0 + TAU * turn * 12.0) + place.x * 0.10;
            if (kept > 0.18 + 0.95 * bump(place.y, ribbon, 105.0)) { continue; }
            let phase = TAU * (turn * 2.0 * floor(40.0 + 50.0 * z.y) + z.x);
            let from = (g - middle - vec2<f32>(0.10 * sin(phase), 0.13 * cos(phase))) * w.cell;
            if (clear_of(from, size, 0.0)) { continue; }
            let q = turned(from, -(o.y * TAU + phase));
            // It tips over as it turns.
            let tip = 0.35 + 0.65 * abs(cos(phase * 0.5 + o.x * 3.0));
            let y = abs(q.y) / tip;
            let d = max(abs(q.x) * 0.8 + y * 0.75, max(y, q.x * 0.9 + q.y * 0.5)) - size;
            most = max(most, cover(d * tip));
        }
    }
    return most;
}

// How much of the pixel what the wind carries hides. It leaves `fine` in units of its own: nothing with an edge comes
// after it.
fn blown(s: vec2<f32>) -> f32 {
    if ((near & (LARGE_NEAR | SMALL_NEAR | FLAKES_NEAR)) == 0u) { return 0.0; }
    fine /= blown_smaller;
    let p = s * blown_smaller;
    var most = 0.0;
    if ((near & LARGE_NEAR) != 0u) { most = feathers(p, large_feathers()); }
    if ((near & SMALL_NEAR) != 0u) { most = max(most, feathers(p, small_feathers())); }
    if ((near & FLAKES_NEAR) != 0u) { most = max(most, flakes(p, few_flakes())); }
    return most;
}

// ---- what may be where: helper.wgsl finds it for each square of pixels, so that most pixels look for none of it

// What may be in a square: large feathers, small ones, flakes, stars.
const LARGE_NEAR: u32 = 1u;
const SMALL_NEAR: u32 = 2u;
const FLAKES_NEAR: u32 = 4u;
const STARS_NEAR: u32 = 8u;
// Which of them may be in this pixel's square.
var<private> near: u32;

// As the helper found; all of them where it isn't there.
fn near_here() -> u32 {
    let found = helped(here / COARSE);
    if (found.w != 1.0) { return 15u; }
    return u32(found.x * 15.0 + 0.5);
}

// Whether a feather of `w` may be within `reach` of `p`: a pixel so far away looks in the cells one further, either way.
fn feather_near(p: vec2<f32>, w: Wind, reach: f32) -> bool {
    var any = false;
    let g = in_cells(p, w);
    let b = vec2<i32>(floor(g - 1.5));
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            let id = b + vec2<i32>(i, j);
            if (dice(id, w.n) > w.keep) { continue; }
            let o = dice2(id, w.n + 1u);
            let z = dice2(id, w.n + 2u);
            let size = w.cell * (0.075 + 0.10 * z.x * z.x);
            let phase = TAU * (turn * 2.0 * floor(18.0 + 14.0 * z.y) + z.x);
            let from = (g - vec2<f32>(id) - 0.08 - 0.84 * o - vec2<f32>(0.11 * sin(phase), 0.05 * sin(2.0 * phase))) * w.cell;
            if (!clear_of(from, size, reach)) { any = true; }
        }
    }
    return any;
}

fn flake_near(p: vec2<f32>, w: Wind, reach: f32) -> bool {
    var any = false;
    let g = in_cells(p, w);
    let b = vec2<i32>(floor(g - 1.5));
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            let id = b + vec2<i32>(i, j);
            let kept = dice(id, w.n) / w.keep;
            if (kept > 1.13) { continue; }
            let o = dice2(id, w.n + 1u);
            let z = dice2(id, w.n + 2u);
            let size = w.cell * (0.035 + 0.075 * z.x * z.x);
            let place = (vec2<f32>(id) + 0.5 - w.drift * seconds / 4.0) * w.cell / blown_smaller;
            let ribbon = 175.0 + 95.0 * sin(place.x / 230.0 + TAU * turn * 12.0) + place.x * 0.10;
            if (kept > 0.18 + 0.95 * bump(place.y, ribbon, 105.0)) { continue; }
            let phase = TAU * (turn * 2.0 * floor(40.0 + 50.0 * z.y) + z.x);
            let from = (g - vec2<f32>(id) - 0.05 - 0.90 * o - vec2<f32>(0.10 * sin(phase), 0.13 * cos(phase))) * w.cell;
            if (!clear_of(from, size, reach)) { any = true; }
        }
    }
    return any;
}

// Whether a star may be within `reach` of `p`, which is less than half a cell of theirs.
fn star_near(p: vec2<f32>, reach: f32) -> bool {
    var any = false;
    let g = p / 17.0;
    let b = vec2<i32>(floor(g - reach / 17.0));
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let id = b + vec2<i32>(i, j);
            let n = star_dice(id);
            if (dice2(id, 71u + n).x > 0.34) { continue; }
            let r = (0.35 + 0.75 * sq(dice2(id, 72u + n).x)) / 17.0;
            if (length(g - vec2<f32>(id) - 0.2 - 0.6 * dice2(id, 73u + n)) < r + 0.045 + reach / 17.0) { any = true; }
        }
    }
    return any;
}

// What may be in the square of pixels whose middle is at `s`. It leaves `fine` as `blown` does.
fn near_square(s: vec2<f32>) -> u32 {
    // From its middle to a corner.
    let reach = 0.7072 * f32(COARSE) / fine;
    // In a window so small a square is as large as a cell: anything may be anywhere.
    if (reach * blown_smaller > 13.0 || reach * smaller > 8.0) { return 15u; }
    var found = 0u;
    if (star_near(s * smaller, reach * smaller)) { found |= STARS_NEAR; }
    fine /= blown_smaller;
    let p = s * blown_smaller;
    if (feather_near(p, large_feathers(), reach * blown_smaller)) { found |= LARGE_NEAR; }
    if (feather_near(p, small_feathers(), reach * blown_smaller)) { found |= SMALL_NEAR; }
    if (flake_near(p, few_flakes(), reach * blown_smaller)) { found |= FLAKES_NEAR; }
    return found;
}

// ---- under the list

// The list's veil begins as a torn, soft edge under the toolbar, and is whole before the column titles.
fn veil(at: vec2<f32>) -> f32 {
    // The noise can't be seen where it's whole.
    if (at.y >= LIST + 9.0) { return 1.0; }
    let n = wisp(vec2<f32>(at.x / 70.0 + seconds / 16.0, at.y / 26.0), 341u);
    return max(ease(-1.0, 1.0, (at.y - LIST + 2.0 + (n - 0.5) * 24.0) / 8.0), ease(LIST + 2.0, LIST + 9.0, at.y));
}

// The scene's light as a step on one dark green ramp, so the moon turns deep green under the veil and not gray, and all
// of it flatter, so no shape argues with a number.
fn sunk(c: vec3<f32>) -> vec3<f32> {
    let t = pow(light(rune_srgb_to_linear(c)), 0.42);
    var r = mix(color(LISTED), color(LISTED + 1u), ease(0.08, 0.32, t));
    r = mix(r, color(LISTED + 2u), ease(0.30, 0.55, t));
    r = mix(r, color(LISTED + 3u), ease(0.55, 0.95, t));
    return mix(mix(r, c * 0.4, 0.12), color(SUNK), 0.26);
}

// The same by day, on one pale green ramp.
fn faded(c: vec3<f32>) -> vec3<f32> {
    let l = light(rune_srgb_to_linear(c));
    var r = mix(color(LISTED), color(LISTED + 1u), ease(0.05, 0.45, l));
    r = mix(r, color(LISTED + 2u), ease(0.40, 0.75, l));
    return mix(r, color(LISTED + 3u), ease(0.70, 1.0, l));
}

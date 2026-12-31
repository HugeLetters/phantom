// The heap of lemon moons and stars along the foot of Jose's night (sky.rs), with the glints among them, clear between them.
//
// params, as floats: 0 how far through its loop it is, 0 to 1; 1 where the strip that's shaded begins in the window, from its top,
// and 2 how high the window is, in points.
//
// Where things are comes from `noise`, as in the approved sketch, so nothing is stored. Every loop in the code ends at a
// number: a shader that never ends hangs the machine's graphics.

// The heap: 144 things in a lane 1220 points long, one to a slot, three lanes one after the other. SEARCH either side of a
// pixel reach it, of the small stars only NEAR.
const LANE: f32 = 1220.0;
const SLOTS: i32 = 144;
const SLOT: f32 = 1220.0 / 144.0;
const HEAP: i32 = 432;
const AROUND: i32 = 21;
const SEARCH: i32 = 10;
const NEAR: i32 = 7;
// The glints: one to a slot too, a little slower.
const GLINT: f32 = 1220.0 / 90.0;
const GLINTS: i32 = 243;

// ---- the heap

fn turned(p: vec2<f32>, by: f32) -> vec2<f32> {
    let c = cos(by);
    let s = sin(by);
    return vec2<f32>(c * p.x + s * p.y, c * p.y - s * p.x);
}

// How far `p` is from a crescent: two circles, and the tips where they meet.
fn moon(p: vec2<f32>, r: f32) -> f32 {
    let q = vec2<f32>(p.x, abs(p.y));
    let tip = vec2<f32>(0.65, 0.76) * r;
    if (q.x * tip.y - q.y * tip.x > 0.4 * r * max(tip.y - q.y, 0.0)) { return distance(q, tip); }
    return max(length(p) - r, 0.8 * r - length(p - vec2<f32>(0.4 * r, 0.0)));
}
// A star with five round points and round corners between them.
fn star(p: vec2<f32>, r: f32) -> f32 {
    let q = p / r;
    let angle = atan2(q.x, -q.y);
    let folded = abs(fract(angle / TAU * 5.0 + 0.5) - 0.5) * TAU / 5.0;
    let l = length(q);
    let at = l * vec2<f32>(cos(folded), sin(folded));
    // The edge from the point at (1, 0) to the corner at 36 degrees, 0.58 out, and the two it meets there.
    let out = vec2<f32>(0.5403, 0.8415);
    let here = dot(at, out) - 0.5403;
    let over = dot(vec2<f32>(at.x, -at.y), out) - 0.5403;
    let next = l * vec2<f32>(cos(1.2566371 - folded), sin(1.2566371 - folded));
    let beside = dot(next, out) - 0.5403;
    let a = max(0.2 - abs(here - over), 0.0) / 0.2;
    let point = max(here, over) + a * a * 0.05;
    let b = max(0.15 - abs(here - beside), 0.0) / 0.15;
    // Beyond a point the two lines run on, so it's the point itself that's near.
    return max((min(point, beside) - b * b * 0.0375) * r, l * r - 0.97 * r);
}

// How high the pile is at `x`, `least` in the middle of the window and `more` higher at its sides: lower in a low window.
fn pile(x: f32, least: f32, more: f32) -> f32 {
    let side = 2.0 * (x / window.x - 0.5);
    return (least + more * side * side) * min(window.y / 600.0, 1.0);
}

// The heap here: the two things in front, and the light round them all.
struct Heap { top: vec4<f32>, under: vec4<f32>, light: f32 }

fn heap(p: vec2<f32>) -> Heap {
    var found = Heap(vec4<f32>(0.0), vec4<f32>(0.0), 0.0);
    let side = 85.0 * sign(p.x - 0.5 * window.x);
    if (window.y - p.y > 90.0 + pile(p.x + side, 80.0, 190.0)) { return found; }
    var top_depth = 9.0;
    var under_depth = 9.0;
    let along = p.x + 130.0 - fract(clock * 4.0) * 3.0 * LANE;
    let sway = round_at(0.08);
    let first = i32(round(along / SLOT)) - SEARCH;
    for (var m = 0; m < AROUND; m++) {
        let k = first + m;
        let known = ((k % HEAP) + HEAP) % HEAP;
        let slot = known % SLOTS;
        // The sketch's number for what's in this slot: every one lies about a golden section further than the last.
        let i = (slot * 89) % SLOTS;
        let is_moon = i % 3 == 0;
        if (!is_moon && abs(m - SEARCH) > NEAR) { continue; }
        let n = u32(i + known - slot) * 5u;
        let speed = noise(n + 4u) - 0.5;
        let x = f32(k) * SLOT + (noise(n + 1u) - 0.5) * 2.0 * LANE / 140.0 + 31.5 * speed * sin(sway) - along + p.x;
        let kind = noise(n + 3u);
        var r = 8.0 + 16.0 * kind;
        if (is_moon) { r = 20.0 + 30.0 * kind; }
        let reach = 1.06 * r + 8.0;
        if (abs(p.x - x) > reach) { continue; }
        let depth = noise(n + 2u);
        let y = window.y - 8.0 - depth * pile(x, 80.0, 190.0) - x / window.x * 20.0;
        if (abs(p.y - y) > reach) { continue; }
        let q = turned(p - vec2<f32>(x, y), round_at(0.35 * (kind - 0.5)) + noise(n + 6u) * 6.0);
        var d = 0.0;
        if (is_moon) { d = moon(q, r); } else { d = star(q, r); }
        found.light = max(found.light, 0.62 * blurred(d - 0.06 * r, 4.0));
        let covers = cover(d);
        if (covers <= 0.0 || depth >= under_depth) { continue; }
        // Its own shade of lemon, lighter the nearer it is.
        let shade = (noise(n + 9u) - 0.5 + (0.5 - depth) * 0.6) * 0.35;
        var c = mix(hex(0xffec1fu), hex(0xfffef0u), max(shade, 0.0));
        c = mix(c, hex(0xffc21au), max(-shade, 0.0));
        let one = vec4<f32>(c, covers);
        if (depth < top_depth) {
            // What's under a pixel the top one covers whole never shows.
            under_depth = select(top_depth, depth, covers >= 1.0);
            found.under = found.top;
            found.top = one;
            top_depth = depth;
        } else {
            found.under = one;
            under_depth = depth;
        }
    }
    return found;
}

// The glints here: their light, under the heap, and their points and sparkles, over it.
fn glints(p: vec2<f32>) -> vec2<f32> {
    var found = vec2<f32>(0.0);
    let side = 26.0 * sign(p.x - 0.5 * window.x);
    if (window.y - p.y > 58.0 + pile(p.x + side, 90.0, 200.0)) { return found; }
    let along = p.x + 130.0 - fract(clock * 4.0) * f32(GLINTS) * GLINT;
    let first = i32(floor(along / GLINT)) - 3;
    for (var m = 0; m < 7; m++) {
        let k = first + m;
        let n = u32(((k % GLINTS) + GLINTS) % GLINTS) * 11u;
        let x = (f32(k) + noise(n + 1u)) * GLINT - along + p.x;
        let y = window.y - 6.0 - noise(n + 2u) * pile(x, 90.0, 200.0) - x / window.x * 20.0;
        let q = abs(p - vec2<f32>(x, y));
        if (max(q.x, q.y) > 26.0) { continue; }
        let d = length(q);
        let twinkle = 0.5 + 0.5 * sin(round_at(2.0 + 3.0 * noise(n + 3u)) + f32(n) * 0.118);
        found.x = add(found.x, 0.9 * twinkle * soft_disc(d, 4.0 + 5.0 * twinkle, 7.0));
        found.y = add(found.y, (0.5 + 0.5 * twinkle) * cover(d - 1.0 - 1.4 * twinkle));
        // Every 6 to 10 seconds it flashes a sparkle of four points, for 0.8.
        let times = round(LOOP / (6.0 + 4.0 * noise(n + 5u)));
        let since = fract(clock * times + noise(n + 6u)) * LOOP / times;
        if (since < 0.8) {
            let flash = sin(TAU * 0.5 * since / 0.8);
            let long = (5.0 + 6.0 * twinkle) * max(flash, 0.4);
            let rays = min(q.x / long + q.y / 0.9, q.y / long + q.x / 0.9) - 1.0;
            found.y = add(found.y, 0.9 * flash * cover(rays * 0.9));
        }
    }
    return found;
}

// `color` laid over what's there, as much as it covers; the light in it stays multiplied by how much that is.
fn over(there: vec4<f32>, color: vec3<f32>, covers: f32) -> vec4<f32> {
    return there * (1.0 - covers) + vec4<f32>(color, 1.0) * covers;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    clock = rune_param(0u);
    fine = max(u_rune.scale, 0.01);
    window = vec2<f32>(u_rune.size.x, rune_param(2u));
    let p = in.uv * u_rune.size + vec2<f32>(0.0, rune_param(1u));

    let white = vec3<f32>(1.0);
    let sparks = glints(p);
    let things = heap(p);
    var c = over(vec4<f32>(0.0), white, sparks.x);
    c = over(c, hex(0xefe02au), things.light);
    c = over(c, things.under.rgb, things.under.a);
    c = over(c, things.top.rgb, things.top.a);
    c = over(c, white, sparks.y);
    return rune_from_srgb(vec4<f32>(c.rgb / max(c.a, 0.0001), c.a));
}
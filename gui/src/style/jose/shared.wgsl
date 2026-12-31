// What the night's shaders use (ground.wgsl, glow.wgsl).

const TAU: f32 = 6.2831853;
const LOOP: f32 = 697.1428571428571;

var<private> clock: f32;
var<private> fine: f32;
var<private> window: vec2<f32>;

fn noise(seed: u32) -> f32 {
    var x = seed * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    x = (x >> 22u) ^ x;
    return f32(x & 0xffffu) / 65535.0;
}

fn hex(c: u32) -> vec3<f32> {
    return vec3<f32>(f32((c >> 16u) & 255u), f32((c >> 8u) & 255u), f32(c & 255u)) / 255.0;
}

// 0 at `a`, 1 at `b`, eased, with `a` on either side of `b`.
fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// How much shows of an edge blurred by `wide`, `d` points outside it.
fn blurred(d: f32, wide: f32) -> f32 { return ease(1.88 * wide, -1.88 * wide, d); }

// How much of the pixel a shape covers whose edge is `d` points away, inside it below 0.
fn cover(d: f32) -> f32 { return clamp(0.5 - d * fine, 0.0, 1.0); }

// How far round something is that turns `rate` radians a second, or as nearly as makes whole turns in a loop.
fn round_at(rate: f32) -> f32 { return fract(clock * round(rate * LOOP / TAU)) * TAU; }

// `r` points of a disc blurred by `wide`, `d` points from its middle.
fn soft_disc(d: f32, r: f32, wide: f32) -> f32 {
    let w = wide * wide;
    return (1.0 - exp(-r * r / (2.0 * w))) * exp(-d * d / (2.0 * w + 0.5 * r * r));
}

fn add(to: f32, more: f32) -> f32 { return to + (1.0 - to) * more; }

// Where a pixel is of what's shaded `coarse` times smaller than it shows, a pixel past every side (`soft` in sky.rs).
fn place(uv: vec2<f32>, coarse: f32) -> vec2<f32> { return (uv * u_rune.size - 1.0) * coarse; }

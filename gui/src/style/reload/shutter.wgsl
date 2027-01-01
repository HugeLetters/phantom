// Letters, or a dialog's mark, between filled and outlined: a train of slanted stripes runs through what's drawn and
// leaves it changed, and one slanted edge brings it back. The outline is the band just inside the letters' own edge,
// found in what's drawn, so both states have one shape and any script does.

// The train, front to back: the front along the line `top`, in points; past what edge it all has changed; the capitals'
// height as the train counts it; and how many stripes.
fn front() -> f32 { return rune_param(0u); }
fn kept_to() -> f32 { return rune_param(1u); }
// Then the line `top`, how thick the outline is, and whether what's drawn rests as an outline.
const LEAN: f32 = 0.7002075;
const ACROSS: f32 = 0.8191520;
const MOST: i32 = 8;
const ROUND: i32 = 16;
const NEARER: i32 = 8;
const TURN: f32 = 6.2831853;

// How wide a stripe is that has changed, and the one behind it that hasn't, in the capitals' heights; counted from the back.
fn stripe(back: i32) -> vec2<f32> {
    if (back == 0) { return vec2<f32>(0.38, 0.15); }
    if (back == 1) { return vec2<f32>(0.58, 0.42); }
    if (back == 2) { return vec2<f32>(0.65, 0.54); }
    if (back == 3) { return vec2<f32>(0.69, 0.56); }
    return vec2<f32>(0.67, 0.55);
}

// How much of a pixel is past an edge that's `by` points off, along the line.
fn past(by: f32) -> f32 { return clamp(by * u_rune.scale * ACROSS + 0.5, 0.0, 1.0); }

fn changed(at: vec2<f32>) -> f32 {
    let x = at.x + (at.y - rune_param(4u)) * LEAN;
    let behind = front() - x;
    let count = i32(rune_param(3u));
    var start = 0.0;
    var sum = 0.0;
    for (var i = 0; i < MOST; i++) {
        if (i < count) {
            let w = stripe(count - 1 - i) * rune_param(2u);
            sum += past(behind - start) - past(behind - start - w.x);
            start += w.x + w.y;
        }
    }
    sum += past(behind - start);
    return clamp(sum, 0.0, 1.0) * past(x - kept_to());
}

// The least that's drawn within `far` pixels: what's left of the letters without their edge.
fn within(uv: vec2<f32>, far: f32) -> f32 {
    var least = rune_sample(uv).a;
    for (var i = 0; i < ROUND; i++) {
        let a = f32(i) * TURN / f32(ROUND);
        least = min(least, rune_sample(uv + vec2<f32>(cos(a), sin(a)) * far / u_rune.pixel_size).a);
    }
    for (var i = 0; i < NEARER; i++) {
        let a = (f32(i) + 0.5) * TURN / f32(NEARER);
        least = min(least, rune_sample(uv + vec2<f32>(cos(a), sin(a)) * far * 0.5 / u_rune.pixel_size).a);
    }
    return least;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let drawn = rune_sample(in.uv);
    var hollow = changed(in.uv * u_rune.size);
    if (rune_param(6u) > 0.5) { hollow = 1.0 - hollow; }
    if (hollow <= 0.0 || drawn.a <= 0.0) { return drawn; }
    let inner = within(in.uv, rune_param(5u) * u_rune.scale);
    return drawn * (1.0 - hollow * inner / drawn.a);
}
// The moon's face in Dark Hour: seas of uneven size with torn, speckled edges in a few flat tones, some mottling, and a
// few craters. `q` is a place on it, 1 from its middle to its edge.

// Round blots that run into each other into seas: the middle of each and its radius.
const BLOTS: i32 = 17;
const BLOT: array<vec3<f32>, 17> = array<vec3<f32>, 17>(
    vec3<f32>(-0.40, 0.25, 0.27), vec3<f32>(-0.18, 0.40, 0.18), vec3<f32>(-0.62, 0.33, 0.14), vec3<f32>(-0.44, 0.03, 0.13),
    vec3<f32>(0.02, -0.15, 0.20), vec3<f32>(0.17, -0.02, 0.12), vec3<f32>(0.42, -0.36, 0.27), vec3<f32>(0.62, -0.17, 0.17),
    vec3<f32>(0.24, -0.56, 0.14), vec3<f32>(-0.28, -0.53, 0.17), vec3<f32>(-0.11, -0.59, 0.09), vec3<f32>(0.53, 0.29, 0.15),
    vec3<f32>(0.38, 0.40, 0.09), vec3<f32>(0.06, 0.68, 0.14), vec3<f32>(0.24, 0.66, 0.09), vec3<f32>(-0.73, -0.20, 0.14),
    vec3<f32>(-0.14, 0.13, 0.07),
);

// How far into a sea a place is; below 0 outside.
fn seas(q: vec2<f32>) -> f32 {
    var most = 0.0;
    var sum = 0.0;
    for (var i = 0; i < BLOTS; i++) {
        let blot = BLOT[i];
        let b = max(1.0 - length(q - blot.xy) / (blot.z * 1.55), 0.0);
        sum += b * b * blot.z * 5.0;
        most = max(most, b * (0.55 + 1.4 * blot.z));
    }
    return min(1.0, most * 0.75 + sum * 0.45) - 0.34;
}

// Turned, so the grids of two layers never lie along each other.
fn askew(p: vec2<f32>) -> vec2<f32> { return vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y); }

fn grain(p: vec2<f32>, n: u32) -> f32 {
    let p2 = askew(p) * 2.03;
    let p3 = askew(p2) * 2.03;
    return noise(p, n) * 0.46 + noise(p2, n + 1u) * 0.27 + noise(p3, n + 2u) * 0.17 + noise(askew(p3) * 2.03, n + 3u) * 0.10;
}

// Round pits in a share `keep` of the cells: 1 in the middle of one, 0 from its edge out.
fn pits(at: vec2<f32>, n: u32, keep: f32) -> f32 {
    let p = at + (vec2<f32>(noise(at * 1.9, n + 7u), noise(at * 1.9 + 9.0, n + 8u)) - 0.5) * 0.75;
    let b = vec2<i32>(floor(p - 0.5));
    let thrown = dice4(b, n);
    var deepest = 0.0;
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let id = b + vec2<i32>(i, j);
            if (thrown[2 * j + i] > keep) { continue; }
            let size = 0.13 + 0.31 * sq(dice(id, n + 2u));
            deepest = max(deepest, 1.0 - length(p - vec2<f32>(id) - 0.25 - 0.5 * dice2(id, n + 1u)) / size);
        }
    }
    return deepest;
}

// A crater's edge, a pixel wide: 1 where `d` is above 0. A crater is drawn 6 to the moon's radius.
fn crater_edge(d: f32) -> f32 { return clamp(d * MOON.z * fine / 6.0 + 0.5, 0.0, 1.0); }

fn moon(q: vec2<f32>) -> vec3<f32> {
    let bent = vec2<f32>(noise(q * 2.6 + 38.7, 401u), noise(q * 2.6 + 48.7, 402u)) - 0.5;
    let sea = seas(q + bent * 0.20);
    // Specks of dark and light along a sea's edge.
    let edge = ease(-0.75, -0.05, sea) * ease(1.1, 0.3, sea);
    let dark = max(pits(askew(q) * 13.0 + 3.0, 411u, 0.62), pits(q * 27.0 + 9.0, 414u, 0.55) * 0.8);
    let pale = max(pits(askew(q) * 16.0 + 21.0, 417u, 0.55), pits(q * 31.0 + 2.0, 420u, 0.50) * 0.8);
    let in_sea = sea + (grain(q * 5.0 + 65.29, 405u) - 0.5) * 1.25 + 0.55 * edge * (dark * 1.1 - pale * 0.9);
    let mottled = grain(q * 8.0 + 30.0, 431u) + 0.22 * pits(q * 19.0 + 5.0, 434u, 0.5) - 0.16 * pits(askew(q) * 23.0 + 5.0, 437u, 0.5);

    let deep = color(SEAS + 1u);
    var c = mix(color(FACE), color(FACE + 1u), ease(-0.16, 0.16, mottled - 0.56) * 0.7);
    c = mix(c, color(SEAS), ease(-0.16, 0.16, in_sea - 0.04));
    c = mix(c, deep, ease(-0.20, 0.20, in_sea - 0.48 + (mottled - 0.5) * 0.5) * 0.7);

    // Craters with a lit lip.
    let g = q * 6.0 + vec2<f32>(0.3, 0.7);
    let b = vec2<i32>(floor(g - 0.5));
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let id = b + vec2<i32>(i, j);
            if (dice(id, 441u) > 0.115) { continue; }
            let o = dice2(id, 442u);
            let r = 0.05 + 0.09 * o.x * o.y;
            let e = g - vec2<f32>(id) - 0.25 - 0.5 * o;
            c = mix(c, color(LIP), crater_edge(r + 0.006 - length(e + vec2<f32>(-0.028, 0.028))) * 0.75);
            c = mix(c, deep, crater_edge(r - length(e)) * 0.9);
        }
    }
    // A greener band that brightens to the rim, more on the lower left.
    let away = length(q);
    c = mix(c, color(RIM), ease(0.72, 0.94, away) * 0.45);
    let left = ease(-0.7, 0.7, dot(q, vec2<f32>(-0.55, 0.75)));
    return mix(c, color(RIM + 1u), ease(0.90, 0.995, away) * (0.30 + 0.55 * left));
}

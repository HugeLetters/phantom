//! The geometry and the numbers the Phantom Thieves' blocks are cut with: polygons as point lists
//! and noise seeded from keys and activations, so a shape stays put between frames.

/// A small deterministic noise, 0–1.
pub fn noise(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x & 0xffff) as f32 / 65535.0
}

/// A key's own number.
pub fn key_seed(key: &str) -> u32 {
    key.bytes().fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619))
}

/// The seed of a key's `n`th activation: each one lands differently.
pub fn activation_seed(key: &str, n: u32) -> u32 {
    key_seed(key) ^ n.wrapping_mul(2_654_435_761)
}

/// A tilt for `seed`: between `min` and `max` radians, either way.
pub fn tilt(seed: u32, min: f32, max: f32) -> f32 {
    let a = min + (max - min) * noise(seed.wrapping_mul(7).wrapping_add(3));
    if noise(seed.wrapping_add(17)) < 0.5 { -a } else { a }
}

/// A slab cut on the slant over the `w` × `h` box: the parallelogram leaning `lean` points
/// (its top edge right, its bottom left), each corner knocked by up to `jitter` points.
pub fn cut(w: f32, h: f32, lean: f32, jitter: f32, seed: u32) -> Vec<[f32; 2]> {
    let r = |k: u32| (noise(seed.wrapping_mul(53).wrapping_add(k)) - 0.5) * 2.0 * jitter;
    vec![[lean + r(1), r(2)], [w + r(3), r(4)], [w - lean + r(5), h + r(6)], [r(7), h + r(8)]]
}

/// `pts` moved by (`dx`, `dy`).
pub fn moved(pts: &[[f32; 2]], dx: f32, dy: f32) -> Vec<[f32; 2]> {
    pts.iter().map(|p| [p[0] + dx, p[1] + dy]).collect()
}

/// `pts` grown outward by `d` with mitred corners: drawn under `pts`, a thick outline that keeps
/// the cut's points.
pub fn inflate(pts: &[[f32; 2]], d: f32) -> Vec<[f32; 2]> {
    let n = pts.len();
    let area: f32 = (0..n).map(|i| pts[i][0] * pts[(i + 1) % n][1] - pts[(i + 1) % n][0] * pts[i][1]).sum();
    let s = if area > 0.0 { 1.0 } else { -1.0 };
    let norm = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-4);
        [s * dy / l, -s * dx / l]
    };
    (0..n)
        .map(|i| {
            let (p, c, q) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let (n1, n2) = (norm(p, c), norm(c, q));
            let m = [n1[0] + n2[0], n1[1] + n2[1]];
            let dot = (m[0] * n1[0] + m[1] * n1[1]).max(0.35);
            [c[0] + m[0] * d / dot, c[1] + m[1] * d / dot]
        })
        .collect()
}

/// `poly` clipped to the convex polygon `clip` (Sutherland–Hodgman); empty when they don't meet.
pub fn clip_convex(poly: &[[f32; 2]], clip: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = clip.len();
    let cx = clip.iter().map(|p| p[0]).sum::<f32>() / n as f32;
    let cy = clip.iter().map(|p| p[1]).sum::<f32>() / n as f32;
    let mut out = poly.to_vec();
    for i in 0..n {
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let side = |p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let inner = side([cx, cy]).signum();
        let input = std::mem::take(&mut out);
        if input.is_empty() {
            break;
        }
        for j in 0..input.len() {
            let (p, q) = (input[j], input[(j + 1) % input.len()]);
            let (sp, sq) = (side(p) * inner, side(q) * inner);
            if sp >= 0.0 {
                out.push(p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_activation_has_its_own_seed_and_a_count_repeats_it() {
        let seeds: Vec<u32> = (0..8).map(|n| activation_seed("add", n)).collect();
        for (i, a) in seeds.iter().enumerate() {
            assert!(seeds[i + 1..].iter().all(|b| b != a), "activation {i} lands like another");
        }
        assert_eq!(activation_seed("add", 3), seeds[3], "counts, not random: a still repeats");
    }
}

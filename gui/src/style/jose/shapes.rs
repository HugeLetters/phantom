//! What the shop's drawings are cut with: the sketch's numbers and outlines (`design/persona5/src`).

/// A number from 0 to 1 that's always the same for a `seed`. `sky.wgsl` has the same.
pub fn noise(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x & 0xffff) as f32 / 65535.0
}

/// 0 at `a`, 1 at `b`, eased.
pub fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The outline of a `w` × `h` box as if cut by hand, a bend about every `step` points, up to `amp` off its edge, and back to its
/// start; and where in it each side begins, and the last ends.
pub fn jagged(w: f32, h: f32, amp: f32, step: f32, seed: u32) -> (Vec<[f32; 2]>, [usize; 5]) {
    let mut k = seed.wrapping_mul(97);
    let mut j = || {
        k = k.wrapping_add(1);
        (noise(k) - 0.5) * 2.0 * amp
    };
    let n = |len: f32| ((len / step).round() as usize).max(1);
    let (nx, ny) = (n(w), n(h));
    let along = |i: usize, n: usize| i as f32 / n as f32;
    let mut points = Vec::with_capacity(2 * (nx + ny));
    points.extend((0..nx).map(|i| [w * along(i, nx) + j() * 0.5, amp * 0.5 - j().abs()]));
    points.extend((0..ny).map(|i| [w - j().abs() + amp * 0.5, h * along(i, ny) + j() * 0.5]));
    points.extend((0..nx).map(|i| [w - w * along(i, nx) + j() * 0.5, h + j().abs() - amp * 0.5]));
    points.extend((0..ny).map(|i| [j().abs() - amp * 0.5, h - h * along(i, ny) + j() * 0.5]));
    points.push(points[0]);
    (points, [0, nx, nx + ny, 2 * nx + ny, 2 * (nx + ny)])
}

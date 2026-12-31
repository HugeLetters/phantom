//! What the shop's drawings are cut with: the sketch's numbers and outlines (`design/persona5/src`).

use rune::{Color, Shape};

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

/// A closed outline: its corners in turn.
pub type Outline = Vec<[f32; 2]>;

/// The same number for the same words, for [`noise`].
pub fn seed_of(words: &str) -> u32 {
    words.bytes().fold(2_166_136_261, |seed: u32, byte| (seed ^ u32::from(byte)).wrapping_mul(16_777_619)) >> 8
}

/// `points` moved by (`dx`, `dy`).
pub fn moved(points: &[[f32; 2]], dx: f32, dy: f32) -> Outline {
    points.iter().map(|[x, y]| [x + dx, y + dy]).collect()
}

/// `points` turned by `angle` about (`cx`, `cy`).
pub fn turned(points: &[[f32; 2]], angle: f32, [cx, cy]: [f32; 2]) -> Outline {
    let (sin, cos) = angle.sin_cos();
    points.iter().map(|[x, y]| [cx + (x - cx) * cos - (y - cy) * sin, cy + (x - cx) * sin + (y - cy) * cos]).collect()
}

/// `points` grown outward by `by`, or drawn in where it's negative, its corners kept sharp.
pub fn inflate(points: &[[f32; 2]], by: f32) -> Outline {
    // Two points in one place (the ends of a round track) have no side between them to push out.
    let mut points = points.to_vec();
    points.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01);
    if let (Some(first), Some(last)) = (points.first(), points.last())
        && points.len() > 1
        && (first[0] - last[0]).hypot(first[1] - last[1]) < 0.01
    {
        points.pop();
    }
    let n = points.len();
    let area: f32 = (0..n).map(|i| points[i][0] * points[(i + 1) % n][1] - points[(i + 1) % n][0] * points[i][1]).sum();
    let side = if area > 0.0 { 1.0 } else { -1.0 };
    let out = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy).max(1e-4);
        [side * dy / long, -side * dx / long]
    };
    (0..n)
        .map(|i| {
            let (before, at, after) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            let (one, two) = (out(before, at), out(at, after));
            let mid = [one[0] + two[0], one[1] + two[1]];
            let far = (mid[0] * one[0] + mid[1] * one[1]).max(0.35);
            [at[0] + mid[0] * by / far, at[1] + mid[1] * by / far]
        })
        .collect()
}

pub fn circle(x: f32, y: f32, r: f32) -> Outline {
    let n = if r < 2.0 { 10 } else { 24 };
    (0..n).map(|i| i as f32 * std::f32::consts::TAU / n as f32).map(|a| [x + a.cos() * r, y + a.sin() * r]).collect()
}

/// A strip `w` × `h` of tape, its short ends torn.
pub fn tape(w: f32, h: f32, seed: u32) -> Outline {
    const TEARS: u32 = 5;
    let tear = |k: u32| 2.0 + 4.0 * noise(seed.wrapping_mul(31).wrapping_add(k));
    let bite = |i: u32, k: u32| if i % 2 == 1 { tear(k) } else { -tear(k) * 0.6 };
    let down = |i: u32| h * i as f32 / TEARS as f32;
    let mut points = vec![[6.0, 0.0], [w - 6.0, 0.0]];
    points.extend((1..TEARS).map(|i| [w - 6.0 + bite(i, i), down(i)]));
    points.extend([[w - 6.0, h], [6.0, h]]);
    points.extend((1..TEARS).rev().map(|i| [6.0 - bite(i, i + 20), down(i)]));
    points
}

/// A quad round a `w` × `h` box whose corners never rest, up to `reach` out, at `t` seconds. `seed` gives it its own rhythm
/// and lean.
pub fn living([w, h]: [f32; 2], reach: f32, t: f64, seed: u32) -> [[f32; 2]; 4] {
    let r = |k: u32| noise(seed.wrapping_mul(29).wrapping_add(k));
    let wave = |k: u32| {
        let (speed, phase) = (2.2 + 2.4 * r(k), r(k + 40) * std::f32::consts::TAU);
        0.5 + 0.5 * wave(t, speed, phase)
    };
    let lean = reach * (0.6 + 0.6 * r(90)) * if r(91) < 0.5 { -1.0 } else { 1.0 };
    [
        [-reach * (0.2 + 0.8 * wave(1)) + lean, -reach * (0.3 + 0.9 * wave(2))],
        [w + reach * (0.4 + 1.4 * wave(3)) + lean, -reach * (0.5 * wave(4))],
        [w + reach * (0.1 + 0.6 * wave(5)) - lean, h + reach * (0.3 + 0.9 * wave(6))],
        [-reach * (0.3 + 1.2 * wave(7)) - lean, h + reach * (0.5 * wave(8))],
    ]
}

/// A sine `rate` radians a second quick, `phase` in, at `t` seconds: an app open for days keeps its precision.
pub fn wave(t: f64, rate: f32, phase: f32) -> f32 {
    (t * f64::from(rate) + f64::from(phase)).sin() as f32
}

/// `points` cut to the convex outline `clip`; fewer than three where they don't meet.
pub fn clipped(points: &[[f32; 2]], clip: &[[f32; 2]]) -> Outline {
    let n = clip.len();
    let mid = [0, 1].map(|i| clip.iter().map(|p| p[i]).sum::<f32>() / n as f32);
    let mut left = points.to_vec();
    for i in 0..n {
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let side = |p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let inner = side(mid).signum();
        let all = std::mem::take(&mut left);
        for j in 0..all.len() {
            let (p, q) = (all[j], all[(j + 1) % all.len()]);
            let (at_p, at_q) = (side(p) * inner, side(q) * inner);
            if at_p >= 0.0 {
                left.push(p);
            }
            if (at_p >= 0.0) != (at_q >= 0.0) {
                let along = at_p / (at_p - at_q);
                left.push([p[0] + (q[0] - p[0]) * along, p[1] + (q[1] - p[1]) * along]);
            }
        }
    }
    left
}

/// A moon in the middle of `at`, `r` in radius and `lit` (0 new, 1 full) from the right, in slices that each fill as drawn.
pub fn phase([cx, cy]: [f32; 2], r: f32, lit: f32) -> Vec<Outline> {
    const SLICES: usize = 16;
    let dark = 1.0 - 2.0 * lit.clamp(0.0, 1.0);
    let angle = |i: usize| -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / SLICES as f32;
    (0..SLICES)
        .map(|i| {
            let ((sin0, cos0), (sin1, cos1)) = (angle(i).sin_cos(), angle(i + 1).sin_cos());
            // Each goes a quarter of a point into the next, so that no seam shows.
            let (top, foot) = (cy + r * sin0 - 0.25, cy + r * sin1 + 0.25);
            vec![[cx + r * cos0, top], [cx + r * cos1, foot], [cx + dark * r * cos1, foot], [cx + dark * r * cos0, top]]
        })
        .collect()
}

/// A crescent in the middle of `at`, `r` in radius, its horns turned by `turn`, in pieces that each fill as drawn.
pub fn crescent([cx, cy]: [f32; 2], r: f32, turn: f32) -> Vec<Outline> {
    const PIECES: usize = 12;
    let (inner_r, off) = (0.8 * r, 0.4 * r);
    let horn = (r * r - inner_r * inner_r + off * off) / (2.0 * off);
    let (from_out, from_in) = ((horn / r).clamp(-1.0, 1.0).acos(), ((horn - off) / inner_r).clamp(-1.0, 1.0).acos());
    let (sin, cos) = turn.sin_cos();
    let place = |x: f32, y: f32| [cx + x * cos - y * sin, cy + x * sin + y * cos];
    let on = |from: f32, r: f32, off: f32, along: f32| {
        let a = from + (std::f32::consts::TAU - 2.0 * from) * along;
        place(off + a.cos() * r, a.sin() * r)
    };
    let pad = 0.2 / PIECES as f32;
    (0..PIECES)
        .map(|k| {
            let from = (k as f32 / PIECES as f32 - pad).max(0.0);
            let to = ((k + 1) as f32 / PIECES as f32 + pad).min(1.0);
            vec![on(from_out, r, 0.0, from), on(from_out, r, 0.0, to), on(from_in, inner_r, off, to), on(from_in, inner_r, off, from)]
        })
        .collect()
}

/// A `w` × `h` box whose corners are round by `r`.
pub fn rounded(w: f32, h: f32, r: f32) -> Outline {
    let corners = [(w - r, r, -0.5), (w - r, h - r, 0.0), (r, h - r, 0.5), (r, r, 1.0)];
    let turn = |(cx, cy, from): (f32, f32, f32)| {
        (0..=4).map(move |k| (from + k as f32 * 0.125) * std::f32::consts::PI).map(move |a| [cx + a.cos() * r, cy + a.sin() * r])
    };
    corners.into_iter().flat_map(turn).collect()
}

/// `points` with every corner rounded off by up to `r`.
pub fn soft(points: &[[f32; 2]], r: f32) -> Outline {
    let n = points.len();
    (0..n)
        .flat_map(|i| {
            let (before, at, after) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            let toward = |other: [f32; 2]| {
                let (dx, dy) = (other[0] - at[0], other[1] - at[1]);
                let along = (r / dx.hypot(dy).max(1e-3)).min(0.45);
                [at[0] + dx * along, at[1] + dy * along]
            };
            let (from, to) = (toward(before), toward(after));
            (0..=4).map(move |k| {
                let u = k as f32 / 4.0;
                let [a, b, c] = [(1.0 - u) * (1.0 - u), 2.0 * u * (1.0 - u), u * u];
                [from[0] * a + at[0] * b + to[0] * c, from[1] * a + at[1] * b + to[1] * c]
            })
        })
        .collect()
}

/// A plump five-point star.
pub fn star([x, y]: [f32; 2], r: f32, turn: f32) -> Outline {
    let points: Outline = (0..10)
        .map(|i| {
            let a = turn - std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let far = if i % 2 == 0 { r } else { r * 0.58 };
            [x + a.cos() * far, y + a.sin() * far]
        })
        .collect();
    soft(&points, r * 0.22)
}

/// A glow of `color` round `points`, `reach` points out, `strong` at its strongest: a few larger copies, faint. A blur would
/// need a sheet of its own on every frame.
pub fn glow(shape: Shape, points: &[[f32; 2]], reach: f32, color: Color, strong: f32) -> Shape {
    const COPIES: u32 = 4;
    (1..=COPIES).rev().fold(shape, |shape, k| {
        let out = k as f32 / COPIES as f32;
        shape.fill(inflate(points, reach * out), color.alpha(strong * (1.25 - out) / (0.625 * COPIES as f32)))
    })
}

/// [`glow`] in more, closer steps, for what's small: in a few, a glow this near its edge shows as rings.
pub fn halo(shape: Shape, points: &[[f32; 2]], reach: f32, color: Color, strong: f32) -> Shape {
    const COPIES: u32 = 9;
    if strong <= 0.003 {
        return shape;
    }
    (1..=COPIES).rev().fold(shape, |shape, k| {
        let out = k as f32 / COPIES as f32;
        shape.fill(inflate(points, reach * out), color.alpha(strong * 1.7 * (1.0 - out + 0.06) / COPIES as f32))
    })
}

/// A crescent as [`crescent`]'s, as one outline.
pub fn horned([cx, cy]: [f32; 2], r: f32, turn: f32) -> Outline {
    const BENDS: usize = 28;
    let (inner_r, off) = (0.8 * r, 0.4 * r);
    let horn = (r * r - inner_r * inner_r + off * off) / (2.0 * off);
    let (from_out, from_in) = ((horn / r).clamp(-1.0, 1.0).acos(), ((horn - off) / inner_r).clamp(-1.0, 1.0).acos());
    let (sin, cos) = turn.sin_cos();
    let on = |from: f32, r: f32, off: f32, i: usize| {
        let a = from + (std::f32::consts::TAU - 2.0 * from) * i as f32 / BENDS as f32;
        let (x, y) = (off + a.cos() * r, a.sin() * r);
        [cx + x * cos - y * sin, cy + x * sin + y * cos]
    };
    (0..=BENDS).map(|i| on(from_out, r, 0.0, i)).chain((0..=BENDS).rev().map(|i| on(from_in, inner_r, off, i))).collect()
}

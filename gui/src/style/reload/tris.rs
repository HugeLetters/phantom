//! What the look's splashes, foam and feathers are drawn with: triangles in one color a layer, balls that aren't quite round,
//! feathers, and the chance they come from. The details pane's splash ([`super::plunge`]) and what a modal opens with
//! ([`super::opening`]) are both made of these.

use std::f32::consts::{PI, TAU};
use std::hash::{BuildHasher, Hasher, RandomState};

/// One layer: triangles, three points each. Rune goes over each of them on every frame, so what can't be seen isn't here.
#[derive(Default)]
pub struct Tris {
    pub points: Vec<[f32; 2]>,
    /// Circles that are full, by their middle and radius: what of a later ball is in one of them is left out.
    pub full: Vec<([f32; 2], f32)>,
}

impl Tris {
    /// A closed outline that's all in sight from `middle`.
    pub fn fan(&mut self, middle: [f32; 2], outline: &[[f32; 2]]) {
        for (i, a) in outline.iter().enumerate() {
            self.points.extend([middle, *a, outline[(i + 1) % outline.len()]]);
        }
    }

    /// What's between two lines, point by point.
    pub fn between(&mut self, a: &[[f32; 2]], b: &[[f32; 2]]) {
        for (a, b) in a.windows(2).zip(b.windows(2)) {
            for corners in [[a[0], a[1], b[1]], [a[0], b[1], b[0]]] {
                self.points.extend(corners.into_iter().filter(|_| !is_line(corners)));
            }
        }
    }

    /// What shows of `outline`, moved `by` so far, from under itself.
    pub fn beside(&mut self, at: [f32; 3], [dx, dy]: [f32; 2], outline: &[[f32; 2]]) {
        for (i, p) in outline.iter().enumerate() {
            let q = &outline[(i + 1) % outline.len()];
            // Only the edges that lead: the outline goes round clockwise.
            if (q[1] - p[1]) * dx - (q[0] - p[0]) * dy > 0.0 {
                let [a, b] = [placed(at, p), placed(at, q)];
                let [c, d] = [b, a].map(|[x, y]| [x + dx, y + dy]);
                self.points.extend([a, b, c, a, c, d]);
            }
        }
    }

    /// An uneven ball round `(x, y)`: `r` in radius, more or less by `wild` of it.
    pub fn blob(&mut self, [x, y]: [f32; 2], r: f32, seed: i64, wild: f32) {
        if r <= 0.4 {
            return;
        }
        let (n, steps) = if r > 30.0 {
            (11, 4)
        } else if r > 12.0 {
            (9, 3)
        } else if r > 4.0 {
            (7, 2)
        } else {
            (7, 1)
        };
        let near = |&&([a, b], full): &&([f32; 2], f32)| (x - a).hypot(y - b) < full + r;
        let over: Vec<_> = self.full.iter().filter(near).copied().collect();
        self.full.push(([x, y], r * (0.99 - wild) * (PI / (n * steps) as f32).cos()));
        let turn = chance(seed, 3) * TAU;
        let at = |i: usize| {
            let (i, a) = (i % n, turn + (i % n) as f32 / n as f32 * TAU);
            let q = r * (1.0 + wild * (chance(seed, i as i64 + 10) * 2.0 - 1.0));
            [x + a.cos() * q, y + a.sin() * q]
        };
        let outline = curve(n, steps, at);
        // Short of the circle's edge, which is soft.
        let is_in = |p: [f32; 2], &(at, full): &([f32; 2], f32)| (p[0] - at[0]).hypot(p[1] - at[1]) + 1.0 <= full;
        for (i, a) in outline.iter().enumerate() {
            let corners = [[x, y], *a, outline[(i + 1) % outline.len()]];
            if !over.iter().any(|circle| corners.iter().all(|p| is_in(*p, circle))) {
                self.points.extend(corners);
            }
        }
    }

    /// A lump of foam: a body and smaller balls on its edge, or for a small one a heap of three.
    pub fn lump(&mut self, [x, y]: [f32; 2], r: f32, seed: i64) {
        if r < 17.0 {
            let a = chance(seed, 41) * TAU;
            self.blob([x, y], r * 0.92, seed, 0.06);
            self.blob([x + a.cos() * r * 0.85, y + a.sin() * r * 0.6], r * 0.62, seed + 1, 0.06);
            self.blob([x + (a + 2.3).cos() * r * 0.9, y + (a + 2.3).sin() * r * 0.7], r * 0.42, seed + 2, 0.06);
            return;
        }
        self.blob([x, y], r, seed, 0.05);
        for i in 0..7 {
            let a = (i as f32 + chance(seed, i + 40) * 0.8) / 7.0 * TAU;
            let q = r * (0.32 + 0.3 * chance(seed, i + 60));
            self.blob([x + a.cos() * r * 0.82, y + a.sin() * r * 0.82], q, seed + i * 31 + 1, 0.05);
        }
    }

    /// A flake with four or five corners.
    pub fn flake(&mut self, [x, y]: [f32; 2], r: f32, seed: i64, turn: f32) {
        let (sin, cos) = turn.sin_cos();
        let corner = |[u, v]: [f32; 2]| [x + r * (u * cos - v * sin), y + r * (u * sin + v * cos)];
        self.fan([x, y], &flake(seed).into_iter().map(corner).collect::<Vec<_>>());
    }

    /// A feather: a bent vane that narrows to its tip, its barbs parted in a few places, and a bare shaft.
    pub fn feather(&mut self, [x, y]: [f32; 2], &Quill { long, turn, bend, open, seed }: &Quill) {
        let steps = if long < 14.0 { 7 } else { 9 };
        let (sin, cos) = turn.sin_cos();
        // `u` along it, -1 to 1, and `v` off its spine.
        let at = |u: f32, v: f32| {
            let (p, q) = (u * long, (spine(bend, u) + v) * long);
            [x + p * cos - q * sin, y + p * sin + q * cos]
        };
        for side in VANES {
            let (sign, vane) = (side.0, |u: f32| open * breadth(side, u));
            let parts = parted(seed, side);
            let mut stops: Vec<[f32; 2]> = whole(steps, &parts).map(|u| [u, vane(u)]).collect();
            for &(k, deep) in &parts {
                // Up to the gap the vane is whole.
                stops.extend([[k - 0.1, vane(k - 0.1)], [k - 0.1, vane(k - 0.1) * deep], [k + 0.035, vane(k + 0.035) * 0.93]]);
                self.points.extend([at(k - 0.1, vane(k - 0.1)), at(k, vane(k) * 1.06), at(k - 0.1, vane(k - 0.1) * deep)]);
            }
            stops.sort_by(|a, b| a[0].total_cmp(&b[0]));
            // A little past the spine, so no line shows between the two vanes.
            let past = |u: f32| -sign * vane(u).abs().min(0.03);
            let (outer, inner): (Vec<_>, Vec<_>) = stops.iter().map(|&[u, v]| (at(u, v), at(u, past(u)))).unzip();
            self.between(&outer, &inner);
        }
        self.points.extend([at(-1.36, -0.02), at(-0.9, 0.02), at(-0.9, -0.02)]);
    }
}

/// A feather's two vanes: which side of its spine each is on, how broad it is, and the first of its chances.
const VANES: [(f32, f32, i64); 2] = [(1.0, 0.35, 3), (-1.0, 0.23, 43)];

fn spine(bend: f32, u: f32) -> f32 {
    bend * (u * u - 0.35)
}

fn breadth((sign, wide, _): (f32, f32, i64), u: f32) -> f32 {
    sign * wide * (1.0 - u * u).max(0.0).powf(0.55) * (0.78 + 0.34 * u)
}

/// Where a vane's barbs part: a gap that opens toward the tip, from deep in the vane.
fn parted(seed: i64, (_, _, first): (f32, f32, i64)) -> Vec<(f32, f32)> {
    let parts = (0..4i64).filter(|i| chance(seed, first + 9 + i) < 0.74);
    parts.map(|i| (-0.5 + 0.36 * i as f32 + 0.22 * chance(seed, first + i), 0.3 + 0.35 * chance(seed, first + 20 + i))).collect()
}

/// The places along a vane where it's whole.
fn whole(steps: i32, parts: &[(f32, f32)]) -> impl Iterator<Item = f32> {
    let within = |u: f32| parts.iter().any(|(k, _)| u > k - 0.1 && u < k + 0.035);
    (0..=steps).map(move |i| -0.93 + 1.93 * i as f32 / steps as f32).filter(move |u| !within(*u))
}

/// The outline of [`Tris::feather`], 1 half as long and flat, for one that's cut once and then moved: with fewer `steps` and
/// `gaps` for a small one.
pub fn feather(bend: f32, seed: i64, steps: i32, gaps: usize) -> Vec<[f32; 2]> {
    let mut outline = Vec::new();
    for side in VANES {
        let mut parts = parted(seed, side);
        parts.truncate(gaps);
        // Each with its place in the order they come in: the two at a gap's start are at one place along it.
        let mut stops: Vec<(f32, [f32; 2])> = whole(steps, &parts).map(|u| (u, [u, breadth(side, u)])).collect();
        for &(k, deep) in &parts {
            let v = |u: f32| breadth(side, u);
            let gap = [[k - 0.1, v(k - 0.1)], [k, v(k) * 1.06], [k - 0.1, v(k - 0.1) * deep], [k + 0.035, v(k + 0.035) * 0.93]];
            stops.extend((0_u8..).zip(gap).map(|(i, at)| (k - 0.1 + f32::from(i) * 1e-3, at)));
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stops = stops.into_iter().map(|(_, at)| at);
        // Out along one vane to the tip, which both have, and back along the other.
        if side.0 > 0.0 { outline.extend(stops) } else { outline.extend(stops.rev().skip(1)) }
    }
    outline.extend([[-0.93, -0.02], [-1.36, 0.0], [-0.93, 0.02]]);
    outline.into_iter().map(|[u, v]| [u, spine(bend, u) + v]).collect()
}

/// The point `p` of a shape 1 in radius, on one `r` in radius with its middle at `x` and `y`.
pub fn placed([x, y, r]: [f32; 3], p: &[f32; 2]) -> [f32; 2] {
    [x + r * p[0], y + r * p[1]]
}

/// The outline of [`Tris::flake`], 1 in radius.
pub fn flake(seed: i64) -> Vec<[f32; 2]> {
    let (n, flat) = (if chance(seed, 3) > 0.6 { 5 } else { 4 }, 0.4 + 0.6 * chance(seed, 4));
    let corner = |i: i64| {
        let a = i as f32 / n as f32 * TAU + 0.5 * chance(seed, i + 5);
        let long = 0.8 + 0.4 * chance(seed, i + 11);
        [a.cos() * long * 1.15, a.sin() * long * flat]
    };
    (0..n).map(corner).collect()
}

/// How a feather lies.
pub struct Quill {
    /// Half its length.
    pub long: f32,
    pub turn: f32,
    pub bend: f32,
    /// 1 flat, less as it's turned edge on.
    pub open: f32,
    pub seed: i64,
}

/// Whether a triangle has no width to see.
fn is_line([a, b, c]: [[f32; 2]; 3]) -> bool {
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() < 0.02
}

/// A smooth closed line through `n` points, each stretch of it in `steps`.
fn curve(n: usize, steps: usize, at: impl Fn(usize) -> [f32; 2]) -> Vec<[f32; 2]> {
    let points: Vec<[f32; 2]> = (0..n).map(at).collect();
    let mut out = Vec::with_capacity(n * steps);
    for i in 0..n {
        let [a, b, c, d] = [i + n - 1, i, i + 1, i + 2].map(|j| points[j % n]);
        for step in 0..steps {
            let t = step as f32 / steps as f32;
            let one = 1.0 - t;
            out.push(std::array::from_fn(|v| {
                let (to_b, to_c) = (b[v] + (c[v] - a[v]) / 6.0, c[v] - (d[v] - b[v]) / 6.0);
                one.powi(3) * b[v] + 3.0 * one * one * t * to_b + 3.0 * one * t * t * to_c + t.powi(3) * c[v]
            }));
        }
    }
    out
}

/// An uneven ball's outline, `r` large, round nothing and 1 in radius: worked out once, for one drawn over and over.
pub fn round(r: f32, seed: i64, wild: f32) -> Vec<[f32; 2]> {
    let (n, steps) = if r > 12.0 { (9, 3) } else { (7, 2) };
    let turn = chance(seed, 3) * TAU;
    curve(n, steps, |i| {
        let a = turn + i as f32 / n as f32 * TAU;
        let q = 1.0 + wild * (chance(seed, i as i64 + 10) * 2.0 - 1.0);
        [a.cos() * q, a.sin() * q]
    })
}

/// What one opening's splash, foam or feathers come from: another each time.
pub fn seed() -> u32 {
    #[cfg(test)]
    if let Some(seed) = tests::SEED.get() {
        return seed;
    }
    RandomState::new().build_hasher().finish() as u32
}

/// A number from 0 to 1, always the same for the same two: the mockup's, so what's drawn is what was approved.
pub fn chance(a: i64, b: i64) -> f32 {
    hash(a * 7919 + 13, b * 104_729 + 7)
}

fn hash(x: i64, y: i64) -> f32 {
    let h = (x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263))) as i32;
    let h = (h ^ (h as u32 >> 13) as i32).wrapping_mul(1_274_126_177);
    (h as u32 ^ (h as u32 >> 16)) as f32 / u32::MAX as f32
}

/// The same, going smoothly from one whole number to the next.
pub fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (a, b, i, j) = (ease(x - i), ease(y - j), i as i64, j as i64);
    let [p, r, s, t] = [hash(i, j), hash(i + 1, j), hash(i, j + 1), hash(i + 1, j + 1)];
    p + (r - p) * a + (s - p) * b + (p - r - s + t) * a * b
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;

    thread_local! {
        /// The seed of every opening in this test, for one that compares pictures.
        pub static SEED: Cell<Option<u32>> = const { Cell::new(None) };
    }
}

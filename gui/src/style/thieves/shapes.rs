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

/// The design sketch's loose cut over the `w` × `h` box (its `cut`): every corner moves in or out
/// by up to `slant` points, the sides leaning the same way so the slab reads as one cut. Its top
/// edge always falls to the right and its bottom edge rises to the left, so it looks turned a
/// few degrees, by how much `seed` says.
pub fn loose(w: f32, h: f32, slant: f32, seed: u32) -> Vec<[f32; 2]> {
    let r = |k: u32| noise(seed.wrapping_mul(53).wrapping_add(k));
    let lean = slant * (0.5 + 0.5 * r(1));
    vec![
        [lean * (0.6 + 0.4 * r(2)), -slant * 0.25 * r(3)],
        [w + slant * 0.2 * r(4), slant * (0.15 + 0.25 * r(5))],
        [w - lean * (0.6 + 0.4 * r(6)), h + slant * 0.2 * r(7)],
        [-slant * 0.2 * r(8), h - slant * (0.1 + 0.25 * r(9))],
    ]
}

/// A box leaned as Rune's `El::slant` leans one: at `x`, `y`, `w` × `h`, its top edge moved right
/// by `tan(angle) · h` and each horizontal edge shortened by as much, so it stays in its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaned {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
}

impl Leaned {
    /// Its four corners, clockwise from the top left.
    #[cfg(test)]
    pub fn corners(&self) -> [[f32; 2]; 4] {
        let lean = self.angle.tan() * self.h;
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        [[x + lean, y], [x + w, y], [x + w - lean, y + h], [x, y + h]]
    }
}

/// The smallest leaned box, at the lean of the quad's own sides, that holds every point of the
/// quad `pts` (clockwise from the top left): a hit area Rune can test that covers a shape it
/// can't.
pub fn cover(pts: &[[f32; 2]]) -> Leaned {
    let [a, b, c, d] = [pts[0], pts[1], pts[2], pts[3]];
    // The lean: the mean of the left side's and the right side's, as x per y going up.
    let t = ((a[0] - d[0]) / (d[1] - a[1]) + (b[0] - c[0]) / (c[1] - b[1])) / 2.0;
    let top = pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let bottom = pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
    // Each point slid along the lean down to the bottom edge: the box's left and right there.
    let along = |p: &[f32; 2]| p[0] - t * (bottom - p[1]);
    let left = pts.iter().map(along).fold(f32::INFINITY, f32::min);
    let right = pts.iter().map(along).fold(f32::NEG_INFINITY, f32::max);
    let h = bottom - top;
    Leaned { x: left, y: top, w: right - left + t * h, h, angle: t.atan() }
}

/// A *living* quad, as the game draws a highlighted choice: a quad around the `w` × `h` box whose
/// corners never rest, each drifting on its own slow wave at the time `t` (seconds), so the shape
/// keeps reshaping while it's shown. `reach` is how far the corners go out; `seed` gives it its
/// rhythm and lean. The design sketch's `living`.
pub fn living(w: f32, h: f32, reach: f32, t: f32, seed: u32) -> Vec<[f32; 2]> {
    let r = |k: u32| noise(seed.wrapping_mul(29).wrapping_add(k));
    let wave = |k: u32| {
        let speed = 2.2 + 2.4 * r(k);
        let phase = r(k + 40) * std::f32::consts::TAU;
        0.5 + 0.5 * (t * speed + phase).sin()
    };
    // Leaning one way, as a cut, and the far corners reaching the furthest.
    let lean = reach * (0.6 + 0.6 * r(90)) * if r(91) < 0.5 { -1.0 } else { 1.0 };
    vec![
        [-reach * (0.2 + 0.8 * wave(1)) + lean, -reach * (0.3 + 0.9 * wave(2))],
        [w + reach * (0.4 + 1.4 * wave(3)) + lean, -reach * 0.5 * wave(4)],
        [w + reach * (0.1 + 0.6 * wave(5)) - lean, h + reach * (0.3 + 0.9 * wave(6))],
        [-reach * (0.3 + 1.2 * wave(7)) - lean, h + reach * 0.5 * wave(8)],
    ]
}

/// Screentone over the `w` × `h` box: lines at 45°, `pitch` apart and `width` thick, each cut to
/// the convex `clip`, as convex pieces to fill.
pub fn hatch(w: f32, h: f32, pitch: f32, width: f32, clip: &[[f32; 2]]) -> Vec<Vec<[f32; 2]>> {
    let half = width / (2.0 * std::f32::consts::SQRT_2);
    let mut lines = Vec::new();
    let mut x = -h - pitch;
    while x < w + pitch {
        // The line through (x + u, h - u), long enough to cross the box, as a thin quad.
        let (a, b) = ([x - pitch, h + pitch], [x + h + pitch, -pitch]);
        let quad = [[a[0] - half, a[1] - half], [b[0] - half, b[1] - half], [b[0] + half, b[1] + half], [a[0] + half, a[1] + half]];
        let piece = clip_convex(&quad, clip);
        if piece.len() >= 3 {
            lines.push(piece);
        }
        x += pitch;
    }
    lines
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

    #[test]
    fn a_living_slab_moves_with_the_clock_and_stays_within_its_reach() {
        let (w, h, reach) = (60.0, 20.0, 2.0);
        let at = |t: f32| living(w, h, reach, t, 7);
        assert_ne!(at(0.0), at(0.25), "its corners drift");
        assert_eq!(at(1.5), at(1.5), "the same at the same time: a still repeats");
        for t in (0..200).map(|i| i as f32 * 0.05) {
            for [x, y] in at(t) {
                assert!(
                    (-4.0 * reach..=w + 4.0 * reach).contains(&x) && (-2.0 * reach..=h + 2.0 * reach).contains(&y),
                    "({x}, {y}) at {t}"
                );
            }
        }
    }

    /// Whether `p` is inside the convex polygon `poly`, or within `slack` of its edge.
    fn holds(poly: &[[f32; 2]], p: [f32; 2], slack: f32) -> bool {
        let n = poly.len();
        let (cx, cy) = (poly.iter().map(|q| q[0]).sum::<f32>() / n as f32, poly.iter().map(|q| q[1]).sum::<f32>() / n as f32);
        (0..n).all(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let side = |q: [f32; 2]| ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])) / l;
            side(p) * side([cx, cy]).signum() >= -slack
        })
    }

    #[test]
    fn a_cover_holds_every_corner_of_the_loose_cut_and_leans_as_rune_leans() {
        for seed in 0..200 {
            for (w, h) in [(57.6, 26.0), (120.0, 26.0), (40.0, 20.8)] {
                let quad = inflate(&loose(w, h, h * 0.5, seed), 2.0);
                let c = cover(&quad);
                assert!(c.angle > 0.0 && c.angle.tan() * c.h < c.w, "seed {seed}: it leans right and stays a parallelogram: {c:?}");
                for p in &quad {
                    assert!(holds(&c.corners(), *p, 1e-3), "seed {seed}: {p:?} is outside {c:?}");
                }
                // No bigger than it needs to be: each of its sides touches a corner of the quad.
                let k = c.corners();
                for i in 0..4 {
                    let (a, b) = (k[i], k[(i + 1) % 4]);
                    let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
                    let gap = quad
                        .iter()
                        .map(|q| ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])).abs() / l)
                        .fold(f32::INFINITY, f32::min);
                    assert!(gap < 1e-2, "seed {seed}: side {i} of {c:?} is {gap} from the quad");
                }
            }
        }
    }

    #[test]
    fn a_loose_cut_looks_turned_the_same_way_whatever_its_seed() {
        for seed in 0..200 {
            let q = loose(57.6, 26.0, 13.0, seed);
            assert!(q[1][1] > q[0][1] && q[2][1] > q[3][1], "seed {seed}: the top falls and the bottom rises to the left: {q:?}");
        }
    }

    #[test]
    fn a_hatch_stays_inside_its_shape() {
        let shape = loose(80.0, 26.0, 13.0, 1);
        let lines = hatch(80.0, 26.0, 5.0, 1.2, &shape);
        assert!(lines.len() > 10, "lines across it: {}", lines.len());
        let inside = |p: [f32; 2]| {
            clip_convex(
                &[[p[0] - 0.01, p[1] - 0.01], [p[0] + 0.01, p[1] - 0.01], [p[0] + 0.01, p[1] + 0.01], [p[0] - 0.01, p[1] + 0.01]],
                &shape,
            )
            .len()
                >= 3
        };
        for line in &lines {
            let n = line.len() as f32;
            let centre = [line.iter().map(|p| p[0]).sum::<f32>() / n, line.iter().map(|p| p[1]).sum::<f32>() / n];
            assert!(inside(centre), "a piece at {centre:?} is outside the slab");
        }
    }
}

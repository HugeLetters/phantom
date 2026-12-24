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

/// Which way a slab cut at rest goes: its sides' lean and its edges' slope, each either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posture {
    /// The top edge stands left of the bottom one, not right.
    pub left: bool,
    /// The top and bottom edges rise to the right, not fall.
    pub rising: bool,
}

impl Posture {
    /// Top right of the bottom, edges falling to the right: the design sketch's cut.
    pub const SKETCH: Posture = Posture { left: false, rising: false };

    /// The posture of `seed`. Its two draws are picked so that the buttons that stand side by side
    /// don't all come out alike.
    pub fn of(seed: u32) -> Posture {
        let r = |k: u32| noise(seed.wrapping_mul(53).wrapping_add(k));
        Posture { left: r(10) < 0.5, rising: r(18) < 0.5 }
    }

    /// The lean's sign: 1 with the top edge right, -1 with it left.
    pub fn side(self) -> f32 {
        if self.left { -1.0 } else { 1.0 }
    }
}

/// A slab cut on the slant over the `w` × `h` box: the parallelogram leaning `lean` points, the
/// way of `seed`'s [`Posture`], each corner knocked by up to `jitter` points. The switch's bar.
pub fn cut(w: f32, h: f32, lean: f32, jitter: f32, seed: u32) -> Vec<[f32; 2]> {
    let r = |k: u32| (noise(seed.wrapping_mul(53).wrapping_add(k)) - 0.5) * 2.0 * jitter;
    let [a, b, c, d] = [[lean + r(1), r(2)], [w + r(3), r(4)], [w - lean + r(5), h + r(6)], [r(7), h + r(8)]];
    if !Posture::of(seed).left {
        return vec![a, b, c, d];
    }
    // Mirrored, and still clockwise from the top left.
    let m = |p: [f32; 2]| [w - p[0], p[1]];
    vec![m(b), m(a), m(d), m(c)]
}

/// The design sketch's loose cut over the `w` × `h` box (its `cut`): every corner moves in or out
/// by up to `slant` points, the sides leaning the same way so the slab reads as one cut, and the top
/// and bottom edges sloping together. `seed` says how far; `posture` says which way.
pub fn loose(w: f32, h: f32, slant: f32, seed: u32, posture: Posture) -> Vec<[f32; 2]> {
    let r = |k: u32| noise(seed.wrapping_mul(53).wrapping_add(k));
    let lean = slant * (0.5 + 0.5 * r(1));
    // Each corner's x, then its y, clockwise from the top left.
    let mut x = [lean * (0.6 + 0.4 * r(2)), w + slant * 0.2 * r(4), w - lean * (0.6 + 0.4 * r(6)), -slant * 0.2 * r(8)];
    let mut y = [-slant * 0.25 * r(3), slant * (0.15 + 0.25 * r(5)), h + slant * 0.2 * r(7), h - slant * (0.1 + 0.25 * r(9))];
    if posture.left {
        x = [w - x[1], w - x[0], w - x[3], w - x[2]];
    }
    if posture.rising {
        y = [y[1], y[0], y[3], y[2]];
    }
    (0..4).map(|i| [x[i], y[i]]).collect()
}

/// A box leaned as Rune's `El::slant` leans one: at `x`, `y`, `w` × `h`, its top edge moved right
/// by `tan(angle) · h` (left, for a negative angle) against its bottom one, and each horizontal
/// edge shortened by as much, so it stays in its box.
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
        let (right, left) = (lean.max(0.0), lean.min(0.0));
        [[x + right, y], [x + w + left, y], [x + w - right, y + h], [x - left, y + h]]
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
    // Leaning left, its top edge starts at the box's left and its foot stands in from it.
    Leaned { x: left + (t * h).min(0.0), y: top, w: right - left + (t * h).abs(), h, angle: t.atan() }
}

/// A shard over the `w` × `h` box: a quad sheared one way or the other, its corners knocked out
/// by up to `reach`, one of them drawn out into a spike along the box's diagonal.
pub fn blade(w: f32, h: f32, reach: f32, seed: u32) -> Vec<[f32; 2]> {
    let r = |k: u32| noise(seed.wrapping_mul(31).wrapping_add(k));
    // Sheared one way or the other, so no corner comes out square.
    let shear = reach * (0.8 + 0.8 * r(11)) * if r(12) < 0.5 { -1.0 } else { 1.0 };
    let mut pts = vec![
        [-reach * (0.3 + r(1)) + shear, -reach * (0.2 + 0.6 * r(2))],
        [w + reach * (0.2 + 0.8 * r(3)) + shear, -reach * 0.5 * r(4)],
        [w + reach * (0.1 + 0.5 * r(5)) - shear, h + reach * (0.2 + 0.6 * r(6))],
        [-reach * (0.1 + 0.6 * r(7)) - shear, h + reach * 0.4 * r(8)],
    ];
    // The spike: out of one corner, along the box's diagonal, then half again.
    let c = (r(9) * 4.0) as usize % 4;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let p = pts[c];
    let (dx, dy) = (p[0] - cx, p[1] - cy);
    let l = (dx * dx + dy * dy).sqrt().max(1e-3);
    let len = reach * (1.4 + 1.2 * r(10));
    pts[c] = [p[0] + dx / l * len, p[1] + dy / l * len * 0.6];
    pts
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

/// How round a [`Zigzag`]'s corners are: 0 sharp, 1 as round as they go. Sharp, the user's pick
/// (desk b78475dc), for every zigzag.
pub const SMOOTH: f32 = 0.0;

/// The red zigzag under what the pointer is on: a hovered row, tab or segment, a quiet button. From
/// `x0` to `x1`, its corners on `y` and `amp` below it in turn, starting on `y`: as many as fit
/// about `pitch` apart (two sides at least), spread to end exactly at `x1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zigzag {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    pub pitch: f32,
    pub amp: f32,
}

impl Zigzag {
    /// Its line, each inner corner rounded by `smooth` (0–1): the corner becomes a curve from
    /// `smooth / 2` of the way along the side before it to as far along the side after, bent toward
    /// the corner. 0 keeps the corners; 1 runs the curves into each other, a wave.
    pub fn points(&self, smooth: f32) -> Vec<[f32; 2]> {
        let n = ((self.x1 - self.x0) / self.pitch).max(2.0) as usize;
        let step = (self.x1 - self.x0) / n as f32;
        let corner = |k: usize| [self.x0 + k as f32 * step, self.y + if k.is_multiple_of(2) { 0.0 } else { self.amp }];
        let s = smooth.clamp(0.0, 1.0) / 2.0;
        if s <= 0.0 {
            return (0..=n).map(corner).collect();
        }
        // Points along each curve, its ends included.
        const SAMPLES: usize = 6;
        let at = |a: [f32; 2], b: [f32; 2], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let mut pts = vec![corner(0)];
        for k in 1..n {
            let (c, before, after) = (corner(k), corner(k - 1), corner(k + 1));
            let (a, b) = (at(c, before, s), at(c, after, s));
            for i in 0..=SAMPLES {
                let t = i as f32 / SAMPLES as f32;
                pts.push(at(at(a, c, t), at(c, b, t), t));
            }
        }
        pts.push(corner(n));
        pts
    }

    /// It stroked onto `shape`, `width` thick, in `color`, as one line, so a faded one fades evenly,
    /// at [`SMOOTH`].
    pub fn draw(&self, shape: rune::Shape, width: f32, color: rune::Color) -> rune::Shape {
        shape.stroke(self.points(SMOOTH), width, color)
    }
}

/// `pts` moved by (`dx`, `dy`).
pub fn moved(pts: &[[f32; 2]], dx: f32, dy: f32) -> Vec<[f32; 2]> {
    pts.iter().map(|p| [p[0] + dx, p[1] + dy]).collect()
}

/// `pts` turned `a` radians about (`cx`, `cy`).
pub fn turned(pts: &[[f32; 2]], a: f32, cx: f32, cy: f32) -> Vec<[f32; 2]> {
    let (s, c) = a.sin_cos();
    pts.iter().map(|p| [cx + (p[0] - cx) * c - (p[1] - cy) * s, cy + (p[0] - cx) * s + (p[1] - cy) * c]).collect()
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

/// A circle of radius `r` about (`x`, `y`), of as few corners as it needs at that size.
pub fn circle(x: f32, y: f32, r: f32) -> Vec<[f32; 2]> {
    let n = if r < 2.0 {
        6
    } else if r < 5.0 {
        10
    } else {
        18
    };
    (0..n).map(|i| i as f32 * std::f32::consts::TAU / n as f32).map(|a| [x + a.cos() * r, y + a.sin() * r]).collect()
}

/// Whether `p` is inside the convex polygon `poly`.
pub fn inside(poly: &[[f32; 2]], p: [f32; 2]) -> bool {
    let sides = (0..poly.len()).map(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    });
    let (mut left, mut right) = (false, false);
    for side in sides.filter(|s| s.abs() >= 1e-4) {
        left |= side > 0.0;
        right |= side < 0.0;
    }
    !(left && right)
}

/// The part of the segment from `a` to `b` inside the convex polygon `poly`, if any is.
pub fn clip_segment(a: [f32; 2], b: [f32; 2], poly: &[[f32; 2]]) -> Option<([f32; 2], [f32; 2])> {
    let n = poly.len();
    let cx = poly.iter().map(|p| p[0]).sum::<f32>() / n as f32;
    let cy = poly.iter().map(|p| p[1]).sum::<f32>() / n as f32;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let d = [b[0] - a[0], b[1] - a[1]];
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        // The edge's inward normal: the side the centre is on.
        let mut normal = [q[1] - p[1], p[0] - q[0]];
        if normal[0] * (cx - p[0]) + normal[1] * (cy - p[1]) < 0.0 {
            normal = [-normal[0], -normal[1]];
        }
        let from = normal[0] * (a[0] - p[0]) + normal[1] * (a[1] - p[1]);
        let along = normal[0] * d[0] + normal[1] * d[1];
        if along.abs() < 1e-6 {
            if from < 0.0 {
                return None;
            }
        } else if along > 0.0 {
            t0 = t0.max(-from / along);
        } else {
            t1 = t1.min(-from / along);
        }
    }
    let at = |t: f32| [a[0] + d[0] * t, a[1] + d[1] * t];
    (t0 < t1).then(|| (at(t0), at(t1)))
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
            for ((w, h), posture) in
                [(57.6, 26.0), (120.0, 26.0), (39.2, 26.0), (40.0, 20.8)].into_iter().flat_map(|s| POSTURES.map(|p| (s, p)))
            {
                let quad = inflate(&loose(w, h, h * 0.5, seed, posture), 2.0);
                let c = cover(&quad);
                let leans = c.angle * posture.side() > 0.0 && c.angle.abs().tan() * c.h < c.w;
                assert!(leans, "seed {seed}, {posture:?}: it leans its way and stays a parallelogram: {c:?}");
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
    fn a_loose_cut_goes_the_ways_its_posture_says_whatever_its_seed() {
        for (seed, posture) in (0..200).flat_map(|s| POSTURES.map(|p| (s, p))) {
            let q = loose(57.6, 26.0, 13.0, seed, posture);
            let at = format!("seed {seed}, {posture:?}: {q:?}");
            assert!((q[0][0] > q[3][0], q[1][0] > q[2][0]) == (!posture.left, !posture.left), "both sides lean its way: {at}");
            assert!((q[1][1] < q[0][1], q[2][1] < q[3][1]) == (posture.rising, posture.rising), "both edges slope its way: {at}");
        }
    }

    #[test]
    fn keys_take_all_four_postures_and_each_keeps_its_own() {
        let of = |i: usize| Posture::of(key_seed(&format!("button-{i}")));
        for posture in POSTURES {
            assert!((0..40).any(|i| of(i) == posture), "no key of 40 takes {posture:?}");
        }
        assert!((0..40).all(|i| of(i) == of(i)));
        // Its size changes, as with its label, and its posture doesn't.
        let seed = key_seed("add");
        let [narrow, wide] = [57.6, 120.0].map(|w| loose(w, 26.0, 13.0, seed, Posture::of(seed)));
        assert_eq!(narrow[0][0] > narrow[3][0], wide[0][0] > wide[3][0]);
        assert_eq!(narrow[1][1] > narrow[0][1], wide[1][1] > wide[0][1]);
    }

    const POSTURES: [Posture; 4] = [
        Posture::SKETCH,
        Posture { left: true, rising: false },
        Posture { left: false, rising: true },
        Posture { left: true, rising: true },
    ];

    #[test]
    fn a_zigzag_spans_its_ends_and_smoothing_only_rounds_its_corners() {
        let z = Zigzag { x0: 4.0, x1: 61.0, y: 20.0, pitch: 6.0, amp: 3.5 };
        let sharp = z.points(0.0);
        assert_eq!(sharp.len(), 10, "9 sides of about 6: {sharp:?}");
        assert_eq!((sharp[0], *sharp.last().unwrap()), ([4.0, 20.0], [61.0, 23.5]), "from end to end");
        for smooth in [0.35, 0.65, 1.0] {
            let pts = z.points(smooth);
            assert_eq!((pts[0], *pts.last().unwrap()), (sharp[0], *sharp.last().unwrap()), "{smooth}: the same ends");
            assert!(pts.windows(2).all(|p| p[1][0] >= p[0][0]), "{smooth}: it only goes right");
            assert!(pts.iter().all(|p| (20.0..=23.5).contains(&p[1])), "{smooth}: inside its depth");
            // A rounded corner falls short of the sharp one's depth (the ends stay where they are).
            let deepest = pts[1..pts.len() - 1].iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            assert!(deepest < 23.5 - 0.1 && deepest > 20.0 + 3.5 * (1.0 - smooth), "{smooth}: {deepest}");
        }
        assert!(Zigzag { x1: 5.0, ..z }.points(0.0).len() == 3, "two sides at least, however short");
    }
}

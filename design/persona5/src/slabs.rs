//! Two random slabs behind a dialog (#1012, rounds 6 and 7). The content's box is given; a seed picks
//! how the slabs lie. Nothing is retried: every seed gives a shape inside the bounds below, and
//! the same seed on another box or window gives the same shape stretched, so an open dialog whose
//! content grows never jumps to a new one.
//!
//! The upper slab covers the box from its top down past the lower slab's top edge, and the lower
//! one from there to the bottom, so together they always hold the content and neither does alone.
//! One sticks out at the left, the other at the right. Along each side the one that sticks out
//! leans so that the gap only widens away from the step, so the slabs never cross.

use crate::noise::noise;

/// What the slabs leave free at the window's edge, so a corner never looks clipped by it.
pub const EDGE: f32 = 8.0;
/// How far apart the tilts of the two edges inside the pair may be, in degrees either way.
const INNER_SPREAD: f32 = 0.4;
/// On a tall dialog the sides lean less, so they never run further sideways than they do here.
const LEAN_RUN: f32 = 260.0;

/// How closely the slabs hug the content: the grey around it, and the bounds a seed picks within.
/// Angles are in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// The grey the dialog wants around its content; a small window gets less, never under `least`.
    pub margin: f32,
    /// The least grey: no letter or button looks cut.
    pub least: f32,
    /// More grey on top of the margin, picked per edge, so the content isn't always as close.
    pub extra: f32,
    /// How far one slab sticks out past the other where their edges part. Under 14 it reads as a
    /// mistake or as one rectangle; the game's card has about 28 at this size, and past 44 the
    /// slabs stop reading as one card.
    pub step: [f32; 2],
    /// The pair's top and bottom edges, rising to the right as the game's do. One is steep and one
    /// gentle, so they're never parallel. The game's card has 5.2 and 2.2. A steep edge leaves an
    /// empty wedge between it and the content, so a closer fit is less steep.
    pub steep: [f32; 2],
    /// The steep one when it's the bottom edge, where nothing under the buttons fills the wedge.
    pub steep_bottom: [f32; 2],
    pub gentle: [f32; 2],
    /// The sides' lean from upright. The game's has 3 to 10. Past 9 the text beside it looks out
    /// of line.
    pub lean: [f32; 2],
}

/// Round 6's.
pub const LOOSE: Fit = Fit {
    margin: 34.0,
    least: 14.0,
    extra: 12.0,
    step: [16.0, 44.0],
    steep: [3.5, 6.0],
    steep_bottom: [3.5, 4.5],
    gentle: [1.0, 3.0],
    lean: [3.0, 9.0],
};
/// Round 7's A.
pub const CLOSE: Fit = Fit {
    margin: 20.0,
    least: 12.0,
    extra: 7.0,
    step: [16.0, 32.0],
    steep: [3.2, 4.8],
    steep_bottom: [2.4, 3.4],
    gentle: [1.0, 2.2],
    lean: [3.0, 7.0],
};
/// Round 7's B.
pub const TIGHT: Fit = Fit {
    margin: 13.0,
    least: 12.0,
    extra: 4.0,
    step: [14.0, 24.0],
    steep: [2.8, 4.0],
    steep_bottom: [1.8, 2.6],
    gentle: [0.8, 1.6],
    lean: [2.5, 5.0],
};

/// What the slabs hold: a `w` × `h` box, whose top may slant as the title's bar does.
#[derive(Clone, Copy, Debug)]
pub struct Content {
    pub w: f32,
    pub h: f32,
    /// The height of its top edge at the box's left and right side.
    pub top: [f32; 2],
}

/// Where the lower slab's top edge and the upper one's bottom edge pass the box's middle, as
/// parts of its height: each slab misses at least the title or the buttons, and they overlap.
const LOWER_TOP: [f32; 2] = [0.22, 0.42];
const UPPER_BOTTOM: [f32; 2] = [0.60, 0.80];
/// The least room between the content's box and the window's edge, sideways and up and down. A
/// dialog keeps its content this small (a long list scrolls), and then every seed fits.
pub const ROOM: [f32; 2] = [40.0, 33.0];

pub type Quad = [[f32; 2]; 4];

/// What the seed picks, each 0–1 within its bound.
#[derive(Clone, Copy, Debug)]
pub struct Recipe {
    /// The upper slab sticks out at the right and the lower one at the left, not the other way.
    pub flip: bool,
    /// The top edge is the steep one, not the bottom.
    pub steep_top: bool,
    pub steep: f32,
    pub gentle: f32,
    pub inner: f32,
    pub spread: f32,
    /// The left side's two leans and the right side's two.
    pub lean: [f32; 4],
    /// The step at the left and at the right.
    pub step: [f32; 2],
    /// Extra grey: left, right, top, bottom.
    pub extra: [f32; 4],
    pub lower_top: f32,
    pub upper_bottom: f32,
}

impl Recipe {
    pub fn seeded(seed: u32) -> Recipe {
        let r = |k: u32| noise(seed.wrapping_mul(2_654_435_761).wrapping_add(k.wrapping_mul(40_503)));
        Recipe {
            flip: r(1) < 0.5,
            steep_top: r(2) < 0.5,
            steep: r(3),
            gentle: r(4),
            inner: r(5),
            spread: r(6),
            lean: [r(7), r(8), r(9), r(10)],
            step: [r(11), r(12)],
            extra: [r(13), r(14), r(15), r(16)],
            lower_top: r(17),
            upper_bottom: r(18),
        }
    }
}

fn lerp([a, b]: [f32; 2], k: f32) -> f32 {
    a + (b - a) * k
}

/// A line up or down the page, `x` for a height, and one across it, `y` for an `x`.
#[derive(Clone, Copy)]
struct Side {
    x: f32,
    at: f32,
    run: f32,
}
#[derive(Clone, Copy)]
struct Across {
    y: f32,
    at: f32,
    rise: f32,
}
impl Side {
    fn x(self, y: f32) -> f32 {
        self.x + self.run * (y - self.at)
    }
}
impl Across {
    fn y(self, x: f32) -> f32 {
        self.y - self.rise * (x - self.at)
    }
}
fn cross(s: Side, a: Across) -> [f32; 2] {
    // x = s0 + run·y and y = a0 − rise·x.
    let (s0, a0) = (s.x(0.0), a.y(0.0));
    let y = (a0 - a.rise * s0) / (1.0 + a.rise * s.run);
    [s.x(y), y]
}

/// The upper and the lower slab for a content box in the middle of the window, in the box's
/// points, clockwise from the top left.
pub fn slabs(r: &Recipe, Content { w, h, top: held }: Content, f: &Fit, (win_w, win_h): (f32, f32)) -> [Quad; 2] {
    let room_x = (win_w - w) / 2.0 - EDGE;
    let room_y = (win_h - h) / 2.0 - EDGE;
    // A slanted edge is nearer its corner of the box than it is straight across.
    let true_margin = f.lean[1].to_radians().cos().recip();
    let mx = f.margin.min((room_x - f.step[0]) * 0.6).max(f.least) * true_margin;
    let my = f.margin.min(room_y * 0.5).max(f.least) * true_margin;
    let rise = |deg: f32| deg.to_radians().tan();

    // The outer edges. In a low window their tilts and their extra grey shrink together.
    let (steep, gentle) = (rise(lerp(if r.steep_top { f.steep } else { f.steep_bottom }, r.steep)), rise(lerp(f.gentle, r.gentle)));
    let (top, bottom) = if r.steep_top { (steep, gentle) } else { (gentle, steep) };
    let outer = |rise: f32, extra: f32| {
        let want = f.extra * extra + rise * (w + room_x);
        let k = ((room_y - my) / want.max(1e-3)).clamp(0.0, 1.0);
        (rise * k, my + f.extra * extra * k)
    };
    let (top, top_m) = outer(top, r.extra[2]);
    let (bottom, bottom_m) = outer(bottom, r.extra[3]);
    // It clears the content's own slant at both its ends, and touches the margin at one.
    let top = Across { y: held[0].min(held[1] + top * w) - top_m, at: 0.0, rise: top };
    let bottom = Across { y: h + bottom_m, at: w, rise: bottom };

    // The inner edges, which cross the middle of the content.
    let flat = 0.1 * h / (w / 2.0);
    let inner = lerp(f.gentle, r.inner);
    let spread = INNER_SPREAD * (2.0 * r.spread - 1.0);
    let lower_top = Across { y: h * lerp(LOWER_TOP, r.lower_top), at: w / 2.0, rise: rise(inner - spread).min(flat) };
    let upper_bottom = Across { y: h * lerp(UPPER_BOTTOM, r.upper_bottom), at: w / 2.0, rise: rise(inner + spread).min(flat) };

    // The sides. On the left the upper slab leans more, on the right the lower one: that's what
    // keeps the gap widening, whichever of the two sticks out.
    let tall = h + my + f.extra;
    let run = |k: f32| rise(lerp(f.lean, k)) * (LEAN_RUN / tall).min(1.0);
    let side = |a: f32, b: f32, step: f32, extra: f32| {
        let (more, less) = (run(a.max(b)), run(a.min(b)));
        let step = lerp(f.step, step) - f.step[0];
        let want = step + f.extra * extra + more * tall;
        let k = ((room_x - mx - f.step[0]) / want.max(1e-3)).clamp(0.0, 1.0);
        (more * k, less * k, f.step[0] + step * k, mx + f.extra * extra * k)
    };
    let (upper_l, lower_l) = {
        let (upper, lower, step, m) = side(r.lean[0], r.lean[1], r.step[0], r.extra[0]);
        let (up_end, low_start) = (upper_bottom.y(-m), lower_top.y(-m));
        if r.flip {
            let out = |m: f32| {
                let u = Side { x: -m, at: up_end, run: upper };
                (u, Side { x: u.x(low_start) - step, at: low_start, run: lower })
            };
            // The lower slab leans in on its way down: both move out until its foot clears too.
            let short = (out(m).1.x(h) + mx).max(0.0);
            out(m + short)
        } else {
            let l = Side { x: -m, at: h, run: lower };
            (Side { x: l.x(up_end) - step, at: up_end, run: upper }, l)
        }
    };
    let (upper_r, lower_r) = {
        let (lower, upper, step, m) = side(r.lean[2], r.lean[3], r.step[1], r.extra[1]);
        let (up_end, low_start) = (upper_bottom.y(w + m), lower_top.y(w + m));
        if r.flip {
            let out = |m: f32| {
                let l = Side { x: w + m, at: low_start, run: lower };
                (Side { x: l.x(up_end) + step, at: up_end, run: upper }, l)
            };
            let short = (w + mx - out(m).0.x(0.0)).max(0.0);
            out(m + short)
        } else {
            let u = Side { x: w + m, at: 0.0, run: upper };
            (u, Side { x: u.x(low_start) + step, at: low_start, run: lower })
        }
    };
    let quad = |l: Side, r: Side, t: Across, b: Across| [cross(l, t), cross(r, t), cross(r, b), cross(l, b)];
    [quad(upper_l, upper_r, top, upper_bottom), quad(lower_l, lower_r, lower_top, bottom)]
}

/// The leftmost point of `quads` at height `y`.
pub fn left_edge(quads: &[Quad; 2], y: f32) -> f32 {
    quads
        .iter()
        .filter_map(|q| {
            let (a, b) = (q[0], q[3]);
            (a[1] <= y && y <= b[1]).then(|| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]))
        })
        .fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: u32 = 6000;
    /// Rounding.
    const EPS: f32 = 0.05;

    /// How far inside a convex clockwise quad `p` is; negative outside.
    fn depth(q: &Quad, p: [f32; 2]) -> f32 {
        (0..4)
            .map(|i| {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                (dx * (p[1] - a[1]) - dy * (p[0] - a[0])) / dx.hypot(dy)
            })
            .fold(f32::MAX, f32::min)
    }

    /// Where the quad's left or right side is at height `y`.
    fn side_x(q: &Quad, right: bool, y: f32) -> f32 {
        let (a, b) = if right { (q[1], q[2]) } else { (q[0], q[3]) };
        a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
    }

    /// The widest bare grey beside, above and below the content: left, right, above, below.
    fn bare(q: &[Quad; 2], w: f32, h: f32, top: [f32; 2]) -> [f32; 4] {
        let [up, low] = q;
        let line = |a: [f32; 2], b: [f32; 2], x: f32| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]);
        let ends = |f: &dyn Fn(f32) -> f32| f(0.0).max(f(w));
        [
            -q.iter().flatten().map(|p| p[0]).fold(f32::MAX, f32::min),
            q.iter().flatten().map(|p| p[0]).fold(f32::MIN, f32::max) - w,
            ends(&|x| top[0] + (top[1] - top[0]) * x / w - line(up[0], up[1], x)),
            ends(&|x| line(low[3], low[2], x) - h),
        ]
    }

    /// Every bound, measured on the corners alone.
    fn check(q: &[Quad; 2], flip: bool, Content { w, h, top }: Content, f: &Fit, (win_w, win_h): (f32, f32), what: &str) {
        let [up, low] = q;
        // In the window.
        for p in q.iter().flatten() {
            let (x, y) = (p[0] + (win_w - w) / 2.0, p[1] + (win_h - h) / 2.0);
            assert!(
                x >= EDGE - EPS && x <= win_w - EDGE + EPS && y >= EDGE - EPS && y <= win_h - EDGE + EPS,
                "off the window at {x},{y}: {what}"
            );
        }
        // Each a convex quad with its corners in order: no bow tie.
        for s in q {
            for i in 0..4 {
                let (a, b, c) = (s[i], s[(i + 1) % 4], s[(i + 2) % 4]);
                assert!((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 100.0, "not convex: {what}");
            }
        }
        // The content with its margin is on the pair: circles of the margin's size around points
        // along the content's edge, and points in it.
        let m = f.least - EPS;
        for i in 0..=24 {
            let x = w * i as f32 / 24.0;
            let head = top[0] + (top[1] - top[0]) * x / w;
            for j in 0..=12 {
                let y = head + (h - head) * j as f32 / 12.0;
                let edge = i == 0 || i == 24 || j == 0 || j == 12;
                for a in 0..if edge { 16 } else { 1 } {
                    let (sn, cs) = (a as f32 * std::f32::consts::TAU / 16.0).sin_cos();
                    let p = if edge { [x + m * cs, y + m * sn] } else { [x, y] };
                    assert!(depth(up, p).max(depth(low, p)) >= -EPS, "{p:?} is off the slabs: {what}");
                }
            }
        }
        // And no big bare gap: the outer edges stay near the content, whichever window it's in.
        let [left, right, above, below] = bare(q, w, h, top);
        let across = f.extra + f.margin + f.step[1] + f.lean[1].to_radians().tan() * LEAN_RUN + 8.0;
        let up_down = |deg: f32| f.extra + f.margin + deg.to_radians().tan() * w + 8.0;
        assert!(left <= across && right <= across, "bare at the sides, {left} and {right}: {what}");
        assert!(
            above <= up_down(f.steep[1]) && below <= up_down(f.steep_bottom[1].max(f.gentle[1])),
            "bare above or below, {above} and {below}: {what}"
        );
        // Each slab alone misses content at the end that isn't its own.
        for x in [0.0, w / 2.0, w] {
            assert!(depth(low, [x, top[0] + (top[1] - top[0]) * x / w + 1.0]) < 0.0, "the lower slab holds the title: {what}");
            assert!(depth(up, [x, h - 8.0]) < 0.0, "the upper slab holds the buttons: {what}");
        }
        // The outline steps exactly twice: at opposite ends, by a step that's within its bound.
        let (up_out, up_in) = if flip { (up[2], up[3]) } else { (up[3], up[2]) };
        let (low_out, low_in) = if flip { (low[0], low[1]) } else { (low[1], low[0]) };
        assert!(depth(low, up_in) > 4.0 && depth(up, low_in) > 4.0, "an inner corner shows: {what}");
        for (p, other, right) in [(up_out, low, flip), (low_out, up, !flip)] {
            let step = (p[0] - side_x(other, right, p[1])) * if right { 1.0 } else { -1.0 };
            assert!(step >= f.step[0] - 1.0 && step <= f.step[1] + 1.0, "a step of {step}: {what}");
        }
        // And its height shows: what's left of the other slab past each step.
        let (foot, head) = if flip { (low[2], up[0]) } else { (low[3], up[1]) };
        let least = f.margin.min(16.0) + 4.0;
        assert!(foot[1] - up_out[1] >= least && low_out[1] - head[1] >= least, "a low step: {what}");
        // Gentle angles.
        for s in q {
            for (a, b) in [(s[0], s[1]), (s[3], s[2])] {
                let deg = ((a[1] - b[1]) / (b[0] - a[0])).atan().to_degrees();
                assert!((-0.01..=f.steep[1] + 0.01).contains(&deg), "a tilt of {deg}: {what}");
            }
            for (a, b) in [(s[0], s[3]), (s[1], s[2])] {
                let deg = ((b[0] - a[0]) / (b[1] - a[1])).atan().to_degrees();
                assert!((-0.01..=f.lean[1] + 0.01).contains(&deg), "a lean of {deg}: {what}");
            }
        }
    }

    const FITS: [Fit; 3] = [LOOSE, CLOSE, TIGHT];

    /// A content and a window that `seed` picks: windows from the smallest up, boxes up to what
    /// the window has room for, their tops level or slanted as the title's bar.
    fn case(seed: u32) -> (Content, (f32, f32)) {
        let r = |k: u32| noise(seed.wrapping_mul(7919).wrapping_add(k));
        let small = r(0) < 0.3;
        let win = if small { (640.0, 320.0) } else { (640.0 + 960.0 * r(1), 320.0 + 680.0 * r(2)) };
        let most = (win.0 - 2.0 * ROOM[0], win.1 - 2.0 * ROOM[1]);
        // Now and then exactly the most that fits.
        let pick = |k: f32| if k > 0.9 { 1.0 } else { k / 0.9 };
        let (w, h) = (lerp([300.0, most.0.min(760.0)], pick(r(3))), lerp([96.0, most.1], pick(r(4))));
        let top = if r(5) < 0.5 { [0.0; 2] } else { [0.036 * w, 0.0] };
        (Content { w, h, top }, win)
    }

    #[test]
    fn every_seed_keeps_the_bounds() {
        for f in FITS {
            for seed in 0..SEEDS {
                let (r, (c, win)) = (Recipe::seeded(seed), case(seed));
                check(&slabs(&r, c, &f, win), r.flip, c, &f, win, &format!("seed {seed}, {c:?} in {win:?}, {f:?}"));
            }
        }
    }

    /// Every bound at its end, in every combination of the ends.
    #[test]
    fn the_ends_of_the_bounds_keep_them() {
        for bits in 0..1u32 << 15 {
            let b = |k: u32| (bits >> k & 1) as f32;
            let r = Recipe {
                flip: bits & 1 != 0,
                steep_top: bits & 2 != 0,
                steep: b(2),
                gentle: b(3),
                inner: b(4),
                spread: b(5),
                lean: [b(6), b(7), b(7), b(6)],
                step: [b(8), b(9)],
                extra: [b(10), b(11), b(12), b(12)],
                lower_top: b(13),
                upper_bottom: b(14),
            };
            for (size, win) in [
                ((484.0, 160.0), (960.0, 600.0)),
                ((560.0, 254.0), (640.0, 320.0)),
                ((484.0, 96.0), (640.0, 320.0)),
                ((484.0, 500.0), (960.0, 600.0)),
            ] {
                for f in FITS {
                    let c = Content { w: size.0, h: size.1, top: [16.0, 0.0] };
                    check(&slabs(&r, c, &f, win), r.flip, c, &f, win, &format!("{r:?}, {c:?} in {win:?}, {f:?}"));
                }
            }
        }
    }

    /// The same seed as the content grows by a point, or the window by one: nothing jumps.
    #[test]
    fn a_growing_dialog_stretches() {
        for f in FITS {
            for seed in 0..SEEDS {
                let (r, (c, win)) = (Recipe::seeded(seed), case(seed));
                let at = |h: f32, win: (f32, f32)| {
                    let q = slabs(&r, Content { h, ..c }, &f, win);
                    q.map(|q| q.map(|p| [p[0] + (win.0 - c.w) / 2.0, p[1] + (win.1 - h) / 2.0]))
                };
                let was = at(c.h - 1.0, win);
                for (what, now) in [("content", at(c.h, win)), ("window", at(c.h - 1.0, (win.0 + 1.0, win.1 + 1.0)))] {
                    for (a, b) in was.iter().flatten().zip(now.iter().flatten()) {
                        let d = (a[0] - b[0]).hypot(a[1] - b[1]);
                        assert!(d < 3.0, "seed {seed}: a corner moved {d} for a point of {what}");
                    }
                }
            }
        }
    }

    /// Seeds one apart (one opening and the next) look different.
    #[test]
    fn the_next_opening_differs() {
        let c = Content { w: 484.0, h: 160.0, top: [16.0, 0.0] };
        // A tighter fit has less room to differ in.
        for (f, least) in [(LOOSE, 6.0), (CLOSE, 3.0), (TIGHT, 2.0)] {
            let at = |seed: u32| slabs(&Recipe::seeded(seed), c, &f, (960.0, 600.0));
            for seed in 0..SEEDS {
                let (a, b) = (at(seed), at(seed + 1));
                let most = a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max);
                assert!(most > least, "seeds {seed} and the next differ by {most}");
            }
        }
    }
}

//! The stars on the torn poster's black shard (#1012, round 2), after the game's menu: each a small
//! solid star inside nested outlines, laid over its neighbours so their lines end at its edge. Every
//! star is round 1's: the same five points and the same line to gap.
//!
//! The field is endless and fixed: a star's place, size and turn come from its cell's number alone,
//! counted from the window's top right corner. So it keeps to that corner as the window is resized,
//! with nothing jumping and no seam.

use super::grounds::shard_white;
use super::*;
use rune::{FillRule, Path};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stars {
    /// Round 1's one big star, which `Dir::window` draws.
    One,
    /// A: scattered, off-white on black, some with mid grey for the black.
    Game,
    /// B: A's layout in round 1's dark colours.
    Quiet,
    /// C: one star over and over, in B's colours.
    Repeat,
}

/// Round 1's star, by the distance between its outlines: the solid star's points and an outline's width.
const CORE: f32 = 26.0 / 34.0;
const LINE: f32 = 13.0 / 34.0;

#[derive(Clone, Copy)]
struct Star {
    at: [f32; 2],
    /// From one outline to the next, along a point.
    pitch: f32,
    /// Outlines round the solid star.
    rings: u32,
    turn: f32,
    grey: bool,
    /// Which lies over which: the higher over the lower.
    over: f32,
}

impl Star {
    /// To the points' ends, with the gap that parts it from its neighbours.
    fn reach(&self) -> f32 {
        self.pitch * (CORE + self.rings as f32 + 1.0 - LINE)
    }
    fn outline(&self, r: f32) -> Vec<[f32; 2]> {
        (0..10)
            .map(|i| {
                let a = self.turn + i as f32 * std::f32::consts::TAU / 10.0;
                let k = if i % 2 == 0 { r } else { r * 0.56 };
                [self.at[0] + a.cos() * k, self.at[1] + a.sin() * k]
            })
            .collect()
    }
    /// All its lines as one shape, over the star's own ground where it has one to cover what's under it.
    fn draw(&self, sh: Shape, ground: Option<Color>, line: Color) -> Shape {
        let mut path = Path::new();
        let mut add = |r: f32| {
            let mut p = std::mem::take(&mut path);
            for (i, q) in self.outline(r).into_iter().enumerate() {
                p = if i == 0 { p.move_to(q) } else { p.line_to(q) };
            }
            path = p.close();
        };
        add(self.pitch * CORE);
        for k in 1..=self.rings {
            let r = self.pitch * (CORE + k as f32);
            add(r - self.pitch * LINE);
            add(r);
        }
        let sh = if let Some(c) = ground { sh.fill(self.outline(self.reach()), c) } else { sh };
        sh.fill_path_with(&path, FillRule::EvenOdd, line)
    }
}

/// How far `p` is outside the convex `room`; 0 within.
fn outside(p: [f32; 2], room: &[[f32; 2]]) -> f32 {
    let n = room.len();
    // Clockwise on the screen, as every room here is.
    (0..n)
        .map(|i| {
            let (a, b) = (room[i], room[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (dy * (p[0] - a[0]) - dx * (p[1] - a[1])) / dx.hypot(dy)
        })
        .fold(0.0, f32::max)
}

/// The cells whose stars may show in `w` × `h`, with their middles: a lattice of `step` whose every other
/// row is half a step along, tilted, with its first cell `off` from the window's top right corner. The tilt
/// lets a level strip between two panes cross several rows, so some stars show whole at any height.
fn lattice((w, h): (f32, f32), step: [f32; 2], off: [f32; 2]) -> Vec<(i32, i32, [f32; 2])> {
    let far = ((w.hypot(h) + 200.0) / step[0].min(step[1])).ceil() as i32;
    let (sin, cos) = TILT.sin_cos();
    let mut all = vec![];
    for j in -far..=far {
        for i in -far..=far {
            let x = (i as f32 + if j.rem_euclid(2) == 1 { 0.5 } else { 0.0 }) * step[0] + off[0];
            let y = j as f32 * step[1] + off[1];
            let p = [w + x * cos - y * sin, x * sin + y * cos];
            if p[0] > -200.0 && p[0] < w + 200.0 && p[1] > -200.0 && p[1] < h + 200.0 {
                all.push((i, j, p));
            }
        }
    }
    all
}
const TILT: f32 = -0.16;

/// A and B's stars: small ones over a few big ones, over a layer of the biggest that leaves no bare
/// ground.
fn scattered(size: (f32, f32)) -> Vec<Star> {
    // The scatter, of some hundreds tried, that shows the most whole stars in the windows' strips.
    const SEED: u32 = 41;
    let random = |i: i32, j: i32, n: u32| noise((i + 4096) as u32 * 8209 + (j + 4096) as u32 * 131 + n * 7919 + SEED * 104729);
    let turned = |k: f32| k * std::f32::consts::TAU / 5.0;
    let under = lattice(size, [105.0, 90.0], [0.0, 0.0]).into_iter().map(|(i, j, at)| {
        let r = |n: u32| random(i, j, n + 20);
        Star { at, pitch: 14.0 + 2.0 * r(1), rings: 6, turn: turned(r(4)), grey: r(5) < 0.16, over: r(6) - 20.0 }
    });
    let mut all: Vec<Star> = lattice(size, [44.0, 38.0], [0.0, 0.0])
        .into_iter()
        .map(|(i, j, p)| {
            let r = |n: u32| random(i, j, n);
            let (pitch, rings) = match r(0) {
                k if k < 0.50 => (8.0 + 1.5 * r(1), 2),
                k if k < 0.82 => (10.0 + 2.0 * r(1), 3),
                _ => (14.0 + 2.0 * r(1), 5),
            };
            Star {
                at: [p[0] + (r(2) - 0.5) * 14.0, p[1] + (r(3) - 0.5) * 12.0],
                pitch,
                rings,
                turn: turned(r(4)),
                grey: r(5) < 0.16,
                over: r(6) - rings as f32,
            }
        })
        .chain(under)
        .collect();
    all.sort_by(|a, b| a.over.total_cmp(&b.over));
    all
}

/// C's stars, side by side: none covers another.
fn repeated(size: (f32, f32)) -> Vec<Star> {
    lattice(size, [47.0, 39.0], [0.0, 68.0])
        .into_iter()
        .map(|(_, _, at)| Star { at, pitch: 8.0, rings: 2, turn: TILT - std::f32::consts::FRAC_PI_2, grey: false, over: 0.0 })
        .collect()
}

impl Stars {
    /// The stars that show in the convex `room` of a `size` window. They run out past its edges.
    pub fn draw(self, sh: Shape, size: (f32, f32), room: &[[f32; 2]]) -> Shape {
        let all = if self == Stars::Repeat { repeated(size) } else { scattered(size) };
        let (quiet, grey) = (hex("#33302f"), hex("#828180"));
        let shown = all.iter().filter(|s| outside(s.at, room) < s.reach());
        let before = sh.ops.len();
        let sh = shown.fold(sh, |sh, s| match self {
            Stars::Game => s.draw(sh, Some(if s.grey { grey } else { black() }), shard_white()),
            Stars::Repeat => s.draw(sh, None, quiet),
            _ => s.draw(sh, Some(black()), quiet),
        });
        if env("P5_COUNT").is_some() {
            println!("{self:?} {size:?}: {} shapes for the stars", sh.ops.len() - before);
        }
        sh
    }
}

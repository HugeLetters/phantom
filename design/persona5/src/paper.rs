//! The one paper of Phantom Thieves (#1012, panes round 2): a sheet whose straight edges wander a little, as
//! the notice's and the palette's do, in an even off-white rim. One number says how ragged it is.
//!
//! - **What the number is:** how many times as deep as the notice's the bends are. At 1 an edge wanders over
//!   [`DEPTH`] points, at 1.6 (the palette) over 2.2. In points and not degrees: a sheet of any size has the same
//!   edge, a larger one only more of it.
//! - **What keeps it still:** an edge is an endless line of bends [`EVERY`] points apart, measured from the end
//!   that stays where it is. Where the sheet ends only cuts that line: a sheet that grows uncovers bends, and
//!   none moves or changes.

use crate::noise::noise;
use crate::shapes::inflate;

/// How far an edge wanders at raggedness 1, how far apart its bends are, and how wide the rim is.
pub const DEPTH: f32 = 1.4;
const EVERY: f32 = 36.0;
pub const RIM: f32 = 3.0;

pub const LEFT: u32 = 0;
pub const FOOT: u32 = 1;
pub const RIGHT: u32 = 2;
pub const TOP: u32 = 3;

/// One edge's bends. `against`: it's the other side of a tear, so it's out where the first one is in.
#[derive(Clone, Copy)]
pub struct Edge {
    pub seed: u32,
    pub side: u32,
    pub against: bool,
}

impl Edge {
    pub fn of(seed: u32, side: u32) -> Edge {
        Edge { seed, side, against: false }
    }
    /// Bend `i`: how far along the edge, and how far out, 0 to 1.
    fn bend(self, i: u32) -> (f32, f32) {
        let r = |k: u32| noise(self.seed.wrapping_mul(97).wrapping_add(self.side * 64 + 2 * i + k)) * 2.0 - 1.0;
        let out = r(2).abs();
        (i as f32 * EVERY + r(1) * DEPTH * 0.5, if self.against { 1.0 - out } else { out })
    }
    /// How far out the edge is `u` along it.
    pub fn at(self, u: f32) -> f32 {
        let mut a = self.bend(0);
        for i in 1.. {
            let b = self.bend(i);
            if u <= b.0 {
                return a.1 + (b.1 - a.1) * ((u - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
            }
            a = b;
        }
        unreachable!()
    }
    /// The bends between `from` and `to`.
    fn between(self, from: f32, to: f32) -> Vec<f32> {
        (0..).map(|i| self.bend(i).0).take_while(|u| *u < to - 0.25).filter(|u| *u > from + 0.25).collect()
    }
}

/// A sheet: where each edge is at its innermost, and its bends. The content keeps inside those lines.
pub struct Paper {
    pub ragged: f32,
    pub left: f32,
    pub right: f32,
    /// The top's height at `x` 0 and at `right`: it may slant with what's under it.
    pub top: [f32; 2],
    pub foot: f32,
    /// Left, foot, right, top.
    pub edges: [Edge; 4],
    /// The sides' bends are counted up from this height, not down from 0: for a sheet whose foot stays put.
    pub up_from: Option<f32>,
}

/// A sheet's outline, clockwise from the top left, and which of its points are the foot's, corners and all.
pub struct Outline {
    pub face: Vec<[f32; 2]>,
    pub foot: std::ops::RangeInclusive<usize>,
}

impl Paper {
    /// How far the edges wander.
    pub fn depth(&self) -> f32 {
        DEPTH * self.ragged
    }

    pub fn outline(&self) -> Outline {
        let d = self.depth();
        let [l, f, r, t] = self.edges;
        let along = |y: f32| self.up_from.map_or(y, |from| from - y);
        let left = |y: f32| self.left - d * l.at(along(y));
        let right = |y: f32| self.right + d * r.at(along(y));
        let top = |x: f32| self.top[0] + (self.top[1] - self.top[0]) * x / self.right - d * t.at(x);
        let foot = |x: f32| self.foot + d * f.at(x);
        let corner = |side: &dyn Fn(f32) -> f32, across: &dyn Fn(f32) -> f32, x: f32| {
            let x = (0..8).fold(x, |x, _| side(across(x)));
            [x, across(x)]
        };
        let (tl, tr) = (corner(&left, &top, self.left), corner(&right, &top, self.right));
        let (bl, br) = (corner(&left, &foot, self.left), corner(&right, &foot, self.right));
        // Down a side: its bends' heights, from the top.
        let down = |e: Edge, from: f32, to: f32| {
            let (a, b) = (along(from), along(to));
            let mut ys: Vec<f32> = e.between(a.min(b), a.max(b)).into_iter().map(along).collect();
            ys.sort_by(f32::total_cmp);
            ys
        };
        let mut face = vec![tl];
        face.extend(t.between(tl[0], tr[0]).into_iter().map(|x| [x, top(x)]));
        face.push(tr);
        face.extend(down(r, tr[1], br[1]).into_iter().map(|y| [right(y), y]));
        let from = face.len();
        face.push(br);
        face.extend(f.between(bl[0], br[0]).into_iter().rev().map(|x| [x, foot(x)]));
        face.push(bl);
        let to = face.len() - 1;
        face.extend(down(l, tl[1], bl[1]).into_iter().rev().map(|y| [left(y), y]));
        Outline { face, foot: from..=to }
    }
}

impl Outline {
    /// The band `d` wide just outside the foot, as convex pieces that overlap a little: drawn over rows, it cuts
    /// them along the edge itself.
    pub fn under_foot(&self, d: f32) -> Vec<Vec<[f32; 2]>> {
        let out = inflate(&self.face, d);
        let (from, to) = (*self.foot.start(), *self.foot.end());
        (from..to)
            .map(|i| {
                let (a, b, c, e) = (self.face[i], self.face[i + 1], out[i + 1], out[i]);
                // The foot runs to the left.
                vec![a, b, [c[0] - 0.4, c[1]], [e[0] + 0.4, e[1]]]
            })
            .collect()
    }
}

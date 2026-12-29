//! The one paper of Phantom Thieves ([SPEC: Paper](../../../../design/persona5/SPEC.md#paper)): a sheet whose
//! straight edges wander a little, in an even off-white rim. One number says how ragged it is. The panes are cut
//! from it ([`super::backdrop`]); dialogs aren't, they're slabs ([`super::slabs`]).
//!
//! - **The number** is how many times as deep as the notices' the bends are: at 1 an edge wanders over [`DEPTH`]
//!   points, at 1.6 (the palette and the panes) over 2.2. It's points, not a share of the size: a larger sheet has
//!   more of the same edge.
//! - **Nothing jumps in a resize:** an edge is an endless line of bends [`Edge::every`] points apart, counted from the end
//!   that stays where it is. The sheet's size only cuts that line, so growing uncovers bends and moves none.

use rune::{Color, LineCap, Shape};

use super::shapes::{inflate, noise};

/// How far an edge wanders at raggedness 1.
const DEPTH: f32 = 1.4;
/// How wide the off-white rim is.
pub const RIM: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
pub enum Side {
    Left,
    Foot,
    Right,
    Top,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Foot, Side::Right, Side::Top];
}

/// One edge's bends.
#[derive(Clone, Copy)]
pub struct Edge {
    pub seed: u32,
    pub side: Side,
    /// How far apart its bends are.
    pub every: f32,
    /// It's the other side of a tear: out where the first one, of the same seed and side, is in.
    pub against: bool,
}

impl Edge {
    /// How far apart a sheet's bends are.
    pub const EVERY: f32 = 36.0;

    pub fn of(seed: u32, side: Side) -> Edge {
        Edge { seed, side, every: Self::EVERY, against: false }
    }

    /// Bend `i`: how far along the edge, and how far out, 0 to 1.
    fn bend(self, i: u32) -> (f32, f32) {
        let r = |k: u32| noise(self.seed.wrapping_mul(97).wrapping_add(self.side as u32 * 64 + 2 * i + k)) * 2.0 - 1.0;
        let out = r(2).abs();
        (i as f32 * self.every + r(1) * DEPTH * 0.5, if self.against { 1.0 - out } else { out })
    }

    /// How far out the edge is `u` along it, 0 to 1.
    fn at(self, u: f32) -> f32 {
        // The last bend that's surely before `u`; before the first one the edge is level.
        let from = ((u / self.every) as u32).saturating_sub(1);
        let mut a = self.bend(from);
        for i in from + 1.. {
            let b = self.bend(i);
            if u <= b.0 {
                return a.1 + (b.1 - a.1) * ((u - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
            }
            a = b;
        }
        unreachable!("an edge has no last bend")
    }

    /// The bends between `from` and `to`.
    fn between(self, from: f32, to: f32) -> impl Iterator<Item = f32> {
        (0..).map(move |i| self.bend(i).0).take_while(move |u| *u < to - 0.25).filter(move |u| *u > from + 0.25)
    }
}

/// A sheet: its lines, each edge at its innermost, and the bends that wander out from them. What's on the sheet
/// keeps inside the lines.
pub struct Paper {
    pub ragged: f32,
    pub left: f32,
    pub right: f32,
    /// The top's height at `x` 0 and at `right`: it may slant.
    pub top: [f32; 2],
    pub foot: f32,
    /// Left, foot, right, top.
    pub edges: [Edge; 4],
    /// The sides' bends are counted up from this height, for a sheet whose foot stays put; `None` counts them down
    /// from 0.
    pub up_from: Option<f32>,
}

/// A sheet's outline, clockwise from the top left.
pub struct Outline {
    pub face: Vec<[f32; 2]>,
    /// Which of its points are its corners: top left, top right, bottom right, bottom left.
    corners: [usize; 4],
}

/// How far the edges of a sheet this ragged wander.
pub fn depth(ragged: f32) -> f32 {
    DEPTH * ragged
}

impl Paper {
    pub fn outline(&self) -> Outline {
        let d = depth(self.ragged);
        let [l, f, r, t] = self.edges;
        let along = |y: f32| self.up_from.map_or(y, |from| from - y);
        let left = |y: f32| self.left - d * l.at(along(y));
        let right = |y: f32| self.right + d * r.at(along(y));
        let top = |x: f32| self.top[0] + (self.top[1] - self.top[0]) * x / self.right - d * t.at(x);
        let foot = |x: f32| self.foot + d * f.at(x);
        // Where two wandering edges meet.
        let corner = |side: &dyn Fn(f32) -> f32, across: &dyn Fn(f32) -> f32, x: f32| {
            let x = (0..8).fold(x, |x, _| side(across(x)));
            [x, across(x)]
        };
        let (tl, tr) = (corner(&left, &top, self.left), corner(&right, &top, self.right));
        let (bl, br) = (corner(&left, &foot, self.left), corner(&right, &foot, self.right));
        // The heights of a side's bends, from the top down.
        let down = |e: Edge, from: f32, to: f32| {
            let (a, b) = (along(from), along(to));
            let mut ys: Vec<f32> = e.between(a.min(b), a.max(b)).map(along).collect();
            ys.sort_by(f32::total_cmp);
            ys
        };
        let mut face = vec![tl];
        face.extend(t.between(tl[0], tr[0]).map(|x| [x, top(x)]));
        let mut corners = [0, face.len(), 0, 0];
        face.push(tr);
        face.extend(down(r, tr[1], br[1]).into_iter().map(|y| [right(y), y]));
        corners[2] = face.len();
        face.push(br);
        let mut xs: Vec<f32> = f.between(bl[0], br[0]).collect();
        xs.reverse();
        face.extend(xs.into_iter().map(|x| [x, foot(x)]));
        corners[3] = face.len();
        face.push(bl);
        face.extend(down(l, tl[1], bl[1]).into_iter().rev().map(|y| [left(y), y]));
        Outline { face, corners }
    }
}

impl Outline {
    /// The line `d` outside `side`, corners and all, clockwise.
    pub fn side(&self, side: Side, d: f32) -> Vec<[f32; 2]> {
        let mut out = inflate(&self.face, d);
        out.push(out[0]);
        let [_, tr, br, bl] = self.corners;
        match side {
            Side::Top => out[..=tr].to_vec(),
            Side::Right => out[tr..=br].to_vec(),
            Side::Foot => out[br..=bl].to_vec(),
            Side::Left => out[bl..].to_vec(),
        }
    }

    /// The band from `from` to `to` outside `side`, its corners square. It's a line and not the edge of a filled
    /// outline: Rune leaves a nick at some of a filled one's bends, other ones for each size, which would flicker in a
    /// resize. Its joints are round, as straight ones leave a seam at each bend.
    pub fn band(&self, shape: Shape, side: Side, [from, to]: [f32; 2], color: Color) -> Shape {
        let (line, width) = (self.side(side, (from + to) / 2.0), to - from);
        // A round end stops short of its corner: from 2 points before it to half the width past it, a square one.
        let end = |[x, y]: [f32; 2], [bx, by]: [f32; 2]| {
            let (dx, dy) = (x - bx, y - by);
            let long = dx.hypot(dy).max(1e-3);
            let on = |d: f32| [x + dx / long * d, y + dy / long * d];
            [on(-long.min(2.0)), on(width / 2.0)]
        };
        let n = line.len();
        let ends = [end(line[0], line[1]), end(line[n - 1], line[n - 2])];
        let shape = shape.stroke(line, width, color);
        ends.into_iter().fold(shape, |shape, [a, b]| shape.line(a, b, width, LineCap::Butt, color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(ragged: f32, w: f32, h: f32, seed: u32) -> Paper {
        let edges = Side::ALL.map(|side| Edge::of(seed, side));
        Paper { ragged, left: 0.0, right: w, top: [0.0; 2], foot: h, edges, up_from: None }
    }

    /// One number: every point stays out of the lines by no more than the depth, some by most of it, and a sheet
    /// twice as ragged is the same one twice as deep.
    #[test]
    fn the_strength_is_how_deep_the_bends_are_and_nothing_else() {
        let (w, h) = (900.0, 500.0);
        let out = |p: &[f32; 2]| [(-p[0]).max(p[0] - w), (-p[1]).max(p[1] - h)].into_iter().fold(f32::MIN, f32::max);
        for seed in 0..16 {
            let of = |ragged: f32| sheet(ragged, w, h, seed).outline().face;
            for ragged in [1.0, 1.6, 2.6] {
                let outs: Vec<f32> = of(ragged).iter().map(out).collect();
                let (least, most) = outs.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
                let deep = 1.4 * ragged;
                assert!(least >= -1e-3 && most <= deep + 1e-3 && most > 0.8 * deep, "seed {seed}, {ragged}: {least} to {most}");
            }
            // Clear of the corners, which take in or leave out a bend as the sides next to them move.
            let clear = |p: &[f32; 2]| (p[0] > 40.0 && p[0] < w - 40.0) || (p[1] > 40.0 && p[1] < h - 40.0);
            let [once, twice] = [1.0, 2.0].map(|ragged| of(ragged).into_iter().filter(clear).collect::<Vec<_>>());
            assert_eq!(once.len(), twice.len(), "seed {seed}: as many bends");
            for (a, b) in once.iter().zip(&twice) {
                assert!((out(b) - 2.0 * out(a)).abs() < 0.1, "seed {seed}: {a:?} and {b:?}");
            }
        }
    }

    /// The four sides are the whole outline, each from corner to corner, and a line outside one follows its bends.
    #[test]
    fn a_line_outside_a_side_follows_its_bends() {
        let o = sheet(1.6, 900.0, 500.0, 3).outline();
        let round: Vec<_> = [Side::Top, Side::Right, Side::Foot, Side::Left].into_iter().flat_map(|side| o.side(side, 0.0)).collect();
        assert_eq!(round.len(), o.face.len() + 4, "each corner twice");
        for corner in o.corners.map(|i| o.face[i]) {
            assert!(round.windows(2).chain([[round[0], round[round.len() - 1]].as_slice()]).any(|p| p == [corner; 2]), "{corner:?}");
        }
        let (edge, line) = (o.side(Side::Foot, 0.0), o.side(Side::Foot, 1.5));
        for (a, b) in edge.iter().zip(&line).skip(1).take(edge.len() - 2) {
            assert!((b[1] - a[1] - 1.5).abs() < 0.1 && (a[0] - b[0]).abs() < 0.2, "{a:?} to {b:?}");
        }
    }
}

//! How the Phantom Thieves' Settings end under the tabs ([SPEC: Ground and
//! window](../../design/persona5/SPEC.md#ground-and-window)): along a slanted edge that comes out of the tabs to
//! both sides of the window. The rows are erased above it, always and wherever the page is scrolled, so the window's
//! own poster shows there, its stars with it, and at rest there's nothing to see. Once the page is scrolled an off-white line lies along the edge, whole at once,
//! and at the top it's gone at once.

use std::rc::Rc;

use rune::{El, Shape, canvas, el};

use super::cut::Cut;
use super::palette::Palette;
use kit::{PageCut, PageCutData, Ui};

/// Where the edge meets the tabs, down from their foot: at their left end and at their right.
const MEETS: [f32; 2] = [0.5, -9.0];
/// How steeply it falls away on the left and climbs on the right; and how far it keeps from the first row at rest, and
/// from the window's top, as in a window 960 wide: in a wider one it's less steep.
const SLOPE: [f32; 2] = [0.022, 0.072];
const CLEAR: [f32; 2] = [13.5, 4.0];
/// How far under the tabs, and past the window's sides, the line runs.
const TUCKED: [f32; 2] = [4.0, 6.0];
const PAST: f32 = 4.0;

/// The line's thickness, straight down, and how far into it the rows are erased.
const THICK: f32 = 3.2;
const COVER: f32 = 1.0;
/// Its hard shadow: to the right, and below its foot.
const SHADOW: [f32; 2] = [2.0, 3.4];
/// There once the page is scrolled this far, gone again above the other. The highest thing on a page, the plate of
/// Appearance's heading, meets the line after 7.3 points at the least, and the edge itself after 9.
const THRESHOLD: [f32; 2] = [7.0, 5.0];

/// How far past the tabs' foot the box that drags the window goes behind them.
const BEHIND: f32 = 4.0;

/// The block, whole.
pub fn block(pal: Palette) -> PageCut {
    PageCut { past: THRESHOLD, draw: Rc::new(move |ui, d| draw(pal, ui, d)) }
}

/// The edge in a window this wide with the tabs from `l` to `r`, which it meets `meets` down the window.
#[derive(Clone, Copy)]
pub struct Edge {
    w: f32,
    l: f32,
    r: f32,
    meets: [f32; 2],
    /// How far down the first row rests: all of the edge, its line and its shadow are above it.
    rests: f32,
    slope: [f32; 2],
}

impl Edge {
    pub fn new(w: f32, [l, top, wide, high]: [f32; 4], rests: f32) -> Edge {
        let (r, meets) = (l + wide, MEETS.map(|down| top + high + down));
        let furthest = [rests - CLEAR[0] - meets[0], meets[1] - CLEAR[1]];
        let slope = |i: usize, run: f32| SLOPE[i].min(furthest[i].max(0.0) / run.max(1.0));
        Edge { w, l, r, meets, rests, slope: [slope(0, l), slope(1, w - r)] }
    }

    fn left(&self, x: f32) -> f32 {
        self.meets[0] + (self.l - x) * self.slope[0]
    }

    fn right(&self, x: f32) -> f32 {
        self.meets[1] - (x - self.r) * self.slope[1]
    }

    /// Its corners, left to right: past the window's sides, and under the tabs' ends.
    fn corners(&self) -> [[f32; 2]; 4] {
        let ([under_l, under_r], w) = ([self.l + TUCKED[0], self.r - TUCKED[1]], self.w + PAST);
        [[-PAST, self.left(-PAST)], [under_l, self.left(under_l)], [under_r, self.right(under_r)], [w, self.right(w)]]
    }

    /// How far down it is at `x`.
    #[cfg(any(test, feature = "harness"))]
    pub fn at(&self, x: f32) -> f32 {
        let c = self.corners();
        let [a, b] = c.windows(2).map(|p| [p[0], p[1]]).find(|p| x <= p[1][0]).unwrap_or([c[2], c[3]]);
        a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0])
    }

    /// What's above it, and `COVER` of what lies behind the line: two convex pieces that overlap over the tabs.
    fn above(&self) -> [Vec<[f32; 2]>; 2] {
        let [a, b, c, d] = self.corners();
        let under = [c[0] - PAST, self.right(c[0] - PAST)];
        let piece = |foot: &[[f32; 2]]| {
            let mut all = vec![[foot[foot.len() - 1][0], -PAST], [foot[0][0], -PAST]];
            all.extend(foot.iter().map(|[x, y]| [*x, y + COVER]));
            all
        };
        [piece(&[a, b, c]), piece(&[under, d])]
    }

    /// The line on both sides, from under the tabs to past the window's sides: its shadow, and itself.
    fn line(&self, pal: Palette, shape: Shape) -> Shape {
        let [a, b, c, d] = self.corners();
        let sides = [[b, a], [c, d]];
        let shape = sides.iter().fold(shape, |shape, side| {
            let [right, below] = SHADOW;
            shape.cut(strip(*side, right, [THICK / 2.0, THICK + below]), pal.black)
        });
        sides.iter().fold(shape, |shape, side| shape.cut(strip(*side, 0.0, [0.0, THICK]), pal.paper))
    }
}

/// What lies between `top` and `foot` under the edge's side from `start` to `end`, moved `right`.
fn strip([start, end]: [[f32; 2]; 2], right: f32, [top, foot]: [f32; 2]) -> Vec<[f32; 2]> {
    [(start, top), (end, top), (end, foot), (start, foot)].map(|([x, y], down)| [x + right, y + down]).to_vec()
}

/// The slot ([`kit::PageCut`]).
fn draw(pal: Palette, _: &Ui, d: &PageCutData) -> Vec<El> {
    let ([w, _], edge) = (d.window, Edge::new(d.window[0], d.tabs, d.rests));
    // Any color erases, being opaque.
    let away = edge.above().into_iter().fold(Shape::new(), |shape, above| shape.cut(above, pal.black));
    let drawn = |drawing: El| drawing.size(w, d.rests).absolute(0.0, 0.0).instant_changes().inert().a11y_hidden();
    let mut all = vec![d.erases(drawn(canvas(away)).key("cut-away"))];
    if d.past {
        all.push(drawn(canvas(edge.line(pal, Shape::new()))).key("cut-line"));
    }
    all.extend(drags(&edge, d));
    all
}

/// The boxes over all that's above the edge. The two at the sides are turned to lie along it: Rune hits a turned
/// box where it's drawn.
fn drags(edge: &Edge, d: &PageCutData) -> [El; 3] {
    let [a, b, c, e] = edge.corners();
    // As high as the edge can be down the window, and longer than the side by what the turn takes off its upper corner.
    let high = edge.rests;
    let long = |[from, to]: [[f32; 2]; 2]| (to[0] - from[0]).hypot(to[1] - from[1]) + high * SLOPE[1];
    let turn = |slope: f32| -slope.atan();
    let (left, right) = (long([a, b]), long([c, e]));
    [
        d.above(el().key("cut-left").absolute(b[0] - left, b[1] - high).size(left, high).origin(1.0, 1.0).rotate(turn(edge.slope[0]))),
        d.above(el().key("cut-middle").absolute(b[0], 0.0).size(c[0] - b[0], d.tabs[1] + d.tabs[3] + BEHIND)),
        d.above(el().key("cut-right").absolute(c[0], c[1] - high).size(right, high).origin(0.0, 1.0).rotate(turn(edge.slope[1]))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the window, the edge reaches both its sides inside it, above where the first row rests.
    #[test]
    fn the_edge_stays_in_the_window_and_above_the_first_row() {
        for w in (640..=2600).step_by(20).map(|w| w as f32) {
            for (top, high, rests) in [(10.0, 28.0, 60.0), (16.0, 28.0, 72.0), (10.0, 40.0, 72.0), (4.0, 28.0, 54.0)] {
                let edge = Edge::new(w, [(w - 283.0) / 2.0, top, 283.0, high], rests);
                let what = format!("{w}, tabs from {top}, {high} tall: {} to {}", edge.at(0.0), edge.at(w));
                assert!(edge.at(0.0) <= rests - 13.4 && edge.at(w) >= 3.9, "{what}");
            }
        }
    }

    /// The edge goes with the tabs, wherever the band has them and however tall they are (#1552): it meets their
    /// foot at the left and 9 points over it at the right.
    #[test]
    fn the_edge_meets_the_tabs_where_they_are() {
        for (top, high) in [(10.0, 28.0), (16.0, 28.0), (10.0, 40.0), (4.0, 28.0)] {
            let foot = top + high;
            let edge = Edge::new(960.0, [340.0, top, 280.0, high], foot + 22.0);
            let meets = [edge.at(340.0) - foot, edge.at(620.0) - foot];
            assert!((meets[0] - 0.5).abs() < 0.01 && (meets[1] + 9.0).abs() < 0.01, "from {top}, {high} tall: {meets:?}");
        }
    }
}

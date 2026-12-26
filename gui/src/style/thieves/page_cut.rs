//! How the Phantom Thieves' Settings end under the tabs ([SPEC: Ground and
//! window](../../../../design/persona5/SPEC.md#ground-and-window)): along a slanted edge that comes out of the tabs to
//! both sides of the window. The poster covers the rows above it, always and wherever the page is scrolled, so
//! at rest there's nothing to see. Once the page is scrolled an off-white line lies along the edge, whole at once,
//! and at the top it's gone at once.

use std::rc::Rc;

use rune::{El, Shape, canvas, el};

use super::backdrop::poster_sheets;
use super::palette::{black, paper};
use super::shapes::clip_convex;
use crate::ui::{PageCut, PageCutData, Ui};

/// Where the edge meets the tabs, down the window: at their left end and at their right.
const MEETS: [f32; 2] = [38.5, 29.0];
/// How steeply it falls away on the left and climbs on the right, and how far at most: as far as in a window
/// 960 wide, so in a wider one it neither reaches the first row nor leaves by the window's top.
const SLOPE: [f32; 2] = [0.022, 0.072];
const FURTHEST: [f32; 2] = [8.0, 25.0];
/// How far under the tabs, and past the window's sides, the line runs.
const TUCKED: [f32; 2] = [4.0, 6.0];
const PAST: f32 = 4.0;

/// The line's thickness, straight down, and how far the poster over the rows reaches into it.
const THICK: f32 = 3.2;
const COVER: f32 = 1.0;
/// Its hard shadow: to the right, and below its foot.
const SHADOW: [f32; 2] = [2.0, 3.4];
/// There once the page is scrolled this far, gone again above the other. The highest thing on a page, the plate of
/// Appearance's heading, meets the line after 7.3 points at the least, and the edge itself after 9.
const THRESHOLD: [f32; 2] = [7.0, 5.0];

/// How high the boxes that drag the window are, and how far down they go behind the tabs.
const BAND: f32 = 60.0;
const BEHIND: f32 = 42.0;

/// The block, whole.
pub fn block() -> PageCut {
    PageCut { past: THRESHOLD, draw: Rc::new(draw) }
}

/// The edge in a window this wide with the tabs from `l` to `r`.
#[derive(Clone, Copy)]
pub(crate) struct Edge {
    w: f32,
    l: f32,
    r: f32,
    slope: [f32; 2],
}

impl Edge {
    pub(crate) fn new(w: f32, [l, r]: [f32; 2]) -> Edge {
        let slope = |i: usize, run: f32| SLOPE[i].min(FURTHEST[i] / run.max(1.0));
        Edge { w, l, r, slope: [slope(0, l), slope(1, w - r)] }
    }

    fn left(&self, x: f32) -> f32 {
        MEETS[0] + (self.l - x) * self.slope[0]
    }

    fn right(&self, x: f32) -> f32 {
        MEETS[1] - (x - self.r) * self.slope[1]
    }

    /// Its corners, left to right: past the window's sides, and under the tabs' ends.
    fn corners(&self) -> [[f32; 2]; 4] {
        let ([under_l, under_r], w) = ([self.l + TUCKED[0], self.r - TUCKED[1]], self.w + PAST);
        [[-PAST, self.left(-PAST)], [under_l, self.left(under_l)], [under_r, self.right(under_r)], [w, self.right(w)]]
    }

    /// How far down it is at `x`.
    #[cfg(test)]
    pub(crate) fn at(&self, x: f32) -> f32 {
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
    fn line(&self, shape: Shape) -> Shape {
        let [a, b, c, d] = self.corners();
        let sides = [[b, a], [c, d]];
        let shape = sides.iter().fold(shape, |shape, side| {
            let [right, below] = SHADOW;
            shape.fill(strip(*side, right, [THICK / 2.0, THICK + below]), black())
        });
        sides.iter().fold(shape, |shape, side| shape.fill(strip(*side, 0.0, [0.0, THICK]), paper()))
    }
}

/// What lies between `top` and `foot` under the edge's side from `start` to `end`, moved `right`.
fn strip([start, end]: [[f32; 2]; 2], right: f32, [top, foot]: [f32; 2]) -> Vec<[f32; 2]> {
    [(start, top), (end, top), (end, foot), (start, foot)].map(|([x, y], down)| [x + right, y + down]).to_vec()
}

/// The slot ([`crate::ui::PageCut`]).
fn draw(_: &Ui, d: &PageCutData) -> Vec<El> {
    let ([w, h], edge) = (d.window, Edge::new(d.window[0], d.tabs));
    // The poster's own picture again, cut along the edge. Whatever comes to move on the poster has to be
    // drawn here too, from the same clock.
    let sheets = poster_sheets(w, h);
    let cover = edge.above().iter().fold(Shape::new(), |shape, above| {
        sheets.iter().fold(shape, |shape, (sheet, color)| shape.fill(clip_convex(sheet, above), *color))
    });
    let drawn = |drawing: El| drawing.size(w, BAND).absolute(0.0, 0.0).instant_changes().inert().a11y_hidden();
    let mut all = vec![drawn(canvas(cover)).key("cut-cover")];
    if d.past {
        all.push(drawn(canvas(edge.line(Shape::new()))).key("cut-line"));
    }
    all.extend(drags(&edge, d));
    all
}

/// The boxes over all that's above the edge. The two at the sides are turned to lie along it: Rune hits a turned
/// box where it's drawn.
fn drags(edge: &Edge, d: &PageCutData) -> [El; 3] {
    let [a, b, c, e] = edge.corners();
    // Longer than the side by what the turn takes off its upper corner.
    let long = |[from, to]: [[f32; 2]; 2]| (to[0] - from[0]).hypot(to[1] - from[1]) + BAND * SLOPE[1];
    let turn = |slope: f32| -slope.atan();
    let (left, right) = (long([a, b]), long([c, e]));
    [
        d.above(el().key("cut-left").absolute(b[0] - left, b[1] - BAND).size(left, BAND).origin(1.0, 1.0).rotate(turn(edge.slope[0]))),
        d.above(el().key("cut-middle").absolute(b[0], 0.0).size(c[0] - b[0], BEHIND)),
        d.above(el().key("cut-right").absolute(c[0], c[1] - BAND).size(right, BAND).origin(0.0, 1.0).rotate(turn(edge.slope[1]))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the window, the edge reaches both its sides inside it, above where the first row rests.
    #[test]
    fn the_edge_stays_in_the_window_and_above_the_first_row() {
        for w in (640..=2600).step_by(20).map(|w| w as f32) {
            let edge = Edge::new(w, [(w - 283.0) / 2.0, (w + 283.0) / 2.0]);
            assert!(edge.at(0.0) <= 46.6 && edge.at(w) >= 3.9, "{w}: {} to {}", edge.at(0.0), edge.at(w));
        }
    }
}

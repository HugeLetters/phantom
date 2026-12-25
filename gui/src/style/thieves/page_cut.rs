//! How the Phantom Thieves' Settings end under the tabs ([SPEC: Ground and
//! window](../../../../design/persona5/SPEC.md#ground-and-window)): along a slanted edge that comes out of the tabs to
//! both sides of the window. The poster covers the rows above it, always and wherever the page is scrolled, so
//! at rest there's nothing to see. Once the page is scrolled an off-white line shoots out along the edge, at a
//! speed of its own, and back in at the top.

use std::rc::Rc;

use rune::{El, Shape, canvas, el};

use super::backdrop::poster_sheets;
use super::palette::{black, paper};
use super::shapes::clip_convex;
use crate::ui::{Moves, PageCut, PageCutData, Ui};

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
/// The share of its way that its pointed tip takes.
const TIP: f32 = 0.15;
/// All the way out, or in, in seconds.
const TAKES: f64 = 0.065;
/// Out once the page is scrolled this far, in again above the other. The highest thing on a page, the plate of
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

    /// The line on both sides, `k` of its way out: its shadow, and itself.
    fn line(&self, k: f32, shape: Shape) -> Shape {
        let [a, b, c, d] = self.corners();
        let sides = [[b, a], [c, d]];
        let shape = sides.iter().fold(shape, |shape, side| {
            let [right, below] = SHADOW;
            let foot = |thick: f32| thick + below * (thick / THICK).min(1.0);
            shape.fill(blade(*side, k, right, THICK / 2.0, foot), black())
        });
        sides.iter().fold(shape, |shape, side| shape.fill(blade(*side, k, 0.0, 0.0, |thick| thick), paper()))
    }
}

/// One side of the line, from under the tabs to past the window's side, `k` of its way out: four corners once
/// it's all there, with a pointed tip on its way. It's moved `right`, starts `from` below the edge, and its foot
/// is where `foot` puts it for the line's thickness there.
fn blade([start, end]: [[f32; 2]; 2], k: f32, right: f32, from: f32, foot: impl Fn(f32) -> f32) -> Vec<[f32; 2]> {
    let tip = k * (1.0 + TIP);
    if tip <= 0.0 {
        return Vec::new();
    }
    let thick = |out: f32| THICK * ((tip - out) / TIP).clamp(0.0, 1.0);
    let at = |out: f32, down: f32| [start[0] + (end[0] - start[0]) * out + right, start[1] + (end[1] - start[1]) * out + down];
    let (far, full) = (tip.min(1.0), (tip - TIP).clamp(0.0, 1.0));
    let mut points = vec![at(0.0, from.min(thick(0.0))), at(far, from.min(thick(far)))];
    for out in [far, full, 0.0] {
        let point = at(out, foot(thick(out)));
        if points.last() != Some(&point) {
            points.push(point);
        }
    }
    points
}

/// How much of the line is out: always from where it is, at one speed.
#[derive(Clone, Default)]
struct Line {
    out: bool,
    /// The window reduces motion: it's there, or not, at once.
    still: bool,
    k: f32,
    stepped: f64,
    /// Not at rest: `stepped` is the frame before.
    moving: bool,
}

impl Moves for Line {
    fn step(&mut self, now: f64) -> bool {
        let target = if self.out { 1.0 } else { 0.0 };
        if self.still {
            self.k = target;
        } else if self.moving {
            let by = ((now - self.stepped) / TAKES) as f32;
            self.k = if self.out { (self.k + by).min(target) } else { (self.k - by).max(target) };
        }
        self.stepped = now;
        self.moving = self.k != target;
        self.moving
    }
}

/// The slot ([`crate::ui::PageCut`]).
fn draw(ui: &Ui, d: &PageCutData) -> Vec<El> {
    let ([w, h], edge) = (d.window, Edge::new(d.window[0], d.tabs));
    // The poster's own picture again, cut along the edge. Whatever comes to move on the poster has to be
    // drawn here too, from the same clock.
    let sheets = poster_sheets(w, h);
    let cover = edge.above().iter().fold(Shape::new(), |shape, above| {
        sheets.iter().fold(shape, |shape, (sheet, color)| shape.fill(clip_convex(sheet, above), *color))
    });
    let drawn = |drawing: El| drawing.size(w, BAND).absolute(0.0, 0.0).instant_changes().inert().a11y_hidden();
    let mut all = vec![drawn(canvas(cover)).key("cut-cover")];

    let still = ui.reduced_motion();
    let line = ui.moves::<Line>(d.key, |line| (line.out, line.still) = (d.past, still));
    let (k, moving) = (line.borrow().k, line.borrow().on_its_way());
    if moving {
        all.push(drawn(ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| edge.line(line.borrow().k, shape))).key("cut-line"));
    } else if k > 0.0 {
        all.push(drawn(canvas(edge.line(k, Shape::new()))).key("cut-line"));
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

    const FRAME: f64 = 1.0 / 60.0;

    /// `k` after each of `frames` frames.
    fn go(line: &mut Line, now: &mut f64, out: bool, frames: usize) -> Vec<f32> {
        line.out = out;
        (0..frames)
            .map(|_| {
                *now += FRAME;
                line.step(*now);
                line.k
            })
            .collect()
    }

    /// Out and in at one speed, and turned round midway it goes on from where it is, at the same speed. After a rest
    /// it starts from nothing, however long the rest was.
    #[test]
    fn the_line_keeps_one_speed_and_turns_without_a_jump() {
        let (mut line, mut now, by) = (Line::default(), 0.0, (FRAME / TAKES) as f32);
        for _ in 0..2 {
            now += 10.0;
            let out = go(&mut line, &mut now, true, 6);
            for (i, k) in out.iter().enumerate() {
                assert!((k - (i as f32 * by).min(1.0)).abs() < 1e-3, "out: {out:?}");
            }
            assert!(!line.moving);
            let back = go(&mut line, &mut now, false, 3);
            assert!((back[2] - (1.0 - 2.0 * by)).abs() < 1e-3, "in: {back:?}");
            let turned = go(&mut line, &mut now, true, 2);
            assert!((turned[0] - (1.0 - by)).abs() < 1e-3 && turned[1] > 0.999, "turned: {turned:?}");
            assert_eq!(go(&mut line, &mut now, false, 6).last(), Some(&0.0));
        }
    }

    #[test]
    fn with_reduced_motion_the_line_is_there_or_not_at_once() {
        let mut line = Line { still: true, out: true, ..Line::default() };
        assert!(!line.step(1.0) && line.k == 1.0);
        line.out = false;
        assert!(!line.step(2.0) && line.k == 0.0);
    }

    /// Whatever the window, the edge reaches both its sides inside it, above where the first row rests.
    #[test]
    fn the_edge_stays_in_the_window_and_above_the_first_row() {
        for w in (640..=2600).step_by(20).map(|w| w as f32) {
            let edge = Edge::new(w, [(w - 283.0) / 2.0, (w + 283.0) / 2.0]);
            assert!(edge.at(0.0) <= 46.6 && edge.at(w) >= 3.9, "{w}: {} to {}", edge.at(0.0), edge.at(w));
        }
    }
}

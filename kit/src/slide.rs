//! A mark that goes from row to row of a list: a style's cursor sliding to the next row as the keys move (#1781).
//!
//! A row says which list it's in and which one it is there ([`super::HighlightBuilder::nth`]), and a style what its mark
//! moves on ([`super::blocks::Blocks::slides`]). While the mark is on its way over a row, the row is drawn as it is without
//! it, and over that a window as large as the mark, which moves with it: in it the mark and the row's content again, as it
//! is on the mark ([`Passing::over`]). So each thing has its own colors on both sides of the mark's edge. The mark's place
//! is the list's, moved by the window's poll ([`Ui::moves`]): no view is built for a frame of the slide, and one is as it
//! lands.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Live, Shape as Drawing, Transition, el};

use super::highlight::HighlightFlags;
use super::local::{Glide, Moves, Moving, Spring};
use super::{HighlightBuilder, Shape, Ui};

/// The most rows a mark slides over: from further it sets off this far from its new row.
const FURTHEST: f32 = 2.0;
/// The rows made ready past those it's over, for the keys going on before the next view.
const AHEAD: f32 = 2.0;
/// Out of every row's sight.
const NOWHERE: f32 = 1e4;

/// A row's window: which one it is, how tall it is, and how far down the window is, then its content in it.
type Window = (usize, f32, [Live<[f32; 2]>; 2]);

/// Where a list's mark is, in rows from the list's first: each of its parts.
#[derive(Clone, Default)]
struct Track {
    /// The row it's on or on its way to, and its place.
    to: Option<(String, usize)>,
    parts: &'static [Spring],
    glides: Vec<Glide>,
    at: Vec<f32>,
    still: bool,
    /// The view that last had it on a row. Shared by its copies: a frame may build several views, each going it again
    /// from before ([`Ui::moves`]).
    seen: Rc<Cell<u64>>,
    /// The rows between aren't ready: it stays for this view, and sets off in the next one.
    waits: Option<u64>,
    windows: Rc<RefCell<Vec<Window>>>,
}

impl Track {
    /// It's on row `key`, the `index`th now, in `view`.
    fn go(&mut self, key: &str, index: usize, view: u64, now: f64) {
        let new = index as f32;
        let was = self.to.replace((key.to_owned(), index)).filter(|_| self.seen.get() + 1 >= view && !self.still);
        self.seen.set(view);
        let Some((row, old)) = was else {
            // The first one, or the first in sight again.
            (self.at, self.waits) = (vec![new; self.parts.len()], None);
            self.glides = self.parts.iter().map(|_| Glide::default()).collect();
            self.glides.iter_mut().for_each(|g| _ = g.land(new, now));
            return;
        };
        let old = old as f32;
        // Moved as they are, their clocks and speeds too: this frame's way is still to go.
        let set = |s: &mut Self, to: &dyn Fn(f32) -> f32| {
            for (g, at) in s.glides.iter_mut().zip(&mut s.at) {
                let moved = to(*at);
                g.shift(moved - *at);
                *at = moved;
            }
        };
        if row == key && old != new {
            // Sorted or filtered: it goes with its row.
            set(self, &|at| at + new - old);
        } else if row != key && (new - old).abs() > if self.rests() { 1.0 } else { AHEAD } {
            self.waits = Some(view);
        } else if row != key || self.waits.is_some_and(|w| w != view) {
            self.waits = None;
            set(self, &|at| at.clamp(new - FURTHEST, new + FURTHEST));
        }
    }

    fn rests(&self) -> bool {
        self.glides.iter().all(Glide::rests)
    }

    /// Whether row `index` is to be ready for it.
    fn passes(&self, index: usize) -> bool {
        let Some((_, to)) = &self.to else { return false };
        let (to, i) = (*to as f32, index as f32);
        if self.waits.is_some() {
            // Still where it was. The rows it will set off from are ready too: those above its new row are built before
            // it goes.
            return (i - to).abs() <= FURTHEST || self.at.iter().any(|at| (i - at).abs() <= AHEAD);
        }
        let ends = |f: fn(f32, f32) -> f32| self.at.iter().copied().fold(to, f);
        !self.rests() && i >= ends(f32::min) - AHEAD && i <= ends(f32::max) + AHEAD
    }

    fn place(&self) {
        for (index, tall, [down, up]) in &*self.windows.borrow() {
            let y = self.at.first().map_or(NOWHERE, |at| (at - *index as f32) * tall);
            down.set([0.0, y]);
            up.set([0.0, -y]);
        }
    }
}

impl Moves for Track {
    // Then each row is drawn as at rest.
    const LANDS: bool = true;

    fn step(&mut self, now: f64) -> bool {
        let Some((_, to)) = &self.to else { return false };
        if self.waits.is_some() {
            return true;
        }
        let to = *to as f32;
        for ((g, at), spring) in self.glides.iter_mut().zip(&mut self.at).zip(self.parts) {
            *at = if self.still { g.land(to, now) } else { g.toward(to, *spring, now) };
        }
        self.place();
        !self.rests()
    }
}

/// Whether what does `f` has its list's mark: it's selected, and the keys move from it.
fn has_mark(f: HighlightFlags) -> bool {
    f.selected && (f.focused || f.sole)
}

/// Which inks a row has for the mark's sake: whether it has the mark, and whether it's drawn as selected while the mark
/// passes it, as a row it's coming to is before it's there. With the frame that last changed them.
#[derive(Default)]
struct Turn {
    inks: [bool; 2],
    /// Each view of that frame has no fade, not the first alone.
    at: Option<f64>,
}

impl Turn {
    /// Whether they changed in this frame, `now`.
    fn to(&mut self, inks: [bool; 2], now: f64) -> bool {
        if inks != self.inks {
            (self.inks, self.at) = (inks, Some(now));
        }
        self.at == Some(now)
    }
}

/// A list's mark on its way, over a row now or soon.
pub(super) struct Mark {
    ui: Ui,
    track: Rc<RefCell<Moving<Track>>>,
    index: usize,
    tall: f32,
}

impl HighlightBuilder<'_> {
    /// The row's content, its flags `f`, with no fade in the frame the mark comes to it, goes, or sets off towards it: the
    /// words, icons and marks change ink with the mark, never after it. The spring is the row's and all it holds, for their places too, so only that
    /// frame has none. Where the look slides nothing, `content` as it is.
    pub(super) fn turned(&self, content: El, f: HighlightFlags, passing: bool) -> El {
        if self.ui.blocks.slides.is_empty() || !matches!(self.shape, Shape::Row | Shape::Item) {
            return content;
        }
        let turn = self.ui.local::<Turn>(&format!("{}\u{0}turn", self.key));
        let turns = turn.borrow_mut().to([has_mark(f), passing && f.selected], self.ui.clocks()[0]);
        if turns { content.motion(rune::Spring::NONE) } else { content }
    }

    /// The list's mark while it's on its way and this row, doing `flags`, may show a part of it, and the row with it and
    /// without.
    pub(super) fn mark(&self, flags: HighlightFlags) -> Option<(Mark, [HighlightFlags; 2])> {
        let (list, index, ui) = (self.list.as_ref()?, self.index?, self.ui);
        let parts = ui.blocks.slides;
        if parts.is_empty() {
            return None;
        }
        let (key, locals) = (format!("{list}\u{0}mark"), &ui.locals);
        let (view, now, still, here) = (locals.view(), locals.now(), ui.reduced_motion(), has_mark(flags));
        let track = ui.local::<Moving<Track>>(&key);
        // Asked for each of a row's cells: it goes there once a view.
        let gone = track.borrow().seen.get() == view && track.borrow().to.as_ref().is_some_and(|(row, _)| *row == self.key);
        if here && !gone {
            ui.moves::<Track>(&key, |t| {
                (t.parts, t.still) = (parts, still);
                t.go(&self.key, index, view, now);
            });
            if track.borrow().waits.is_some() {
                locals.keep_drawing();
            }
        }
        let passes = {
            let t = track.borrow();
            let leaves = !here && t.to.as_ref().is_some_and(|(row, _)| *row == self.key);
            !still && t.seen.get() + 1 >= view && (leaves || t.passes(index))
        };
        let tall = if self.shape == Shape::Row { ui.spacing.row } else { ui.spacing.palette_row };
        let with = HighlightFlags { hovered: false, selected: true, focused: self.several, sole: !self.several, ..flags };
        let without = if here { HighlightFlags { selected: self.several, focused: false, sole: false, ..flags } } else { flags };
        passes.then(|| (Mark { ui: ui.clone(), track, index, tall }, [with, without]))
    }
}

/// A list's mark on its way over a row ([`super::HighlightData::passing`]).
pub struct Passing {
    pub(super) mark: Mark,
    /// The row's content again, as it is on the mark: a style lays it out as it does the row's own.
    pub content: El,
}

impl Passing {
    /// `row`, its own content as without the mark, with the mark over it. `behind` draws all there is behind the content,
    /// `side` points inside the row's left and right, given that box and how far under it each part of the mark is, in rows
    /// (0 at its place, 1 a row further down). What of the first part no content shows through is `inside` its row, from
    /// the top, right, foot and left.
    pub fn over(self, row: El, side: f32, inside: [f32; 4], behind: impl Fn([f32; 2], &[f32]) -> Drawing + 'static) -> El {
        let Passing { mark: Mark { ui, track, index, tall }, content } = self;
        let windows = track.borrow().windows.clone();
        let own = [(); 2].map(|()| Live::new([0.0, NOWHERE]));
        {
            let mut windows = windows.borrow_mut();
            windows.retain(|w| w.0 != index);
            windows.push((index, tall, own.clone()));
        }
        track.borrow().place();
        let (locals, behind) = (ui.locals.clone(), Rc::new(behind));
        let drawn = || {
            let (track, locals, behind) = (track.clone(), locals.clone(), behind.clone());
            let all = Some(0.0);
            let canvas = ui.canvas_on_clock(
                |_| f64::INFINITY,
                move |size, _, _| {
                    let t = track.borrow();
                    // On no row that's built: nowhere.
                    let on = t.seen.get() == locals.view();
                    let at: Vec<f32> = t.at.iter().map(|at| if on { at - index as f32 } else { NOWHERE }).collect();
                    behind(size, &at)
                },
            );
            el().pin(Some(side), all, Some(side), all).clip_rounded(0.0).child(canvas.pin(all, all, all, all))
        };
        let bare = |e: El| e.instant_changes().transition(Transition::none()).inert().a11y_hidden();
        let [top, right, foot, left] = inside;
        let (left, right) = (left + side, right + side);
        let whole = el().pin(Some(-left), Some(-top), Some(-right), Some(-foot)).live_offset(&own[1]);
        let window = el().key("on-the-mark").pin(Some(left), Some(top), Some(right), Some(foot)).clip_rounded(0.0).live_offset(&own[0]);
        let content = content.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        row.child(bare(drawn()).paint_order(-1)).child(bare(window.child(whole.child(drawn()).child(content))).paint_order(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn track() -> Track {
        Track { parts: &[Spring { omega: 45.0, zeta: 1.0 }], ..Track::default() }
    }

    fn run(t: &mut Track, now: &mut f64, frames: usize) {
        for _ in 0..frames {
            *now += FRAME;
            t.step(*now);
        }
    }

    #[test]
    fn it_slides_to_the_next_row_and_lands() {
        let (mut t, mut now) = (track(), 1.0);
        t.go("a", 3, 1, now);
        assert!(t.at == [3.0]);
        run(&mut t, &mut now, 60);
        t.go("b", 4, 2, now);
        run(&mut t, &mut now, 2);
        assert!(t.at[0] > 3.1 && t.at[0] < 4.0, "{:?}", t.at);
        assert!((2..=6).all(|i| t.passes(i)) && !t.passes(8));
        run(&mut t, &mut now, 60);
        assert!(t.at == [4.0] && t.rests());
    }

    #[test]
    fn sorted_midway_it_goes_with_its_row() {
        let (mut t, mut now) = (track(), 1.0);
        t.go("a", 3, 1, now);
        t.go("b", 4, 2, now);
        run(&mut t, &mut now, 2);
        let short = 4.0 - t.at[0];
        t.go("b", 40, 3, now);
        assert!((40.0 - t.at[0] - short).abs() < 1e-3);
    }

    #[test]
    fn from_further_it_waits_a_view_and_sets_off_two_rows_away() {
        let (mut t, mut now) = (track(), 1.0);
        t.go("a", 3, 1, now);
        t.step(now);
        t.go("z", 20, 2, now);
        assert!(t.waits.is_some() && t.at == [3.0]);
        assert!(t.passes(3) && t.passes(20) && !t.passes(10), "the old row and the new one are both drawn by where it is");
        run(&mut t, &mut now, 1);
        t.go("z", 20, 3, now);
        assert!(t.waits.is_none() && t.at == [18.0]);
    }

    #[test]
    fn back_in_sight_it_is_on_its_row_at_once() {
        let (mut t, now) = (track(), 1.0);
        t.go("a", 3, 1, now);
        t.go("b", 4, 9, now);
        assert!(t.at == [4.0]);
    }
}

//! A change of page under tabs (Settings' pages, the details pane's Files and Info), as a look moves it: the page left and the page
//! picked are both there on the way, and the look's slot places them by how far it has come. No view is built on the way: what
//! the slot binds ([`PageTurnData::live`], [`PageTurnData::canvas`]) is moved by the window's poll ([`Moves`]). Turned back
//! midway, it goes on from where it is, as fast. Without the slot, or under Reduce Motion, the page picked is there at once.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Live, Shape, canvas_with, col};

use super::local::Moving;
use super::{Glide, Moves, Pace, Ui};

/// What a page turn is drawn from.
pub struct PageTurnData {
    /// The page it set off from and the one it set off to; each in a layer as wide as the page, and only the one picked takes
    /// the pointer.
    pub old: El,
    pub new: El,
    /// It set off to a tab further right.
    pub forward: bool,
    /// How wide and how high the pages are seen.
    pub room: [f32; 2],
    /// How far what the slot draws may reach past the pages' sides.
    pub past: f32,
    /// How tall the two are, once laid out: until then, as high as they're seen.
    pub tall: [Rc<Cell<f32>>; 2],
    way: Rc<RefCell<Moving<Way>>>,
}

impl PageTurnData {
    /// What `of` makes of how far it has come, 0 the page it set off from and 1 the other
    /// (a spring goes past), back again if it's turned back, as it moves.
    pub fn amount(&self, of: impl Fn(f32) -> f32 + 'static) -> Live<f32> {
        let live = Live::new(of(self.way.borrow().at));
        let bound = live.clone();
        self.bind(move |at| _ = bound.set(of(at)));
        live
    }

    /// The same, for a place.
    pub fn place(&self, of: impl Fn(f32) -> [f32; 2] + 'static) -> Live<[f32; 2]> {
        let live = Live::new(of(self.way.borrow().at));
        let bound = live.clone();
        self.bind(move |at| _ = bound.set(of(at)));
        live
    }

    fn bind(&self, set: impl Fn(f32) + 'static) {
        self.way.borrow().bound.borrow_mut().push(Rc::new(set));
    }

    /// A drawing from how far it has come, drawn again as it moves.
    pub fn canvas(&self, ui: &Ui, draw: impl Fn([f32; 2], f32, Shape) -> Shape + 'static) -> El {
        let way = self.way.clone();
        ui.canvas_on_clock(|_| f64::INFINITY, move |size, _, shape| draw(size, way.borrow().at, shape))
    }
}

/// How a look turns a page.
#[derive(Clone)]
pub struct PageTurn {
    pub pace: Pace,
    /// The layers of the page, drawn over each other, from the data.
    pub draw: Rc<dyn Fn(&Ui, PageTurnData) -> Vec<El>>,
}

/// Sets what's bound to where the turn is.
type Bound = Rc<dyn Fn(f32)>;

#[derive(Clone, Default)]
struct Way {
    /// The page it set off from and the other one, by their places among the tabs. Turned back, it's the same way, run the
    /// other way round: 0 is always the first of them.
    pages: [usize; 2],
    forward: bool,
    /// It goes to the second of them.
    on: bool,
    begun: bool,
    pace: Option<Pace>,
    at: f32,
    speed: f32,
    stepped: f64,
    glide: Glide,
    going: bool,
    /// It sets off in this frame, or turns round.
    fresh: bool,
    bound: Rc<RefCell<Vec<Bound>>>,
    tall: [Rc<Cell<f32>>; 2],
}

impl Way {
    /// The page picked.
    fn picked(&self) -> usize {
        self.pages[usize::from(self.on)]
    }

    /// The tab `to` is picked.
    fn pick(&mut self, to: usize, pace: Pace, still: bool) {
        self.pace = Some(pace);
        if !self.begun || still {
            *self = Way { pages: [to; 2], on: true, begun: true, at: 1.0, pace: self.pace, ..Way::default() };
        } else if to != self.picked() {
            if !self.going {
                (self.pages, self.forward) = ([self.picked(), to], to > self.picked());
                (self.on, self.at, self.speed) = (true, 0.0, 0.0);
            } else if to == self.pages[usize::from(!self.on)] {
                self.on = !self.on;
            } else {
                // A third page takes the place of the one on its way.
                self.pages[usize::from(self.on)] = to;
            }
            (self.going, self.fresh) = (true, true);
        }
    }
}

impl Moves for Way {
    const LANDS: bool = true;

    fn step(&mut self, now: f64) -> bool {
        if self.going {
            let to = f32::from(u8::from(self.on));
            let long = if self.fresh { 0.0 } else { (now - self.stepped).min(0.1) as f32 };
            match self.pace.unwrap_or(Pace::Timed(0.2)) {
                Pace::Spring(spring) => {
                    if self.fresh {
                        self.glide = Glide::going(self.at, self.speed, now);
                    }
                    self.at = self.glide.toward(to, spring, now);
                    self.speed = self.glide.speed();
                    self.going = (to - self.at).abs() > 2e-3 || self.speed.abs() > 0.05;
                }
                // Soon as fast as it goes, and so to the end.
                Pace::Timed(takes) => {
                    let (most, way) = (1.1 / takes as f32, to * 2.0 - 1.0);
                    self.speed = (self.speed + way * most * long / (0.18 * takes as f32)).clamp(-most, most);
                    self.at += self.speed * long;
                    self.going = (to - self.at) * way > 0.0;
                }
            }
            if !self.going {
                (self.at, self.speed) = (to, 0.0);
            }
        }
        (self.stepped, self.fresh) = (now, false);
        self.bound.borrow().iter().for_each(|set| set(self.at));
        self.going
    }
}

/// The pages as last built, by their places among the tabs: the one shown, and the one being left.
#[derive(Default)]
struct Pages {
    built: Vec<(usize, El)>,
    /// They were on their way in the last view.
    moved: bool,
}

impl Ui {
    /// `page`, the one at `at` among its tabs, turned to from the last one as the look has it. `fills`: it's as tall as its
    /// place, else the place is as tall as it. `room` is how wide and high it's seen, `past` how far past its sides the look may draw.
    pub fn turned_page(&self, key: &str, at: usize, page: El, fills: bool, room: [f32; 2], past: f32) -> El {
        let layer = |i: usize, page: El, first: bool, at_once: bool| {
            let layer = col().key(format!("page-{i}")).child(page);
            let layer = if at_once { layer.instant_changes() } else { layer };
            match (first, fills) {
                (true, true) => layer.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                (true, false) => layer.w_full(),
                (false, true) => layer.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden(),
                (false, false) => layer.pin(Some(0.0), Some(0.0), Some(0.0), None).inert().a11y_hidden(),
            }
        };
        let place = col().key(key.to_owned()).w_full();
        let Some(turn) = &self.blocks.page_turn else {
            return if fills { place } else { place.instant_changes() }.child(layer(at, page, true, !fills));
        };
        let still = self.reduced_motion();
        let way = self.moves::<Way>(&format!("{key}\u{0}turn"), |w| {
            w.pick(at, turn.pace, still);
            w.bound = Rc::default();
            w.tall = [(); 2].map(|()| Rc::new(Cell::new(room[1])));
        });
        let pages = self.local::<Pages>(&format!("{key}\u{0}pages"));
        let mut pages = pages.borrow_mut();
        let (moving, [from, to], forward, on) = {
            let way = way.borrow();
            (way.on_its_way(), way.pages, way.forward, way.on)
        };
        // Rune fades a page that comes or goes, unless it's at once: on the way, and in the view that takes the page left away.
        let moved = std::mem::replace(&mut pages.moved, moving);
        let at_once = !fills || moving || moved || still;
        let place = if at_once { place.instant_changes() } else { place };
        let other = if on { from } else { to };
        pages.built.retain(|(i, _)| moving && *i == other && *i != at);
        let old = pages.built.first().cloned();
        pages.built.push((at, page.clone()));
        let Some((_, old)) = old else { return place.child(layer(at, page, true, at_once)) };
        let tall = way.borrow().tall.clone();
        // Rune hands a drawing its size as it's laid out.
        let measured = |page: El, tall: &Rc<Cell<f32>>| {
            let tall = tall.clone();
            let ruler = canvas_with(move |[_, h], _| {
                tall.set(h);
                Shape::new()
            });
            page.child(ruler.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert())
        };
        let (left, picked) = (layer(other, old, false, true), layer(at, page, true, true));
        let (old, new) = if on { (left, picked) } else { (picked, left) };
        let (old, new) = (measured(old, &tall[0]), measured(new, &tall[1]));
        let data = PageTurnData { old, new, forward, room, past, tall, way };
        // What goes off the foot of a place that's its own size isn't seen under it.
        let place = if fills { place.clip_y() } else { place };
        place.children((turn.draw)(self, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Spring;

    /// Turned back midway, either pace goes on from where it is, in steps no larger than before, and lands on the page it left.
    #[test]
    fn turned_back_midway_it_goes_on_from_where_it_is() {
        for pace in [Pace::Timed(0.22), Pace::Spring(Spring { omega: 25.0, zeta: 0.74 })] {
            let (mut way, mut now, mut seen) = (Way::default(), 0.0, Vec::new());
            let mut go = |way: &mut Way, to: usize, frames: usize| {
                for _ in 0..frames {
                    way.pick(to, pace, false);
                    now += 1.0 / 60.0;
                    way.step(now);
                    seen.push(way.at);
                }
            };
            go(&mut way, 0, 2);
            go(&mut way, 1, 6);
            assert!((0.1..0.9).contains(&way.at), "midway: {}", way.at);
            let before = way.at;
            go(&mut way, 0, 60);
            assert_eq!((way.at, way.going, way.picked()), (0.0, false, 0));
            assert!(seen[8..].windows(2).all(|w| (w[1] - w[0]).abs() < 0.2) && (seen[8] - before).abs() < 0.2, "{pace:?}: {seen:?}");
        }
    }
}

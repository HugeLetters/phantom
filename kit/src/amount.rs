//! A number that moves on by itself, frame by frame, and what's drawn from it: how far round a loop with no end is
//! ([`Ui::turning`](super::Ui::turning)), how far gone something is that leaves ([`Ui::with_exit`](super::Ui::with_exit)).
//! What's bound to it follows as the window is painted, with nothing built again.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::Live;

/// The number, for what draws from it. A drawing that can be bound to a value takes one of [`Amount::live`]; one that can't, as
/// its elements or its shapes are others at each step, reads it with [`Amount::get`], and is built again for each.
#[derive(Clone)]
pub struct Amount {
    source: Rc<Source>,
    /// What it is of the source's number, at a time of the window's clock.
    of: Option<Rc<Of>>,
}

type Of = dyn Fn(f32, f64) -> f32;
/// Told its source's number at each step, and the time.
type Step = Box<dyn Fn(f32, f64)>;
/// What was read of its source, and the number that was.
type Read = (Option<Rc<Of>>, f32);

struct Source {
    at: Cell<f32>,
    now: Cell<f64>,
    goes: bool,
    read: RefCell<Vec<Read>>,
    follow: RefCell<Vec<Step>>,
}

impl Default for Amount {
    /// 0, and it stays there.
    fn default() -> Amount {
        Amount::new(0.0, 0.0, false)
    }
}

impl Amount {
    /// `at` at the time `now`, for one drawing: made anew, it's handed a new one, and what followed this is let go. `goes`: it
    /// moves on from there.
    pub(super) fn new(at: f32, now: f64, goes: bool) -> Amount {
        let source = Source { at: Cell::new(at), now: Cell::new(now), goes, read: RefCell::default(), follow: RefCell::default() };
        Amount { source: Rc::new(source), of: None }
    }

    /// It's `at` at the time `now`. Whether what's drawn from it is to be built again for that: a number read of it is another.
    pub(super) fn goes_to(&self, at: f32, now: f64) -> bool {
        self.source.at.set(at);
        self.source.now.set(now);
        self.source.follow.borrow().iter().for_each(|follow| follow(at, now));
        self.source.read.borrow().iter().any(|(of, was)| of.as_ref().map_or(at, |of| of(at, now)) != *was)
    }

    fn value(&self, at: f32, now: f64) -> f32 {
        self.of.as_ref().map_or(at, |of| of(at, now))
    }

    /// What it is now. What reads it as it's drawn is built again for the next step that makes it another.
    pub fn get(&self) -> f32 {
        let is = self.value(self.source.at.get(), self.source.now.get());
        self.source.read.borrow_mut().push((self.of.clone(), is));
        is
    }

    /// Whether it stays as it is for as long as this is drawn: nothing need be bound to it.
    pub fn rests(&self) -> bool {
        !self.source.goes
    }

    /// `of` it, at every step, for an element or a shader to be bound to. Not for a shader in a picture that's kept
    /// ([`rune::El::cache`]): Rune keeps none with a bound value in it, and shades it again on every frame.
    pub fn live(&self, of: impl Fn(f32) -> f32 + 'static) -> Live<f32> {
        let live = Live::new(of(self.value(self.source.at.get(), self.source.now.get())));
        let bound = live.clone();
        self.follow(move |at| {
            bound.set(of(at));
        });
        live
    }

    /// Has `step` told what it is, now and at every step: for several values worked out together, or of another kind.
    pub fn follow(&self, step: impl Fn(f32) + 'static) {
        let of = self.of.clone();
        let step = move |at, now| step(of.as_ref().map_or(at, |of| of(at, now)));
        step(self.source.at.get(), self.source.now.get());
        self.source.follow.borrow_mut().push(Box::new(step));
    }

    /// The number `of` makes of this one and the window's clock.
    pub fn map(&self, of: impl Fn(f32, f64) -> f32 + 'static) -> Amount {
        let before = self.of.clone();
        let of = move |at, now| of(before.as_ref().map_or(at, |before| before(at, now)), now);
        Amount { source: self.source.clone(), of: Some(Rc::new(of)) }
    }
}

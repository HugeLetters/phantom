//! An element's local state ([ADR 0016]): what a block keeps between frames, per element key, in
//! the window it's drawn in. [`Ui::local`] makes it on first use and drops it once the window's
//! view no longer builds that element (at the next frame's [`Locals::poll`]). [`Ui::spring`] is a helper on it: a value gliding
//! to its target on a spring, on the window's clock, which keeps frames coming until it settles.
//!
//! Local state is view state: it never reaches the model or `gui.json`.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use rune::{Tx, Waker};

use super::Ui;

/// A window's local state, every element's; cheap to clone (one store). Each window keeps its
/// own, so the same key in two windows is two elements.
#[derive(Clone, Default)]
pub struct Locals(Rc<Store>);

#[derive(Default)]
struct Store {
    entries: RefCell<HashMap<(String, TypeId), Entry>>,
    /// The view being built, counted from 1; an entry the last one didn't use is dropped.
    view: Cell<u64>,
    /// The window's clock as its poll last read it, in seconds.
    now: Cell<f64>,
    /// A spring is still on its way: the window draws another frame.
    moving: Cell<bool>,
    /// The window reduces motion, as its view last told Rune ([`Ui::motion`]).
    reduced: Cell<bool>,
    /// The last poll asked for the next frame.
    asked: Cell<bool>,
    /// What wakes the window for a frame ([`Locals::wake_with`]).
    wake: RefCell<Option<Waker>>,
    /// The window's width in the view's points ([`Ui::in_room`]); 0 until told.
    width: Cell<f32>,
}

struct Entry {
    value: Rc<dyn Any>,
    /// The view that last used it.
    used: u64,
}

impl Locals {
    /// What wakes the window for a frame, given once as it's set up. Rune polls before it builds the
    /// view, so what sets off in the view (a hover in an idle window) has no poll left to ask for
    /// the next frame.
    pub fn wake_with(&self, wake: Waker) {
        *self.0.wake.borrow_mut() = Some(wake);
    }

    /// A view of the window begins, before it draws.
    pub fn begin(&self) {
        self.0.view.set(self.0.view.get() + 1);
    }

    /// The window's poll, with its clock, before each frame: what the last view didn't build is
    /// gone, and its state with it. While a spring is on its way it asks for the next frame and
    /// says the view changed, so it's built again with the spring moved on.
    pub fn poll(&self, now: f64, tx: &mut Tx) -> bool {
        let last = self.0.view.get();
        self.0.entries.borrow_mut().retain(|_, e| e.used >= last);
        self.0.now.set(now);
        let moving = self.0.moving.replace(false);
        self.0.asked.set(moving);
        if moving {
            tx.wake_after(Duration::ZERO);
        }
        moving
    }

    /// The window's clock as its poll last read it, in seconds.
    pub(super) fn now(&self) -> f64 {
        self.0.now.get()
    }

    /// Whether the window reduces motion, as its view last told Rune.
    pub(super) fn set_reduced(&self, reduced: bool) {
        self.0.reduced.set(reduced);
    }

    /// Something drawn from the clock is still changing: the window draws another frame. The poll
    /// before this view asked for it if something moved by then; else the window is woken.
    pub(super) fn keep_drawing(&self) {
        if !self.0.moving.replace(true)
            && !self.0.asked.get()
            && let Some(wake) = &*self.0.wake.borrow()
        {
            wake();
        }
    }

    /// How many elements have local state now.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.entries.borrow().len()
    }

    fn get<T: Default + 'static>(&self, key: &str) -> Rc<RefCell<T>> {
        let view = self.0.view.get();
        let mut entries = self.0.entries.borrow_mut();
        let entry = entries
            .entry((key.to_owned(), TypeId::of::<T>()))
            .or_insert_with(|| Entry { value: Rc::new(RefCell::new(T::default())), used: view });
        entry.used = view;
        entry.value.clone().downcast::<RefCell<T>>().expect("an entry holds the type it's keyed by")
    }
}

/// A spring a value glides on: `omega` how quick it is (radians a second: higher is stiffer),
/// `zeta` how it lands (1 without overshoot, below 1 with a bounce).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

/// Where a spring is and how fast it's going, and when it was last stepped.
#[derive(Default)]
struct Glide {
    at: f32,
    speed: f32,
    stepped: f64,
    started: bool,
    /// Landed: it sets off toward a new target from when it's handed one, however long the view
    /// went unbuilt.
    resting: bool,
}

/// Close enough to the target, and slow enough, to land on it.
const REST: f32 = 1e-3;
/// The step a spring is integrated in, in seconds.
const STEP: f64 = 1.0 / 240.0;
/// The most time a spring catches up on at once: after a long pause it has landed anyway.
const CATCH_UP: f64 = 1.0;

impl Ui {
    /// This look in the window whose local state is `locals` ([`Ui::local`]): a view draws with
    /// it, made once, before drawing.
    pub fn in_window(&self, locals: &Locals) -> Ui {
        Ui { locals: locals.clone(), ..self.clone() }
    }

    /// How wide the window is, in the view's points, as its view last laid it out.
    pub fn in_room(&self, width: f32) {
        self.locals.0.width.set(width);
    }

    /// The window's width, if its view has told it.
    pub(super) fn window_width(&self) -> Option<f32> {
        Some(self.locals.0.width.get()).filter(|w| *w > 0.0)
    }

    /// The local state of type `T` of the element keyed `key`, made with `T::default()` on first
    /// use, kept while the window's view builds the element, and dropped once it doesn't.
    pub fn local<T: Default + 'static>(&self, key: &str) -> Rc<RefCell<T>> {
        self.locals.get(key)
    }

    /// The window's clock, in seconds (virtual in a headless run), for a block drawn from time
    /// itself, as a shape whose corners drift: reading it draws the window again next frame, so
    /// a block reads it only while it moves.
    pub fn clock(&self) -> f64 {
        self.locals.keep_drawing();
        self.locals.now()
    }

    /// Whether the window reduces motion (the Mac's Reduce Motion, or the look's Motion): a
    /// block drawn from the clock, such as a shake, then doesn't move.
    pub fn reduced_motion(&self) -> bool {
        self.locals.0.reduced.get()
    }

    /// `name`'s value for the element keyed `key`, gliding toward `target` on `spring` and kept
    /// as its local state: it starts at its first target, and the window draws frames while it's
    /// on its way, on the window's clock (virtual in a headless run).
    pub fn spring(&self, key: &str, name: &'static str, target: f32, spring: Spring) -> f32 {
        let glide = self.locals.get::<Glide>(&format!("{key}\u{0}spring\u{0}{name}"));
        let mut g = glide.borrow_mut();
        let now = self.locals.0.now.get();
        if !g.started {
            *g = Glide { at: target, speed: 0.0, stepped: now, started: true, resting: true };
            return target;
        }
        if g.resting {
            g.stepped = now;
        }
        let mut left = (now - g.stepped).clamp(0.0, CATCH_UP);
        g.stepped = now;
        let (w, z) = (spring.omega, spring.zeta);
        while left > 0.0 {
            let dt = left.min(STEP) as f32;
            left -= STEP;
            let pull = -w * w * (g.at - target) - 2.0 * z * w * g.speed;
            g.speed += pull * dt;
            g.at += g.speed * dt;
        }
        if (g.at - target).abs() < REST && g.speed.abs() < REST {
            g.at = target;
            g.speed = 0.0;
            g.resting = true;
        } else {
            g.resting = false;
            self.locals.keep_drawing();
        }
        g.at
    }
}

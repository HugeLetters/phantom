//! An element's local state ([ADR 0016]): what a block keeps between frames, per element key, in
//! the window it's drawn in. [`Ui::local`] makes it on first use and drops it once the window's
//! view no longer builds that element (at the next frame's [`Locals::poll`]). [`Ui::spring`] is a helper on it: a value gliding
//! to its target on a spring, on the window's clock, which keeps frames coming until it settles.
//!
//! Local state is view state: it never reaches the model or `gui.json`.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use rune::{Cx, El, LiveRev, RegionToken, RetainedRegion, Shape, Tx, VirtualItems, WakeKey, Waker, canvas_with_live, el};

use super::Ui;
use super::amount::Amount;
use super::exit::Exits;
use super::hover_tip::Hovered;
use super::layer::Modals;
use super::shaders::Shaders;
use crate::style::{PowerSaving, PowerState};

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
    /// Something the view is built for once it lands is on its way ([`Locals::hovers`]).
    passing: Cell<bool>,
    /// The window reduces motion, as its view last told Rune ([`Ui::motion`]).
    reduced: Cell<bool>,
    /// What the window can do with its look's shaders, as its view last asked Rune ([`Ui::motion`]).
    shaders: Cell<Shaders>,
    /// Whether this window has the keys, and what says whether the app is in front from that ([`Locals::follow_front`]).
    focused: Cell<bool>,
    front: RefCell<Option<InFront>>,
    /// When endless motion stopped, the app no longer in front; none while it is.
    left: Cell<Option<f64>>,
    /// How long it has stood so before that, in all.
    stood: Cell<f64>,
    /// Whether it ran ([`Store::runs`]) as the view was last built.
    ran: Cell<bool>,
    /// What says how the system is powered ([`Locals::follow_power`]), and what it said to the last poll.
    power: RefCell<Option<Powered>>,
    powered: Cell<PowerState>,
    /// When its look saves power, as its view last said ([`Ui::motion`]).
    saving: Cell<PowerSaving>,
    /// A test counts the frames of something else ([`Locals::hold_turning`]).
    #[cfg(feature = "harness")]
    held: Cell<bool>,
    /// The last poll asked for the next frame.
    asked: Cell<bool>,
    /// What wakes the window for a frame ([`Locals::wake_with`]).
    wake: RefCell<Option<Waker>>,
    /// How large the window is in the view's points ([`Ui::in_room`]); 0 until told.
    room: Cell<(f32, f32)>,
    painted: Painted,
    /// What's on its way as it's painted ([`Ui::moves`]).
    movers: RefCell<Vec<Weak<dyn Mover>>>,
    /// What turns for as long as it's shown ([`Ui::turning`]).
    turning: RefCell<Vec<Weak<RefCell<Turning>>>>,
    /// When a list last scrolled ([`Locals::scrolls`]), and whether one's row is being built ([`Locals::in_row`]).
    scrolled: Cell<Option<f64>>,
    in_row: Cell<bool>,
    /// Puts a drawing of its own in an element of this window ([`Apart`]), once its first view has said how.
    apart: RefCell<Option<Apart>>,
    /// Whether the keys, not the pointer, moved the focus last, as the poll read it; and the last view drawn by it
    /// ([`Locals::keys_show`]).
    keys: Cell<bool>,
    keys_read: Cell<u64>,
    exits: Exits,
    modals: Modals,
    hovered: Hovered,
}

/// Whether the app is in front, told whether this window has the keys.
type InFront = Rc<dyn Fn(bool) -> bool>;
/// How the system is powered now.
type Powered = Rc<dyn Fn() -> PowerState>;

/// Has an element hold what's drawn, drawn again by itself when its region says so, with no view built. Rune types
/// this by the window's state, which a block doesn't know.
type Apart = Rc<dyn Fn(El, &RetainedRegion, Rc<dyn Fn() -> El>) -> El>;

/// What the window paints from its clock ([`Ui::canvas_on_clock`]). A drawing says when it next
/// changes as it's painted, so one out of sight (a row scrolled away, still built) asks for nothing.
struct Painted {
    /// Moved on to paint them again, without building the view.
    rev: LiveRev,
    /// When the first of those painted since it moved on draws otherwise; infinite for none.
    due: Cell<f64>,
    /// When it last moved on, and when the window looks next whatever they say.
    at: Cell<f64>,
    looks: Cell<f64>,
}

impl Default for Painted {
    fn default() -> Painted {
        Painted { rev: LiveRev::default(), due: Cell::new(f64::INFINITY), at: Cell::new(f64::NEG_INFINITY), looks: Cell::new(0.0) }
    }
}

impl Painted {
    /// Paints them again if they're due at `now`; how long until the window polls for them again, if
    /// it does. Painted again, they say when they're next due only after this: it's taken to be as long as the last
    /// time, if that's soon, and one that's due sooner wakes the window ([`Painted::sooner`]).
    fn poll(&self, now: f64) -> Option<f64> {
        /// A frame this much early is the one meant.
        const EARLY: f64 = 1e-3;
        /// A longer wait could outlast what asked for it, and wake a window that sleeps.
        const SOON: f64 = 0.1;
        let due = self.due.get();
        if due > now + EARLY {
            return due.is_finite().then_some(due - now);
        }
        let long = due - self.at.replace(now);
        let wait = if (EARLY..SOON).contains(&long) { long } else { 0.0 };
        self.looks.set(now + wait);
        self.due.set(f64::INFINITY);
        self.rev.bump();
        Some(wait)
    }

    /// One that's painted is next due at `due`; whether that's before the window looks again.
    fn sooner(&self, due: f64, now: f64) -> bool {
        const NEAR: f64 = 1e-3;
        if due >= self.due.get() {
            return false;
        }
        self.due.set(due);
        self.looks.get() <= now || due < self.looks.get() - NEAR
    }
}

/// The window's one timer for the next picture of what turns or is painted from its clock. Each frame between two pictures asks for the same one:
/// timers of their own would each bring a frame.
const NEXT_PICTURE: WakeKey = WakeKey::new(1511);

/// A loop with no end, drawn a few times a second ([`Ui::turning`]).
#[derive(Default)]
struct Turning {
    /// What's drawn from it, and the number that was handed; none before it's first drawn.
    region: RetainedRegion,
    drawn: Option<Amount>,
    /// Which item it's drawn as ([`Pictures`]), if it is one.
    item: Option<u64>,
    /// How far round it is, 0 to 1.
    at: f64,
    /// Seconds once round, and from one picture to the next.
    round: f64,
    picture: f64,
    /// When it was last drawn, and when it's next due; none while it stands still, so it goes on from where it
    /// stopped.
    going: Option<(f64, f64)>,
    /// In how many frames the next picture is drawn, as [`Ui::turning_over`] is told; none for one.
    frames: Option<Frames>,
    /// How many of them the last one has left, and when it was drawn.
    left: usize,
    last: f64,
}

/// In how many frames a picture is drawn that begins at a time of the window's clock.
type Frames = Rc<dyn Fn(f64) -> usize>;

/// What [`Ui::turning`] draws, as Rune's one item of a set the kit picks. While a list scrolls each picture is another item,
/// which Rune puts in in the same pass as new rows: for a region drawn anew beside them it builds the whole view. That pass
/// costs more than the region alone, so at rest it's the region. In a list's row it always is: Rune shows no such item there.
struct Pictures {
    of: Weak<RefCell<Turning>>,
    draw: Box<dyn Fn() -> El>,
}

impl VirtualItems for Pictures {
    fn version(&self) -> u64 {
        self.of.upgrade().and_then(|t| t.borrow().item).unwrap_or_default()
    }

    fn keys(&self) -> Vec<String> {
        vec![self.version().to_string()]
    }

    fn build(&self, _: &str) -> El {
        (self.draw)()
    }
}

impl Turning {
    /// Goes on to the next picture if it's due at `now`; how long until the one after, and whether it went on.
    /// Pictures keep to their own beat, however late a frame comes.
    fn go_on(&mut self, now: f64) -> (f64, bool) {
        /// A frame this much early is the one meant.
        const EARLY: f64 = 1e-3;
        // The window's clock keeps the beat, so what turns at one pace, or at half of it, shares its frames.
        let beat = ((now + EARLY) / self.picture).floor().mul_add(self.picture, self.picture);
        let (last, due) = *self.going.get_or_insert((now, beat));
        if now + EARLY < due {
            return (due - now, false);
        }
        // What stood still without a poll (a Mac asleep) doesn't leap.
        self.at = (self.at + (now - last).min(2.0 * self.picture) / self.round).fract();
        let next = if now - due < self.picture { due + self.picture } else { beat };
        self.going = Some((now, next));
        (next - now, true)
    }
}

impl Store {
    /// Whether what never stops stands still: motion is reduced, or the look saves power now.
    fn still(&self) -> bool {
        self.reduced.get() || self.saving.get().saves(self.powered.get())
    }

    /// Whether what never stops runs: the app is in front, and nothing stands still ([`Store::still`]).
    fn runs(&self) -> bool {
        self.follow_front() && !self.still()
    }

    /// Whether the app is in front; keeps count of how long it isn't.
    fn follow_front(&self) -> bool {
        let focused = self.focused.get();
        let front = self.front.borrow().as_ref().map_or(focused, |front| front(focused));
        match (front, self.left.get()) {
            (false, None) => self.left.set(Some(self.now.get())),
            (true, Some(left)) => {
                self.stood.set(self.stood.get() + self.now.get() - left);
                self.left.set(None);
            }
            _ => {}
        }
        front
    }

    /// The time endless motion is at: the window's clock, but for while the app wasn't in front, so it goes on
    /// from where it stopped.
    fn motion_now(&self) -> f64 {
        self.follow_front();
        self.left.get().unwrap_or_else(|| self.now.get()) - self.stood.get()
    }

    /// Whether a background moves in this window.
    fn turns(&self) -> bool {
        #[cfg(feature = "harness")]
        if self.held.get() {
            return false;
        }
        self.runs()
    }

    /// Moves on what turns, in the window `tx` is of; how long until the next picture is due, if one is.
    fn turn(&self, now: f64, tx: &mut Tx) -> Option<f64> {
        /// New rows still come this long after the list last moved.
        const COME: f64 = 0.5;
        /// Rune may poll a frame again, by a clock that's off by rounding.
        const SAME: f64 = 1e-3;
        let mut turning = self.turning.borrow_mut();
        turning.retain(|t| t.strong_count() > 0);
        // An item and a region in one frame would have it build the view too.
        let all_items = turning.iter().filter_map(Weak::upgrade).all(|t| t.borrow().item.is_some());
        let as_items = all_items && self.scrolled.get().is_some_and(|at| now - at < COME);
        let turns = tx.window_visible() && self.turns();
        let waits = turning.iter().filter_map(Weak::upgrade).filter_map(|t| {
            let mut t = t.borrow_mut();
            if !turns {
                t.going = None;
                return None;
            }
            let (wait, fresh) = t.go_on(now);
            // Asked before the number goes on: what's drawn may choose its next picture by that.
            let (frames, mut anew) = (if fresh { t.frames.clone().map_or(1, |frames| frames(now)) } else { 1 }, false);
            // What's bound to it follows; only what reads it is built again.
            if fresh && t.drawn.as_ref().is_some_and(|drawn| drawn.goes_to(t.at as f32, now)) {
                anew = true;
                (t.left, t.last) = (frames.saturating_sub(1), now);
            } else if t.left > 0 && now - t.last > SAME {
                anew = true;
                (t.left, t.last) = (t.left - 1, now);
            }
            if anew {
                match &mut t.item {
                    Some(item) if as_items => *item += 1,
                    _ => tx.invalidate_region(t.region.token()),
                }
            }
            Some(if t.left > 0 { 0.0 } else { wait })
        });
        waits.reduce(f64::min)
    }

    /// Moves on to `now` what's on its way ([`Ui::moves`]), to be painted again; whether any has
    /// further to go.
    fn go_on(&self, now: f64) -> bool {
        self.passing.set(false);
        let mut movers = self.movers.borrow_mut();
        if movers.is_empty() {
            return false;
        }
        movers.retain(|m| {
            m.upgrade().is_some_and(|m| {
                let further = m.go_on(now);
                if m.lands() {
                    let to = if further { &self.passing } else { &self.moving };
                    to.set(true);
                }
                further
            })
        });
        self.painted.rev.bump();
        !movers.is_empty()
    }

    /// Wakes the window for a frame, unless its poll already asked for one.
    fn wake(&self) {
        if !self.asked.get()
            && let Some(wake) = &*self.wake.borrow()
        {
            wake();
        }
    }
}

/// What an element keeps moving as it's painted, on springs of its own ([`Ui::moves`]).
pub trait Moves: Clone + Default + 'static {
    /// Once it has landed the view is built again: what it's drawn as at rest is another thing. No view is
    /// built until then for what comes under a pointer that stays ([`Locals::hovers`]).
    const LANDS: bool = false;
    /// Goes on to `now`, in seconds, and hands what's bound to it its values; whether it has further
    /// to go. Asked again with nothing changed for the same time, it stays where it is.
    fn step(&mut self, now: f64) -> bool;
}

/// What moves, and what it was before the last frame it moved on.
#[derive(Default)]
pub struct Moving<T> {
    now: T,
    before: T,
    /// The time it last moved on to.
    at: f64,
    /// It has further to go.
    further: bool,
}

impl<T> Moving<T> {
    /// Whether it has further to go.
    pub fn on_its_way(&self) -> bool {
        self.further
    }
}

impl<T> std::ops::Deref for Moving<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.now
    }
}

/// A [`Moving`] of any kind, for the window's poll.
trait Mover {
    fn go_on(&self, now: f64) -> bool;
    fn lands(&self) -> bool;
}

impl<T: Moves> Mover for RefCell<Moving<T>> {
    fn go_on(&self, now: f64) -> bool {
        let mut m = self.borrow_mut();
        // Rune polls a frame again once a handler has run: it has moved on already.
        if m.at != now {
            m.before = m.now.clone();
            m.at = now;
            m.further = m.now.step(now);
        }
        m.further
    }

    fn lands(&self) -> bool {
        T::LANDS
    }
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
        let (leaves, drawn_anew) = self.0.exits.go_on(now);
        if leaves {
            self.0.painted.rev.bump();
        }
        if drawn_anew {
            self.0.moving.set(true);
        }
        let on_the_way = self.0.go_on(now) | leaves;
        // A window no one sees paints nothing; Rune polls it once when it shows again.
        let painted = tx.window_visible().then(|| self.0.painted.poll(now)).flatten();
        // The system's power changed what stands still: the view is built again, once.
        let still = self.0.still();
        if let Some(power) = &*self.0.power.borrow() {
            self.0.powered.set(power());
        }
        let switched = self.0.still() != still;
        // What stood or ran as the last view was built doesn't any more: built again, once.
        let runs = self.0.runs();
        let switched = switched | (self.0.ran.replace(runs) != runs);
        if let Some(wait) = self.0.turn(now, tx).into_iter().chain(painted).reduce(f64::min) {
            tx.wake_after_key(NEXT_PICTURE, Duration::from_secs_f64(wait.max(0.0)));
        }
        let keys = tx.focus_visible();
        let light = self.0.keys.replace(keys) != keys && self.0.keys_read.get() == last && last > 0;
        let tooltip = self.0.hovered.news();
        let moving = self.0.moving.replace(false);
        self.0.asked.set(moving || on_the_way || painted == Some(0.0));
        if moving || on_the_way {
            tx.wake_after(Duration::ZERO);
        }
        moving || switched || tooltip || light
    }

    /// Whether the focus shows because the keys moved it: the view that asks is built again once that changes.
    pub(super) fn keys_show(&self) -> bool {
        self.0.keys_read.set(self.0.view.get());
        self.0.keys.get()
    }

    /// The pointer came over something, or left it: the view is built for it once what's on its way has landed
    /// ([`Moves::LANDS`]), if anything is, else now.
    pub(super) fn hovers(&self, tx: &mut Tx) {
        if self.passing() {
            tx.live_only();
        }
    }

    /// The window's clock as its poll last read it, in seconds.
    pub(super) fn now(&self) -> f64 {
        self.0.now.get()
    }

    /// The view being built.
    pub(super) fn view(&self) -> u64 {
        self.0.view.get()
    }

    /// What has an exit ([`Ui::with_exit`]).
    pub(super) fn exits(&self) -> &Exits {
        &self.0.exits
    }

    /// The modals of the view being built ([`Ui::floating`]).
    pub(super) fn modals(&self) -> &Modals {
        &self.0.modals
    }

    /// The tooltip that's open ([`Ui::hover_tip`]).
    pub(super) fn hover(&self) -> &Hovered {
        &self.0.hovered
    }

    /// Wakes the window for a frame, unless its poll already asked for one.
    pub(super) fn wake(&self) {
        self.0.wake();
    }

    /// A list, or another box, scrolls.
    pub(super) fn scrolls(&self) {
        self.0.scrolled.set(Some(self.0.now.get()));
    }

    /// What `build` builds of a list's row.
    pub(super) fn in_row<T>(&self, build: impl FnOnce() -> T) -> T {
        let was = self.0.in_row.replace(true);
        let built = build();
        self.0.in_row.set(was);
        built
    }

    /// Whether the window reduces motion, as its view last told Rune.
    pub fn set_reduced(&self, reduced: bool) {
        self.0.reduced.set(reduced);
    }

    /// What the window can do with its look's shaders.
    pub(super) fn set_shaders(&self, shaders: Shaders) {
        self.0.shaders.set(shaders);
    }

    /// The view has said all that decides whether endless motion runs, and is built by it: the poll builds it again
    /// once that changes.
    pub(super) fn built_as_it_runs(&self) {
        self.0.ran.set(self.0.runs());
    }

    /// Whether the window has the keys, as its view last read it or as it was told.
    pub fn set_focused(&self, focused: bool) {
        self.0.focused.set(focused);
        self.0.follow_front();
    }

    /// How to tell whether the app is in front, given once, as the window is set up: `in_front` hears whether this
    /// window has the keys, and knows of the app's others. Without it, the app is in front while this window has
    /// the keys. The window is to be woken when the answer changes.
    pub fn follow_front(&self, in_front: impl Fn(bool) -> bool + 'static) {
        *self.0.front.borrow_mut() = Some(Rc::new(in_front));
    }

    /// When the window's look saves power, as its view last said.
    pub(super) fn set_saving(&self, saving: PowerSaving) {
        self.0.saving.set(saving);
    }

    /// The window's state is an `S`: how what's drawn apart from its view is held in it.
    pub(super) fn set_apart<S: 'static>(&self) {
        let mut apart = self.0.apart.borrow_mut();
        if apart.is_none() {
            *apart = Some(Rc::new(|el, region, draw| el.retained(region, move |_: &S, _: &mut Cx<S>| draw())));
        }
    }

    /// How to tell how the system is powered, given once, as the window is set up. Without it nothing is known, and no
    /// power is saved for it. The window is to be woken when the answer changes.
    pub fn follow_power(&self, power: impl Fn() -> PowerState + 'static) {
        self.0.powered.set(power());
        *self.0.power.borrow_mut() = Some(Rc::new(power));
    }

    /// Something drawn from the clock is still changing: the window draws another frame. The poll
    /// before this view asked for it if something moved by then; else the window is woken.
    pub(super) fn keep_drawing(&self) {
        if !self.0.moving.replace(true) {
            self.0.wake();
        }
    }

    /// Has what turns ([`Ui::turning`]) stand still, or go on: a test that counts the frames something else asks
    /// for has none of its.
    #[cfg(feature = "harness")]
    pub fn hold_turning(&self, held: bool) {
        self.0.held.set(held);
    }

    /// How many times the window's view was built.
    #[cfg(feature = "harness")]
    pub fn views(&self) -> u64 {
        self.0.view.get()
    }

    /// How many elements have local state now.
    #[cfg(feature = "harness")]
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.0.entries.borrow().len()
    }

    /// Something is on its way that the view is built for once it lands ([`Locals::hovers`]).
    pub(super) fn passing(&self) -> bool {
        self.0.passing.get()
    }

    /// Changes where `moving` goes, from what it was before this frame ([`Ui::moves`]).
    pub(super) fn turns<T: Moves>(&self, moving: &Rc<RefCell<Moving<T>>>, change: impl FnOnce(&mut T)) {
        let store = &self.0;
        let further = {
            let (mut m, now) = (moving.borrow_mut(), store.now.get());
            if m.at == now {
                m.now = m.before.clone();
            } else {
                (m.before, m.at) = (m.now.clone(), now);
            }
            change(&mut m.now);
            m.further = m.now.step(now);
            m.further
        };
        if T::LANDS {
            store.passing.set(further);
        }
        if further {
            let mover: Weak<dyn Mover> = Rc::downgrade(&(moving.clone() as Rc<dyn Mover>));
            let mut movers = store.movers.borrow_mut();
            if !movers.iter().any(|m| m.ptr_eq(&mover)) {
                movers.push(mover);
            }
            store.wake();
        }
    }

    /// [`Locals::turns`] from a handler, with no view built. What's there at once is painted now: no poll moves it.
    pub(super) fn points<T: Moves>(&self, moving: &Rc<RefCell<Moving<T>>>, change: impl FnOnce(&mut T)) {
        self.turns(moving, change);
        if !moving.borrow().on_its_way() {
            self.0.painted.rev.bump();
        }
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

/// How something goes to its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// It sets off and lands gently, this many seconds after it set off.
    Timed(f64),
    /// As a spring carries it.
    Spring(Spring),
}

/// Where a spring is and how fast it's going, and when it was last stepped.
#[derive(Clone, Default)]
pub struct Glide {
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

impl Glide {
    /// Already on its way: `at` there and going at `speed`, a second, as of `now`.
    pub fn going(at: f32, speed: f32, now: f64) -> Glide {
        Glide { at, speed, stepped: now, started: true, resting: false }
    }

    /// How fast it's going, a second.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Goes on toward `target` on `spring` until `now`, and where it is then. It starts at its first
    /// target.
    pub fn toward(&mut self, target: f32, spring: Spring, now: f64) -> f32 {
        if !self.started {
            *self = Glide { at: target, speed: 0.0, stepped: now, started: true, resting: true };
            return target;
        }
        if self.resting {
            self.stepped = now;
        }
        let mut left = (now - self.stepped).clamp(0.0, CATCH_UP);
        self.stepped = now;
        let (w, z) = (spring.omega, spring.zeta);
        while left > 0.0 {
            let dt = left.min(STEP) as f32;
            left -= STEP;
            let pull = -w * w * (self.at - target) - 2.0 * z * w * self.speed;
            self.speed += pull * dt;
            self.at += self.speed * dt;
        }
        self.resting = (self.at - target).abs() < REST && self.speed.abs() < REST;
        if self.resting {
            (self.at, self.speed) = (target, 0.0);
        }
        self.at
    }

    /// Is `by` further on, going as it was.
    pub(super) fn shift(&mut self, by: f32) {
        self.at += by;
    }

    /// Lands on `target` at once.
    pub fn land(&mut self, target: f32, now: f64) -> f32 {
        *self = Glide { at: target, speed: 0.0, stepped: now, started: true, resting: true };
        target
    }

    /// Whether it has landed.
    pub fn rests(&self) -> bool {
        self.resting
    }
}

impl Ui {
    /// This look in the window whose local state is `locals` ([`Ui::local`]): a view draws with
    /// it, made once, before drawing.
    pub fn in_window(&self, locals: &Locals) -> Ui {
        Ui { locals: locals.clone(), ..self.clone() }
    }

    /// How large the window is, in the view's points, as its view last laid it out.
    pub fn in_room(&self, size: (f32, f32)) {
        self.locals.0.room.set(size);
    }

    /// The window's width and height, if its view has told them.
    pub fn window_size(&self) -> Option<(f32, f32)> {
        Some(self.locals.0.room.get()).filter(|(w, h)| *w > 0.0 && *h > 0.0)
    }

    /// How much smaller a line `wide` across is set for the window to have room for it and `clear` at each side: 1 where it has.
    pub fn fits_window(&self, wide: f32, clear: f32) -> f32 {
        self.window_size().map_or(1.0, |(w, _)| ((w - 2.0 * clear) / wide.max(1.0)).min(1.0))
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

    /// The window's clock in this frame, and what a [`Ui::canvas_on_clock`] painted in it is told: they ask for no other
    /// frame.
    pub fn clocks(&self) -> [f64; 2] {
        [self.locals.now(), self.locals.0.motion_now()]
    }

    /// Whether the window reduces motion (the Mac's Reduce Motion, or the look's Motion): a
    /// block drawn from the clock, such as a shake, then doesn't move.
    pub fn reduced_motion(&self) -> bool {
        self.locals.0.reduced.get()
    }

    /// What the window can do with the look's shaders: whether any runs, and whether they're compiled, which may take seconds.
    pub fn shaders(&self) -> Shaders {
        self.locals.0.shaders.get()
    }

    /// Whether what never stops stands still (a pattern racing through a bar, a shape whose corners drift): under
    /// Reduce Motion, and while the look saves power ([`PowerSaving`]). What answers the person and ends goes by
    /// [`Ui::reduced_motion`] alone.
    pub fn still(&self) -> bool {
        self.locals.0.still()
    }

    /// Whether what never stops runs: not [`Ui::still`], and the app is in front. Behind another it
    /// stands where it was, at [`Ui::endless_clock`].
    pub fn runs(&self) -> bool {
        self.locals.0.runs()
    }

    /// [`Ui::clock`] for what never stops: it stands, and asks for no frame, while that doesn't run ([`Ui::runs`]),
    /// and goes on from where it stood.
    pub fn endless_clock(&self) -> f64 {
        if self.runs() {
            self.locals.keep_drawing();
        }
        self.locals.0.motion_now()
    }

    /// A canvas painted from the window's clock, for motion that goes on for as long as it's shown (a
    /// pattern racing through a bar). `draw` gets its size, the time and an empty shape to draw in, and
    /// is run again as it's painted: the view isn't built or laid out for it, as it is for
    /// [`Ui::clock`]. `next` says how long after a time it next draws otherwise: 0 while it moves. The
    /// time is [`Ui::endless_clock`]'s, and it asks for nothing while the app isn't in front.
    ///
    /// Rune's own loops (`El::looping`) cost less only where Rune can move what's drawn without a
    /// frame of the window: rectangles and text sliding sideways in a rectangular clip, all of them in
    /// sight, with nothing else on the clock. A [`Shape`], a leaning edge or a mask isn't that.
    pub fn canvas_on_clock(&self, next: impl Fn(f64) -> f64 + 'static, draw: impl Fn([f32; 2], f64, Shape) -> Shape + 'static) -> El {
        self.canvas_due(move |_, now| next(now), draw)
    }

    /// [`Ui::canvas_on_clock`] with a picture every `picture` seconds while it `moves`, on the beat of what turns at that pace
    /// ([`Ui::turning`]): all of them share the window's frames, also once the app was behind another.
    pub fn canvas_on_beat(
        &self,
        picture: f64,
        moves: impl Fn() -> bool + 'static,
        draw: impl Fn([f32; 2], f64, Shape) -> Shape + 'static,
    ) -> El {
        /// A frame this much early is the one meant.
        const EARLY: f64 = 1e-3;
        let next = move |window: f64, _| {
            let beat = ((window + EARLY) / picture).floor().mul_add(picture, picture);
            if moves() { beat - window } else { f64::INFINITY }
        };
        self.canvas_due(next, draw)
    }

    /// `next` is told the window's clock and the time of endless motion, and says how long until it draws otherwise.
    fn canvas_due(&self, next: impl Fn(f64, f64) -> f64 + 'static, draw: impl Fn([f32; 2], f64, Shape) -> Shape + 'static) -> El {
        let store = self.locals.0.clone();
        let rev = store.painted.rev.clone();
        canvas_with_live(&rev, move |size, _, shape| {
            let now = store.motion_now();
            // Painted after the frame's poll, so it asks for the frame that polls for it itself.
            let due = store.now.get() + next(store.now.get(), now);
            if store.follow_front() && store.painted.sooner(due, store.now.get()) {
                store.wake();
            }
            draw(size, now, shape)
        })
    }

    /// `host`, holding what `draw` makes of how far round a loop with no end is, 0 to 1: `round` seconds once
    /// round, a picture every `picture` seconds. What `draw` binds to the number ([`Amount::live`]) follows it with nothing
    /// built; where it reads it ([`Amount::get`]), `draw` is run again for each picture, alone, and in either case no view
    /// is built. In between the last picture can be kept ([`El::cache`]). It stands still in a window that is hidden
    /// or covered, and wherever what never stops doesn't run ([`Ui::runs`]); then it goes on from where it stopped,
    /// so the window sleeps. `draw` is also handed the window's clock, in seconds. `host` keeps its size whatever
    /// `draw` makes, and holds nothing else.
    pub fn turning(&self, key: &str, host: El, times: [f64; 2], draw: impl Fn(&Amount, f64) -> El + 'static) -> El {
        self.turns(key, host, times, None, draw)
    }

    /// [`Ui::turning`] with pictures that take more than a frame to draw: `draw` is run for each in as many frames as `frames`
    /// says, one right after another, and does a part of the work in each. `frames` is asked as a picture begins, by the window's
    /// clock.
    pub fn turning_over(
        &self,
        key: &str,
        host: El,
        times: [f64; 2],
        frames: impl Fn(f64) -> usize + 'static,
        draw: impl Fn(&Amount, f64) -> El + 'static,
    ) -> El {
        self.turns(key, host, times, Some(Rc::new(frames)), draw)
    }

    fn turns(
        &self,
        key: &str,
        host: El,
        [round, picture]: [f64; 2],
        frames: Option<Frames>,
        draw: impl Fn(&Amount, f64) -> El + 'static,
    ) -> El {
        let store = &self.locals.0;
        let turning = self.locals.get::<Turning>(key);
        let mut t = turning.borrow_mut();
        (t.round, t.picture, t.frames) = (round, picture, frames);
        let known = store.turning.borrow().iter().any(|k| std::ptr::eq(k.as_ptr(), Rc::as_ptr(&turning)));
        if !known {
            store.turning.borrow_mut().push(Rc::downgrade(&turning));
        }
        // The poll before this view knew nothing of it, or had it stand still.
        if t.going.is_none() && store.turns() {
            store.wake();
        }
        let (at, window) = (Rc::downgrade(&turning), Rc::downgrade(store));
        let draw = move || {
            let (turning, now) = (at.upgrade(), window.upgrade().map_or(0.0, |w| w.now.get()));
            let number = Amount::new(turning.as_ref().map_or(0.0, |t| t.borrow().at) as f32, now, true);
            if let Some(turning) = turning {
                turning.borrow_mut().drawn = Some(number.clone());
            }
            draw(&number, now)
        };
        match &*store.apart.borrow() {
            Some(apart) if store.in_row.get() => {
                t.item = None;
                apart(host, &t.region, Rc::new(draw))
            }
            Some(apart) => {
                t.item.get_or_insert(0);
                let pictures: Rc<dyn VirtualItems> = Rc::new(Pictures { of: Rc::downgrade(&turning), draw: Box::new(draw) });
                apart(host, &t.region, Rc::new(move || el().w_full().h_full().virtual_items(pictures.clone())))
            }
            // A block drawn alone, in no window.
            None => host,
        }
    }

    /// What has the drawing of [`Ui::turning`] keyed `key` made again at once.
    pub fn turning_again(&self, key: &str) -> RegionToken {
        self.locals.get::<Turning>(key).borrow().region.token()
    }

    /// What the element keyed `key` moves on springs as it's painted, as its local state: `change`
    /// says where to, in the view, and the window's poll takes it there, frame by frame, without the
    /// view being built. What's drawn from it is a [`Ui::canvas_on_clock`], or a `Live` value it holds.
    ///
    /// The poll has already moved it on by the time a view changes where it's going, so each view
    /// of a frame goes that frame again, from before it: it turns on the frame that asked for it, for a
    /// key as for a click.
    pub fn moves<T: Moves>(&self, key: &str, change: impl FnOnce(&mut T)) -> Rc<RefCell<Moving<T>>> {
        let moving = self.locals.get::<Moving<T>>(key);
        self.locals.turns(&moving, change);
        moving
    }

    /// `name`'s value for the element keyed `key`, gliding toward `target` on `spring` and kept
    /// as its local state: it starts at its first target, and the window draws frames while it's
    /// on its way, on the window's clock (virtual in a headless run).
    pub fn spring(&self, key: &str, name: &'static str, target: f32, spring: Spring) -> f32 {
        let glide = self.locals.get::<Glide>(&format!("{key}\u{0}spring\u{0}{name}"));
        let mut g = glide.borrow_mut();
        let at = g.toward(target, spring, self.locals.now());
        if !g.rests() {
            self.locals.keep_drawing();
        }
        at
    }
}

//! How the empty list's picture comes and goes: one clock that runs on while it's shown and back, faster, while it isn't, and
//! each part placed by it. So it turns round wherever it is, and no view is built on the way.

use std::cell::RefCell;
use std::rc::Rc;

use rune::Live;

use kit::{Moves, Ui};

type Bound = Rc<dyn Fn(f32)>;

/// How long it takes to come, and how much faster it goes.
pub const COMES: f32 = 0.46;
const GOES: f32 = 2.2;

#[derive(Clone, Default)]
struct Clock {
    begun: bool,
    shown: bool,
    still: bool,
    going: bool,
    /// What it says; another comes anew.
    what: u32,
    t: f32,
    at: f64,
    bound: Rc<RefCell<Vec<Bound>>>,
}

impl Moves for Clock {
    const LANDS: bool = true;

    fn step(&mut self, now: f64) -> bool {
        // It sets off from the frame that asked for it.
        let long = if self.going { (now - self.at).min(0.05) as f32 } else { 0.0 };
        let to = if self.shown { COMES } else { 0.0 };
        if !self.begun || self.still {
            self.t = to;
        } else if self.shown {
            self.t = (self.t + long).min(to);
        } else {
            self.t = (self.t - long * GOES).max(0.0);
        }
        (self.begun, self.at) = (true, now);
        self.bound.borrow().iter().for_each(|set| set(self.t));
        self.going = self.t != to;
        self.going
    }
}

/// The way in of what's keyed, in this view.
pub struct Coming(Clock);

/// `key` is `shown`, and says `what`. `None` once it's gone.
pub fn coming(ui: &Ui, key: &str, shown: bool, what: u32) -> Option<Coming> {
    let still = ui.reduced_motion();
    let clock = ui.moves::<Clock>(&format!("{key}\u{0}comes"), |c| {
        if c.begun && shown && c.what != what {
            (c.t, c.going) = (0.0, false);
        }
        (c.what, c.still, c.bound) = (if shown { what } else { c.what }, still, Rc::default());
        c.shown = shown;
    });
    let now: Clock = (**clock.borrow()).clone();
    (shown || now.t > 0.0).then_some(Coming(now))
}

impl Coming {
    /// What `of` makes of the seconds gone by, as they go.
    pub fn live(&self, of: impl Fn(f32) -> [f32; 2] + 'static) -> Live<[f32; 2]> {
        let live = Live::new(of(self.0.t));
        let bound = live.clone();
        self.0.bound.borrow_mut().push(Rc::new(move |t| _ = bound.set(of(t))));
        live
    }

    /// The same, for a turn or a size.
    pub fn amount(&self, of: impl Fn(f32) -> f32 + 'static) -> Live<f32> {
        let live = Live::new(of(self.0.t));
        let bound = live.clone();
        self.0.bound.borrow_mut().push(Rc::new(move |t| _ = bound.set(of(t))));
        live
    }
}

/// How far what sets off at `from` and takes `takes` has come after `t`: 0 to 1, past it by `past` on the way.
pub fn slam(t: f32, from: f32, takes: f32, past: f32) -> f32 {
    let u = ((t - from) / takes).clamp(0.0, 1.0) - 1.0;
    1.0 + (past + 1.0) * u * u * u + past * u * u
}

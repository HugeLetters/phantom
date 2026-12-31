//! What a control draws from its springs ([ADR 0010]). While they're on their way it's drawn again alone, frame by frame: the view
//! is built once for what the control does, not for each frame of its answer.
//!
//! [ADR 0010]: ../../docs/adr/0010-component-state-as-eased-amounts.md

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, RetainedRegion};

use kit::{Glide, Moves, Spring, Ui};

/// The springs of the control keyed `key`, as its picture is drawn.
pub(super) struct Springs<'a> {
    pub(super) ui: &'a Ui,
    key: &'a str,
    /// The time they go on to.
    now: f64,
    going: Cell<bool>,
}

impl Springs<'_> {
    /// [`Ui::spring`], for what [`sprung`] draws: on its way it asks for the picture again, not for the view.
    pub(super) fn spring(&self, name: &'static str, target: f32, spring: Spring) -> f32 {
        let glide = self.ui.local::<Glide>(&format!("{}\u{0}sprung\u{0}{name}", self.key));
        let mut glide = glide.borrow_mut();
        let at = glide.toward(target, spring, self.now);
        self.going.set(self.going.get() | !glide.rests());
        at
    }
}

/// A picture some of whose springs are on their way. The window's poll has it drawn again, and they step as it is.
#[derive(Clone, Default)]
struct Drawn {
    region: Rc<RetainedRegion>,
    going: Rc<Cell<bool>>,
    /// The view of this frame has it drawn anyway.
    fresh: bool,
}

impl Moves for Drawn {
    fn step(&mut self, _: f64) -> bool {
        if !std::mem::take(&mut self.fresh) && self.going.get() {
            self.region.token().invalidate();
        }
        self.going.get()
    }
}

/// `host`, holding what `draw` makes of the springs of the control keyed `key`, which has one such picture. It takes no
/// pointer and isn't read out; `host` keeps its size whatever `draw` makes, and holds nothing else.
///
/// At rest it's a part of the view like any other: Rune scrolls no list by itself with a region of its own in it.
pub(super) fn sprung(ui: &Ui, key: &str, host: El, draw: impl Fn(&Springs) -> El + 'static) -> El {
    let host = host.inert().a11y_hidden();
    let now = ui.clocks()[0];
    let (drawn, going) = picture(ui, key, now, &draw);
    if !going {
        return host.child(drawn);
    }
    let moving = ui.moves::<Drawn>(key, |d| {
        d.going.set(true);
        d.fresh = true;
    });
    let Drawn { region, going, .. } = (**moving.borrow()).clone();
    // Kept as long as the view builds the control. What a dialog leaves with is drawn on with no view of it: there it
    // stands still, as all else in the dialog does.
    let built = Rc::downgrade(&moving);
    let (ui, key, last) = (ui.clone(), key.to_owned(), Cell::new(now));
    host.retained_erased(&region, move |_, _| {
        if built.strong_count() > 0 {
            last.set(ui.clocks()[0]);
        }
        let (drawn, further) = picture(&ui, &key, last.get(), &draw);
        going.set(further);
        drawn
    })
}

/// What `draw` makes at `now`, and whether any of its springs has further to go.
fn picture(ui: &Ui, key: &str, now: f64, draw: &impl Fn(&Springs) -> El) -> (El, bool) {
    let springs = Springs { ui, key, now, going: Cell::new(false) };
    let drawn = draw(&springs);
    (drawn, springs.going.get())
}

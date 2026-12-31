//! What a control draws from its springs ([ADR 0010]). While they're on their way it's drawn again alone, frame by frame: the view
//! is built once for what the control does, not for each frame of its answer.
//!
//! [ADR 0010]: ../../docs/adr/0010-component-state-as-eased-amounts.md

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, RetainedRegion};

use kit::{Glide, Moves, Moving, Spring, Ui};

/// The springs of the control keyed `key`, as its picture is drawn.
pub(super) struct Springs<'a> {
    pub(super) ui: &'a Ui,
    key: &'a str,
    going: Cell<bool>,
}

impl Springs<'_> {
    /// [`Ui::spring`], for what [`sprung`] draws: on its way it asks for the picture again, not for the view.
    pub(super) fn spring(&self, name: &'static str, target: f32, spring: Spring) -> f32 {
        let glide = self.ui.local::<Glide>(&format!("{}\u{0}sprung\u{0}{name}", self.key));
        let mut glide = glide.borrow_mut();
        let at = glide.toward(target, spring, self.ui.clocks()[0]);
        self.going.set(self.going.get() | !glide.rests());
        at
    }
}

/// A picture some of whose springs are on their way. The window's poll has it drawn again, and they step as it is.
#[derive(Clone, Default)]
struct Drawn {
    region: Rc<RetainedRegion>,
    going: bool,
    /// It was drawn in this frame.
    fresh: bool,
}

impl Moves for Drawn {
    fn step(&mut self, _: f64) -> bool {
        if !std::mem::take(&mut self.fresh) && self.going {
            self.region.token().invalidate();
        }
        self.going
    }
}

/// `host`, holding what `draw` makes of the springs of the control keyed `key`, which has one such picture. It takes no
/// pointer and isn't read out; `host` keeps its size whatever `draw` makes, and holds nothing else.
///
/// At rest it's a part of the view like any other: Rune scrolls no list by itself with a region of its own in it.
pub(super) fn sprung(ui: &Ui, key: &str, host: El, draw: impl Fn(&Springs) -> El + 'static) -> El {
    let host = host.inert().a11y_hidden();
    let (drawn, going) = picture(ui, key, &draw);
    if !going {
        return host.child(drawn);
    }
    let region = ui.local::<Moving<Drawn>>(key).borrow().region.clone();
    let (ui, key) = (ui.clone(), key.to_owned());
    host.retained_erased(&region, move |_, _| {
        let (drawn, going) = picture(&ui, &key, &draw);
        ui.moves::<Drawn>(&key, |d| (d.going, d.fresh) = (going, true));
        drawn
    })
}

/// What `draw` makes now, and whether any of its springs has further to go.
fn picture(ui: &Ui, key: &str, draw: &impl Fn(&Springs) -> El) -> (El, bool) {
    let springs = Springs { ui, key, going: Cell::new(false) };
    let drawn = draw(&springs);
    (drawn, springs.going.get())
}

//! How the details pane comes and goes, as its style says ([`PaneMotion`]): the pane and the
//! divider come up from the status bar as one piece, and the list's foot rides on them.
//!
//! No view is built on the way. The room the piece takes of the list, its lean and the rows' offset are `Live`,
//! moved by the window's poll ([`Moves`]); the list is laid out once, as tall as without the pane, and its panel
//! cuts it. The first frame builds the view, and the one after it has landed.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, Live, col};

use crate::style::PaneMotion;
use crate::ui::{Glide, Moves, Pace, Spring, Ui};

#[cfg(test)]
thread_local! {
    /// The tests' `settle` lands it at once, as Rune's springs, with no time gone by.
    pub static SETTLES: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
pub(super) fn settles() -> bool {
    SETTLES.get()
}

#[cfg(not(test))]
pub(super) fn settles() -> bool {
    false
}

/// The list's rows, as its view knows them.
#[derive(Clone, Copy, Default)]
pub struct Rows {
    /// How far they're scrolled as it sets off.
    pub scrolled: f32,
    /// How tall they are together, and the room for them without the pane.
    pub tall: f32,
    pub room: f32,
    /// The foot of the row that stays in sight: the selected one's.
    pub keep: Option<f32>,
}

/// From where a timed way set off, how fast, when, and how many seconds it takes.
#[derive(Clone, Copy)]
struct SetOff {
    from: f32,
    speed: f32,
    began: f64,
    takes: f64,
}

#[derive(Clone)]
struct Way {
    /// The way it's going, and how far it leans all the way down.
    pace: Pace,
    leans: f32,
    /// There, gone or as tall at once: the window reduces motion, or it's there already.
    still: bool,
    begun: bool,
    shown: bool,
    /// It was on its way before this frame, or sets off or is there at once in it: every change of layout lands.
    instant: bool,
    going: bool,
    /// How much of the list's room the piece is to take, and takes now.
    to: f32,
    at: f32,
    /// How much it takes once it's there, and how far it reaches in under the window's foot.
    whole: f32,
    behind: f32,
    /// How fast it goes, as of when, and whether a spring is what brought it here.
    speed: f32,
    stepped: f64,
    sprung: bool,
    /// The spring's, in parts of how tall the piece was as it set off.
    glide: Glide,
    unit: f32,
    /// The timed way's, and to where it goes.
    set_off: Option<SetOff>,
    aim: f32,
    rows: Rows,
    /// How far the rows are scrolled in the list laid out once, and seem to be now.
    laid: f32,
    scrolled: f32,
    height: Live<f32>,
    lean: Live<f32>,
    pushed: Live<[f32; 2]>,
    landed: Rc<Cell<Option<f32>>>,
}

impl Default for Way {
    fn default() -> Way {
        Way {
            pace: Pace::Timed(0.0),
            leans: 0.0,
            still: false,
            begun: false,
            shown: false,
            instant: false,
            going: false,
            to: 0.0,
            at: 0.0,
            whole: 1.0,
            behind: 0.0,
            speed: 0.0,
            stepped: 0.0,
            sprung: false,
            glide: Glide::default(),
            unit: 1.0,
            set_off: None,
            aim: 0.0,
            rows: Rows::default(),
            laid: 0.0,
            scrolled: 0.0,
            height: Live::new(0.0),
            lean: Live::new(0.0),
            pushed: Live::new([0.0; 2]),
            landed: Rc::default(),
        }
    }
}

impl Way {
    /// Goes on for as long as [`Pace::Timed`] says: a cubic from where it was and as fast, which lands at rest.
    fn ease(&mut self, takes: f64, now: f64) -> bool {
        (self.at, self.speed) = match self.set_off.filter(|off| now - off.began < off.takes) {
            Some(SetOff { from, speed, began, takes }) => {
                let s = ((now - began) / takes) as f32;
                let (v, d) = (speed * takes as f32, self.aim - from);
                let (a, b) = (v - 2.0 * d, 3.0 * d - 2.0 * v);
                (from + v * s + b * s * s + a * s * s * s, (v + 2.0 * b * s + 3.0 * a * s * s) / takes as f32)
            }
            None => {
                self.set_off = None;
                (self.aim, 0.0)
            }
        };
        // Turned round, or to a pane of another height: from where it got to in this frame.
        if self.to != self.aim {
            (self.set_off, self.aim) = (Some(SetOff { from: self.at, speed: self.speed, began: now, takes }), self.to);
        }
        self.set_off.is_some()
    }

    /// A spring takes over from a timed way, or the other way round: from where this frame finds it, and as fast.
    fn take_over(&mut self, now: f64) {
        self.at = (self.at + self.speed * (now - self.stepped) as f32).max(0.0);
        match self.pace {
            Pace::Timed(takes) => {
                (self.set_off, self.aim) = (Some(SetOff { from: self.at, speed: self.speed, began: now, takes }), self.to)
            }
            Pace::Spring(_) => self.glide = Glide::going(self.at / self.unit, self.speed / self.unit, now),
        }
    }

    /// Goes on as [`Pace::Spring`] says.
    fn spring(&mut self, spring: Spring, now: f64) -> bool {
        self.at = self.glide.toward(self.to / self.unit, spring, now).max(0.0) * self.unit;
        self.speed = self.glide.speed() * self.unit;
        !self.glide.rests()
    }

    /// The rows go up with the list's foot where it would cover the one that stays in sight, and come down with
    /// it at the list's end.
    fn push(&mut self, taken: f32) {
        let seen = self.rows.room - taken;
        let most = (self.rows.tall - seen).max(0.0);
        self.scrolled = self.rows.scrolled.min(most).max(self.rows.keep.map_or(0.0, |foot| foot - seen));
        self.pushed.set([0.0, self.laid - self.scrolled]);
    }
}

impl Moves for Way {
    const LANDS: bool = true;

    fn step(&mut self, now: f64) -> bool {
        let first = !std::mem::replace(&mut self.begun, true);
        self.instant |= self.going;
        let sprung = matches!(self.pace, Pace::Spring(_));
        let other = std::mem::replace(&mut self.sprung, sprung) != sprung;
        let further = if first || self.still || settles() {
            // As tall as it stands: a way out by spring is measured against that.
            self.unit = self.whole;
            self.glide.land(self.to / self.unit, now);
            (self.at, self.speed, self.set_off, self.aim) = (self.to, 0.0, None, self.to);
            false
        } else {
            if other {
                self.take_over(now);
            }
            match self.pace {
                Pace::Timed(takes) => self.ease(takes, now),
                Pace::Spring(spring) => self.spring(spring, now),
            }
        };
        self.stepped = now;
        let taken = (self.at * 2.0).round() / 2.0;
        self.height.set(taken + self.behind);
        self.lean.set(self.leans * (1.0 - self.at / self.whole).max(0.0));
        self.push(taken);
        if self.going && !further {
            self.landed.set(Some(self.pushed.get()[1]));
        }
        self.going = further;
        further
    }
}

/// The way of the pane in this view.
pub struct Motion {
    /// The rows' offset while it moves: the list is then laid out as tall as without the pane.
    pub pushed: Option<Live<[f32; 2]>>,
    height: Live<f32>,
    lean: Live<f32>,
    /// Every change of layout lands at once: it moves, has just landed, or came or went with no motion.
    pub instant: bool,
}

/// The pane is `shown`, that tall with the divider, or isn't. `landed` hears how far the rows are pushed as it lands.
pub fn follow(ui: &Ui, shown: Option<f32>, rows: Rows, landed: &Rc<Cell<Option<f32>>>) -> Motion {
    let way = ui.moves::<Way>("pane-way", |w| {
        let turns = w.begun && w.shown != shown.is_some();
        w.shown = shown.is_some();
        w.instant = turns;
        w.whole = shown.unwrap_or(w.whole);
        let motion = ui.pane_motion();
        (w.pace, w.leans) = (if shown.is_some() { motion.enter } else { motion.leave }, motion.lean);
        (w.to, w.behind) = (shown.unwrap_or(0.0), motion.under);
        // One that's there is as tall as the divider is dragged to, at once.
        w.still = ui.reduced_motion() || !(turns || w.going);
        w.landed = landed.clone();
        let scrolled = if turns && !w.going {
            w.unit = w.whole;
            w.laid = rows.scrolled.min((rows.tall - rows.room).max(0.0));
            rows.scrolled
        } else if turns || w.rows.keep != rows.keep {
            w.scrolled
        } else {
            w.rows.scrolled
        };
        w.rows = Rows { scrolled, ..rows };
    });
    // The poll has told it: this frame's view only goes that way again.
    landed.take();
    let way = way.borrow();
    Motion {
        pushed: way.on_its_way().then(|| way.pushed.clone()),
        height: way.height.clone(),
        lean: way.lean.clone(),
        instant: way.instant || way.on_its_way(),
    }
}

/// The piece, or what's left of it, in the room it takes of the list.
pub fn slot(ui: &Ui, shown: Option<(El, f32)>, motion: &Motion) -> Option<El> {
    let moving = motion.pushed.is_some();
    // As last drawn, for its way out.
    let kept = ui.local::<Option<(El, f32)>>("pane-kept");
    let mut kept = kept.borrow_mut();
    let leaves = shown.is_none();
    if !leaves {
        *kept = shown;
    } else if !moving {
        *kept = None;
    }
    let (piece, height) = kept.clone()?;
    let piece = piece.h(height);
    let margin = ui.spacing().margin;
    let slot = col().key("pane-slot").self_stretch().mx(-margin).px(margin);
    if !moving {
        return Some(slot.h(height).child(piece));
    }
    let PaneMotion { lean, under, .. } = ui.pane_motion();
    let piece = if lean == 0.0 { piece } else { piece.origin(0.0, 1.0).live_rotation(&motion.lean) };
    let piece = if leaves { piece.inert().a11y_hidden() } else { piece };
    // It goes in under the window's foot, cut there.
    Some(slot.live_height(&motion.height).mb(-under).clip_rounded(0.0).child(piece))
}

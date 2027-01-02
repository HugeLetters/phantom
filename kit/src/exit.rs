//! Leaving in a style's own way ([ADR 0016]). To the app something closed is gone at once: its view no
//! longer draws it, and nothing says so. [`Ui::with_exit`] keeps how it was last drawn, in the
//! window's local state, and draws it on while it leaves, on the window's clock, for as long and in
//! whatever way its style likes: bound to how far gone it is ([`Amount`]), it leaves with no view built. Rune's own exits (`El::transition`) are presets, a fade, a scale, a
//! slide, and play only for what the window's input caused.
//!
//! What leaves is a picture: it takes no pointer, key or focus, and a screen reader doesn't find it.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::RefCell;
use std::rc::Rc;

use rune::El;

use super::Ui;
use super::amount::Amount;

type Draw = Rc<dyn Fn(&Amount) -> Vec<El>>;

/// A window's parts that have an exit, shown or leaving, in the order they were first shown.
#[derive(Default)]
pub(super) struct Exits(RefCell<Vec<Exit>>);

struct Exit {
    key: String,
    /// The modal it hangs on ([`Exits::hang`]): it leaves over that one, not under it.
    over: Option<String>,
    draw: Draw,
    takes: f32,
    /// How far gone it is: 0 shown, 1 dropped; and that as it was last drawn from.
    gone: f32,
    drawn: Amount,
    /// The view that last showed it.
    shown: u64,
    leaving: bool,
    /// The clock when `gone` was last worked out; and both as they were before that, until a view has drawn them.
    at: f64,
    before: (f32, f64),
}

impl Exit {
    /// Goes on to `now`, out or back.
    fn go_on(&mut self, now: f64) {
        if self.at == now {
            return;
        }
        self.before = (self.gone, self.at);
        let by = (now - self.at) as f32 / self.takes;
        self.at = now;
        self.gone = if self.leaving { self.gone + by } else { (self.gone - by).max(0.0) };
    }

    /// The view at `now` turns it round. The poll may have moved it on for this frame already: that's taken back, so that it turns on
    /// the frame that asked for it. What a view has drawn isn't.
    fn turn(&mut self, now: f64) {
        if self.at == now {
            (self.gone, self.at) = self.before;
        }
        self.leaving = !self.leaving;
    }

    /// What it's drawn with next.
    fn draws(&mut self) -> (Draw, Amount) {
        self.before = (self.gone, self.at);
        self.drawn = Amount::new(self.gone, self.at, self.leaving || self.gone > 0.0);
        (self.draw.clone(), self.drawn.clone())
    }
}

impl Exits {
    /// The window's poll at `now`: whether any is on its way out or back, and whether the view is built for that: one has got
    /// there, or is drawn from what it reads.
    pub(super) fn go_on(&self, now: f64) -> (bool, bool) {
        let mut all = self.0.borrow_mut();
        all.iter_mut().filter(|e| !e.drawn.rests()).fold((false, false), |(_, anew), e| {
            e.go_on(now);
            let there = if e.leaving { e.gone >= 1.0 } else { e.gone <= 0.0 };
            (true, anew | e.drawn.goes_to(e.gone.min(1.0), now) | there)
        })
    }

    /// Says that `els`, keyed as their exits are, hang on `modal` in this view.
    pub(super) fn hang(&self, els: &[El], modal: &str) {
        for e in self.0.borrow_mut().iter_mut() {
            if els.iter().any(|el| el.key_ref() == Some(&*e.key)) {
                e.over = Some(modal.to_owned());
            }
        }
    }
}

impl Ui {
    /// What `draw` returns, over the page (a dialog, a menu), with an exit of `takes` seconds: once the
    /// view no longer calls this for `key`, the window's [`Ui::root`] draws it from `draw` as it was
    /// last handed here. `draw` gets how far gone it is: 0 while it's shown, then up to 1. What it binds to that
    /// ([`Amount::live`]) follows it; where it reads it ([`Amount::get`]), the view is built for each frame of the
    /// exit. Shown again on its way out, it comes back from where it is. With Reduce Motion it goes at once.
    ///
    /// The first call of `draw` is the one that's shown; any later one is its leaving, which begins at 0.
    pub fn with_exit(&self, key: &str, takes: f32, draw: impl Fn(&Amount) -> Vec<El> + 'static) -> Vec<El> {
        let exits = self.locals.exits();
        if self.reduced_motion() {
            exits.0.borrow_mut().retain(|e| e.key != key);
            return draw(&Amount::default());
        }
        let draw: Draw = Rc::new(draw);
        let (at, shown) = (self.locals.now(), self.locals.view());
        let mut kept = exits.0.borrow_mut();
        let known = kept.iter().position(|e| e.key == key).unwrap_or_else(|| {
            let (key, drawn) = (key.to_owned(), Amount::default());
            kept.push(Exit { key, over: None, draw: draw.clone(), takes, gone: 0.0, drawn, shown, leaving: false, at, before: (0.0, at) });
            kept.len() - 1
        });
        let e = &mut kept[known];
        if e.leaving {
            e.turn(at);
        }
        e.go_on(at);
        (e.over, e.draw, e.takes, e.shown) = (None, draw, takes, shown);
        let (draw, gone) = e.draws();
        drop(kept);
        if !gone.rests() {
            self.locals.wake();
        }
        draw(&gone)
    }

    /// What this view no longer shows and is still on its way out, for the window's root: each drawing, and
    /// the modal it hung on.
    pub(super) fn leaving(&self) -> Vec<(Option<String>, El)> {
        let exits = self.locals.exits();
        let (now, view, reduced) = (self.locals.now(), self.locals.view(), self.reduced_motion());
        exits.0.borrow_mut().retain_mut(|e| {
            if e.shown == view {
                return true;
            }
            if e.leaving {
                e.go_on(now);
            } else {
                // It sets off from now, however long the window slept with it shown.
                e.turn(now);
                e.at = now;
            }
            !reduced && e.gone < 1.0
        });
        // Drawn with nothing borrowed: a part may hold others with exits.
        let gone: Vec<_> = exits.0.borrow_mut().iter_mut().filter(|e| e.leaving).map(|e| (e.over.clone(), e.draws())).collect();
        if !gone.is_empty() {
            self.locals.wake();
        }
        gone.into_iter()
            .flat_map(|(over, (draw, gone))| draw(&gone).into_iter().map(move |el| (over.clone(), el.inert().a11y_hidden())))
            .collect()
    }
}

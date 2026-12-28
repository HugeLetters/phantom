//! Leaving in a style's own way ([ADR 0016]). To the app something closed is gone at once: its view no
//! longer draws it, and nothing says so. [`Ui::with_exit`] keeps how it was last drawn, in the
//! window's local state, and draws it on while it leaves, on the window's clock, for as long and in
//! whatever way its style likes. Rune's own exits (`El::transition`) are presets, a fade, a scale, a
//! slide, and play only for what the window's input caused.
//!
//! What leaves is a picture: it takes no pointer, key or focus, and a screen reader doesn't find it.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::RefCell;
use std::rc::Rc;

use rune::El;

use super::Ui;

/// A window's parts that have an exit, shown or leaving, in the order they were first shown.
#[derive(Default)]
pub(super) struct Exits(RefCell<Vec<Exit>>);

struct Exit {
    key: String,
    /// The modal it hangs on ([`Exits::hang`]): it leaves over that one, not under it.
    over: Option<String>,
    draw: Rc<dyn Fn(f32) -> Vec<El>>,
    takes: f32,
    /// How far gone it is: 0 shown, 1 dropped.
    gone: f32,
    /// The view that last showed it.
    shown: u64,
    leaving: bool,
    /// The clock when `gone` was last worked out.
    at: f64,
}

impl Exits {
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
    /// last handed here. `draw` gets how far gone it is: 0 while it's shown, then up to 1. Shown again on
    /// its way out, it comes back from where it is. With Reduce Motion it goes at once.
    ///
    /// The first call of `draw` is the one that's shown; any later one is its leaving.
    pub fn with_exit(&self, key: &str, takes: f32, draw: impl Fn(f32) -> Vec<El> + 'static) -> Vec<El> {
        let exits = self.locals.exits();
        if self.reduced_motion() {
            exits.0.borrow_mut().retain(|e| e.key != key);
            return draw(0.0);
        }
        let draw: Rc<dyn Fn(f32) -> Vec<El>> = Rc::new(draw);
        let (at, shown) = (self.locals.now(), self.locals.view());
        let mut kept = exits.0.borrow_mut();
        let gone = match kept.iter_mut().find(|e| e.key == key) {
            Some(e) => {
                let gone = (e.gone - (at - e.at) as f32 / e.takes).max(0.0);
                *e = Exit { key: std::mem::take(&mut e.key), over: None, draw: draw.clone(), takes, gone, shown, leaving: false, at };
                gone
            }
            None => {
                kept.push(Exit { key: key.to_owned(), over: None, draw: draw.clone(), takes, gone: 0.0, shown, leaving: false, at });
                0.0
            }
        };
        drop(kept);
        if gone > 0.0 {
            self.locals.keep_drawing();
        }
        draw(gone)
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
                e.gone += (now - e.at) as f32 / e.takes;
            }
            // It sets off from now, however long the window slept with it shown.
            (e.leaving, e.at) = (true, now);
            !reduced && e.gone < 1.0
        });
        // Drawn with nothing borrowed: a part may hold others with exits.
        let gone: Vec<_> = exits.0.borrow().iter().filter(|e| e.leaving).map(|e| (e.over.clone(), e.draw.clone(), e.gone)).collect();
        if !gone.is_empty() {
            self.locals.keep_drawing();
        }
        gone.into_iter()
            .flat_map(|(over, draw, gone)| draw(gone).into_iter().map(move |el| (over.clone(), el.inert().a11y_hidden())))
            .collect()
    }
}

//! The tooltips of `.help`, in a look that draws its own. Rune decides everything about one: when it opens and
//! goes, which control it's about, what it says and where its box is, inside the window. In a look whose floats
//! have an exit of their own ([`Backdrop::exit`](super::backdrop::Backdrop)) Rune's is drawn in nothing
//! ([`Ui::help_look`]), and the window's root shows a [`Float::Tip`] of the same words in the same box. Any other
//! look leaves the drawing to Rune.

use std::cell::{Cell, RefCell};

use rune::El;

use super::float::{At, Close, Floating};
use super::{Cut, Float, Locals, Role, Ui};

/// How far inside the window Rune keeps a tooltip that the look draws: a tilted slip's ends stay in it too.
pub(super) const ROOM: f32 = 12.0;

/// The tooltip Rune has open in a window, as its last frame had it.
#[derive(Default)]
pub(super) struct Hovered {
    /// The window's look draws it.
    ours: Cell<bool>,
    open: RefCell<Option<Open>>,
    /// How many have opened: each is a float of its own, so one leaves as the next comes.
    count: Cell<u64>,
    /// It changed since the window's last poll.
    changed: Cell<bool>,
}

#[derive(Clone, PartialEq)]
struct Open {
    words: String,
    at: [f32; 4],
}

impl Hovered {
    /// Whether it changed, once.
    pub fn news(&self) -> bool {
        self.changed.take()
    }
}

impl Locals {
    /// What `Runtime::help_tooltip` says after a frame: the window is woken to draw it if it's another.
    pub fn hovered(&self, tip: Option<(&str, [f32; 4])>) {
        let hovered = self.hover();
        let tip = tip.filter(|_| hovered.ours.get());
        let mut open = hovered.open.borrow_mut();
        if open.as_ref().map(|open| (&*open.words, open.at)) == tip {
            return;
        }
        if open.is_none() {
            hovered.count.set(hovered.count.get() + 1);
        }
        *open = tip.map(|(words, at)| Open { words: words.to_owned(), at });
        hovered.changed.set(true);
        self.wake();
    }
}

impl Ui {
    /// The tooltip that's open, over all that's on `layer`, in a look that draws its own.
    pub(super) fn hover_tip(&self, layer: &mut Vec<El>) {
        let hovered = self.locals.hover();
        hovered.ours.set(self.draws_tooltips());
        let Some(Open { words, at: [x, y, w, _] }) = hovered.open.borrow().clone().filter(|_| self.draws_tooltips()) else { return };
        let key = format!("hover-tip-{}", hovered.count.get());
        let body = |ui: &Ui| ui.tip_body("hover-tip", ui.text(Role::Text, &words).cut(Cut::Wrap).build(), w);
        self.floats::<()>(Floating { key: &key, kind: Float::Tip, at: At::Box { x, y, w } }, Close::Itself, body, layer);
    }

    /// Whether the look draws the tooltips of `.help`, not Rune.
    pub(super) fn draws_tooltips(&self) -> bool {
        self.blocks.backdrop.exit.is_some()
    }
}

//! The tooltips of `.help`, in a look that draws its own. Rune decides everything about one: when it opens and
//! goes, which control it's about, what it says and where its box is, inside the window. In a look that
//! says it draws them ([`Backdrop::draws_tips`](super::backdrop::Backdrop)) Rune's is drawn in nothing
//! ([`Ui::help_look`]), and the window's root shows a [`Float::Tip`] of the same words in the same box. Any other
//! look leaves the drawing to Rune.
//!
//! Rune says a tooltip's words as one text, its keys among them. One that lists keys is given here
//! ([`Ui::help_lines`], [`help_keyed`](super::Button::help_keyed)), which keeps what it lists by
//! those words: a line's keys are then a text of their own ([`Role::Key`]).
//! So is one whose signs are icons ([`Ui::tip_signs`]): the signs of any other stay letters, a person's names among them.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use rune::{El, col, row};

use super::float::{At, Close, Floating};
use super::shortcut::shortcut;
use super::{Cut, Float, Locals, Role, Ui};

/// How far inside the window Rune keeps a tooltip that the look draws: a tilted slip's ends stay in it too.
pub(super) const ROOM: f32 = 12.0;

/// A line of a tooltip that lists keys: what they do, and the keys as they're shown, one each.
#[derive(Clone)]
pub struct KeyLine {
    pub does: String,
    pub keys: Vec<String>,
}

impl KeyLine {
    pub fn new(does: impl Into<String>, keys: Vec<String>) -> KeyLine {
        KeyLine { does: does.into(), keys }
    }
}

/// How far a line's keys are from its words, at the least: they're at the tooltip's right end.
const KEYS_AFTER: f32 = 6.0;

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
    /// What each tooltip built so far that lists keys lists, by all it says: as few as the app has such controls.
    keyed: RefCell<HashMap<String, Vec<KeyLine>>>,
    /// The words of each tooltip built so far whose signs are icons.
    signed: RefCell<HashSet<String>>,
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
    /// `el` with a tooltip that lists what keys do, a line each. Rune draws the keys in boxes; a look that draws its own
    /// tooltips, its text block draws a line's as a [`Role::Key`]. Screen readers hear every line, its keys after its words.
    pub fn help_lines(&self, mut el: El, lines: Vec<KeyLine>) -> El {
        let mut read = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            el = if i == 0 { el.help(line.does.clone()) } else { el.help_row(line.does.clone()) }.help_keys(line.keys.clone());
            read.push(std::iter::once(&*line.does).chain(line.keys.iter().map(String::as_str)).collect::<Vec<_>>().join(" "));
        }
        self.locals.hover().keyed.borrow_mut().insert(read.join("\n"), lines);
        el
    }

    /// A look that draws its own tooltips shows `line` for the one that reads `words`.
    pub(super) fn keyed_help(&self, words: &str, line: KeyLine) {
        self.locals.hover().keyed.borrow_mut().insert(words.to_owned(), vec![line]);
    }

    /// Says that the signs in the tooltip that reads `words`, a sentence of Phantom's own, are icons
    /// ([`Ui::signed`]) in a look that draws its own tooltips. Rune, in any other, has them as letters.
    pub fn tip_signs(&self, words: &str) {
        self.locals.hover().signed.borrow_mut().insert(words.to_owned());
    }

    /// What the tooltip that reads `words` shows: its keys drawn, where it lists some and the look draws them,
    /// and its signs as icons, where it was said to have them ([`tip_signs`](Self::tip_signs)).
    fn tip_lines(&self, words: &str, lines: Option<&[KeyLine]>) -> El {
        let text = |words: &str| self.text(Role::Text, words).cut(Cut::Wrap).build();
        if self.locals.hover().signed.borrow().contains(words) {
            let face = self.text(Role::Text, words);
            return self.signed(words, face.font(), face.ink()).wrap();
        }
        let Some(lines) = lines else { return text(words) };
        let line = |line: &KeyLine| {
            let keys = self.text(Role::Key, &shortcut(&line.keys)).build().key("keys");
            row().gap(KEYS_AFTER).center_y().justify_between().child(text(&line.does).min_w(0.0).shrink()).child(keys)
        };
        col().items_stretch().children(lines.iter().map(line).collect::<Vec<_>>())
    }
    /// How much wider than Rune's box the tooltip that reads `words` is: an icon takes more room than the letter
    /// Rune sized the box for.
    fn signs_room(&self, words: &str) -> f32 {
        if !self.locals.hover().signed.borrow().contains(words) {
            return 0.0;
        }
        let font = self.text(Role::Text, words).font();
        (super::signed_size(words, font, None).0 - rune::text::measure(words, &[], font, None).0).max(0.0).ceil()
    }

    /// How much wider than Rune's box, `w` wide, the tooltip that lists `lines` is: a look may draw a key wider than its
    /// letters, which Rune sized the box for.
    fn keys_room(&self, lines: &[KeyLine], w: f32) -> f32 {
        let ui = &*self.on(super::Ground::Slip);
        let wide =
            |line: &KeyLine| ui.text(Role::Text, &line.does).width() + KEYS_AFTER + ui.text(Role::Key, &shortcut(&line.keys)).width();
        let widest = lines.iter().map(wide).fold(0.0, f32::max);
        if widest > 0.0 { (widest.ceil() + 2.0 * self.spacing.s5 - w).max(0.0) } else { 0.0 }
    }
    /// The tooltip that's open, over all that's on `layer`, in a look that draws its own.
    pub(super) fn hover_tip(&self, layer: &mut Vec<El>) {
        let hovered = self.locals.hover();
        hovered.ours.set(self.draws_tooltips());
        let Some(Open { words, at: [x, y, w, _] }) = hovered.open.borrow().clone().filter(|_| self.draws_tooltips()) else { return };
        // Wider about the same middle: the window's edge has [`ROOM`] to spare.
        let lines = hovered.keyed.borrow().get(&words).cloned();
        let more = self.signs_room(&words).max(self.keys_room(lines.as_deref().unwrap_or_default(), w));
        let (left, w) = (x - more / 2.0, w + more);
        // What grew stays in the window, going to the side that has the room.
        let x = if more > 0.0 { self.window_size().map_or(left, |(all, _)| left.min(all - w - ROOM).max(ROOM)) } else { x };
        let key = format!("hover-tip-{}", hovered.count.get());
        let body = |ui: &Ui| ui.tip_body("hover-tip", ui.tip_lines(&words, lines.as_deref()), w);
        self.floats::<()>(Floating { key: &key, kind: Float::Tip, at: At::Box { x, y, w } }, Close::Itself, body, layer);
    }

    /// Whether the look draws the tooltips of `.help`, not Rune.
    pub(super) fn draws_tooltips(&self) -> bool {
        self.blocks.backdrop.draws_tips
    }
}

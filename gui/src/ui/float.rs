//! Floats: the notices popover, the color picker, the command palette, the menus and the small notes under a control. Phantom keeps what's in
//! one, where it is, what closes it and the focus; its look draws only what's behind it, through the
//! Backdrop ([`Backing::Float`]).
//!
//! In a look whose floats have an exit of their own ([`Backdrop::exit`](super::backdrop::Backdrop)), a closed
//! one leaves as a picture ([`Ui::with_exit`]): its content as last built, where it last was, with no scrim,
//! no modal and nothing to press.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, Transition, Tx, el};
use rune_kit::{Placement, popover, scrim, scrim_tx};

use super::ground::{self, Ground};
use super::{Backing, Ui};

/// Which float it is, all its look decides by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Float {
    /// A menu, or a submenu of one.
    Menu,
    /// `tail`: attached by its foot to what opened it (the notices). Without: the color picker.
    Popover { tail: bool },
    /// The command palette. The first element in it is its search row, on a [`Backing::Search`] of its own; what's
    /// after is its rows, which a look may move apart from it.
    Palette,
    /// A note under a control: a tooltip, or why something isn't allowed.
    Tip,
}

impl Float {
    /// What it is to what's in it.
    fn ground(self) -> Ground {
        match self {
            Float::Menu | Float::Popover { .. } | Float::Palette => Ground::Raised,
            Float::Tip => Ground::Slip,
        }
    }
}

/// Something floated: `key` names it, with what it's beside.
pub(super) struct Floating<'a> {
    pub key: &'a str,
    pub kind: Float,
    pub at: At,
}

/// Where a float is.
pub(super) enum At {
    Beside(Beside),
    /// In the window's points, `w` wide at most.
    Box {
        x: f32,
        y: f32,
        w: f32,
    },
    /// The caller places it, with the scrim it's given while it's open, in one element.
    Own(Placing),
}

pub(super) type Placing = Rc<dyn Fn(&Ui, El, Option<El>) -> El>;

/// Beside the element keyed `anchor`, `gap` away from it. Rune flips it and keeps it in the window.
pub(super) struct Beside {
    anchor: String,
    placement: Placement,
    gap: f32,
    /// Where the anchor last was, once the float is leaving: the anchor may have gone before it.
    was: Cell<Option<[f32; 4]>>,
}

impl Beside {
    pub fn new(anchor: &str, placement: Placement, gap: f32) -> Beside {
        Beside { anchor: anchor.to_owned(), placement, gap, was: Cell::new(None) }
    }

    pub fn place(&self, ui: &Ui, kind: Float, el: El, leaving: bool) -> El {
        if leaving && self.was.get().is_none() {
            self.was.set(rune::memo::window_layout(&self.anchor));
        }
        let el = match self.was.get().filter(|_| leaving) {
            Some(rect) => popover::anchored_rect(&ui.k, el, rect, self.placement, self.gap),
            None => popover::anchored(&ui.k, el, &self.anchor, self.placement, self.gap),
        };
        // One with an exit of its own isn't faded by Rune's too.
        if ui.exit_of(kind).is_some() { el.transition(Transition::none()) } else { el }
    }
}

/// What closes a float.
pub(super) enum Close<S> {
    /// Nothing the person does to it: it takes no pointer, key or focus.
    Itself,
    /// Its menu, which it's a submenu of. It takes the pointer, the keys and the focus as that does.
    Menu,
    /// A press outside. The window keeps the keys and the focus.
    Press(Rc<dyn Fn(&mut S)>),
    /// A press outside, and Escape. The focus goes into it, stays there, and goes back as it closes.
    Modal { press: Rc<dyn Fn(&mut S)>, escape: Rc<dyn Fn(&mut S)> },
    /// As [`Close::Modal`], both by one handler, which gets the change's `Tx`. The float itself is the modal, wherever
    /// its caller places it.
    Dismiss(Dismiss<S>),
}

pub(super) type Dismiss<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

impl Ui {
    /// How long one of `kind` takes to leave, where the look draws that ([`Backdrop::exit`](super::backdrop::Backdrop)).
    /// A menu goes by Rune's fade in every look.
    fn exit_of(&self, kind: Float) -> Option<f32> {
        self.blocks.backdrop.exit.filter(|_| kind != Float::Menu)
    }

    /// Floats what `content` builds, on the ground its kind makes and on the look's background, over what's
    /// on `layer`, the window's overlays, so far.
    pub(super) fn floats<S: 'static>(&self, f: Floating, close: Close<S>, content: impl FnOnce(&Ui) -> El, layer: &mut Vec<El>) {
        let Floating { key, kind, at } = f;
        let ground = kind.ground();
        let ui = self.on(ground).into_owned();
        let content = content(&ui);
        let exit = self.exit_of(kind);
        // One for each control it's beside: the tip of one leaves as its neighbour's comes.
        let id = match &at {
            At::Beside(beside) => format!("{key}\u{0}{}", beside.anchor),
            At::Box { .. } | At::Own(_) => key.to_owned(),
        };
        let width = if let At::Box { w, .. } = at { Some(w) } else { None };
        let (key, name) = (key.to_owned(), id.clone());
        let close = Cell::new(Some(close));
        let draw = move |gone: f32| -> Vec<El> {
            let el = ui.backdrop_leaving(&name, Backing::Float(kind), content.clone(), (gone, width));
            let close = close.take();
            // A tip, or what leaves, takes no pointer, nor does what the look draws around it.
            let inert = matches!(close, None | Some(Close::Itself));
            let under = format!("{key}-scrim");
            let on_press = |press: Rc<dyn Fn(&mut S)>| Some(scrim(under.clone(), move |s: &mut S| press(s)));
            let el = if inert { el.inert() } else { el };
            let (el, scrim, escape, leaving) = match close {
                None => (el, None, None, true),
                Some(Close::Itself | Close::Menu) => (el, None, None, false),
                Some(Close::Press(press)) => (el, on_press(press), None, false),
                Some(Close::Modal { press, escape }) => (el, on_press(press), Some(escape), false),
                Some(Close::Dismiss(dismiss)) => {
                    let press = dismiss.clone();
                    let scrim = scrim_tx(under.clone(), move |s: &mut S, tx: &mut Tx| press(s, tx));
                    (el.modal_tx(true, move |s: &mut S, tx: &mut Tx| dismiss(s, tx)), Some(scrim), None, false)
                }
            };
            let drawn = match &at {
                At::Beside(beside) => {
                    let el = match escape {
                        Some(escape) => el.modal(true, move |s: &mut S| escape(s)),
                        None => el,
                    };
                    scrim.into_iter().chain([beside.place(&ui, kind, el, leaving)]).collect()
                }
                At::Box { x, y, .. } => {
                    let el = el.absolute(*x, *y).transition(Transition::none());
                    scrim.into_iter().chain([el.inert().a11y_hidden()]).collect()
                }
                At::Own(place) => {
                    let el = place(&ui, el, scrim);
                    let el = if exit.is_some() { el.transition(Transition::none()) } else { el };
                    vec![match escape {
                        Some(escape) => el.modal(false, move |s: &mut S| escape(s)),
                        None => el,
                    }]
                }
            };
            drawn.into_iter().map(|el| ground::marked(el, ground)).collect()
        };
        layer.extend(match exit {
            None => draw(0.0),
            // What leaves has a place of its own in the tree: with its modal gone from the old one, Rune gives the
            // focus back at once, and it may leave beside another of its name.
            Some(takes) => {
                let (open, name) = (Cell::new(true), id.clone());
                self.with_exit(&id, takes, move |gone| {
                    let key = if open.take() { name.clone() } else { format!("{name}\u{0}leaving") };
                    let whole = el().key(key).absolute(0.0, 0.0).w_full().h_full();
                    vec![whole.children(draw(gone)).transition(Transition::none())]
                })
            }
        });
    }
}

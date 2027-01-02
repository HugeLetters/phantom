//! Floats: the notices popover, the color picker, the command palette, the menus and the small notes under a control. Phantom keeps what's in
//! one, where it is, what closes it and the focus; its look draws only what's behind it, through the
//! Backdrop ([`Backing::Float`]).
//!
//! In a look whose floats have an exit of their own ([`Backdrop::exit`](super::backdrop::Backdrop)), a closed
//! one leaves as a picture ([`Ui::with_exit`]): its content as last built, where it last was, with no scrim,
//! no modal and nothing to press.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Transition, Tx, el};
use rune_kit::{Placement, popover, scrim, scrim_tx};

use super::amount::Amount;
use super::ground::{self, Ground};
use super::{Backing, Ui};

/// Which float it is, all its look decides by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Float {
    /// `sub`: a submenu, beside its item. `left`: it lies to its item's left, known from its second frame. `holds_sub`: a
    /// submenu is open beside one of its rows, and takes its scale from an `El::scale`, none from a scale bound to a value.
    Menu { sub: bool, left: bool, holds_sub: bool },
    /// `tail`: attached by its foot to what opened it (the notices), whose tail is this far in from its left end:
    /// where it starts or its tip, as the style draws it.
    /// Without: the color picker.
    Popover { tail: Option<f32> },
    /// The command palette: its search row, on a [`Backing::Search`] of its own, and its rows, which a look may move
    /// apart ([`PaletteParts::of`](super::PaletteParts::of)).
    Palette,
    /// A note under a control: a tooltip, or why something isn't allowed.
    Tip,
}

impl Float {
    /// What it is to what's in it.
    fn ground(self) -> Ground {
        match self {
            Float::Menu { .. } | Float::Popover { .. } | Float::Palette => Ground::Raised,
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

    pub fn place(&self, ui: &Ui, el: El, leaving: bool) -> El {
        if leaving && self.was.get().is_none() {
            self.was.set(rune::memo::window_layout(&self.anchor));
        }
        let el = match self.was.get().filter(|_| leaving) {
            Some(rect) => popover::anchored_rect(&ui.k, el, rect, self.placement, self.gap),
            None => popover::anchored(&ui.k, el, &self.anchor, self.placement, self.gap),
        };
        // One with an exit of its own isn't faded by Rune's too.
        if ui.blocks.backdrop.exit.is_some() { el.transition(Transition::none()) } else { el }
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

/// How far a box that scrolls was last scrolled, and what the look that drew it so measured it by.
#[derive(Default)]
struct Scrolled<M> {
    at: [f32; 2],
    by: M,
}

impl Ui {
    /// `viewport`, a box that scrolls, which stays scrolled where it was when it's a new element to Rune, that would show
    /// it from its top: every look puts its own boxes round what's in a window, so with another look all of them are new,
    /// and so is the picture a float leaves as. `key`: its own in the window. It's kept while the view builds the box.
    pub fn stays_scrolled(&self, viewport: El, key: &str) -> El {
        self.stays_scrolled_by(viewport, key, (), |at, ()| at)
    }

    /// [`Ui::stays_scrolled`] for a box whose rows aren't as tall in every look: `place` is told how far it was scrolled,
    /// and the `by` of the look it was so in, and says how far it's to be in this one.
    pub(super) fn stays_scrolled_by<M: Copy + Default + 'static>(
        &self,
        viewport: El,
        key: &str,
        by: M,
        place: impl Fn([f32; 2], M) -> [f32; 2] + 'static,
    ) -> El {
        let was = self.local::<Scrolled<M>>(&format!("{key}\u{0}scrolled"));
        // By its key Rune finds the first of that name, which may be the picture of the one that leaves.
        let path = Rc::new(RefCell::new(String::new()));
        let (seen, own, locals) = (was.clone(), path.clone(), self.locals.clone());
        viewport
            .bind_path(move |path, _| path.clone_into(&mut own.borrow_mut()))
            .chain_scroll_offset(move |now| {
                if std::mem::replace(&mut *seen.borrow_mut(), Scrolled { at: now.offset, by }).at != now.offset {
                    locals.scrolls();
                }
            })
            .on_mount_any(move |tx| {
                let was = was.borrow();
                match place(was.at, was.by) {
                    // As it comes.
                    [0.0, 0.0] => tx.live_only(),
                    [x, y] => tx.scroll_to_instant(path.borrow().clone(), x, y),
                }
            })
    }

    /// Floats what `content` builds, on the ground its kind makes and on the look's background, over what's
    /// on `layer`, the window's overlays, so far.
    pub(super) fn floats<S: 'static>(&self, f: Floating, close: Close<S>, content: impl FnOnce(&Ui) -> El, layer: &mut Vec<El>) {
        let Floating { key, kind, at } = f;
        let ground = kind.ground();
        let ui = self.on(ground).into_owned();
        let content = content(&ui);
        // What it is to a screen reader, and how the keys move in it, go with what's modal and lies beside its trigger:
        // all of it, and not the content a look may put a box round. Else Rune takes a menu for a dialog.
        let (role, label) = (content.role_name(), content.label_ref().map(str::to_owned));
        let content = content.role("none");
        let exit = self.blocks.backdrop.exit;
        // One for each control it's beside: the tip of one leaves as its neighbour's comes.
        let id = match &at {
            At::Beside(beside) => format!("{key}\u{0}{}", beside.anchor),
            At::Box { .. } | At::Own(_) => key.to_owned(),
        };
        let width = if let At::Box { w, .. } = at { Some(w) } else { None };
        let (key, name) = (key.to_owned(), id.clone());
        let close = Cell::new(Some(close));
        let draw = move |gone: &Amount| -> Vec<El> {
            let el = ui.backdrop_leaving(&name, Backing::Float(kind), content.clone(), (gone.clone(), width)).role(role);
            let el = label.iter().fold(el, |el, label| el.label(label.clone()));
            let el = if role == "menu" { el.focus_group() } else { el };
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
                    scrim.into_iter().chain([beside.place(&ui, el, leaving)]).collect()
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
            None => draw(&Amount::default()),
            // What leaves has a place of its own in the tree: with its modal gone from the old one, Rune gives the
            // focus back at once, and it may leave beside another of its name.
            Some(takes) => {
                let (open, name) = (Cell::new(true), id.clone());
                self.with_exit(&id, takes, move |gone| {
                    let key = if open.take() { name.clone() } else { format!("{name}\u{0}leaving") };
                    let whole = el().key(key).role("none").absolute(0.0, 0.0).w_full().h_full();
                    vec![whole.children(draw(gone)).transition(Transition::none())]
                })
            }
        });
    }
}

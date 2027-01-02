//! The Backdrop: what a style draws as the background of a window, a panel, a card, a
//! settings row, a line between two groups and what floats over a window ([design/ui-kit.md](../../design/ui-kit.md) §2, part 1). The kit lays the element out and
//! hands it to the look's slot, which draws behind and around it.

use std::rc::Rc;

use rune::{Color, El};

use super::Ui;
use super::amount::Amount;
use super::float::Float;

/// What a background is drawn for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backing {
    Window(WindowPlace),
    /// One of the window's panels ([`Ui::panel`]).
    Panel(PanelPlace),
    /// A card of rows ([`Ui::card`]).
    Card,
    /// One of a card's rows, inside its card.
    Row,
    /// One of the rows of a card whose rows are one list ([`Ui::joined_card`]), and whether it's the first and the last.
    Joined {
        first: bool,
        last: bool,
    },
    /// The line of a list's column titles ([`Ui::table`]), as wide as its panel.
    Header,
    /// A line between two groups, a point tall: between a menu's groups of items, a card's rows
    /// ([`CardRows::Hairline`](crate::style::CardRows::Hairline)), a theme's editor's ([`BackdropData::beside`]), and
    /// where a sheet's body or a popover scrolls under what stays ([`Ui::rule`]). The `Ui`'s ground tells it from the
    /// others.
    Rule,
    /// A heading among a theme's editor's rows, a section's or a group's: its whole line, in either half a look's own.
    Heading,
    /// An edge that cuts what scrolls in a dialog, a sheet or a popover ([`Ui::scroll_ends`]), while there's more past it:
    /// its `top` or its foot. As wide as the rows, over them, and a few points into the box from the cut. Only in a style
    /// that [cuts what scrolls](Backdrop::cuts_scroll).
    Cut {
        top: bool,
    },
    /// The thumb of a scroll bar ([`Ui::scroll_bar`]), in a look that draws its own ([`Backdrop::scroll_thumb`]), at the
    /// size it's to be. It lies under what scrolls, and takes no pointer: the bar, unseen, does.
    ScrollThumb,
    /// Something over the window's page ([`Ui::floats`]).
    Float(Float),
    /// The command palette's search row, in its [`Float::Palette`]: the field, on [`Ground::Slip`](super::Ground::Slip).
    Search,
}

/// Which of the app's windows it is: its main one, or the one its settings are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPlace {
    Main,
    Settings,
}

/// Where a panel lies: over the divider, or on its own; under it, where it comes and goes; or at the window's
/// foot, out to its sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPlace {
    Above,
    Below,
    Foot,
}

/// What a style draws a background from.
pub struct BackdropData<'a> {
    /// The element's key, a row's its card's and its place there: the key of its local state
    /// ([`Ui::local`]) too.
    pub key: &'a str,
    pub backing: Backing,
    /// What's in it draws past its edges ([`Ui::panel`]), so the slot must not clip it.
    pub bleeds: bool,
    /// How far gone a [`Backing::Float`] is, where its style has an exit ([`Backdrop::exit`]): 0 while it's
    /// open, up to 1. Any other background never leaves.
    pub gone: Amount,
    /// How wide a [`Backing::Float`] is at most, where that's known before it's laid out.
    pub width: Option<f32>,
    /// Of a [`Backing::Rule`] or a [`Backing::Card`] across a theme's editor's two halves ([`Ui::halves_card`]): the other
    /// half's look. Each look draws its own half of a line; a card is there only where the two are one.
    pub beside: Option<&'a Ui>,
}

/// Draws a background behind and around an element, which holds its content already: it never moves or
/// resizes it, but for a [`Backing::Float`] and a [`Backing::Search`], which it may turn, scale, shift and fade with their content, and a
/// [`Backing::Rule`], which it may turn; and what it
/// draws past the element's edges takes no pointer. It may draw over the content
/// at an edge that cuts it (a panel's foot, over its rows), taking no pointer there either. The `Ui` is
/// that of the ground the element makes. An element's background is drawn after those of all that's in it, a window's
/// after every other on its page, so it may go by what they left in the window's local state ([`Ui::local`]).
pub type DrawBackdrop = Rc<dyn Fn(&Ui, &BackdropData, El) -> El>;

/// A style's backdrop block.
#[derive(Clone)]
pub struct Backdrop {
    pub draw: DrawBackdrop,
    /// How many seconds a [`Backing::Float`] is drawn for as it leaves ([`Ui::with_exit`]); `None` leaves by
    /// Rune's fade.
    pub exit: Option<f32>,
    /// It draws the tooltips of `.help` too, each a [`Float::Tip`]; else Rune draws those ([`Ui::help_look`]).
    pub draws_tips: bool,
    /// The color of the table's own hairlines, under a list's column titles and between them: clear where the
    /// style's [`Backing::Header`] does without. Where a list has room past its edges, they run on into it.
    pub table_lines: Color,
    /// What scrolls in a dialog, a sheet, a popover or a menu is cut hard at its edges, each a [`Backing::Cut`]; else a list
    /// fades out there, and a sheet's body and a popover's head have a hairline under them.
    pub cuts_scroll: bool,
    /// The kit's scroll bars have this look's thumb ([`Backing::ScrollThumb`]), this wide; else they're rune-kit's.
    pub scroll_thumb: Option<f32>,
}

impl Ui {
    /// `el`, keyed `key`, on the background the look draws for it.
    pub(super) fn backdrop(&self, key: &str, backing: Backing, bleeds: bool, el: El) -> El {
        self.drawn(BackdropData { key, backing, bleeds, gone: Amount::default(), width: None, beside: None }, el)
    }

    /// A line across, `key`ed, as the look draws one ([`Backing::Rule`]), `beside` another look's half of it.
    pub(super) fn line(&self, key: &str, beside: Option<&Ui>) -> El {
        let line = rune::el().key(key.to_owned()).w_full().h(1.0).a11y_hidden();
        self.drawn(BackdropData { key, backing: Backing::Rule, bleeds: false, gone: Amount::default(), width: None, beside }, line)
    }

    pub(super) fn drawn(&self, data: BackdropData, el: El) -> El {
        super::heard::round(el, |el| (self.blocks.backdrop.draw)(self, &data, el))
    }

    /// The look's line where what scrolls ends: under a popover's top row, or over a sheet's buttons. `None` in a look
    /// that cuts what scrolls, whose line is there only once something is scrolled away under it ([`Ui::scroll_ends`]).
    pub fn rule(&self, key: &str) -> Option<El> {
        (!self.blocks.backdrop.cuts_scroll).then(|| self.line(key, None))
    }

    /// [`Self::backdrop`] of what's `gone` this far, and at most this `width`.
    pub(super) fn backdrop_leaving(&self, key: &str, backing: Backing, el: El, (gone, width): (Amount, Option<f32>)) -> El {
        self.drawn(BackdropData { key, backing, bleeds: false, gone, width, beside: None }, el)
    }
}

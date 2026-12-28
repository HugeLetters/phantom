//! The Backdrop: what a style draws as the background of a window, a panel, the status bar, a card, a
//! settings row, a menu's separator and what floats over a window ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 1). The kit lays the element out and
//! hands it to the look's slot, which draws behind and around it.

use std::rc::Rc;

use rune::El;
use rune_kit::popover;

use super::Ui;
use super::float::Float;

/// What a background is drawn for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backing {
    Window(WindowPlace),
    /// The list or the details pane ([`Ui::panel`]).
    Panel(PanelPlace),
    /// A card of rows ([`Ui::card`]).
    Card,
    /// One of a card's rows, inside its card.
    Row,
    /// One of the rows under a card's head row ([`Ui::headed_card`]), and whether it's the first of them and the last.
    /// The head is a [`Backing::Row`].
    UnderHead {
        first: bool,
        last: bool,
    },
    /// The main window's status bar ([`Ui::status_panel`]), out to the window's sides and foot.
    StatusBar,
    /// The line of a list's column titles ([`Ui::table`]), as wide as its panel.
    Header,
    /// The line between two groups of a menu's items, a point tall and as wide as the style's
    /// [`Spacing::menu_rule`](crate::style::Spacing::menu_rule) leaves it.
    Rule,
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

/// Which of the main window's two panes a panel is. The details lie under the list, the divider between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPlace {
    List,
    Details,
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
    pub gone: f32,
    /// How wide a [`Backing::Float`] is at most, where that's known before it's laid out.
    pub width: Option<f32>,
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
    /// A list's column titles have the table's own hairlines, under them and between them. Not in a style whose
    /// [`Backing::Header`] does without. Where a list has room past its edges, they run on into it.
    pub header_lines: bool,
}

impl Backdrop {
    /// Phantom's.
    pub fn phantom() -> Backdrop {
        Backdrop { draw: Rc::new(phantom), exit: None, draws_tips: false, header_lines: true }
    }
}

impl Ui {
    /// `el`, keyed `key`, on the background the look draws for it.
    pub(super) fn backdrop(&self, key: &str, backing: Backing, bleeds: bool, el: El) -> El {
        (self.blocks.backdrop.draw)(self, &BackdropData { key, backing, bleeds, gone: 0.0, width: None }, el)
    }

    /// [`Self::backdrop`] of what's `gone` this far, and at most this `width`.
    pub(super) fn backdrop_leaving(&self, key: &str, backing: Backing, el: El, (gone, width): (f32, Option<f32>)) -> El {
        (self.blocks.backdrop.draw)(self, &BackdropData { key, backing, bleeds: false, gone, width }, el)
    }
}

/// Phantom's: plain fills, a panel's and a card's rounded, nothing for a row, the status bar or a list's header,
/// a hairline between a menu's groups, and a raised surface for what floats.
pub fn phantom(ui: &Ui, d: &BackdropData, el: El) -> El {
    let c = &ui.k.c;
    match d.backing {
        Backing::Window(WindowPlace::Main) => el.fill(c.page),
        Backing::Window(WindowPlace::Settings) => el.fill(c.layer_01),
        Backing::Panel(_) | Backing::Card => {
            let el = el.radius(ui.k.radius.md).fill(c.bg_base);
            let el = if d.bleeds { el } else { el.clip_rounded(ui.k.radius.md) };
            if d.backing == Backing::Card { el.border(1.0, ui.colors.border_on_page) } else { el }
        }
        Backing::Row | Backing::UnderHead { .. } | Backing::StatusBar | Backing::Header => el,
        Backing::Rule => el.fill(c.border_muted),
        Backing::Search => {
            // In the last point of the row's height, under the field.
            let rule = rune::el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0);
            el.child(rule.fill(c.border_muted).a11y_hidden())
        }
        Backing::Float(Float::Popover { tail: Some(at) }) => {
            let (fill, edge) = (ui.colors.raised_fill, ui.colors.raised_edge);
            let el = el.child(tail(at, ui.spacing.tail, fill, edge));
            ui.k.elevate(el.radius(ui.k.radius.lg).fill(fill).border(1.0, edge), &ui.k.elevation.overlay)
        }
        Backing::Float(Float::Menu { .. }) => ui.k.elevate(el.radius(ui.k.radius.md).fill(c.layer_01), &ui.k.elevation.floating),
        Backing::Float(Float::Palette) => {
            let el = el.radius(ui.k.radius.lg).fill(c.layer_01).border(1.0, ui.colors.border_on_page).token_motion(ui.k.motion.overlay);
            ui.k.shadow_layers(&ui.k.elevation.overlay).fold(el, |el, shadow| el.box_shadow(shadow))
        }
        Backing::Float(Float::Popover { tail: None } | Float::Tip) => {
            popover::raised(&ui.k, el, ui.k.radius.md).border(1.0, ui.colors.border_on_page)
        }
    }
}

/// The tail under a popover, `depth` long, which starts `at` in from its left edge: a turned square in its fill and border, clipped to its lower half,
/// which covers the panel's own border where they meet.
fn tail(at: f32, depth: f32, fill: rune::Color, border: rune::Color) -> El {
    let side = depth * std::f32::consts::SQRT_2;
    let square = rune::el()
        .size(side, side)
        .fill(fill)
        .border(1.0, border)
        .rotate(std::f32::consts::FRAC_PI_4)
        .absolute(depth - side / 2.0, -side / 2.0);
    rune::el()
        .key("notice-tail")
        .size(2.0 * depth, depth + 1.0)
        .pin(Some(at), None, None, Some(-depth - 1.0))
        .clip_rounded(0.0)
        .child(square)
}

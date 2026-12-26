//! The Backdrop: what a style draws as the background of a window, a panel, the status bar, a card and a
//! settings row ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 1). The kit lays the element out and
//! hands it to the look's slot, which draws behind and around it.

use std::rc::Rc;

use rune::El;

use super::Ui;

/// What a background is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backing {
    Window(WindowPlace),
    /// The list or the details pane ([`Ui::panel`]).
    Panel(PanelPlace),
    /// A card of rows ([`Ui::card`]).
    Card,
    /// One of a card's rows, inside its card.
    Row,
    /// The main window's status bar ([`Ui::status_panel`]), out to the window's sides and foot.
    StatusBar,
    /// The line of a list's column titles ([`Ui::table`]), as wide as its panel.
    Header,
}

/// Which window it is, for Phantom's own slot alone, whose windows differ in color. Every other style
/// ignores it.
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
}

/// Draws a background behind and around an element, which holds its content already: it never moves or
/// resizes it, and what it draws past the element's edges takes no pointer. It may draw over the content
/// at an edge that cuts it (a panel's foot, over its rows), taking no pointer there either. The `Ui` is
/// that of the ground the element makes.
pub type Backdrop = Rc<dyn Fn(&Ui, &BackdropData, El) -> El>;

impl Ui {
    /// `el`, keyed `key`, on the background the look draws for it.
    pub(super) fn backdrop(&self, key: &str, backing: Backing, bleeds: bool, el: El) -> El {
        (self.blocks.backdrop)(self, &BackdropData { key, backing, bleeds }, el)
    }
}

/// Phantom's: plain fills, a panel's and a card's rounded, and nothing for a row, the status bar or a list's header.
pub(super) fn phantom(ui: &Ui, d: &BackdropData, el: El) -> El {
    let c = &ui.k.c;
    match d.backing {
        Backing::Window(WindowPlace::Main) => el.fill(c.page),
        Backing::Window(WindowPlace::Settings) => el.fill(c.layer_01),
        Backing::Panel(_) | Backing::Card => {
            let el = el.radius(ui.k.radius.md).fill(c.bg_base);
            let el = if d.bleeds { el } else { el.clip_rounded(ui.k.radius.md) };
            if d.backing == Backing::Card { el.border(1.0, ui.colors.border_on_page) } else { el }
        }
        Backing::Row | Backing::StatusBar | Backing::Header => el,
    }
}

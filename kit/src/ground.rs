//! Grounds: what a part sits on ([design/ui-kit.md](../../design/ui-kit.md) §2). A [`Ui`] carries the
//! one it draws on, and whatever makes a new one (a dialog, a popover, a chosen row) hands what's in it a
//! `Ui` of its own ([`Ui::on`]). No part takes its ground as an argument, and a style that draws otherwise
//! on one asks [`Ui::ground`], never what color is under it.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{Color, El};
use rune_kit::Kit;

use super::Ui;
use super::highlight::HighlightFlags;
use crate::style::Colors;

/// What a part sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    /// The window itself: its toolbar, a heading over Settings' cards.
    #[default]
    Main,
    /// A panel on the window ([`Ui::panel`]) or a card's rows
    /// ([`Ui::card`]): the list, the details pane, Settings' rows, a half of a theme's editor.
    Panel,
    /// A dialog or a sheet.
    Secondary,
    /// A popover, a menu, the command palette.
    Raised,
    /// A tooltip, or a note that says why something isn't allowed: a look may cut it from another paper
    /// than what's `Raised`. The command palette's search row too.
    Slip,
    /// A chosen row, or a list's chosen item, on any of the others.
    Chosen,
}

/// The colors and fonts of what's on one ground.
#[derive(Clone)]
pub struct Tokens {
    pub kit: Kit,
    pub colors: Colors,
}

impl Tokens {
    /// rune-kit's neutral kit, light or dark, and the colors that follow from it: what a style that draws
    /// everything itself starts from, to put its own over.
    pub fn neutral(dark: bool) -> Tokens {
        let kit = Kit::neutral(dark);
        Tokens { colors: Colors::of(&kit), kit }
    }
}

/// What a look draws with on each ground but [`Ground::Main`], whose tokens are the look's own.
#[derive(Clone)]
pub struct Grounds {
    /// `None`: as on the window. So are `secondary`, `raised` and `slip`.
    pub panel: Option<Tokens>,
    pub secondary: Option<Tokens>,
    pub raised: Option<Tokens>,
    pub slip: Option<Tokens>,
    /// The window's foot, a panel of its own ([`PanelPlace::Foot`](super::PanelPlace)): `None`, as on any panel.
    pub foot: Option<Tokens>,
    /// The ink of every text and icon on a chosen row, for a look whose highlight its own inks don't read on. The `Ui` says
    /// what ground its list is on ([`Ui::ground`]) and what the row is doing ([`Ui::within`]). `None` keeps each its own.
    pub chosen: ChosenInk,
}

/// The ink of what's on a chosen row, if it's not each its own ([`Grounds::chosen`]).
pub type ChosenInk = Rc<dyn Fn(&Ui) -> Option<Color>>;

impl Default for Grounds {
    fn default() -> Self {
        Self { panel: None, secondary: None, raised: None, slip: None, foot: None, chosen: Rc::new(|_| None) }
    }
}

impl Ui {
    /// What this `Ui` draws on.
    pub fn ground(&self) -> Ground {
        self.ground
    }

    /// This `Ui` for what sits on `ground`: the look's tokens there, and nothing else changed. The kit's
    /// surfaces and highlights hand their content one, a table's rows their cells ([`Ui::rows`]). A screen calls it only to
    /// say what a part it builds elsewhere really sits on, never to pick a look.
    pub fn on(&self, ground: Ground) -> Cow<'_, Ui> {
        if ground == self.ground {
            return Cow::Borrowed(self);
        }
        let (main, looks) = &*self.grounds;
        // On a chosen row it's still in its Highlight; any other ground is a part of its own, in none.
        let within = if ground == Ground::Chosen { self.within } else { HighlightFlags::default() };
        let mut ui = Ui { ground, within, ..self.clone() };
        let tokens = match ground {
            Ground::Main => main,
            Ground::Panel => looks.panel.as_ref().unwrap_or(main),
            Ground::Secondary => looks.secondary.as_ref().unwrap_or(main),
            Ground::Raised => looks.raised.as_ref().unwrap_or(main),
            Ground::Slip => looks.slip.as_ref().unwrap_or(main),
            Ground::Chosen => {
                if let Some(ink) = (looks.chosen)(self) {
                    inked(&mut ui.k, ink);
                    ui.colors.menu_marks = None;
                }
                return Cow::Owned(ui);
            }
        };
        (ui.k, ui.colors) = (tokens.kit.clone(), tokens.colors.clone());
        Cow::Owned(ui)
    }

    /// This `Ui` for the panel at the window's foot ([`Grounds::foot`]).
    pub(super) fn at_foot(&self) -> Ui {
        let mut ui = self.on(Ground::Panel).into_owned();
        if let Some(foot) = &self.grounds.1.foot {
            (ui.k, ui.colors) = (foot.kit.clone(), foot.colors.clone());
        }
        ui
    }

    /// This `Ui` for what's in a row that's `off` (a file that isn't downloaded). It's beside the ground, as
    /// a row can be both chosen and off. Phantom's own parts don't read it: only the row's word is grey there.
    pub fn off(&self, off: bool) -> Cow<'_, Ui> {
        if off == self.off { Cow::Borrowed(self) } else { Cow::Owned(Ui { off, ..self.clone() }) }
    }

    /// What the Highlight this `Ui` draws in is doing: a row, an item, a tab, a segment. All `false` outside one.
    pub fn within(&self) -> HighlightFlags {
        self.within
    }

    /// Whether what this `Ui` draws is off.
    pub fn is_off(&self) -> bool {
        self.off
    }

    /// Floats what `draw` pushes to `layer`, the window's overlays: everything over a window's page goes
    /// there through here, and is drawn with the `Ui` of the ground it makes.
    pub(super) fn float<R>(&self, ground: Ground, layer: &mut Vec<El>, draw: impl FnOnce(&Ui, &mut Vec<El>) -> R) -> R {
        let from = layer.len();
        let drawn = draw(&self.on(ground), layer);
        let floated: Vec<El> = layer.drain(from..).map(|el| marked(el, ground)).collect();
        layer.extend(floated);
        drawn
    }
}

/// Every text and icon `kit` colors, in `ink`.
pub fn inked(kit: &mut Kit, ink: Color) {
    let c = &mut kit.c;
    for each in [&mut c.text_strong, &mut c.text_base, &mut c.text_weak, &mut c.text_muted, &mut c.text_faint, &mut c.icon_base] {
        *each = ink;
    }
    for tone in [&mut c.success, &mut c.warning, &mut c.danger] {
        tone.icon = ink;
        tone.fg = ink;
    }
}

#[cfg(feature = "harness")]
impl Ground {
    /// What marks an element as this ground.
    pub fn mark(self) -> &'static str {
        match self {
            Ground::Main => "on Main",
            Ground::Panel => "on Panel",
            Ground::Secondary => "on Secondary",
            Ground::Raised => "on Raised",
            Ground::Slip => "on Slip",
            Ground::Chosen => "on Chosen",
        }
    }
}

/// `el`, as `ground` to what's in it, for a part that has a ground of its own inside: what the tests hold its parts to
/// (`tests::grounds`).
#[cfg(feature = "harness")]
pub fn marked(el: El, ground: Ground) -> El {
    el.trace_name(ground.mark())
}

#[cfg(not(feature = "harness"))]
pub fn marked(el: El, _: Ground) -> El {
    el
}

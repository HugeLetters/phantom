//! Phantom's building blocks: every screen draws with these, never with rune-kit or raw styling,
//! so a style can override them one at a time ([ADR 0004]). Every color, font, radius and
//! timing a block uses is a token of the look (a rune-kit [`Kit`]); the blocks a style can draw
//! itself are in [`blocks`].
//!
//! [`Ui`] carries one resolved look (`crate::style`). Blocks return Rune elements, which screens
//! lay out (grow, gaps, keys) and give behaviour (handlers, help).
//!
//! [ADR 0004]: ../../../docs/adr/0004-styles-override-building-blocks.md

pub mod blocks;
mod button;
mod color_picker;
mod dialog;
mod empty;
mod exit;
mod file_lines;
pub mod highlight;
mod icon;
pub mod layer;
mod local;
mod menu;
mod notice;
mod palette;
mod path;
mod popover;
mod progress;
mod scroll_fade;
mod sentence;
mod sheet;
mod status;
pub mod surface;
mod table;
pub mod tabs;
mod text;
mod text_field;
mod toggle;
pub mod wiring;

use rune::{El, col, el, row};
use rune_kit::Kit;

use crate::style::{Colors, Motion, Spacing};

pub use blocks::{BlockOverrides, Blocks};
#[cfg(test)]
pub use blocks::{ProgressBar, StatusDot};
pub use button::{ButtonData, Emphasis, Size};
pub use color_picker::{FIELD_HEIGHT, Pick, PopupParts};
pub use dialog::{Asks, DialogButtons};
pub use file_lines::FileLine;
#[cfg(test)]
pub use highlight::{HighlightAttach, HighlightFlags};
pub use highlight::{HighlightData, HighlightWiring, On, Place, Shape};
pub use icon::Icon;
pub use local::{Locals, Spring};
#[cfg(test)]
pub use menu::off_key;
pub use menu::{At, Entry};
pub use notice::NOTICES_REST;
pub use palette::PaletteRow;
#[cfg(test)]
pub(crate) use path::shown;
pub use progress::{Bar, ProgressData, percent};
pub use scroll_fade::fading;
pub use sentence::note_words;
#[cfg(test)]
pub use sheet::CHIP_REACH;
pub use sheet::{Fit, HEADER, HalfChip, Halves, IMAGES, titlebar};
#[cfg(test)]
pub(crate) use sheet::{NAME_LH, ROW_PAD, ROW_PIC};
pub use status::Tone;
pub use surface::{Level, Room, ScrimData, Surface, SurfaceData, SurfaceParts, SurfacePlace, SurfaceTokens, SurfaceWiring};
pub use table::{Table, TableColumn};
pub use tabs::BandSide;
pub use tabs::{Tab, TabsData, TabsPlace, TabsWiring};
pub use text::{shorten_middle, shorten_path};
#[cfg(test)]
pub(crate) use text_field::{BUILT as FIELDS_BUILT, FieldFlags};
pub use text_field::{Editor, FieldData};
pub use toggle::{ToggleData, ToggleKind};
pub use wiring::{ButtonWiring, FieldWiring, ToggleWiring};

#[derive(Clone)]
pub struct Ui {
    /// The look's tokens: palette, type, radii, elevation, motion, glyphs.
    k: Kit,
    /// The colors the look sets that `k` has no field for.
    colors: Colors,
    /// The room between and around things, and the fixed heights, as the look sets them.
    spacing: Spacing,
    blocks: Blocks,
    motion: Motion,
    /// The local state of the window it draws in ([`Ui::in_window`]); the look's own until then.
    locals: Locals,
}

/// How round the App icon's picture is, as a share of its side: the icon's own squircle, the same
/// whatever Corners says (the shipped picture and any added image are drawn that shape).
const ICON_SQUIRCLE: f32 = 0.22;

/// The corner radius of an App icon's picture `side` wide.
pub fn icon_radius(side: f32) -> f32 {
    side * ICON_SQUIRCLE
}

impl Ui {
    /// This `Ui` for what sits on a highlight, `chosen` or not: on a chosen one, every text and
    /// icon ink and the page's color are the look's [`Colors::on_chosen`] where it sets them (Phantom
    /// Thieves' paper on its red band), so a row's name, figures and status read on it, and a block
    /// there knows what it's drawn on; else this one as it is.
    pub fn on_chosen(&self, chosen: bool) -> std::borrow::Cow<'_, Ui> {
        let Some((ink, ground)) = self.colors.on_chosen.filter(|_| chosen) else { return std::borrow::Cow::Borrowed(self) };
        let mut ui = self.clone();
        let c = &mut ui.k.c;
        c.page = ground;
        for each in [&mut c.text_strong, &mut c.text_base, &mut c.text_weak, &mut c.text_muted, &mut c.text_faint, &mut c.icon_base] {
            *each = ink;
        }
        for tone in [&mut c.success, &mut c.warning, &mut c.danger] {
            tone.icon = ink;
            tone.fg = ink;
        }
        std::borrow::Cow::Owned(ui)
    }

    /// The look of `tokens` and `blocks`, as a style resolved them, moving as `motion` says.
    pub fn new(tokens: Kit, colors: Colors, spacing: Spacing, blocks: Blocks, motion: Motion) -> Self {
        Self { k: tokens, colors, spacing, blocks, motion, locals: Locals::default() }
    }

    /// The look's spacing, which screens lay out with.
    pub fn spacing(&self) -> &Spacing {
        &self.spacing
    }

    /// Tells Rune, once a view, whether this look's window reduces motion
    /// (`ui.motion(cx)`): Follow leaves Rune's reading of the Mac's Reduce Motion alone. Blocks
    /// read it back ([`Ui::reduced_motion`]).
    pub fn motion<S>(&self, cx: &mut rune::Cx<S>) {
        if self.motion != Motion::Follow {
            cx.reduced_motion(self.motion.reduced(cx.system_reduced_motion()));
        }
        self.locals.set_reduced(cx.is_reduced_motion());
    }

    #[cfg(test)]
    pub fn blocks(&self) -> &Blocks {
        &self.blocks
    }

    /// A quiet tile's fill in a sheet (what a row of the App icon's list is filled with).
    #[cfg(test)]
    pub fn tile_fill(&self) -> rune::Color {
        self.colors.tile_fill
    }

    /// The look's tokens, as a block of another look's reads them (a theme's editor draws
    /// each half's column on its own card color).
    pub fn tokens(&self) -> &Kit {
        &self.k
    }

    /// Phantom with the Tone that matches `dark`, as a fresh install shows it: for tests that
    /// draw a block alone.
    #[cfg(test)]
    pub fn phantom(dark: bool) -> Self {
        crate::style::phantom::look(dark).ui
    }

    /// The window's background, holding everything else, edge to edge: the content runs under a
    /// transparent titlebar, whose band the screen fills itself (the toolbar, #33).
    pub fn page(&self) -> El {
        col().w_full().h_full().fill(self.k.c.page)
    }

    /// The divider between two parts of a page that a drag moves (the list and the details pane):
    /// a grip in its middle.
    pub fn divider(&self, height: f32) -> El {
        row().w_full().h(height).center().cursor(rune::Cursor::ResizeRow).child(el().w(36.0).h(4.0).radius(2.0).fill(self.k.c.border_weak))
    }

    /// A raised, rounded area for the main content.
    pub fn panel(&self) -> El {
        self.panel_unclipped().clip_rounded(self.k.radius.md)
    }

    /// A [`panel`](Self::panel) that lets what's in it draw past its edges.
    pub fn panel_unclipped(&self) -> El {
        col().radius(self.k.radius.md).fill(self.k.c.bg_base)
    }

    /// `list`, a column of rows that clips them (a scroll viewport) and is as wide as its parent,
    /// its rows `pad` points in from its sides. Where the look leaves room past a list's edges
    /// ([`crate::style::Spacing::list_bleed`]), it reaches that far past its parent each side, its
    /// rows padded as far in, so they stay where they were and nothing it clips cuts what a
    /// highlight draws past them ([`HighlightData::room`]). The room is outside the rows: the
    /// pointer over it is on none.
    pub fn list_room(&self, list: El, pad: f32) -> El {
        let bleed = self.spacing.list_bleed;
        if bleed > 0.0 { list.self_stretch().mx(-bleed).px(pad + bleed) } else { list.w_full() }
    }

    /// The window's root, around the page: where Rune routes window-level pastes and drops,
    /// and where `overlays` (see [`Ui::note`]) and tooltips draw, in the order [`layer`] puts them in.
    pub fn root(&self, page: El, overlays: Vec<El>) -> El {
        let nowhere = el()
            .key(NOWHERE)
            .absolute(0.0, 0.0)
            .size(1.0, 1.0)
            .focusable(true)
            .tab_index(-1)
            .focus_ring(0.0, 0.0, rune::Color::TRANSPARENT)
            .a11y_hidden()
            .on_focus_change_any(|focused, tx| {
                if focused {
                    tx.blur();
                }
            });
        rune_kit::root(page, std::iter::once(nowhere).chain(self.floating(overlays)).collect::<Vec<_>>())
    }

    /// A marker for an element whose leaving takes the focus in it nowhere: drawn beside it, going
    /// when it goes. Rune would hand the focus to a neighbour, and the next key (⌘⌫, Return) would
    /// act there: on the files, when a notice was dismissed.
    pub fn focus_goes_nowhere(&self) -> El {
        el().key("focus-goes-nowhere").absolute(0.0, 0.0).w(0.0).h(0.0).focus_return(NOWHERE)
    }
}

/// The element that gives up the focus it's handed ([`Ui::focus_goes_nowhere`]).
const NOWHERE: &str = "nowhere";

/// A kit button with its focus ring 2.5 points out, as Phantom's is (the kit's is 2).
fn ringed(button: El, k: &Kit) -> El {
    button.focus_ring(2.0, 2.5, k.c.border_focus)
}

/// A control Tab reaches with Full Keyboard Access off, as macOS has it by default, which takes
/// Tab to text fields, lists and controls that own their keys only: it owns its keys, but takes
/// none, so Space still presses it and Return the default button.
fn tab_stop(control: El) -> El {
    control.on_key_any(|_, _| false)
}

/// [`keyed`], for a screen that builds a kit component itself (the band's main menu button).
pub fn keyed_el(key: impl Into<String>, e: El) -> El {
    keyed(key, e)
}

/// Gives a kit component a key, for tests, scripts and anchoring menus.
fn keyed(key: impl Into<String>, e: El) -> El {
    el().key(key).child(e)
}

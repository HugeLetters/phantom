//! How what scrolls in a dialog, a sheet, a popover or a menu ends: fading softly, or cut hard under a line of the look's.

use rune::{El, Live, ScrollPos, col, el};

use super::{Backing, Ui};
use crate::style::Sides;

/// How far a scrolling box's edges fade while there's more under them, and how far from either edge a row scrolled into
/// view stops.
const FADE: f32 = 16.0;
/// How far into the box from an edge a look may draw where it's cut ([`Backing::Cut`]).
const CUT: f32 = 8.0;
/// How much has to be hidden past a cut edge for it to be drawn: less is only the room round the rows, and a line there would
/// lie on the rim of a row that's whole.
const HIDDEN: f32 = 7.0;

/// `scroll`, a scroll viewport, with its top edge fading while there's more above and its bottom
/// edge while there's more below, nothing while all of it shows; a row scrolled into view stops
/// clear of the fade.
fn fading(scroll: El) -> El {
    scroll.scroll_edge_fade(FADE).scroll_margin(FADE)
}

/// The opacity of the lines at a cut viewport's top and foot, which follows what it hides past them.
struct Lines([Live<f32>; 2]);

impl Default for Lines {
    fn default() -> Lines {
        Lines([Live::new(0.0), Live::new(0.0)])
    }
}

impl Ui {
    /// `scroll`, a scroll viewport whose own edge something else already draws (a menu's rim): it fades there, or in a look
    /// that cuts what scrolls ([`Backdrop::cuts_scroll`](super::Backdrop::cuts_scroll)), it's cut and no more.
    pub(super) fn ends_bare(&self, scroll: El) -> El {
        if self.blocks.backdrop.cuts_scroll { scroll.scroll_margin(FADE) } else { fading(scroll) }
    }

    /// `scroll`, a whole scroll viewport, as the look ends one: fading, or cut hard, each edge drawn as [`Backing::Cut`]
    /// while there's more past it. Used by the folder browser, a clash's paths and files and the notices' list, so they
    /// hint alike, and by a sheet's body where it's cut. `key`: its own in the window. `inside`: how far in from the
    /// sides of the viewport's place the rows are, and its top and foot (less than 0 where it reaches past them).
    pub fn scroll_ends(&self, key: &str, scroll: El, inside: Sides) -> El {
        if !self.blocks.backdrop.cuts_scroll {
            return fading(scroll);
        }
        // Each edge is always there, shown by its opacity: the view isn't rebuilt as an edge comes or goes.
        let shown = self.local::<Lines>(&format!("{key}\u{0}ends")).borrow().0.clone();
        let watch = shown.clone();
        let scroll = scroll.scroll_margin(FADE).chain_scroll_offset(move |at: ScrollPos| {
            let more = [at.offset[1], at.max[1] - at.offset[1]].map(|more| more >= HIDDEN);
            for (shown, more) in watch.iter().zip(more) {
                shown.set(f32::from(u8::from(more)));
            }
        });
        let edges = [true, false].into_iter().zip(shown).map(|(top, shown)| {
            let name = if top { "cut-top" } else { "cut-foot" };
            let edge = self.backdrop(&format!("{key}-{name}"), Backing::Cut { top }, false, el().key(name).h(CUT)).live_opacity(&shown);
            let edge = if top {
                edge.pin(Some(inside.left), Some(inside.top), Some(inside.right), None)
            } else {
                edge.pin(Some(inside.left), None, Some(inside.right), Some(inside.bottom))
            };
            edge.instant_changes().inert().a11y_hidden()
        });
        col().key(format!("{key}-ends")).w_full().shrink().min_h(0.0).instant_changes().child(scroll).children(edges.collect::<Vec<_>>())
    }
}

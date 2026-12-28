//! How what scrolls in a dialog, a sheet, a popover or a menu ends: fading softly, or cut hard under a line of the look's.

use std::cell::Cell;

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

/// What a scroll viewport hides past its top and past its foot.
struct Hidden {
    /// Whether it's enough for a line there; `None` before its first layout.
    known: Cell<Option<[bool; 2]>>,
    /// The lines' opacity in the frame of that layout, whose view was built before it. Only for that frame: Rune's GPU
    /// renderer has painted a sheet's element whose live opacity rests at 0.
    first: [Live<f32>; 2],
}

impl Default for Hidden {
    fn default() -> Hidden {
        Hidden { known: Cell::new(None), first: [Live::new(0.0), Live::new(0.0)] }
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
        // The view is built once each time an edge comes or goes, and not otherwise as it scrolls.
        let hidden = self.local::<Hidden>(&format!("{key}\u{0}ends"));
        let (seen, locals) = (hidden.clone(), self.locals.clone());
        let scroll = scroll.scroll_margin(FADE).chain_scroll_offset(move |at: ScrollPos| {
            let now = [at.offset[1], at.max[1] - at.offset[1]].map(|more| more >= HIDDEN);
            let seen = seen.borrow();
            if seen.known.replace(Some(now)) != Some(now) {
                for (first, more) in seen.first.iter().zip(now) {
                    first.set(f32::from(u8::from(more)));
                }
                locals.keep_drawing();
            }
        });
        let (known, [over, under]) = (hidden.borrow().known.get(), hidden.borrow().first.clone());
        let edges = [(true, over), (false, under)].into_iter().enumerate().filter(|(i, _)| known.is_none_or(|known| known[*i]));
        let edges = edges.map(|(_, (top, first))| {
            let name = if top { "cut-top" } else { "cut-foot" };
            let edge = self.backdrop(&format!("{key}-{name}"), Backing::Cut { top }, false, el().key(name).h(CUT));
            let edge = if known.is_none() { edge.live_opacity(&first) } else { edge };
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

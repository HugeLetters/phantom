//! The scroll bar of what scrolls in a box: rune-kit's, or in a look that draws the thumb itself
//! ([`Backdrop::scroll_thumb`](crate::Backdrop::scroll_thumb)), that thumb inside the box's right side, under what
//! scrolls, so a lit row covers it. Either way Rune
//! scrolls, takes the drag and the track's paging, and sizes and places the thumb. A menu taller than its window has one.

use std::cell::Cell;

use rune::{Color, El, Live, ScrollPos, col, el};
use rune_kit::{ScrollBar, ScrollBarStyle, scroll_bar};

use super::Ui;
use super::backdrop::Backing;

/// The look's thumb: in from the box's right side, and its track's room at the top and foot, clear of a rim, an uneven
/// edge and a cut corner.
const EDGE: f32 = 3.0;
const INSET: f32 = 6.0;
/// The thumb's least length on the track, [`EDGE`] of it clear at each end.
const LEAST: f32 = 30.0;
/// How wide the strip that takes the pointer is, as wide as rune-kit's own bar's.
const REACH: f32 = 14.0;

/// Where the look's thumb is in the window's local state.
struct Thumb {
    /// Its left, top and length; `None` while all fits.
    at: Cell<Option<[f32; 3]>>,
    /// How far down its track it is.
    down: Live<[f32; 2]>,
}

impl Default for Thumb {
    fn default() -> Thumb {
        Thumb { at: Cell::new(None), down: Live::new([0.0; 2]) }
    }
}

impl Ui {
    /// `viewport`, which scrolls up and down, in a column keyed `area` with its scroll bar. The viewport may reach
    /// `past` the column on each side. The bar is shown while there's more than fits.
    ///
    /// In a look that draws the thumb, what scrolls leaves [`Ui::scroll_bar_room`] at its right side for it.
    pub fn scroll_bar(&self, area: &str, past: f32, viewport: El) -> El {
        let Some(width) = self.blocks.backdrop.scroll_thumb else { return scroll_bar(&self.k, area, "scroll", viewport) };
        let thumb = self.local::<Thumb>(area);
        let (seen, locals) = (thumb.clone(), self.locals.clone());
        let viewport = viewport.key("scroll").chain_scroll_offset(move |at: ScrollPos| {
            let thumb = seen.borrow();
            let ([w, h], max) = (at.viewport, at.max[1]);
            let track = h - 2.0 * INSET;
            let len = (track * h / (h + max)).max(LEAST).min(track);
            thumb.down.set([0.0, (track - len) * (at.offset[1] / max.max(1.0)).clamp(0.0, 1.0)]);
            let left = w - 2.0 * past - EDGE - width;
            let now = (max >= 1.0).then_some([left, INSET + EDGE, len - 2.0 * EDGE]);
            // The view is built again only as the thumb comes, goes or changes size, never as it scrolls.
            if thumb.at.replace(now) != now {
                locals.keep_drawing();
            }
        });
        // Rune's bar, in nothing: it lies over what scrolls and takes the pointer where the look's thumb shows.
        let unseen = ScrollBarStyle::from_kit(&self.k)
            .thumb(Color::TRANSPARENT)
            .thumb_hover(Color::TRANSPARENT)
            .webkit_parts(REACH, EDGE, INSET)
            .min_thumb(LEAST)
            .track_offset(0.0, past)
            .always_visible();
        let thumb = thumb.borrow();
        let drawn = thumb.at.get().map(|[left, top, len]| {
            let el = el().key("look-thumb").absolute(left, top).size(width, len).live_offset(&thumb.down);
            let el = self.backdrop(&format!("{area}-thumb"), Backing::ScrollThumb, false, el);
            el.instant_changes().inert().a11y_hidden()
        });
        // Rune's wrapper takes the viewport's margins, so it reaches `past` the column too, and it listens for the
        // pointer to show a bar that hides, which this one never does: a press beside a menu would be on it.
        let bar = viewport.scroll_bar_styled(unseen).bind_path(|_, wrapper| {
            (wrapper.on_pointer_move, wrapper.on_hover_change) = (None, None);
        });
        // The thumb first: what scrolls, a row's highlight too, is painted over it.
        col().key(area).children(drawn).child(bar)
    }

    /// What the look's thumb takes of the right side of the [`Ui::scroll_bar`] keyed `area`: 0 while all fits, and in a
    /// look with rune-kit's bar, which lies over what scrolls.
    pub fn scroll_bar_room(&self, area: &str) -> f32 {
        let Some(width) = self.blocks.backdrop.scroll_thumb else { return 0.0 };
        if self.local::<Thumb>(area).borrow().at.get().is_some() { width } else { 0.0 }
    }

    /// The key path of the viewport in the [`Ui::scroll_bar`] keyed `area`.
    pub(super) fn scroll_bar_viewport(&self, area: &str) -> String {
        match self.blocks.backdrop.scroll_thumb {
            None => format!("{area}/scroll"),
            Some(_) => format!("{area}/scroll-scroll-area/scroll"),
        }
    }
}

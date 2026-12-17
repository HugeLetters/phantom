//! The scroll hint every scrolling list and sheet body shares.

use rune::El;

/// How far a scrolling box's edges fade while there's more under them.
const FADE: f32 = 16.0;

/// `scroll`, a scroll viewport, with its top edge fading while there's more above and its bottom
/// edge while there's more below, nothing while all of it shows; a row scrolled into view stops
/// clear of the fade. Used by the folder browser, a clash's paths, the notices' list and the sheets'
/// bodies, so they hint alike.
pub fn fading(scroll: El) -> El {
    scroll.scroll_edge_fade(FADE).scroll_margin(FADE)
}

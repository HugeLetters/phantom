//! The grip that resizes the details pane: Phantom's small rounded bar in the look's light, by day in its dark ink, brighter under the pointer and
//! brightest while it's dragged. It's in the window's middle, or where a long name's white bar reaches it, in the middle of
//! what's free, shortened where that's narrow ([`placed`]).

use rune::{Color, El, el};

use super::columns::Glow;
use super::palette::Palette;
use super::way::Title;
use kit::{DividerData, Ui};

pub const SIZE: [f32; 2] = [36.0, 4.0];
/// The least between the title bar and it.
const CLEAR: f32 = 14.0;
/// The least it keeps on either side where what's free is too narrow for it, shortened to that.
const BESIDE: f32 = 8.0;
/// How opaque it is at rest, under the pointer and dragged.
pub const REST: f32 = 0.55;
const POINTED: f32 = 0.75;
const DRAGGED: f32 = 0.95;

/// How far right of the middle of a window `w` wide it is, and how long, where the title bar goes up to `end`.
pub fn placed(w: f32, end: f32) -> [f32; 2] {
    let middle = w / 2.0;
    if end + CLEAR <= middle - SIZE[0] / 2.0 {
        return [0.0, SIZE[0]];
    }
    let long = (w - end - 2.0 * BESIDE).clamp(SIZE[1], SIZE[0]);
    [((end + w) / 2.0).min(w - long / 2.0) - middle, long]
}

/// What it's in: by day the light would be lost on the scenery.
pub fn ink(pal: &Palette) -> Color {
    if pal.light { pal.skin.ink } else { pal.skin.light }
}

/// The divider's slot ([`kit::divider::Divider`]), in `pal`.
pub fn divider(ui: &Ui, d: &DividerData, gap: El, pal: &Palette) -> El {
    let to = match (d.dragging, d.hovered) {
        (true, _) => DRAGGED,
        (_, true) => POINTED,
        _ => REST,
    };
    let still = ui.reduced_motion();
    let glow = ui.moves::<Glow>(d.key, |g| (g.to, g.still) = (to, still));
    let [w, h] = SIZE;
    let bar = el().size(w, h).radius(h / 2.0).fill(ink(pal)).live_opacity(&glow.borrow().at);
    // The name is built after this, and laid out later still.
    let (aside, long) = Title::of(ui).grip(ui.window_size().map_or(0.0, |(w, _)| w));
    gap.child(bar.live_offset(&aside).live_w_frac(&long).instant_changes().inert().a11y_hidden())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stands_in_the_middle_unless_the_title_bar_reaches_it() {
        let left = |end: f32| 480.0 + placed(960.0, end)[0] - SIZE[0] / 2.0;
        assert_eq!((left(0.0), left(448.0)), (462.0, 462.0));
        for end in [449.0, 600.0, 900.0] {
            let x = left(end);
            assert!(x > end && x + SIZE[0] < 960.0, "{end}: {x}");
            assert!(((x - end) - (960.0 - x - SIZE[0])).abs() < 0.01, "{end}: in the middle of what's free");
        }
        let [aside, long] = placed(960.0, 950.0);
        assert!(480.0 + aside + long / 2.0 <= 960.0, "never out of the window");
    }

    /// With almost nothing left past the title bar, as under a long name with no size beside it (its info not
    /// yet here), it's shorter, clear of the bar and of the window's side.
    #[test]
    fn it_is_shorter_where_the_title_bar_leaves_it_little_room() {
        for end in [601.0, 606.0, 620.0] {
            let [aside, long] = placed(640.0, end);
            let left = 320.0 + aside - long / 2.0;
            assert!((SIZE[1]..SIZE[0]).contains(&long), "{end}: {long}");
            assert!(left - end >= BESIDE - 0.01 && 640.0 - left - long >= BESIDE - 0.01, "{end}: from {left}, {long} long");
        }
        assert_eq!(placed(640.0, 0.0), [0.0, SIZE[0]]);
    }
}

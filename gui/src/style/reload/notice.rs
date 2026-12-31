//! The open notice: a dialog's panel, smaller, with a point to the status bar. It comes and goes by the wipe ([`super::wipe`]),
//! cut to its [`outline`], its point included.
//!
//! The other floats but the command palette have today's exit, Rune's fade ([`fading`]): a style's floats have one exit between
//! them ([`kit::Backdrop::exit`]), and with one Rune's own is off.
use std::rc::Rc;

use rune::{El, Live, Path, canvas_with};

use super::palette::Palette;
use super::slabs::Slabs;
use super::wipe::{EDGE, Form, Held, LEAVES, filled, wiped};
use kit::{BackdropData, Ui};

/// How far a small float has left, and how its fade goes.
#[derive(Default)]
struct Fade {
    /// When it was first drawn.
    came: Option<f64>,
    told: f32,
    /// How far gone it was as it began to leave, less a frame; `None` while it's open.
    from: Option<f32>,
}

impl Fade {
    /// How long it has been leaving, in seconds.
    fn told(&mut self, gone: f32) -> Option<f32> {
        let by = gone - std::mem::replace(&mut self.told, gone);
        if by > 0.0 {
            // Rune's has gone a frame further on each: the first drawn as it leaves looks no different from one that's open.
            let before = gone - 2.0 * by;
            self.from.get_or_insert(before);
        } else if by < 0.0 {
            self.from = None;
        }
        self.from.map(|from| (gone - from) / (1.0 - from).min(1.0) * LEAVES)
    }
}

/// `el`, any other float, as Rune's fade has it: it comes as it does there, and goes along the spring it leaves by there.
pub fn fading(ui: &Ui, d: &BackdropData, el: El) -> El {
    let fade = ui.local::<Fade>(d.key);
    let mut fade = fade.borrow_mut();
    // What leaves is a new element to Rune, which would have what's in it come once more.
    // Its first frame's view may be built more than once.
    let now = ui.clocks()[0];
    let el = if now > *fade.came.get_or_insert(now) { el.mount_whole() } else { el };
    drop(fade);
    let shows = Live::new(1.0);
    let (fade, bound) = (ui.local::<Fade>(d.key), shows.clone());
    d.gone.follow(move |gone| {
        // Never quite 0: Rune takes what's at 0 as hidden.
        bound.set(fade.borrow_mut().told(gone).map_or(1.0, |secs| faded(secs).max(0.001)));
    });
    if d.gone.rests() { el } else { el.live_opacity(&shows).instant_changes() }
}

/// How much shows `secs` after it was closed: a spring with no bounce, the one everything has by default.
fn faded(secs: f32) -> f32 {
    let x = std::f32::consts::TAU / 0.25 * secs;
    (1.0 + x) * (-x).exp()
}

/// How long the point under the notice is, how far to the left of where it starts it ends, and how wide it is there. It's
/// longer than [`kit::style::Spacing::tail`], into the gap over the bar: a longer tail there would leave a notice less room.
const POINT: f32 = 10.0;
const LEANS: f32 = 5.0;
const MOUTH: f32 = 13.0;

/// Where the middle of the notice's edge goes: round its box, `w` by `h`, and the point under it, that starts `at` in
/// from its left end. What uncovers it and closes it is cut to this and the edge alone ([`filled`]).
fn outline([w, h]: [f32; 2], at: f32) -> Path {
    let (l, r, f) = (EDGE / 2.0, w - EDGE / 2.0, h - EDGE / 2.0);
    Path::new().polygon([[l, l], [r, l], [r, f], [at + MOUTH, f], [at - LEANS, h + POINT - EDGE], [at, f], [l, f]])
}

/// The dialogs' slabs in a notice `h` high: as steep, and smaller. Only a very low one has them smaller still. The top one
/// ends where all of the sign lies on it, or all of the count, and of a sign under the count nothing does.
fn slabs(h: f32) -> Slabs {
    const SLOPE: f32 = 0.24;
    Slabs { along: (0.62 * h / SLOPE).min(170.0), foot: (0.34 * h / SLOPE).min(118.0), slope: SLOPE }
}

/// The notice `el`, drawn whole, whose point starts `at` in from its left end, coming or going.
pub fn notice(ui: &Ui, d: &BackdropData, el: El, at: f32, pal: &Rc<Palette>) -> El {
    let outline = Rc::new(move |size| outline(size, at));
    wiped(ui, d, el, Form { outline, under: POINT, held: Held::Foot, frame: rune::el }, pal)
}
/// `el` with the notice's ground behind it.
pub fn ground(ui: &Ui, el: El, at: f32, pal: &Rc<Palette>) -> El {
    let inks = pal.clone();
    let drawn = canvas_with(move |[w, h], _| {
        let size = [w, h - POINT];
        let m = &inks.modal;
        filled(&outline(size, at), inks.skin.panel, m.edge, |shape| slabs(size[1]).on(shape, size, m.slab, m.slab))
    });
    let drawn = drawn.pin(Some(0.0), Some(0.0), Some(0.0), Some(-POINT)).paint_order(-1).inert().a11y_hidden();
    ui.tokens().elevate(el, &ui.tokens().elevation.overlay).child(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_has_the_point_in_it() {
        assert_eq!(outline([300.0, 100.0], 18.0).bounds(), Some([0.5, 0.5, 299.0, 108.5]));
    }

    /// The sign or the count lies wholly on the top slab, and a sign under the count wholly off it.
    #[test]
    fn the_top_slab_ends_between_the_signs() {
        let on = |[x, y]: [f32; 2], h: f32| y / slabs(h).slope + x < slabs(h).along;
        // The sign's foot, the count's, and the top of the sign under it, from the notice's corner.
        assert!(on([19.0, 28.0], 80.0) && on([72.0, 22.0], 120.0) && !on([15.0, 38.0], 120.0));
        // In the lowest there is, neither reaches the other edge.
        assert!(slabs(37.0).along * slabs(37.0).slope < 37.0);
    }

    #[test]
    fn nothing_is_left_of_the_fade_when_its_time_is_up() {
        assert_eq!(faded(0.0), 1.0);
        assert!(faded(super::LEAVES) < 0.005, "{}", faded(super::LEAVES));
    }
}

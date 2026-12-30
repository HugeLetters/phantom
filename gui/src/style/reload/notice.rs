//! The open notice: a dialog's panel, smaller, with a point to the status bar. A leaning bright edge uncovers it from its
//! left, and it closes as a dialog does, two circles eating it away. Both are cut to its [`outline`], its point included.
//! Closed or opened again midway, it goes on from where it is, and it never holds up a press: what leaves is a picture.
//!
//! The other floats have today's exit, Rune's fade ([`fading`]): a style's floats have one exit between them
//! ([`kit::Backdrop::exit`]), and with one Rune's own is off.

use std::rc::Rc;

use rune::{BlendMode, Color, El, LineCap, Path, Shape, canvas_with};

use super::circles::{eaten, rims};
use super::motion::FIRST;
use super::palette::Palette;
use super::slabs::Slabs;
use kit::{BackdropData, Float, Ui};

/// How long a float leaves for, in seconds: until Rune's fade can't be seen any more. The notice is gone sooner.
pub const LEAVES: f32 = 0.3;
/// How long the edge takes over the notice, and the circles.
const OPENS: f32 = 0.15;
const CLOSES: f32 = 0.15;

/// How far the notice has left, from how far gone it's told it is: that also counts back down once it's open again.
#[derive(Default)]
struct Leaving {
    told: f32,
    closing: bool,
    /// How far the circles have come, 0 to 1.
    eaten: f32,
    /// When the edge set off.
    since: Option<f64>,
    uncovered: bool,
    /// How large it was laid out.
    size: [f32; 2],
}

impl Leaving {
    fn told(&mut self, gone: f32) {
        let by = gone - self.told;
        let pace = LEAVES / CLOSES;
        if by > 0.0 {
            // However little is left of the time, it's all gone by the end of it.
            let left = (1.0 - self.eaten) / (1.0 - self.told).max(f32::EPSILON);
            self.eaten = (self.eaten + by * left.max(pace)).min(1.0);
            self.closing = true;
        } else if by < 0.0 {
            if std::mem::take(&mut self.closing) && self.eaten >= 1.0 {
                // None of it was left: it comes anew.
                (self.eaten, self.since, self.uncovered) = (0.0, None, false);
            }
            self.eaten = (self.eaten + by * pace).max(0.0);
        }
        self.told = gone;
    }
}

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
pub fn fading(ui: &Ui, d: &BackdropData, kind: Float, el: El) -> El {
    let fade = ui.local::<Fade>(d.key);
    let mut fade = fade.borrow_mut();
    // What leaves is a new element to Rune, which would have what's in it come once more.
    // Its first frame's view may be built more than once.
    let now = ui.clocks()[0];
    let el = if now > *fade.came.get_or_insert(now) { el.mount_whole() } else { el };
    match fade.told(d.gone) {
        None => el,
        // Never quite 0: Rune takes what's at 0 as hidden.
        Some(secs) => el.opacity(faded(kind, secs).max(0.001)).instant_changes(),
    }
}

/// How much shows `secs` after it was closed: a spring with no bounce, a popover's or the one everything has by default.
fn faded(kind: Float, secs: f32) -> f32 {
    let takes = if kind == Float::Palette { 0.24 } else { 0.25 };
    let x = std::f32::consts::TAU / takes * secs;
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

/// How wide the edge is, a dialog's.
const EDGE: f32 = 1.0;

/// All of it up to the outside of its edge, in `fill` and `edge`, with `on` drawn between the two.
fn filled(outline: &Path, fill: Color, edge: Color, on: impl FnOnce(Shape) -> Shape) -> Shape {
    on(Shape::new().fill_path(outline, fill)).stroke_path(outline, EDGE, LineCap::Butt, edge)
}

/// The dialogs' slabs in a notice `h` high: as steep, and smaller. Only a very low one has them smaller still. The top one
/// ends where all of the sign lies on it, or all of the count, and of a sign under the count nothing does.
fn slabs(h: f32) -> Slabs {
    const SLOPE: f32 = 0.24;
    Slabs { along: (0.62 * h / SLOPE).min(170.0), foot: (0.34 * h / SLOPE).min(118.0), slope: SLOPE }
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

/// How far past the box its shadow is drawn, which goes with it.
const PAST: f32 = 48.0;

/// The leaning edge once `x` of its time has gone: where it is at the height `y` over a `w` by `h` box, and how wide the
/// bright strip behind it is.
struct Edge {
    foot: f32,
    lean: f32,
    h: f32,
    wide: f32,
}

impl Edge {
    fn at([w, h]: [f32; 2], x: f32) -> Edge {
        /// How far over the box and past its right side it goes, and how much of its speed it has lost at the end.
        const OVER: f32 = 16.0;
        const SLOWS: f32 = 0.9;
        let lean = 22.0_f32.to_radians().tan();
        let out = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
        let u = out(x * SLOWS) / out(SLOWS);
        let from = -12.0 - (h + OVER) * lean * 0.35;
        Edge { foot: from + (w + OVER - from) * u, lean, h, wide: 9.0 * (1.0 - u) + 3.0 }
    }

    /// From it to `by` to its right, over the box and what's drawn round it.
    fn band(&self, by: f32) -> [[f32; 2]; 4] {
        let at = |y: f32| self.foot + (self.h - y) * self.lean;
        let [top, foot] = [-PAST, self.h + PAST];
        [[at(top), top], [at(top) + by, top], [at(foot) + by, foot], [at(foot), foot]]
    }
}

/// The notice `el`, drawn whole, whose point starts `at` in from its left end, coming or going.
pub fn notice(ui: &Ui, d: &BackdropData, el: El, at: f32, pal: &Rc<Palette>) -> El {
    let state = ui.local::<Leaving>(d.key);
    let (opens, eaten_by, size) = {
        let mut s = state.borrow_mut();
        s.told(d.gone);
        s.uncovered |= ui.reduced_motion();
        let opens = (!s.uncovered).then(|| {
            let now = ui.clock();
            (now - *s.since.get_or_insert(now) + FIRST) as f32 / OPENS
        });
        s.uncovered |= opens.is_some_and(|x| x >= 1.0);
        (opens.filter(|x| *x < 1.0), if ui.reduced_motion() { 0.0 } else { s.eaten }, s.size)
    };
    let laid = state.clone();
    // In a box of its own: what cuts it goes over its border too.
    let whole = rune::el().child(el).on_layout_any(move |[_, _, w, h], tx| {
        laid.borrow_mut().size = [w, h];
        tx.live_only();
    });
    // What's drawn over it, cut to its outline.
    let over = |draw: Box<dyn Fn([f32; 2]) -> Shape>| {
        let layer = |shape: Box<dyn Fn([f32; 2]) -> Shape>| {
            canvas_with(move |[w, h], _| shape([w, h - POINT])).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        };
        let mask = layer(Box::new(move |size| filled(&outline(size, at), Color::WHITE, Color::WHITE, |shape| shape)));
        // The mask takes away only what's in its own box, so what's past that is clipped.
        let cut = rune::el().pin(Some(0.0), Some(0.0), Some(0.0), Some(-POINT)).clip_rounded(0.0).layer_isolated(true);
        cut.child(layer(draw)).child(mask.blend_mode(BlendMode::DstIn)).inert().a11y_hidden()
    };
    let whole = match opens {
        None => whole,
        Some(x) => {
            let hides = canvas_with(move |[w, h], _| {
                let band = Edge::at([w - 2.0 * PAST, h - 2.0 * PAST], x).band(w + 2.0 * h);
                Shape::new().fill(band.map(|[x, y]| [x + PAST, y + PAST]), Color::WHITE)
            });
            let out = Some(-PAST);
            let hides = hides.pin(out, out, out, out).blend_mode(BlendMode::DstOut).inert().a11y_hidden();
            let ink = pal.plunge.strip;
            let strip = over(Box::new(move |size| {
                let edge = Edge::at(size, x);
                Shape::new().fill(edge.band(-edge.wide), ink)
            }));
            whole.child(strip).child(hides).layer_isolated(true)
        }
    };
    // The same elements however it's drawn, so the focus in it stays.
    let place = rune::el().mount_whole();
    if eaten_by <= 0.0 {
        return place.child(whole);
    }
    if eaten_by >= 1.0 {
        return place.child(whole.opacity(0.0));
    }
    let [w, h] = size;
    let holes = eaten(size, [-12.0, -14.0], [w + 24.0, h + 34.0], eaten_by);
    let fades = 1.0 - ((eaten_by - 0.8) / 0.2).max(0.0);
    let inks = pal.clone();
    let rims = over(Box::new(move |_| rims(holes, &inks)));
    let cut = whole.cutout_circles(holes.map(|(at, r)| (at, r, r + 0.7)));
    place.child(cut).child(rims).layer_opacity(fades)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0 / LEAVES;

    #[test]
    fn it_goes_in_its_own_time_and_opened_again_comes_back_from_where_it_was() {
        let mut s = Leaving::default();
        s.told(0.0);
        for i in 0..=4 {
            s.told(i as f32 * FRAME);
        }
        let midway = s.eaten;
        assert!((midway - 4.0 / 60.0 / CLOSES).abs() < 1e-3, "{midway}");
        s.told(3.0 * FRAME);
        assert!(!s.closing && s.eaten < midway && s.eaten > 0.0, "{}", s.eaten);
        s.told(4.0 * FRAME);
        assert!((s.eaten - midway).abs() < 1e-3, "closed once more it goes on: {}", s.eaten);
    }

    #[test]
    fn opened_again_with_none_of_it_left_it_comes_anew() {
        let mut s = Leaving { uncovered: true, ..Default::default() };
        for gone in [0.0, 0.1, 0.9] {
            s.told(gone);
        }
        assert_eq!(s.eaten, 1.0);
        s.told(0.85);
        assert!(s.eaten == 0.0 && !s.uncovered && s.since.is_none());
        // Closed again at once it still goes over frames, and is gone by the end.
        s.told(0.9);
        assert!(s.eaten > 0.0 && s.eaten < 1.0, "{}", s.eaten);
        s.told(1.0);
        assert!(s.eaten > 0.999, "{}", s.eaten);
    }

    #[test]
    fn the_edge_starts_before_the_box_and_ends_past_its_right_side() {
        let size = [320.0, 140.0];
        let right = |x: f32| Edge::at(size, x).foot;
        assert!(right(0.0) < 0.0 && right(1.0) >= size[0], "{} to {}", right(0.0), right(1.0));
        assert!((0..20).all(|i| right(i as f32 / 20.0) < right((i + 1) as f32 / 20.0)));
    }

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
        for kind in [Float::Palette, Float::Tip] {
            assert_eq!(faded(kind, 0.0), 1.0);
            assert!(faded(kind, LEAVES) < 0.005, "{kind:?}: {}", faded(kind, LEAVES));
        }
    }
}

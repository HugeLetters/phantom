//! The wipe the open notice and the command palette come and go by: a leaning bright edge uncovers one from its left, and it
//! closes as a dialog does, two circles eating it away. Both are cut to its outline ([`Form`]). Closed or opened again midway,
//! it goes on from where it is, and it never holds up a press or a key: what's inside is live as it's uncovered, and what
//! leaves is a picture. With Reduce Motion it's there, and gone, at once.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{BlendMode, Color, El, LineCap, Path, Shape, canvas_with, col};

use super::circles::{eaten, rims};
use super::motion::FIRST;
use super::palette::Palette;
use kit::{BackdropData, Ui};

/// How long a float leaves for, in seconds: until Rune's fade ([`super::notice::fading`]) can't be seen any more. What's wiped
/// is gone sooner.
pub const LEAVES: f32 = 0.3;
/// How long the edge takes over it, and the circles.
const OPENS: f32 = 0.15;
const CLOSES: f32 = 0.15;

/// Which side of it stays put as its height changes while it's open.
#[derive(Clone, Copy, PartialEq)]
pub enum Held {
    /// The edge lies as it did over the height it was first drawn at, however tall it becomes.
    Top,
    Foot,
}

/// What's wiped.
#[derive(Clone)]
pub struct Form {
    /// Where the middle of its edge goes, round a box of the given size.
    pub outline: Rc<dyn Fn([f32; 2]) -> Path>,
    /// How far under its box the outline goes.
    pub under: f32,
    pub held: Held,
    /// An element of the layout that it takes the place of, to put it in.
    pub frame: fn() -> El,
}

impl Form {
    /// The command palette's: plain and square, its top where it is, as tall as what it lists and the window leave it.
    pub fn square() -> Form {
        let outline = |[w, h]: [f32; 2]| {
            let (l, r, f) = (EDGE / 2.0, w - EDGE / 2.0, h - EDGE / 2.0);
            Path::new().polygon([[l, l], [r, l], [r, f], [l, f]])
        };
        Form { outline: Rc::new(outline), under: 0.0, held: Held::Top, frame: || col().shrink().min_h(0.0) }
    }
}

/// How wide the edge is, a dialog's.
pub const EDGE: f32 = 1.0;

/// All of it up to the outside of its edge, in `fill` and `edge`, with `on` drawn between the two.
pub fn filled(outline: &Path, fill: Color, edge: Color, on: impl FnOnce(Shape) -> Shape) -> Shape {
    on(Shape::new().fill_path(outline, fill)).stroke_path(outline, EDGE, LineCap::Butt, edge)
}

/// How far it has left, from how far gone it's told it is: that also counts back down once it's open again.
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
    /// How large it was first laid out ([`Held::Top`]).
    first: Option<[f32; 2]>,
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
                (self.eaten, self.since, self.uncovered, self.first) = (0.0, None, false, None);
            }
            self.eaten = (self.eaten + by * pace).max(0.0);
        }
        self.told = gone;
    }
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

    /// From it to `by` to its right, over a box `tall` high and what's drawn round it.
    fn band(&self, by: f32, tall: f32) -> [[f32; 2]; 4] {
        let at = |y: f32| self.foot + (self.h - y) * self.lean;
        let [top, foot] = [-PAST, tall + PAST];
        [[at(top), top], [at(top) + by, top], [at(foot) + by, foot], [at(foot), foot]]
    }
}

/// The edge over what's `size` large now.
fn edge(state: &RefCell<Leaving>, held: Held, size: [f32; 2], x: f32) -> Edge {
    let of = match held {
        Held::Top => state.borrow().first.unwrap_or(size),
        Held::Foot => size,
    };
    Edge::at(of, x)
}

/// `el`, drawn whole, coming or going as `form` has it.
pub fn wiped(ui: &Ui, d: &BackdropData, el: El, form: Form, pal: &Rc<Palette>) -> El {
    let Form { outline, under, held, frame } = form;
    let state = ui.local::<Leaving>(d.key);
    let (opens, eaten_by, size) = {
        let mut s = state.borrow_mut();
        // The circles' places are cut into the element, so it's built for each frame.
        s.told(d.gone.get());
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
    let whole = frame().child(el).on_layout_any(move |[_, _, w, h], tx| {
        let mut s = laid.borrow_mut();
        s.size = [w, h];
        s.first.get_or_insert([w, h]);
        tx.live_only();
    });
    // What's drawn over it, cut to its outline.
    let over = |draw: Box<dyn Fn([f32; 2]) -> Shape>| {
        let layer = |shape: Box<dyn Fn([f32; 2]) -> Shape>| {
            canvas_with(move |[w, h], _| shape([w, h - under])).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        };
        let outline = outline.clone();
        let mask = layer(Box::new(move |size| filled(&outline(size), Color::WHITE, Color::WHITE, |shape| shape)));
        // The mask takes away only what's in its own box, so what's past that is clipped.
        let cut = rune::el().pin(Some(0.0), Some(0.0), Some(0.0), Some(-under)).clip_rounded(0.0).layer_isolated(true);
        cut.child(layer(draw)).child(mask.blend_mode(BlendMode::DstIn)).inert().a11y_hidden()
    };
    let whole = match opens {
        None => whole,
        Some(x) => {
            let of = state.clone();
            let hides = canvas_with(move |[w, h], _| {
                let size = [w - 2.0 * PAST, h - 2.0 * PAST];
                let band = edge(&of, held, size, x).band(w + 2.0 * h, size[1]);
                Shape::new().fill(band.map(|[x, y]| [x + PAST, y + PAST]), Color::WHITE)
            });
            let out = Some(-PAST);
            let hides = hides.pin(out, out, out, out).blend_mode(BlendMode::DstOut).inert().a11y_hidden();
            let (ink, of) = (pal.plunge.strip, state.clone());
            let strip = over(Box::new(move |size| {
                let edge = edge(&of, held, size, x);
                Shape::new().fill(edge.band(-edge.wide, size[1]), ink)
            }));
            whole.child(strip).child(hides).layer_isolated(true)
        }
    };
    // The same elements however it's drawn, so the focus in it stays.
    let mut place = frame().mount_whole();
    // As it leaves or comes back, what's drawn of it lands as it's said: an opacity Rune glided to would show it again once it's gone.
    if !d.gone.rests() {
        place = place.instant_changes();
    }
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
        let mut s = Leaving { uncovered: true, first: Some([1.0; 2]), ..Default::default() };
        for gone in [0.0, 0.1, 0.9] {
            s.told(gone);
        }
        assert_eq!(s.eaten, 1.0);
        s.told(0.85);
        assert!(s.eaten == 0.0 && !s.uncovered && s.since.is_none() && s.first.is_none());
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

    /// Held by its top, the edge stays where it is as the box gets lower or higher; by its foot, it goes with the foot.
    #[test]
    fn the_edge_holds_to_the_side_that_stays_put() {
        let state = RefCell::new(Leaving { first: Some([440.0, 360.0]), ..Default::default() });
        let top = |held, h: f32| {
            let e = edge(&state, held, [440.0, h], 0.4);
            e.foot + e.h * e.lean
        };
        let first = top(Held::Top, 360.0);
        assert_eq!([top(Held::Top, 120.0), top(Held::Top, 400.0)], [first; 2]);
        assert_ne!(top(Held::Foot, 120.0), top(Held::Foot, 360.0));
    }
}

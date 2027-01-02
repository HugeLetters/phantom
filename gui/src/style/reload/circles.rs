//! The two circles that eat away what closes: a modal ([`super::surface`]), the open notice ([`super::notice`]) and the
//! details pane ([`super::plunge`]). Each has a bright rim where the other hasn't eaten.
//!
//! They're cut out of it by a drawing over it in a layer of its own ([`Eaten::cut`]), which follows how far gone it is: no
//! view is built for it, as it would be for Rune's own `El::cutout_circles`.

use std::cell::Cell;
use std::rc::Rc;

use rune::{BlendMode, Color, El, LineCap, LiveRev, Path, Shape, ShapeGradient, Transition, canvas_with_live};

use super::palette::Palette;
use super::scenery::Pace;
use kit::{Amount, Ui};

/// A circle eaten out of something: its middle, in the points of what it's eaten out of, and its radius.
pub type Hole = ([f32; 2], f32);

/// How far any point of the box from `from`, `size` large, is from the nearer of the two circles' middles at most.
pub fn farthest(at: [[f32; 2]; 2], from: [f32; 2], size: [f32; 2]) -> f32 {
    let steps = |i: usize| i as f32 / 24.0;
    let far = |i: usize, j: usize| {
        let p = [from[0] + steps(i) * size[0], from[1] + steps(j) * size[1]];
        at.iter().map(|c| (p[0] - c[0]).hypot(p[1] - c[1])).fold(f32::MAX, f32::min)
    };
    (0..=24).flat_map(|i| (0..=24).map(move |j| (i, j))).map(|(i, j)| far(i, j)).fold(0.0, f32::max)
}

/// The two circles in a `w` by `h` box, `gone` this far: one from its upper right, and a little later one from its lower
/// left. At the end they cover all that's drawn of it: the box from `from`, `size` large.
pub fn eaten([w, h]: [f32; 2], from: [f32; 2], size: [f32; 2], gone: f32) -> [Hole; 2] {
    let at = [[0.8 * w, 0.1 * h], [0.2 * w, 0.8 * h]];
    // As far as any point drawn is from the nearer one.
    let r = farthest(at, from, size) + 6.0;
    [(at[0], r * gone.powf(1.15)), (at[1], r * ((gone - 0.12) / 0.88).max(0.0).powf(1.1))]
}

/// The circles in something of a size, once it's gone so far.
type Holes = dyn Fn([f32; 2], f32) -> [Hole; 2];

/// What the circles eat, as they go on.
#[derive(Clone)]
pub struct Eaten {
    gone: Rc<Cell<f32>>,
    /// Has what's drawn of them drawn again.
    rev: LiveRev,
    holes: Rc<Holes>,
}

impl Eaten {
    /// What's `gone` this far, 0 to 1, and its `holes`.
    pub fn new(ui: &Ui, gone: &Amount, holes: impl Fn([f32; 2], f32) -> [Hole; 2] + 'static) -> Eaten {
        let eaten = Eaten { gone: Rc::default(), rev: LiveRev::new(), holes: Rc::new(holes) };
        let (at, rev) = (eaten.gone.clone(), eaten.rev.clone());
        let (pace, moves) = (Pace::of(ui), !gone.rests());
        let gone = gone.map(move |gone, now| {
            if moves {
                pace.moves(now);
            }
            gone
        });
        gone.follow(move |gone| {
            at.set(gone);
            rev.bump();
        });
        eaten
    }

    /// `el` with the circles cut out of it and all it holds, and only as much left of the rest as `shows` says. What it draws
    /// goes at most so far `past` its box: over it, right, under it and left.
    pub fn cut(&self, el: El, past: [f32; 4], shows: fn(f32) -> f32) -> El {
        let Eaten { gone, rev, holes } = self.clone();
        let [over, right, under, left] = past;
        let mask = canvas_with_live(&rev, move |[w, h], scale, shape| {
            let (gone, size) = (gone.get(), [w - left - right, h - over - under]);
            let shape =
                holes(size, gone).into_iter().fold(shape, |shape, ([x, y], r)| hole(shape, [w, h], ([x + left, y + over], r), scale));
            let gone = 1.0 - shows(gone);
            if gone > 0.0 { shape.rect([0.0, 0.0, w, h], Color::WHITE.alpha(gone)) } else { shape }
        });
        let mask = mask.pin(Some(-left), Some(-over), Some(-right), Some(-under));
        let mask = mask.transition(Transition::none()).instant_changes();
        el.layer_isolated(true).child(mask.blend_mode(BlendMode::DstOut).inert().a11y_hidden())
    }

    /// The rims, drawn in what's as large as what's eaten.
    pub fn rims(&self, pal: &Rc<Palette>) -> El {
        let (Eaten { gone, rev, holes }, pal) = (self.clone(), pal.clone());
        canvas_with_live(&rev, move |size, _, shape| rims(shape, holes(size, gone.get()), &pal))
    }
}

/// The hole drawn in a box of `size`: all of it out to its radius, and no more a hair further out. One shape, and a plain one,
/// which Rune draws straight into the layer it's cut out of.
fn hole(shape: Shape, size: [f32; 2], (at, r): Hole, scale: f32) -> Shape {
    /// How wide its soft edge is, in points, and in pixels at least.
    const SOFT: [f32; 2] = [0.7, 1.0];
    if r <= 0.0 {
        return shape;
    }
    let half = (SOFT[0] / 2.0).max(SOFT[1] / 2.0 / scale);
    let middle = r + SOFT[0] / 2.0;
    let (inner, outer) = ((middle - half).max(0.0), middle + half);
    let [from, to] = [0, 1].map(|i| [(at[i] - outer - 1.0).max(0.0), (at[i] + outer + 1.0).min(size[i])]).map(|[a, b]| [a, b - a]);
    let edge = ShapeGradient::radial(at, outer, [(inner / outer, Color::WHITE), (1.0, Color::WHITE.alpha(0.0))]);
    shape.rect_gradient([from[0], to[0], from[1], to[1]], edge)
}

/// The rims of the `holes`: a soft wide line and a bright thin one along each, where the other hasn't eaten.
fn rims(mut shape: Shape, holes: [Hole; 2], pal: &Palette) -> Shape {
    /// Each line's width, and how far out of the hole's edge its middle is.
    const LINES: [[f32; 2]; 2] = [[6.0, 2.5], [2.4, 0.0]];
    let inks = [pal.modal.rim_wide.alpha(pal.shares.rim), pal.modal.rim_thin];
    for ([wide, out], ink) in LINES.into_iter().zip(inks) {
        for (i, (at, r)) in holes.into_iter().enumerate() {
            let r = r + out;
            if holes[i].1 <= 0.0 {
                continue;
            }
            if let Some([from, to]) = outside(at, r, holes[1 - i]) {
                shape = shape.stroke_path(&Path::arc(at, r, from, to), wide, LineCap::Butt, ink);
            }
        }
    }
    shape
}

/// The angles between which a circle of radius `r` round `at` is outside `other`; `None` if it's nowhere so.
pub fn outside(at: [f32; 2], r: f32, (other, of): Hole) -> Option<[f32; 2]> {
    use std::f32::consts::{PI, TAU};
    let (dx, dy) = (other[0] - at[0], other[1] - at[1]);
    let d = dx.hypot(dy);
    if d >= r + of || of <= 0.0 || r >= d + of {
        return Some([0.0, TAU]);
    }
    if of >= d + r {
        return None;
    }
    // Half of what of it is inside, seen from its middle.
    let half = ((d * d + r * r - of * of) / (2.0 * d * r)).clamp(-1.0, 1.0).acos();
    let toward = dy.atan2(dx);
    (half < PI).then_some([toward + half, toward + TAU - half])
}

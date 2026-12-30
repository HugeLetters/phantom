//! The two circles that eat away what closes: a modal ([`super::surface`]), the open notice ([`super::notice`]) and the
//! details pane ([`super::plunge`]). Each has a bright rim where the other hasn't eaten.

use rune::{LineCap, Path, Shape};

use super::palette::Palette;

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

/// The rims of the `holes`: a soft wide line and a bright thin one along each, where the other hasn't eaten.
pub fn rims(holes: [Hole; 2], pal: &Palette) -> Shape {
    /// Each line's width, and how far out of the hole's edge its middle is.
    const LINES: [[f32; 2]; 2] = [[6.0, 2.5], [2.4, 0.0]];
    let mut shape = Shape::new();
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

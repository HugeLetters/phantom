//! The two slabs across the corners of what's flat with a thin edge: a dialog or a sheet ([`super::surface`]), and the open
//! notice, whose are smaller ([`super::notice`]).

use rune::{Color, Shape};

/// How long the slabs are, across the top left corner and across the bottom right one, and how steep both their edges are:
/// how far down for each point to the left.
#[derive(Clone, Copy, Debug)]
pub struct Slabs {
    pub along: f32,
    pub foot: f32,
    pub slope: f32,
}

impl Slabs {
    /// `shape` with them on it, in a `w` by `h` box, the top one in `ink` and the other in `foot`.
    pub fn on(self, shape: Shape, [w, h]: [f32; 2], ink: Color, foot: Color) -> Shape {
        let Slabs { along, foot: wide, slope } = self;
        shape.fill([[0.0, 0.0], [along, 0.0], [0.0, along * slope]], ink).fill([[w - wide, h], [w, h - wide * slope], [w, h]], foot)
    }
}

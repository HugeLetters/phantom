//! The details pane's title ([SPEC: Details title](../../../../design/persona5/SPEC.md#details-title-1)): the name in black on
//! cut paper over a second sheet, the two a little askew. A name typed over (Rename) lies on the field's tape instead.

use rune::{Color, El, Shape, canvas_with, el};

use kit::style::Sides;
use kit::{Ground, Role, TextData, Ui};

use super::backdrop::behind;
use super::palette::INK;
use super::shapes::moved;

/// The paper and the sheet under it: the second of four pairs, the user's to choose (`design-pass-desk/jose-r2`).
const TITLE_PAPER: u32 = 0xffdf1d;
const TITLE_UNDER: u32 = 0xfffbe0;

/// How far the drawing reaches past the name's box: left and right for the paper, over and under its line.
const LEFT: f32 = 18.0;
const RIGHT: f32 = 28.0;
const OVER: f32 = 8.0;
const UNDER: f32 = 10.0;
/// How far askew it lies.
const ASKEW: f32 = -0.008;

/// What the pane's header keeps round its name: the paper's end before the size, and the lower sheet over the path. It's the
/// style's `field_margin`, which the rename field's tape, torn past its ends, is inside of.
pub const MARGIN: Sides = Sides { left: 0.0, top: 0.0, right: 22.0, bottom: 5.0 };

/// Whether what `d` says is a panel's title, which lies on the paper.
pub fn titles_a_panel(ui: &Ui, d: &TextData) -> bool {
    d.role == Role::Title && ui.ground() == Ground::Panel && !d.plain
}

/// The paper behind a name `w` wide on a line `h` high.
fn sheets(w: f32, h: f32) -> Shape {
    // The sketch's numbers, about the middle of a line 31 high, with 17 of paper before the name and after it.
    let (x, y, tw) = (LEFT - 17.0, OVER + h / 2.0 - 15.5, w + 34.0);
    let paper = [[2.0, 3.0], [tw + 4.0, 0.0], [tw - 1.0, 29.0], [5.0, 31.0]];
    let under = [[-1.0, 8.0], [tw + 10.0, 5.0], [tw + 5.0, 33.0], [9.0, 34.5]];
    let [paper, under] = [paper, under].map(|sheet| moved(&sheet, x, y));
    Shape::new()
        .fill(moved(&paper, 3.0, 5.0), Color::BLACK.alpha(0.35))
        .fill(under, Color::srgb(TITLE_UNDER))
        .fill(paper, Color::srgb(TITLE_PAPER))
}

/// The title's `words`, already in their face and black, on the paper. It takes the words' room and no more.
pub fn title(words: El) -> El {
    let drawn = behind(canvas_with(|[w, h], _| sheets(w - LEFT - RIGHT, h - OVER - UNDER)));
    // The paper alone is askew: the words stay level, so opening Rename over them moves nothing.
    let drawn = drawn.pin(Some(-LEFT), Some(-OVER), Some(-RIGHT), Some(-UNDER)).rotate(ASKEW);
    el().min_w(0.0).shrink().child(drawn).child(words.min_w(0.0)).instant_changes()
}

/// The words' ink on the paper.
pub fn ink() -> Color {
    Color::srgb(INK)
}

//! The titles on cut paper ([SPEC: Details title](../../../../design/persona5/SPEC.md#details-title-1)): the words in black on a
//! lemon sheet over a second one, the two a little askew. The details pane's, whose name typed over (Rename) lies on the field's
//! tape instead; and, larger, the title of an area that fills the list.

use rune::{Color, El, Shape, canvas_with, el};

use kit::style::Sides;
use kit::{Ground, Role, TextData, TextSize, Ui};

use super::backdrop::behind;
use super::fonts::face;
use super::palette::{INK, LEMON};
use super::shapes::{Outline, moved};

/// The sheet under the lemon paper: it sets the title off from the column strip, which is lemon too.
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

/// How large the title of an area that fills the list is, before the face's own fit, and the room left at each side of it.
const AREA: f32 = 32.0;
const CLEAR: f32 = 72.0;
/// The pane's title, whose paper the numbers here are for.
pub const PANE: f32 = 17.5;

/// Whether `d` is the title of an area that fills the list: no torrents, no service.
pub fn heads_area(d: &TextData) -> bool {
    d.role == Role::Message && d.size == TextSize::Large
}

/// How large that title is: smaller where its one line has no room.
pub fn area_size(ui: &Ui, d: &TextData) -> f32 {
    AREA * ui.fits_window(rune::text::advance(d.text, face(AREA)), CLEAR)
}

/// What an area's title, `size` large, keeps round its words for the paper: at either side, over and under them.
pub fn area_room(size: f32) -> [f32; 3] {
    let k = size / PANE;
    [LEFT * k, OVER * k, UNDER * k]
}

/// The paper behind a name `w` wide on a line `h` high, `k` times as large as the pane's.
fn sheets(w: f32, h: f32, k: f32) -> Shape {
    // The sketch's numbers, about the middle of a line 31 high, with 17 of paper before the name and after it.
    let (x, y, tw) = (LEFT - 17.0, OVER + h / k / 2.0 - 15.5, w / k + 34.0);
    let paper = [[2.0, 3.0], [tw + 4.0, 0.0], [tw - 1.0, 29.0], [5.0, 31.0]];
    let under = [[-1.0, 8.0], [tw + 10.0, 5.0], [tw + 5.0, 33.0], [9.0, 34.5]];
    let [paper, under] = [paper, under].map(|sheet| moved(&sheet, x, y).into_iter().map(|[x, y]| [x * k, y * k]).collect::<Outline>());
    Shape::new()
        .fill(moved(&paper, 3.0 * k, 5.0 * k), Color::BLACK.alpha(0.35))
        .fill(under, Color::srgb(TITLE_UNDER))
        .fill(paper, Color::srgb(LEMON))
}

/// The title's `words`, `size` large, already in their face and black, on the paper. It takes the words' room and no more.
pub fn title(words: El, size: f32) -> El {
    let k = size / PANE;
    let [left, right, over, under] = [LEFT, RIGHT, OVER, UNDER].map(|reach| reach * k);
    let drawn = behind(canvas_with(move |[w, h], _| sheets(w - left - right, h - over - under, k)));
    // The paper alone is askew: the words stay level, so opening Rename over them moves nothing.
    let drawn = drawn.pin(Some(-left), Some(-over), Some(-right), Some(-under)).rotate(ASKEW);
    el().min_w(0.0).shrink().child(drawn).child(words.min_w(0.0)).instant_changes()
}

/// The words' ink on the paper.
pub fn ink() -> Color {
    Color::srgb(INK)
}

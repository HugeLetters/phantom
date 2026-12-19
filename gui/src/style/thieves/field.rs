//! The Phantom Thieves' text field: the sketch's paste field ([design/persona5]'s `themes::field`),
//! a paper slab cut on the slant with a fat black rim over a black shadow, its placeholder grey,
//! its text black. The spec draws it at rest only; its focus and refused looks are this style's
//! own, in the button's language (copies sliding out from behind the slab), from amounts that
//! spring toward what the field is doing ([ADR 0010]):
//! - **focused:** a cyan copy takes the shadow's place, as the button's focus does;
//! - **refused:** a red copy slides out at its upper left; the screen's note says why.
//!
//! Only the frame moves: the text, the caret and the selection are Phantom's editor's, where
//! Phantom puts them in every style ([`TEXT_INSET`] in, in the middle of the height), so a field
//! opened over a text (Rename) leaves it where it was. The sketch tilts the whole field a
//! little; here only the frame tilts, for the same reason.
//!
//! [design/persona5]: ../../../../design/persona5/SPEC.md
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md

use rune::{Color, El, Family, Shape, TextStyle, canvas_with, el, row, text};

use super::shapes::{inflate, moved, noise};
use crate::ui::{Editor, FieldData, Spring, TEXT_INSET, Ui};

/// The springs: focus comes as the button's hover does; the refusal snaps in, as the press does.
const FOCUS: Spring = Spring { omega: 17.0, zeta: 0.62 };
const REFUSE: Spring = Spring { omega: 24.0, zeta: 1.0 };

/// The sketch's toolbar field: 28 points of slab in a 34-point bar.
const HEIGHT: f32 = 28.0;
/// The slab starts this far left of the field's box, so the text sits 12 points into it, as in
/// the sketch, while starting where Phantom's does.
const LEFT: f32 = 12.0 - TEXT_INSET;
/// The room the canvas takes around the box for the rim, the shadow and the copies.
const ROOM: f32 = 10.0;
/// How far in from the box's right end the text stops, clear of the slab's slanted end.
const RIGHT: f32 = 8.0;
/// The shadow's offset, and the refused copy's.
const SHADOW: (f32, f32) = (6.0, 5.0);
const REFUSED: (f32, f32) = (-5.0, -4.0);

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("a hex color")
}
fn red() -> Color {
    hex("#e60012")
}
fn black() -> Color {
    hex("#0b0b0b")
}
fn paper() -> Color {
    hex("#f4f2ec")
}
fn cyan() -> Color {
    hex("#3fe0f0")
}

/// The sketch's slab cut on the slant (`shapes::cut` there): a quad over the `w` × `h` box with no
/// square corner, its top and bottom leaning by up to `slant` points and its sides tilting.
fn cut(w: f32, h: f32, slant: f32, seed: u32) -> Vec<[f32; 2]> {
    let r = |k: u32| noise(seed.wrapping_mul(53).wrapping_add(k));
    let lean = slant * (0.5 + 0.5 * r(1));
    vec![
        [lean * (0.6 + 0.4 * r(2)), -slant * 0.25 * r(3)],
        [w + slant * 0.2 * r(4), slant * (0.15 + 0.25 * r(5))],
        [w - lean * (0.6 + 0.4 * r(6)), h + slant * 0.2 * r(7)],
        [-slant * 0.2 * r(8), h - slant * (0.1 + 0.25 * r(9))],
    ]
}

/// The text's face: the sketch's, Avenir Next, demi bold; elsewhere DejaVu Sans, a stand-in, as the
/// button's letters fall back to.
pub fn face(size: f32) -> TextStyle {
    TextStyle::new(size, 600.0).family(Family::Named("Avenir Next, DejaVu Sans"))
}

/// The field's slot ([`crate::ui::blocks::Field`]).
pub fn slab(ui: &Ui, d: &FieldData, editor: Editor) -> El {
    let f = d.flags;
    let h = d.height.unwrap_or(HEIGHT);
    let foc = ui.spring(d.key, "focused", f32::from(u8::from(f.focused)), FOCUS).clamp(0.0, 1.0);
    let refd = ui.spring(d.key, "refused", f32::from(u8::from(f.refused)), REFUSE).clamp(0.0, 1.0);
    // The sketch's tilt, on the frame alone.
    let frame = canvas_with(move |[cw, ch], _| {
        let (w, h) = (cw - 2.0 * ROOM, ch - 2.0 * ROOM);
        let slab = moved(&cut(w, h, 7.0, 41), ROOM - LEFT, ROOM);
        let mut s = Shape::new();
        if refd > 0.001 {
            s = s.fill(moved(&slab, REFUSED.0 * refd, REFUSED.1 * refd), red().alpha(refd));
        }
        s.fill(moved(&slab, SHADOW.0, SHADOW.1), black().mix(cyan(), foc)).fill(inflate(&slab, 2.5), black()).fill(slab, paper())
    })
    .pin(Some(-ROOM), Some(-ROOM), Some(-ROOM), Some(-ROOM))
    .rotate(-0.006)
    .inert();
    let font = face(12.5);
    let editor = editor.font(font).ink(black()).selection(cyan()).plain(ui);
    // The text stops short of the slab's right end, which leans in at the bottom.
    let editor = row().w_full().h(h).pr(RIGHT).child(editor.h(h));
    let mut field = el().w_full().h(h).child(frame).child(editor);
    if f.empty && !d.placeholder.is_empty() {
        let hint = text(d.placeholder.to_owned()).font(font).color(hex("#555555")).truncate();
        field = field.child(row().pin(Some(TEXT_INSET), Some(0.0), Some(TEXT_INSET + RIGHT), Some(0.0)).center_y().inert().child(hint));
    }
    field
}

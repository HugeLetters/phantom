//! The text field: a dark pill, the keyboard's outline round it while it's typed in. What was refused has a wavy line
//! under it and a mark at the field's end, and the screen's note says why. Off, it's drained. It shows no hover. In a
//! list's row, over the name it stands in for, the pill starts nearer the name: a row's cell cuts what's further out.

use std::rc::Rc;

use rune::{Color, El, LineCap, Shape, canvas_with, el, icon, row, text};

use super::capsule::{Body, Inks};
use super::motion::{Doing, Motion, PAD, drawn};
use super::palette::Palette;
use kit::style::Sides;
use kit::{Editor, FieldData, FieldWiring, Ground, Icon, Role, Ui};

/// Where its text starts and ends, from its ends.
pub const TEXT: f32 = 14.0;
/// How tall it is where the screen doesn't say.
const HEIGHT: f32 = 28.0;
/// What the outline takes past its box.
pub const MARGIN: Sides = Sides { left: 4.0, top: 4.0, right: 4.0, bottom: 4.0 };
/// What a pill in a row gives up over and under it.
const IN_ROW: f32 = 2.0;
/// The room the refused mark takes at its end: its middle is that far in.
const MARK: f32 = 18.0;
const SIGN: f32 = 14.0;
/// How tall a cover of the text's end is, over a line of it.
const COVER: f32 = 20.0;
/// The room to type in that the editor keeps after what stands before the text.
const TYPING: f32 = 96.0;

/// The field's slot, in `pal`.
pub fn field(ui: &Ui, d: &FieldData, editor: Editor, wiring: &FieldWiring, pal: &Rc<Palette>) -> El {
    let inks = Inks::of(ui, pal);
    let (skin, c) = (&pal.skin, &pal.controls);
    let f = d.flags;
    let h = d.height.unwrap_or(HEIGHT);
    let body = if f.disabled { Body::pill(&inks).off(c) } else { Body::pill(&inks) };
    let ground = body.fill;
    let motion = Motion::of(ui, d.key, Doing { focused: f.focused && !f.disabled, ..Default::default() });
    let behind = drawn(ui, &motion, move |m, size| body.draw(m.at, size));
    // A name in a row starts the cell's padding in from where the cell cuts, and the outline has to be inside that.
    let in_row = ui.ground() == Ground::Chosen || !d.prefix.is_empty();
    let [side, over] = if in_row { [TEXT - ui.spacing().cell_pad + MARGIN.left, IN_ROW] } else { [0.0; 2] };
    let behind = el().pin(Some(side), Some(over), Some(side), Some(over)).inert().child(behind);
    let (ink, muted) = if f.disabled { (c.off_ink, c.off_ink) } else { (skin.ink, c.muted) };
    let refused = f.refused && !f.disabled;
    let editor = editor.ink(ink).selection(c.label).plain_after(ui, d.prefix, muted).h(h).grow(1.0).min_w(0.0);
    let editor = row().w_full().h(h).child(editor);
    let mut field = el().w_full().h(h).child(behind).child(editor);
    if f.empty && !d.placeholder.is_empty() {
        let hint = text(d.placeholder.to_owned()).font(ui.tokens().ty.ui_compact).color(muted).truncate();
        field = field.child(row().pin(Some(TEXT), Some(0.0), Some(TEXT), Some(0.0)).center_y().inert().child(hint));
    }
    if refused {
        let wrong = c.wrong;
        let (before, long) = typed(ui, d, wiring.value(), in_row);
        let wave = canvas_with(move |[w, h], _| wave([w, h], before, long, wrong)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let sign = icon(ui.icon(Icon::Error), SIGN).color(wrong).pin(None, Some((h - SIGN) / 2.0), Some(MARK - SIGN / 2.0), None);
        // The text ends where the wave does, clear of the sign: covered, as nothing in the field may move.
        let cover = el().pin(None, Some((h - COVER) / 2.0), Some(TEXT), None).size(2.0 * MARK - TEXT, COVER).fill(ground);
        let cover = cover.inert().a11y_hidden();
        field = field.child(cover).child(wave.inert().a11y_hidden()).child(sign.inert().a11y_hidden());
    }
    field
}

/// How wide what stands before the typed text is, and the text, `value`. The pane's fields are in the face of what they stand
/// in for: a file's name in its row, or the name over the details.
fn typed(ui: &Ui, d: &FieldData, value: &str, in_row: bool) -> (f32, f32) {
    let font = match ui.ground() {
        _ if in_row => ui.text(Role::Text, "").plain().font(),
        Ground::Panel => ui.text(Role::Title, "").plain().font(),
        _ => ui.tokens().ty.ui_compact,
    };
    let [before, long] = [d.prefix, value].map(|text| rune::text::measure(text, &[], font, None).0);
    (before, long)
}

/// A wavy line under a text `long` points long, after `before` points of what isn't typed.
fn wave([w, h]: [f32; 2], before: f32, long: f32, ink: Color) -> Shape {
    const WAVE: f32 = 5.0;
    if long <= 0.0 {
        return Shape::new();
    }
    let foot = h / 2.0 + 9.0;
    // As the editor cuts it, to keep room to type in.
    let start = TEXT + before.min(w - TYPING - 2.0 * TEXT).max(0.0);
    let end = (start + long).min(w - 2.0 * MARK);
    let mut wave = rune::Path::new().move_to([start, foot]);
    let mut x = start;
    while x < end {
        for up in [-1.5, 1.5] {
            wave = wave.quad_to([x + WAVE / 4.0, foot + up], [x + WAVE / 2.0, foot]);
            x += WAVE / 2.0;
        }
    }
    Shape::new().stroke_path(&wave, 1.4, LineCap::Butt, ink)
}

const _: () = assert!(MARGIN.left < PAD);

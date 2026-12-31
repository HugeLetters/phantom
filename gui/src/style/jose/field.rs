//! A field ([SPEC: Toolbar](../../../../design/persona5/SPEC.md#toolbar-1)): a strip of cream tape, its ends torn, hung a hair askew over its shadow,
//! with black letters. With the keyboard it's lit: a lemon glow round it and a lemon edge. Refused, it shakes its head.
//! Off, it's all faint.
//!
//! In a chosen row the tape is pasted flat on the row's flag. In place of the details pane's title, whose torrent is being
//! renamed, it hangs as the link field does, in the title's letters. The palette's is [`super::finder`]'s.

use rune::{Color, El, LineCap, Live, Shape, canvas_with, row, text};

use kit::blocks::Field;
use kit::{Editor, FieldData, FieldWiring, Glide, Ground, Moves, PLACEHOLDER_INSET, Spring, Ui};

use super::backdrop::behind;
use super::fonts::face;
use super::palette::{INK, LEMON, LEMON_GLOW, NAVY, TAPE};
use super::shapes::{Outline, halo, moved, tape, turned};
use super::text::on_flag;

const HEIGHT: f32 = 28.0;
const SIZE: f32 = 13.0;
/// How far the tape reaches past the field's box at its ends, where it's torn.
const PAST: [f32; 2] = [5.0, 6.0];
/// How far askew it hangs, in radians, and how far off level its ends are at most.
const ASKEW: f32 = 0.006;
const LEVEL: f32 = 1.5;
/// The placeholder's blue, and what's selected.
const HINT: u32 = 0x2b3f8c;
const MARKED: u32 = 0x2f6bff;

const LIGHT: Spring = Spring { omega: 17.0, zeta: 0.8 };
/// A shake: it swings about four times and settles.
const SHAKE: Spring = Spring { omega: 62.0, zeta: 0.18 };
const SHOVE: f32 = 260.0;

/// Its shake, as it's painted.
#[derive(Clone)]
struct Shakes {
    refused: Option<bool>,
    still: bool,
    swing: Glide,
    at: Live<[f32; 2]>,
}

impl Default for Shakes {
    fn default() -> Self {
        Shakes { refused: None, still: false, swing: Glide::default(), at: Live::new([0.0; 2]) }
    }
}

impl Moves for Shakes {
    fn step(&mut self, now: f64) -> bool {
        let x = if self.still { self.swing.land(0.0, now) } else { self.swing.toward(0.0, SHAKE, now) };
        // What's left of it past half a second no one sees.
        self.at.set([if x.abs() < 0.02 { 0.0 } else { x }, 0.0]);
        !self.swing.rests()
    }
}

/// The field's slot, over its `parent`'s.
pub fn field(ui: &Ui, d: &FieldData, editor: Editor, wiring: &FieldWiring, parent: &Field) -> El {
    let in_row = on_flag(ui);
    // The command palette's search row.
    if ui.ground() == Ground::Slip {
        return super::finder::field(ui, d, editor);
    }
    // One in a chosen item that isn't on the flag.
    if !in_row && ui.ground() == Ground::Chosen {
        return parent(ui, d, editor, wiring);
    }
    let f = d.flags;
    let amount = |name, on: bool| {
        let to = f32::from(u8::from(on));
        if ui.reduced_motion() { to } else { ui.spring(d.key, name, to, LIGHT).clamp(0.0, 1.0) }
    };
    let lit = amount("lit", f.focused && !f.disabled);
    // On a card its right end is in line with what else ends there.
    let right = if ui.ground() == Ground::Main { PAST[1] } else { 0.0 };
    let frame = if in_row { canvas_with(move |size, _| pasted(size)) } else { canvas_with(move |size, _| hung(size, right, lit)) };
    let hint = Color::srgb(HINT);
    let editor = editor.font(face(SIZE)).ink(Color::srgb(INK)).selection(Color::srgb(MARKED)).plain_after(ui, d.prefix, hint);
    let h = d.height.unwrap_or(if ui.ground() == Ground::Raised { kit::FIELD_HEIGHT } else { HEIGHT });
    let mut field = row().w_full().h(h).child(behind(frame)).child(editor.h(h));
    if f.empty && !d.placeholder.is_empty() {
        let words = text(d.placeholder.to_owned()).font(face(SIZE)).color(hint).truncate();
        field =
            field.child(row().pin(Some(PLACEHOLDER_INSET), Some(0.0), Some(PLACEHOLDER_INSET), Some(0.0)).center_y().inert().child(words));
    }
    let now = ui.clocks()[0];
    let shakes = ui.moves::<Shakes>(d.key, |s| {
        s.still = ui.reduced_motion();
        if s.refused.replace(f.refused) == Some(false) && f.refused {
            s.swing = Glide::going(0.0, SHOVE, now);
        }
    });
    let field = field.instant_changes().live_offset(&shakes.borrow().at);
    if f.disabled { field.opacity(0.45) } else { field }
}

/// The tape over what it hangs on, in the field's `w` × `h` box and `right` past it.
fn hung([w, h]: [f32; 2], right: f32, lit: f32) -> Shape {
    let left = PAST[0];
    let strip = moved(&tape(w + left + right, h, 41), -left, 0.0);
    let strip: Outline = turned(&strip, -ASKEW.min(LEVEL / (w / 2.0)), [w / 2.0, h / 2.0]);
    let mut shape = Shape::new().fill(moved(&strip, 2.0, 4.0), Color::BLACK.alpha(0.45));
    if lit > 0.003 {
        shape = halo(shape, &strip, 9.0, Color::srgb(LEMON_GLOW), 0.7 * lit);
    }
    shape = shape.fill(strip.clone(), Color::srgb(TAPE).alpha(0.95 + 0.05 * lit));
    if lit > 0.003 {
        shape = shape.stroke_with(strip, true, 2.0, LineCap::Round, Color::srgb(LEMON).alpha(lit));
    }
    shape
}

/// The tape on a row's flag: inside the row, under the name.
fn pasted([w, h]: [f32; 2]) -> Shape {
    let strip = moved(&tape(w + 8.0, h - 3.0, 23), -6.0, 1.5);
    Shape::new().fill(strip.clone(), Color::srgb(TAPE)).stroke_with(strip, true, 1.2, LineCap::Round, Color::srgb(NAVY))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refusal shakes it to both sides and leaves it where it was, within half a second; under Reduce Motion it stays.
    #[test]
    fn a_refused_field_shakes_and_comes_to_rest() {
        let swing = |still: bool| {
            let mut s = Shakes { still, swing: Glide::going(0.0, SHOVE, 0.0), ..Shakes::default() };
            let mut seen: Vec<f32> = Vec::new();
            for frame in 1..=60 {
                s.step(f64::from(frame) / 60.0);
                seen.push(s.at.get()[0]);
            }
            seen
        };
        let seen = swing(false);
        let [most, least] = [seen.iter().copied().fold(f32::MIN, f32::max), seen.iter().copied().fold(f32::MAX, f32::min)];
        assert!(most > 1.5 && least < -1.0 && most < 6.0, "{least} to {most}");
        assert!(seen[30..].iter().all(|x| x.abs() < 0.1), "still going after half a second: {seen:?}");
        assert!(swing(true).iter().all(|x| *x == 0.0));
    }
}

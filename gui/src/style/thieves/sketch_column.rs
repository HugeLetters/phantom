//! Design round (#1012), prototypes: a column's title under the pointer, pressed and dragged, two versions (`PT_COLUMN` = A
//! or B; else today's).

use rune::{Color, El, Shape, canvas, el, row};

use super::lettering::{self, Base};
use super::palette::{black, cyan, paper, red};
use super::shapes::{Zigzag, clip_convex, inflate, moved, turned};
use crate::ui::{Cut, GripData, Icon, Spring, Ui};

const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
const TAKEN: Spring = Spring { omega: 20.0, zeta: 0.62 };
const LEFT: Spring = Spring { omega: 26.0, zeta: 1.0 };
/// The dragged title keeps up with its place, and with the pointer.
const GOES: Spring = Spring { omega: 26.0, zeta: 0.75 };
const FOLLOWS: Spring = Spring { omega: 90.0, zeta: 1.0 };

fn title(ui: &Ui, d: &GripData, ink: Color, ground: Color) -> El {
    let glyphs = lettering::glyphs(d.title, d.title, Base::Geometric, 13.5, 18.0);
    let words = lettering::line(&glyphs, ink, ground, 18.0, Cut::Never);
    let mark = d.sorted.map(|up| rune::icon(ui.icon(if up { Icon::SortAscending } else { Icon::SortDescending }), 14.0).color(ink));
    let row = row().gap(2.0).center_y().child(words).children(mark);
    row.inert().a11y_hidden()
}

fn width(d: &GripData) -> f32 {
    lettering::width(&lettering::glyphs(d.title, d.title, Base::Geometric, 13.5, 18.0))
}

/// What's drawn over the column's title, in the grip's `w` × `h` box, and whether it lies over the other titles.
pub fn draw(ui: &Ui, d: &GripData) -> (El, bool) {
    let key = format!("column-grip-{}", d.key);
    let still = ui.reduced_motion();
    let amount = |name, on: bool, spring: Spring| {
        let to = f32::from(u8::from(on));
        if still { to } else { ui.spring(&key, name, to, spring) }
    };
    let hover = amount("hover", d.hovered && !d.dragging, HOVER).clamp(0.0, 1.0);
    let held = amount("held", d.pressed && !d.dragging, HOVER).clamp(0.0, 1.0);
    let taken = amount("taken", d.dragging, if d.dragging { TAKEN } else { LEFT });
    let b = super::option("PT_COLUMN") == "B";
    // Where it's drawn, from the list's left edge: its place, or, in B, the pointer's.
    let (w, h) = (d.width, d.height);
    let to = if b && d.dragging { d.at } else { d.start };
    let on = taken > 0.004;
    let x =
        if on || d.dragging { if still { to } else { ui.spring(&key, "x", to, if b && d.dragging { FOLLOWS } else { GOES }) } } else { to };
    let by = if d.dragging || on { x - d.start } else { 0.0 };
    // The title's own ends in the grip: 3 points in, after the cell's padding.
    let words = width(d);
    let x0 = if d.end { w - 3.0 - words - if d.sorted.is_some() { 14.0 } else { 0.0 } } else { 3.0 };
    let mut under = Shape::new();
    if hover > 0.001 {
        under = Zigzag { x0, x1: x0 + words, y: h - 6.8, pitch: 6.0, amp: 2.4 }.draw(under, 1.9 + 1.1 * held, red().alpha(hover));
    }
    let layer = |s: Shape| canvas(s).size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes().inert();
    let base = el().size(w, h).pin(Some(0.0), Some(0.0), None, None).inert().a11y_hidden();
    if !on {
        return (base.child(layer(under)), false);
    }
    let k = taken.max(0.0);
    let place = |title: El| {
        let line = row().size(w, h).center_y().px(3.0).pin(Some(0.0), Some(0.0), None, None).child(title);
        if d.end { line.justify_end() } else { line }
    };
    if b {
        // The place it left and will land in: cut out of the strip, down to the list's black.
        let hole = vec![[1.6, 5.8], [w - 0.6, 7.2], [w - 3.6, h - 3.4], [-1.6, h - 5.2]];
        let m = k.min(1.0);
        // The strip shows again under a title that has moved off, so the hole hides the letters there.
        let hole = Shape::new().fill(hole, black());
        // The title on a card of the strip's own paper, over the button's copies.
        let q = [[0.0, 3.0], [w + 2.0, 4.6], [w - 1.0, h - 1.0], [-3.0, h - 2.6]];
        let (mx, my) = (w / 2.0, h / 2.0);
        let turn = -0.045 * k;
        let card = turned(&q, turn, mx, my);
        let s = Shape::new()
            .fill(moved(&card, -4.8 * k, 0.4 * k), cyan())
            .fill(moved(&card, 4.8 * k, 3.8 * k), red())
            .fill(inflate(&card, 1.6 * m), black())
            .fill(card, paper());
        let words = el().size(w, h).pin(Some(0.0), Some(0.0), None, None).child(place(title(ui, d, black(), paper()))).rotate(turn);
        let lifted = el().size(w, h).pin(Some(by), Some(-3.0 * k), None, None).instant_changes().pixel_snap(false);
        return (base.child(layer(hole).opacity(m)).child(lifted.child(layer(s)).child(words)), true);
    }
    // A: the red of what's chosen, wiped in from the left; the title in off-white on it.
    let q = [[1.4, 0.0], [w + 4.6, 2.2], [w + 0.6, h - 0.2], [-4.4, h - 2.6]];
    let edge = -6.0 + (w + 14.0) * k.min(1.0);
    let wiped = clip_convex(&q, &[[-20.0, -9.0], [edge + 4.0, -9.0], [edge - 4.0, h + 9.0], [-20.0, h + 9.0]]);
    let sliver = [[w - 14.0, h * 0.3], [w + 9.4 * k, h * 0.36], [w + 5.6 * k, h - 1.4], [w - 14.0, h - 5.0]];
    let mut s = Shape::new();
    if k > 0.6 {
        s = s.fill(sliver.to_vec(), cyan().alpha(((k - 0.6) / 0.4).min(1.0)));
    }
    if wiped.len() > 2 {
        s = s.fill(wiped, red());
    }
    let shown =
        el().size(edge.clamp(0.0, w), h).pin(Some(0.0), Some(0.0), None, None).clip_rounded(0.0).child(place(title(ui, d, paper(), red())));
    (
        base.child(el().size(w, h).pin(Some(by), Some(0.0), None, None).instant_changes().pixel_snap(false).child(layer(s)).child(shown)),
        true,
    )
}

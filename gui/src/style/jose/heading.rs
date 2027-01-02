//! A section's title that folds it: the title as any other's, a small lemon arrow before it. Under the pointer, and with the
//! keyboard on it, a line runs out under its word, a star at its end, as under a column's title.

use rune::{Color, El, LineCap, Shape as Drawing, canvas_with, el, row};

use kit::wiring::Flags;
use kit::{HighlightData, HighlightWiring, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::palette::LEMON;
use super::shapes::star;

/// From the title's left end to its word, past the arrow: the arrow is 12 wide.
const WORD: f32 = 12.0;

pub fn heading(ui: &Ui, d: &HighlightData, mut content: El, wiring: &HighlightWiring) -> El {
    let a = amounts(ui, d.key, Flags { hovered: d.flags.hovered || d.flags.focused, ..Flags::default() });
    let over = a.over;
    let from = WORD + ui.spacing().s3;
    let drawn = canvas_with(move |[w, h], _| {
        let (mut shape, lemon) = (Drawing::new(), Color::srgb(LEMON));
        if over > 0.004 {
            let (y, end) = (h + 1.5, from + (w - from) * over);
            shape = shape.line([from, y], [end, y], 1.6, LineCap::Round, lemon).fill(star([end + 1.5, y], 3.6 * over, over * 2.4), lemon);
        }
        shape
    });
    // The arrow and the words, as wide as they are.
    if let Some(mut words) = content.children.pop() {
        if let Some(arrow) = words.children.first_mut() {
            let was = std::mem::replace(arrow, el());
            *arrow = was.color(Color::srgb(LEMON)).scale(1.0 + 0.2 * over).instant_changes();
        }
        content = content.child(row().child(words.child(behind(drawn))));
    }
    wiring.attach(content.no_focus_ring().instant_changes())
}

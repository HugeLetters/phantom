//! Phantom's column title: its words and sort mark, on a tint under the pointer, a stronger one while pressed or dragged.

use rune::El;

use kit::{TitleData, Ui};

pub fn column_title(ui: &Ui, d: &TitleData, place: El) -> El {
    let words = d.words(ui);
    let mark = d.mark(ui, words.ink());
    let place = place.radius(ui.tokens().radius.sm).hover(ui.tokens().c.hover);
    let place = if d.pressed() { place.fill(ui.colors().grip_active) } else { place };
    place.child(words.in_cell()).children(mark)
}

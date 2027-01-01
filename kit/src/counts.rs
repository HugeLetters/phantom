//! Counts worth a look: a few numbers about one thing, each with what it is (a torrent's Uploaded and Ratio). A look draws them
//! large through its slot; without one the screen has them as lines of its own.

use std::rc::Rc;

use rune::{El, el, row};

use super::{Ui, heard};

/// One of them: what finds it, what it is, and its value as the screen words it.
pub struct Count<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub value: &'a str,
}

/// How a look draws them, side by side.
#[derive(Clone)]
pub struct Counts {
    /// How tall they are.
    pub height: f32,
    pub apart: f32,
    /// One of them, by its place in the row.
    pub draw: Rc<dyn Fn(&Ui, usize, &Count) -> El>,
}

impl Ui {
    /// How the look draws them, if it has a way of its own.
    pub fn counts(&self) -> Option<&Counts> {
        self.blocks.counts.as_ref()
    }

    /// `all` in a row, as the look draws them. A screen reader hears what each is and its value, whatever a style's box holds.
    pub fn counts_row(&self, by: &Counts, all: &[Count]) -> El {
        let each = all.iter().enumerate().map(|(i, count)| {
            let said = [count.label, count.value].map(heard::said);
            let drawn = (by.draw)(self, i, count).a11y_hidden();
            el().key(count.key.to_owned()).children(said).child(drawn)
        });
        row().w_full().h(by.height).items_start().gap(by.apart).children(each.collect::<Vec<_>>())
    }
}

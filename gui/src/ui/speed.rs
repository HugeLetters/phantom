//! The Speed, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 15): how fast a torrent
//! comes down or goes up now, in its list's column. The look's slot ([`DrawSpeed`]) draws it from which way
//! it goes, the figure and the ground it's on ([`Ui::ground`]). [`phantom`] is Phantom's own.

use std::rc::Rc;

use rune::El;

use super::{Role, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Down,
    Up,
}

/// What a style draws a speed from.
pub struct SpeedData<'a> {
    /// Whose speed it is, the same for as long as it's shown.
    pub key: &'a str,
    pub way: Way,
    /// The figure with its unit; `None` while nothing goes that way.
    pub value: Option<&'a str>,
    /// What it says on hover, more than the figure does ([`client::display::bytes_finer`]): always,
    /// cut or whole. `None` where the figure is exact.
    pub finer: Option<&'a str>,
}

impl SpeedData<'_> {
    /// The words: the figure, or a dash for none.
    pub fn words(&self) -> &str {
        self.value.unwrap_or("–")
    }
}

/// Draws a speed at the end of its cell, cut where the column is narrower.
pub type DrawSpeed = Rc<dyn Fn(&Ui, &SpeedData) -> El>;

impl Ui {
    /// The speed one `way` of the torrent `key` stands for; no `value` is none.
    pub fn speed(&self, key: &str, way: Way, value: Option<&str>, finer: Option<&str>) -> El {
        (self.blocks.speed)(self, &SpeedData { key, way, value, finer })
    }
}

/// Phantom's: a figure like any other in its column.
pub(super) fn phantom(ui: &Ui, d: &SpeedData) -> El {
    let figure = ui.text(Role::Value, d.words()).column().in_cell();
    match d.finer {
        Some(finer) => figure.help(finer),
        None => figure,
    }
}

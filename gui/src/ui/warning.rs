//! The warning sign, part of the kit's Mark ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 9): what says
//! that something needs a look. The look's slot ([`DrawWarningSign`]) draws every one from what it's the sign of,
//! its size, and the ground it's on ([`Ui::ground`]). [`phantom`] is Phantom's own.

use std::rc::Rc;

use rune::{El, icon};

use super::{Icon, Tone, Ui};

/// What a warning sign is the sign of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warns {
    /// A state that holds now, after its status word: a torrent short of disk space.
    Status,
    /// What a line of text says, before it: a folder that can't be reached.
    Line,
    /// A message with more to read, beside its title: a notice.
    Notice,
}

/// What a style draws a warning sign from.
pub struct WarningData<'a> {
    /// Its element's key, its own in the window.
    pub key: &'a str,
    pub warns: Warns,
    /// How wide and tall it is among what's beside it. A style may draw past that, and takes no more room.
    pub size: f32,
}

/// Draws a warning sign.
pub type DrawWarningSign = Rc<dyn Fn(&Ui, &WarningData) -> El>;

impl Ui {
    /// The warning sign of `warns`, `size` points wide and tall.
    pub(crate) fn warning_sign(&self, key: &str, warns: Warns, size: f32) -> El {
        (self.blocks.warning_sign)(self, &WarningData { key, warns, size })
    }
}

/// Phantom's: the look's icon in its warning color.
pub(super) fn phantom(ui: &Ui, d: &WarningData) -> El {
    icon(ui.icon(Icon::Warning), d.size).color(ui.tone_color(Tone::Warning)).key(d.key.to_owned())
}

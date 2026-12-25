//! What a status is colored by, and its dot.

use rune::{Color, El, el};

use super::Ui;

/// What a piece of text or a status dot means, for the look to color: screens pick the tone,
/// only the building blocks turn it into a color, so a style can restyle each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    /// Secondary: a status, a placeholder, a file set Off.
    Muted,
    Good,
    /// Something changed that needs a look.
    Warning,
    /// Something's wrong and needs the user: an error, missing files.
    Error,
}

impl Ui {
    /// The color of text in `tone`.
    pub(crate) fn tone_color(&self, tone: Tone) -> Color {
        match tone {
            Tone::Normal => self.k.c.text_base,
            Tone::Muted => self.k.c.text_muted,
            Tone::Good => self.k.c.success.icon,
            Tone::Warning => self.k.c.warning.icon,
            Tone::Error => self.k.c.danger.icon,
        }
    }

    /// A dot in the color of `tone`, as the look draws it.
    pub fn status_dot(&self, tone: Tone) -> El {
        (self.blocks.status_dot)(self, tone)
    }
}

/// Phantom's status dot: a small disc.
pub(super) fn phantom_dot(ui: &Ui, tone: Tone) -> El {
    el().size(7.0, 7.0).radius(3.5).fill(ui.tone_color(tone))
}

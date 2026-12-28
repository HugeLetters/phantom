//! What a status is colored by, and its dot.

use std::rc::Rc;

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

    /// A dot in the color of `tone`, keyed `key`, as the look draws it.
    pub fn status_dot(&self, key: &str, tone: Tone) -> El {
        (self.blocks.status_dot.draw)(self, &StatusData { key, tone }).key(key.to_owned())
    }

    /// How wide [`Ui::status_dot`] is.
    pub fn status_dot_width(&self) -> f32 {
        self.blocks.status_dot.width
    }
}

/// What a style's slot draws a status dot from.
pub struct StatusData<'a> {
    /// The key of its local state ([`Ui::local`]).
    pub key: &'a str,
    pub tone: Tone,
}

/// Draws a status dot from its data ([`StatusDot`]).
pub type DrawStatusDot = Rc<dyn Fn(&Ui, &StatusData) -> El>;

/// How a style draws a status's mark, and how wide what it returns is, for a row that lays out round it.
#[derive(Clone)]
pub struct StatusDot {
    pub draw: DrawStatusDot,
    pub width: f32,
}

impl StatusDot {
    /// Phantom's: a small disc.
    pub(super) fn phantom_dot() -> StatusDot {
        const SIZE: f32 = 7.0;
        let draw = |ui: &Ui, d: &StatusData| el().size(SIZE, SIZE).radius(SIZE / 2.0).fill(ui.tone_color(d.tone));
        StatusDot { draw: Rc::new(draw), width: SIZE }
    }
}

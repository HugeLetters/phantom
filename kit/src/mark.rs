//! The mark, the kit's part 9 ([design/ui-kit.md](../../design/ui-kit.md) §2): a small thing that says a state by
//! its shape and color. The look's slot ([`DrawMark`]) draws every one from its data and the ground it's on
//! ([`Ui::ground`]).

use std::rc::Rc;

use rune::{El, el, icon};

use super::{Icon, Tone, Ui};

/// The shape of a mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A state with no shape of its own, at the size the look gives it.
    Dot,
    /// An icon, `size` points wide and tall among what's beside it. A style may draw past that, and takes no more room.
    Icon { icon: Icon, size: f32 },
}

/// What a style draws a mark from.
pub struct MarkData<'a> {
    /// Its element's key, its own in the window.
    pub key: &'a str,
    pub mark: Mark,
    pub tone: Tone,
    /// It's what's going on now, as a status says, not part of a message to read.
    pub live: bool,
}

/// Draws a mark.
pub type DrawMark = Rc<dyn Fn(&Ui, &MarkData) -> El>;

/// The plain mark: a small disc or the look's icon, in the color of its tone.
pub fn plain(ui: &Ui, d: &MarkData) -> El {
    let color = ui.tone_color(d.tone);
    match d.mark {
        Mark::Dot => el().size(7.0, 7.0).radius(3.5).fill(color),
        Mark::Icon { icon: of, size } => icon(ui.icon(of), size).color(color),
    }
}

impl Ui {
    /// The mark of `data`, as the look draws it, keyed as it says. The words beside it say what it stands for.
    pub fn mark(&self, data: MarkData) -> El {
        (self.blocks.mark)(self, &data).key(data.key.to_owned()).a11y_hidden()
    }
}

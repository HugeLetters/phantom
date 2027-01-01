//! Empty state: what an area says when it has nothing to show, and how to fill it.

use rune::text::{InlineAlign, InlineBox};
use rune::{Align, El, col, el};

use super::{Cut, Role, TextSize, Ui};

/// How high over the line a key's middle is, in the words' sizes: at the middle of a capital, so its letter stands on
/// their baseline.
const MIDDLE: f32 = 0.36;

impl Ui {
    /// `title` centred in the area, with `hint` below it, if there's one. `size`: [`TextSize::Large`] for an area that
    /// fills the window's list, [`TextSize::Regular`] for one in a pane. `keys` are the shortcuts `hint` names, each in
    /// brackets there and in the order it names them: a look that draws a key as a thing of its own
    /// ([`TextSlot::keys_apart`](super::TextSlot)) has it there instead.
    pub fn empty_state(&self, size: TextSize, title: &str, hint: &str, keys: &[&str]) -> El {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(self.spacing.s3)
            .px(self.spacing.s7)
            .child(self.text(Role::Message, title).size(size).build())
            .children((!hint.is_empty()).then(|| self.hint(hint, keys)))
    }

    /// `hint`, wrapped and centred, its `keys` drawn as keys where the look sets them apart. It's one text either way,
    /// so a line breaks between words, never in a key, and a screen reader hears the sentence as it's written.
    fn hint(&self, hint: &str, keys: &[&str]) -> El {
        let text = |words| self.text(Role::Detail, words).cut(Cut::Wrap);
        if keys.is_empty() || !self.blocks.text.keys_apart {
            return text(hint).build().align(Align::Center);
        }
        let middle = MIDDLE * text(hint).font().size;
        let (mut words, mut rest, mut drawn) = (String::new(), hint, Vec::new());
        for &key in keys {
            let Some((before, after)) = rest.split_once(&format!("({key})")) else { continue };
            words.push_str(before);
            let shown = self.text(Role::Key, key);
            let (w, h) = (shown.width(), shown.height());
            let room = InlineBox::new(w, h)
                .align(InlineAlign::Baseline)
                .baseline(h / 2.0 + middle)
                // A comma stays on its key's line.
                .keep_with_next(after.starts_with(|c: char| !c.is_whitespace()));
            drawn.push((words.len(), room, shown.build()));
            rest = after;
        }
        words.push_str(rest);
        let line = text(&words).build().align(Align::Center).label(hint);
        drawn.into_iter().fold(line, |line, (at, room, key)| line.inline(at, room, key.a11y_hidden()))
    }

    /// An area that has nothing to show because something is wrong: `title` centred, `hint` under it, and `action` under that, if there is one.
    pub fn unavailable_state(&self, title: &str, hint: El, action: Option<El>) -> El {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(self.spacing.s3)
            .px(self.spacing.s7)
            .child(self.text(Role::Message, title).large().build())
            .child(hint)
            .children(action.map(|action| el().mt(self.spacing.s3).child(action)))
    }
}

//! Empty state: what an area says when it has nothing to show, and how to fill it.

use rune::{El, col, el};

use super::{Role, TextSize, Ui};

impl Ui {
    /// `title` centred in the area, with `hint` below it, if there's one. `size`: [`TextSize::Large`] for an area that
    /// fills the window's list, [`TextSize::Regular`] for one in a pane.
    pub fn empty_state(&self, size: TextSize, title: &str, hint: &str) -> El {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(self.spacing.s3)
            .child(self.text(Role::Message, title).size(size).build())
            .children((!hint.is_empty()).then(|| self.text(Role::Detail, hint).build()))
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

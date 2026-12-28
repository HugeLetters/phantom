//! Empty state: what an area says when it has nothing to show, and how to fill it.

use rune::{El, col, el};

use super::{Role, Ui};

impl Ui {
    /// `title` centred in the area, with `hint` below it, if there's one.
    pub fn empty_state(&self, title: &str, hint: &str) -> El {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(self.spacing.s3)
            .child(self.text(Role::Heading, title).large().build())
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
            .child(self.text(Role::Heading, title).large().build())
            .child(hint)
            .children(action.map(|action| el().mt(self.spacing.s3).child(action)))
    }
}

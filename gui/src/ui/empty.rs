//! Empty state: what an area says when it has nothing to show, and how to fill it.

use rune::{El, col, el, text};

use super::Ui;

impl Ui {
    /// `title` centred in the area, with `hint` below it, if there's one.
    pub fn empty_state(&self, title: &str, hint: &str) -> El {
        col()
            .w_full()
            .h_full()
            .center()
            .gap(self.spacing.s3)
            .child(text(title.to_owned()).font(self.k.ty.body_medium).color(self.k.c.text_base))
            .children((!hint.is_empty()).then(|| text(hint.to_owned()).font(self.k.ty.text_small).color(self.k.c.text_muted)))
    }

    /// An area that has nothing to show because something is wrong: `title` centred, `hint` under it
    /// (wrapped, at most 420 points wide, none if empty), and `action` under that, if there is one.
    pub fn unavailable_state(&self, title: &str, hint: &str, action: Option<El>) -> El {
        let hint = (!hint.is_empty()).then(|| {
            text(hint.to_owned()).font(self.k.ty.text_small).color(self.k.c.text_muted).wrap().max_w(420.0).align(rune::Align::Center)
        });
        col()
            .w_full()
            .h_full()
            .center()
            .gap(self.spacing.s3)
            .px(self.spacing.s7)
            .child(text(title.to_owned()).font(self.k.ty.body_medium).color(self.k.c.text_base))
            .children(hint)
            .children(action.map(|action| el().mt(self.spacing.s3).child(action)))
    }
}

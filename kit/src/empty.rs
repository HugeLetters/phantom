//! Empty state: what an area says when it has nothing to show, and how to fill it.

use std::rc::Rc;

use rune::{El, col, el};

use super::{Role, TextSize, Ui, heard};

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

/// What an area that fills the window's list has nothing to show for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Nothing {
    /// There's nothing yet.
    #[default]
    Empty,
    /// What it would show is on its way.
    Waiting,
    /// It can't be had.
    Lost,
    /// The app has to start again to have it.
    Outdated,
}

/// What a look's own picture of it is drawn from ([`DrawNothing`]).
pub struct NothingData<'a> {
    pub key: &'a str,
    pub what: Nothing,
    pub title: &'a str,
    /// The hint under it, in a look and no wider than that.
    pub hint: &'a dyn Fn(&Ui, f32) -> El,
    pub action: Option<El>,
    /// The area's width and height.
    pub room: [f32; 2],
    /// Else it leaves, or is gone.
    pub shown: bool,
}

/// Draws an area with nothing to show, whole, in a place as large as the area; `None` once it has left. It's asked in every view.
pub type DrawNothing = Rc<dyn Fn(&Ui, &NothingData) -> Option<El>>;

impl Ui {
    /// Whether the look has its own picture of an area with nothing to show.
    pub fn draws_nothing(&self) -> bool {
        self.blocks.nothing.is_some()
    }

    /// That picture, over what the area shows while it leaves.
    pub fn nothing(&self, data: NothingData) -> Option<El> {
        // A screen reader hears the title once, however it's cut up, then the hint and the action.
        let hint = |ui: &Ui, room: f32| heard::whole((data.hint)(ui, room));
        let data = NothingData { hint: &hint, action: data.action.map(|action| heard::whole(el().child(action))), ..data };
        let drawn = self.blocks.nothing.as_ref().and_then(|draw| draw(self, &data))?;
        let drawn = heard::only(drawn);
        let place = el().key(data.key.to_owned()).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).instant_changes();
        let place = place.child(heard::said(data.title)).child(drawn);
        Some(if data.shown { place } else { place.inert().a11y_hidden() })
    }
}

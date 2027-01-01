//! The page cut: how a style ends a window's page of settings under its tabs
//! ([design/ui-kit.md](../../design/ui-kit.md) §2, part 1). With one, the page scrolls up to the window's top, behind
//! the tabs, and the slot erases what goes past an edge of its own shape: the window's background shows there. The edge never moves; what the
//! style draws along it may come and go as the page is scrolled past a threshold. Without one, as in
//! Phantom, the page ends in a straight line under the tabs' band.

use std::cell::Cell;
use std::rc::Rc;

use rune::{BlendMode, El, ScrollPos, el};

use super::Ui;

/// The scroll box of a window's page.
pub(super) const BODY: &str = "sheet-body";

/// What a page cut is drawn from, in the view's points.
pub struct PageCutData {
    pub window: [f32; 2],
    /// The tab bar's box, as Rune gives one: its left end, its top, its width and its height.
    pub tabs: [f32; 4],
    /// How far down the page's first row starts while the page isn't scrolled.
    pub rests: f32,
    /// The page is scrolled past the style's threshold ([`PageCut::past`]).
    pub past: bool,
}

impl PageCutData {
    /// Has `el`, drawn over the page, erase it where `el` is opaque, so the window's background shows there as it is.
    pub fn erases(&self, el: El) -> El {
        el.blend_mode(BlendMode::DstOut)
    }

    /// Makes `el`, a box over what's cut away, the window's: a press there drags the window, nothing under
    /// it is hovered or pressed, and the wheel scrolls the page. The slot covers all of it with these.
    pub fn above(&self, el: El) -> El {
        el.window_drag().wheel_scrolls(BODY)
    }
}

/// Draws over the rows and under the tabs, from the window's top left, in one layer with the page
/// ([`PageCutData::erases`]).
pub type DrawPageCut = Rc<dyn Fn(&Ui, &PageCutData) -> Vec<El>>;

/// How a style ends the page.
#[derive(Clone)]
pub struct PageCut {
    /// How far the page is scrolled when it counts as past, and how far back when it no longer does. Apart,
    /// so a finger resting there doesn't flicker it.
    pub past: [f32; 2],
    pub draw: DrawPageCut,
}

/// Where the page's window and tabs are, as laid out last.
#[derive(Clone, Copy)]
pub struct PageRoom {
    pub window: [f32; 2],
    /// `None` before the first layout.
    pub tabs: Option<[f32; 4]>,
    /// What the tabs' band gives up at its right, for the window's buttons.
    pub aside: f32,
}

impl Ui {
    /// Whether the look ends a window's page in a shape of its own.
    pub fn cuts_page(&self) -> bool {
        self.blocks.page_cut.is_some()
    }

    /// The scroll box `body`, whose first row rests `rests` down it, with the look's cut over it, to go under the tabs. The view is built once each
    /// time the page passes the threshold, and not otherwise as it scrolls.
    pub(super) fn cut_page(&self, cut: &PageCut, key: &str, room: PageRoom, rests: f32, body: El) -> El {
        let past = self.local::<Cell<bool>>(&format!("{key}\u{0}cut"));
        let (seen, locals, [out, back]) = (past.clone(), self.locals.clone(), cut.past);
        let body = body.on_scroll_offset(move |at: ScrollPos| {
            let seen = seen.borrow();
            let now = at.offset[1] >= if seen.get() { back } else { out };
            if seen.replace(now) != now {
                locals.keep_drawing();
            }
        });
        let drawn = room.tabs.map(|tabs| {
            let data = PageCutData { window: room.window, tabs, rests, past: past.borrow().get() };
            (cut.draw)(self, &data)
        });
        // No height of its own, so only what's drawn in it lies over the rows; and Rune fades in or out
        // nothing that comes or goes in it.
        let over = el().key("page-cut").pin(Some(0.0), Some(0.0), Some(0.0), None).h(0.0).instant_changes().paint_order(1);
        // A layer of its own, or what erases the page would erase the window's background too. On what's opaque,
        // as that is, this mode draws as the normal one does, which makes no layer.
        let page = el().key("page").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).blend_mode(BlendMode::SrcAtop);
        page.child(body).child(over.a11y_hidden().children(drawn.into_iter().flatten()))
    }
}

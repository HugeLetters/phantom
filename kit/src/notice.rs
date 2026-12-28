//! The notices' blocks (#87): the status bar's notice, a button of the newest's line, a pill with
//! how many there are and ›; a notice's mark; and the popover it opens in,
//! attached to the bar by a tail.

use rune::{El, ScrollSpec, col, el, icon, row, text};
use rune_kit::Placement;

use std::ops::Add;
use std::rc::Rc;

use super::button::ButtonData;
use super::float::{At, Beside, Close, Floating};
use super::warning::Warns;
use super::wiring::ButtonWiring;
use super::{Float, Icon, Role, Tone, Ui};
use crate::style::Sides;

/// Of the popover's padding (the look's `s5`), what's inside the scrolling body, so a focused
/// control's ring isn't cut off at its edges; what its pager takes of its height.
const RING_ROOM: f32 = 4.0;
/// [`RING_ROOM`] at the sides, where the look may also draw past a button (the × on the right).
const SIDE_ROOM: f32 = 8.0;
const HEAD_ROOM: f32 = 40.0;
/// The popover's width: as wide as the widest notice in the list needs, within these (the
/// minimum fits the pager and Dismiss all).
const MIN_WIDTH: f32 = 320.0;
const MAX_WIDTH: f32 = 480.0;
/// The share of the window the popover may take at most, so at the 640 pt minimum it leaves the list in view.
const WINDOW_SHARE: f32 = 0.7;
/// How far in from the popover's left end its tail is: over the mark in the bar's notice, which the popover starts
/// in line with ([`Ui::notice_button`]: the mark is 16 points wide, 6 in).
const TAIL_AT: f32 = 18.0;
/// Where the focus rests in the popover while on none of its controls.
pub const NOTICES_REST: &str = "notices-rest";

/// What the notices' popover holds ([`Ui::notice_panel`]).
pub struct NoticeParts {
    /// How wide the popover is ([`Ui::popover_width`]).
    pub width: f32,
    /// Stays over the content as it scrolls. `None`: no head, and no room kept for one.
    pub head: Option<El>,
    pub content: El,
}

/// The status bar's notice, as a style's slot gets it ([`super::blocks::Blocks::notice`]).
pub struct NoticeData {
    /// One line of text.
    pub line: El,
    /// The newest one's severity ([`Ui::notice_mark`]); none for a receipt.
    pub mark: Option<El>,
    /// How many notices there are, and the worst one's tone; none for one.
    pub count: Option<(String, Tone)>,
    /// How far across the bar it ends, 0 to 1.
    pub across: f32,
}

/// The status bar's notice as a style draws it: a button, keyed, wired and pressed as any ([`super::blocks::Button`]).
pub type NoticeSlot = Rc<dyn Fn(&Ui, &NoticeData, &ButtonData, &ButtonWiring) -> El>;

#[derive(Clone)]
pub struct DrawnNotice {
    pub draw: NoticeSlot,
    /// How much of the bar it takes besides its words, past what the bar keeps for a notice.
    pub room: f32,
}

impl Ui {
    /// How much of the bar the look's notice takes past what the bar keeps for one ([`DrawnNotice::room`]).
    pub fn notice_extra(&self) -> f32 {
        self.blocks.notice.as_ref().map_or(0.0, |n| n.room)
    }

    /// A button of the status bar's: its notice, keyed `notice`, or another (`key`): the `mark` of the newest's severity
    /// (none for a receipt), then its `line` (`notice-text`), one line of text; the `pill` (`notice-count`), a count tinted by the worst
    /// severity; and › (`notice-open`). It fills on hover. A control: Tab reaches it, with the
    /// look's focus ring, and the popover gives focus back to it. The line is a polite live
    /// region: VoiceOver reads a new one out once it's done speaking, and the focus stays put.
    ///
    /// A look that draws its own gets all of it as data ([`super::blocks::Blocks::notice`]).
    pub fn notice_button<S: 'static>(&self, key: &str, data: NoticeData, on_press: impl Fn(&mut S) + 'static) -> El {
        let NoticeData { line, mark, count, across } = data;
        let line = line.key(format!("{key}-text")).live_region(rune::LiveRegion::Polite);
        if let Some(drawn) = &self.blocks.notice {
            let (data, draw) = (NoticeData { line, mark, count, across }, drawn.draw.clone());
            let button = self.button(key, "").tab_stop().on_press(on_press);
            return button.drawn_by(move |ui, b, wiring| draw(ui, &data, b, wiring)).build().min_w(0.0).shrink();
        }
        let k = &self.k;
        let button = row()
            .key(key.to_owned())
            .gap(self.spacing.s3)
            .center_y()
            .h(self.spacing.status_line)
            .px(self.spacing.s3)
            .radius(k.radius.sm)
            .role("button")
            .focusable(true)
            .focus_ring(2.0, 2.0, k.c.border_focus)
            .min_w(0.0)
            .shrink()
            .children(mark)
            .child(line)
            .children(count.map(|(count, tone)| self.notice_pill(count, tone)))
            .child(self.sign(Icon::Into, &self.text(Role::Detail, "")).key(format!("{key}-open")));
        super::tab_stop(k.interactive(button)).on_press(on_press)
    }

    /// The bar's count of notices: a small oval, tinted by `tone`.
    fn notice_pill(&self, count: String, tone: Tone) -> El {
        let k = &self.k;
        let ink = self.tone_color(tone);
        el().key("notice-count")
            .h(self.spacing.count_h)
            .min_w(self.spacing.count_min_w)
            .px(self.spacing.count_pad)
            .radius(k.radius.lg.min(self.spacing.count_h / 2.0))
            .center()
            .fill(self.colors.count_fill(tone))
            .child(text(count).key("notice-count-text").font(k.ty.text_xsmall_medium.features("'tnum' 1")).color(ink))
    }

    /// A notice's mark, as the style draws its icon: ✓ done, ⚠ a warning, ⛔ an error, in `tone`.
    pub fn notice_mark(&self, mark: Icon, tone: Tone) -> El {
        match mark {
            Icon::Warning => self.warning_sign("notice-mark", Warns::Notice, 16.0),
            _ => icon(self.icon(mark), 16.0).key("notice-mark").color(self.tone_color(tone)),
        }
    }

    /// How wide the popover is for a list of notices: as the widest of them needs, within
    /// 320–480 points and no more than 70 % of the `window`'s width; the same on every page.
    pub fn popover_width(&self, needs: impl IntoIterator<Item = f32>, window: f32) -> f32 {
        let widest_allowed = MAX_WIDTH.min(window * WINDOW_SHARE);
        let least = MIN_WIDTH.min(widest_allowed);
        // At the widest nothing more is measured.
        let widest = needs
            .into_iter()
            .try_fold(least, |widest, need| if need < widest_allowed { Ok(need.max(widest)) } else { Err(widest_allowed) });
        widest.unwrap_or_else(|widest| widest)
    }

    /// How much of a popover `width` wide a notice's text gets: what's left of it beside the mark.
    pub fn notice_room(&self, width: f32) -> f32 {
        let sp = &self.spacing;
        width - (2.0 * sp.s5 + 2.0) - (16.0 + sp.s4) - 2.0
    }

    /// How wide one notice asks the popover to be: its widest line (its `title` that wide, its `lines` that),
    /// the mark, ×, and its `buttons` (each label with its hint) beside it, and the
    /// padding and border.
    pub fn notice_need(&self, title: f32, lines: impl IntoIterator<Item = f32>, buttons: &[(String, Option<String>)]) -> f32 {
        use rune::text::advance;
        let (k, sp) = (&self.k, &self.spacing);
        // Mark and its gap; × and its gap; the panel's padding and border.
        let (mark, cross, frame) = (16.0 + sp.s4, 8.0 + 24.0, 2.0 * sp.s5 + 2.0);
        let title = mark + title + cross;
        let texts = lines.into_iter().map(|line| mark + line);
        let row: f32 = buttons
            .iter()
            .map(|(label, hint)| {
                20.0 + advance(label, k.ty.small_medium) + hint.as_ref().map_or(0.0, |h| sp.s3 + advance(h, k.ty.text_xsmall)) + sp.s4
            })
            .sum();
        texts.chain([title, row]).fold(0.0, f32::max).add(frame)
    }

    /// A hairline across, `key`ed: under a popover's top row. `None` in a look that cuts what scrolls, whose line is there
    /// only once something is scrolled away under it ([`Ui::scroll_ends`]).
    pub fn rule(&self, key: &str) -> Option<El> {
        let rule = || el().key(key.to_owned()).w_full().h(1.0).fill(self.k.c.border_weak).a11y_hidden();
        (!self.blocks.backdrop.cuts_scroll).then(rule)
    }

    /// `trigger` (the bar's notice), with a panel above it while `open`, holding what `parts` builds with
    /// the panel's own `Ui`: a [`Float::Popover`] attached to it by a tail, at most `room` tall, its content
    /// scrolling past that. The panel goes into `layer`. It's modal: focus
    /// goes into it as it opens and stays there for Tab, and back to `trigger` once it closes.
    /// Escape and pressing outside it call `on_close`.
    #[allow(clippy::too_many_arguments)]
    pub fn notice_panel<S: 'static>(
        &self,
        key: &str,
        trigger: El,
        parts: impl FnOnce(&Ui) -> NoticeParts,
        room: f32,
        open: bool,
        on_close: impl Fn(&mut S) + 'static,
        on_key: impl Fn(&mut S, &rune::KeyEvent, &mut rune::Tx) -> bool + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let anchor = format!("{key}-trigger");
        let trigger = row().key(anchor.clone()).min_w(0.0).shrink().child(trigger).child(self.focus_goes_nowhere());
        if !open {
            return trigger;
        }
        let on_close: Rc<dyn Fn(&mut S)> = Rc::new(on_close);
        let at = At::Beside(Beside::new(&anchor, Placement::TopStart, self.spacing.tail + 4.0));
        self.floats(
            Floating { key, kind: Float::Popover { tail: Some(TAIL_AT) }, at },
            Close::Modal { press: on_close.clone(), escape: on_close },
            |ui| ui.notice_content(key, parts(ui), room, on_key),
            layer,
        );
        trigger
    }

    /// [`Ui::notice_panel`]'s panel, on the ground it makes.
    fn notice_content<S: 'static>(
        &self,
        key: &str,
        NoticeParts { width, head, content }: NoticeParts,
        room: f32,
        on_key: impl Fn(&mut S, &rune::KeyEvent, &mut rune::Tx) -> bool + 'static,
    ) -> El {
        let tallest = room.max(80.0);
        let head_room = if head.is_some() { HEAD_ROOM } else { 0.0 };
        // The body itself is bounded: a cap on the panel alone doesn't reach the scroll viewport.
        let scroll = format!("{key}-scroll");
        let body = col()
            .key(scroll.clone())
            .shrink()
            .min_h(0.0)
            .max_h(tallest - 2.0 * self.spacing.s5 - head_room)
            .scroll(ScrollSpec { stick_bottom: false })
            .px(SIDE_ROOM)
            .py(RING_ROOM)
            .child(content);
        let body =
            self.scroll_ends(key, self.leaves_scrolled(body, &scroll), Sides { left: SIDE_ROOM, right: SIDE_ROOM, ..Sides::default() });
        // Takes the focus of a button that left with its notice: in the panel, so its keys still work,
        // and pressing nothing.
        let rest = el()
            .key(NOTICES_REST)
            .absolute(0.0, 0.0)
            .size(1.0, 1.0)
            .focusable(true)
            .tab_index(-1)
            .focus_ring(0.0, 0.0, rune::Color::TRANSPARENT)
            .a11y_hidden();
        col()
            .key(format!("{key}-panel"))
            .role("dialog")
            .w(width)
            .max_h(tallest)
            .px(self.spacing.s5 - SIDE_ROOM)
            .py(self.spacing.s5 - RING_ROOM)
            .gap(self.spacing.s1)
            .children(head.map(|head| head.px(SIDE_ROOM)))
            .child(body)
            .child(rest)
            // Keys while the focus is anywhere in it, on its head, its body or itself.
            .on_key(on_key)
    }
}

//! A small note anchored under an element: `ui.note("add-note", trigger, "Why", open, close, &mut layer)`,
//! and the same note under a field that says why its text isn't allowed ([`Ui::tooltip_under`]).
//! It's as wide as its text, up to a maximum, where rune-kit's `Popover` is never narrower than a
//! dialog.

use rune::{El, col, el, row};
use rune_kit::Placement;

use std::rc::Rc;

use super::float::{At, Beside, Close, Floating};
use super::hover_tip::ROOM;
use super::{Float, Ground, Icon, Mark, MarkData, Role, Tone, Ui};

/// How long the pointer rests on an [`explained`](Ui::explained) control before its tooltip shows.
const EXPLAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(500);
/// The error icon of a [refusal](Ui::refusal), in points.
const ICON: f32 = 14.0;

/// Words with a longer form: `shown`, short, as they're drawn, and `whole`, which a screen reader hears. A plain
/// string is both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub shown: String,
    pub whole: String,
}

impl Said {
    /// `el`, which shows these words, heard whole.
    pub(super) fn heard(&self, el: El) -> El {
        if self.shown == self.whole { el } else { el.description(self.whole.clone()) }
    }
}

impl From<String> for Said {
    fn from(words: String) -> Said {
        Said { shown: words.clone(), whole: words }
    }
}

impl From<&str> for Said {
    fn from(words: &str) -> Said {
        words.to_owned().into()
    }
}

impl Ui {
    /// How Rune draws every `.help` tooltip: in nothing, where the look draws its own in the box Rune gives it
    /// ([`hover_tip`](super::hover_tip)); else the notices popover's fill, an edge that is the popover's
    /// in Light and about half as strong in Dark, and the corners and type of this file's notes, whose own edge is fainter. Told to Rune once a view
    /// (`cx.help_look(ui.help_look())`); on macOS it replaces AppKit's own tooltip.
    pub fn help_look(&self) -> rune::HelpLook {
        let ui = &*self.on(Ground::Slip);
        let k = &ui.k;
        let look = rune::HelpLook::system(false)
            .padding(self.spacing.s5, self.spacing.s3)
            // None: as wide as the window leaves (its width less the margins and padding), never cut; the
            // box is as wide as the text needs.
            .max_width(None)
            .gap(self.spacing.s2)
            .delay(EXPLAIN_AFTER.as_secs_f64());
        if self.draws_tooltips() {
            let nothing = rune::Color::TRANSPARENT;
            // The words that are drawn, whose box this is. Keys are words there too, a space apart.
            let font = ui.text(Role::Text, "").font();
            let (space, line) = rune::text::measure("\u{a0}", &[], font, None);
            return look
                .fill(nothing)
                .ink(nothing)
                .ring(0.0, nothing)
                .font(font)
                .margin(ROOM)
                .keycaps(nothing, nothing, font, false)
                .keycap_shape(line, 0.0, 0.0, space, space)
                .row_gap(0.0);
        }
        let cap = look.key;
        look.fill(ui.colors.raised_fill)
            .ink(k.c.text_base)
            // Keys in the text's own ink, at the system look's strengths: its own colors are for a light card.
            .keycaps(k.c.text_base.alpha(0.08), k.c.text_base.alpha(0.7), cap.font, cap.upper)
            .ring(1.0, ui.colors.tooltip_edge)
            .radius(k.radius.md)
            .font(k.ty.text_small)
            .shadows(k.elevation.md.iter().copied())
    }

    /// `trigger`, with a note of `message` under it while `open`. The note goes into `layer`,
    /// which the page hands to [`Ui::root`]; pressing outside it calls `on_close`. What's known
    /// before anything is sent (why a button is off, why the text can't be added) says so here,
    /// on the control clicked: a [refusal](Self::refusal), the same in Light and Dark.
    pub fn note<S: 'static>(
        &self,
        key: &'static str,
        trigger: El,
        message: &str,
        open: bool,
        on_close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let anchor = format!("{key}-trigger");
        let trigger = rune::row().key(anchor.clone()).child(trigger);
        if !open {
            return trigger;
        }
        self.tip(key, &anchor, Placement::Bottom, Close::Press(Rc::new(on_close)), |ui| ui.refusal(key, message), layer);
        trigger
    }

    /// A [`refusal`](Self::refusal) under the element keyed `anchor`, drawn earlier in
    /// `layer`, that takes no presses: it goes when its owner stops drawing it (a field's on the
    /// next keystroke).
    pub fn tooltip_under(&self, key: &str, anchor: &str, message: impl Into<Said>, layer: &mut Vec<El>) {
        let message = message.into();
        let body = |ui: &Ui| ui.refusal(key, &message.shown);
        self.tip::<()>(key, anchor, Placement::BottomStart, Close::Itself, body, layer);
        layer.push(self.heard_tip(key, anchor, Placement::BottomStart, &message));
    }

    /// `trigger`, which says what it does in a tooltip under it ([`tooltip_below`](Self::tooltip_below))
    /// once the pointer rests on it: `on_rest` hears it come to rest (`true`, after the same wait
    /// as macOS's) and leave (`false`). Screen readers hear `message` as its description.
    pub fn explained<S: 'static>(&self, trigger: El, message: &str, on_rest: impl Fn(&mut S, bool) + 'static) -> El {
        trigger
            .description(message.to_owned())
            .on_hover_change(move |s: &mut S, resting, _: &mut rune::Tx| on_rest(s, resting))
            .hover_delays(EXPLAIN_AFTER, std::time::Duration::ZERO)
    }

    /// A tooltip of `message` centred under the element keyed `anchor`, drawn earlier in `layer`,
    /// that takes no presses: an [`explained`](Self::explained) control's, while the pointer rests
    /// on it.
    pub fn tooltip_below(&self, key: &str, anchor: &str, message: impl Into<Said>, layer: &mut Vec<El>) {
        let message = message.into();
        let body = |ui: &Ui| ui.tooltip(key, &message.shown);
        self.tip::<()>(key, anchor, Placement::Bottom, Close::Itself, body, layer);
        layer.push(self.heard_tip(key, anchor, Placement::Bottom, &message));
    }

    /// What a screen reader gets of a tip that takes no pointer: such a tip is inert, and Rune tells of nothing inert.
    fn heard_tip(&self, key: &str, anchor: &str, placement: Placement, message: &Said) -> El {
        let heard = el().key(format!("{key}-heard")).size(1.0, 1.0).role("tooltip").label(message.whole.clone());
        Beside::new(anchor, placement, 4.0).place(self, heard, false)
    }

    /// What a [refusal](Self::refusal_line) says in a note under what it's about: Add's, a refused name in
    /// Rename, Move/Place, New Folder, a file's Rename…
    fn refusal(&self, key: &str, message: &str) -> El {
        // The text keeps the room it had before the icon came.
        let line = self.refusal_line(format!("{key}-icon"), None, message, Some(3));
        self.tip_body(key, line, self.spacing.note + ICON + self.spacing.s3)
    }

    /// The sign before a line that says what's wrong now with what's set: a setting's warning note, the
    /// default folder's.
    pub fn warning_sign(&self, key: &str) -> El {
        let mark = Mark::Icon { icon: Icon::Warning, size: ICON };
        self.mark(MarkData { key, mark, tone: Tone::Warning, live: false })
    }

    /// A [refusal](Self::refusal)'s line without a surface: the error icon (keyed `icon_key`) before
    /// the text (keyed `text_key`, if any), in at most `lines` lines (all it needs, if none). A setting's note under its label
    /// (`setting_row`) is this line, so a note about text that isn't allowed looks the same in a
    /// tooltip and in a row.
    pub(super) fn refusal_line(&self, icon_key: String, text_key: Option<String>, message: &str, lines: Option<usize>) -> El {
        let mark = Mark::Icon { icon: Icon::Error, size: ICON };
        let mark = self.mark(MarkData { key: &icon_key, mark, tone: Tone::Error, live: false });
        let message = self.text(Role::Text, message).build().shrink().min_w(0.0);
        let message = match lines {
            Some(lines) => message.max_lines(lines),
            None => message.wrap(),
        };
        let message = match text_key {
            Some(key) => message.key(key),
            None => message,
        };
        row().gap(self.spacing.s3).center_y().child(mark).child(message)
    }

    /// A tooltip's words, in the text's own color, as wide as they are up to the style's `note`.
    /// No tint and no error color: it says what's so, it isn't an alarm.
    fn tooltip(&self, key: &str, message: &str) -> El {
        self.tip_body(key, self.text(Role::Text, message).build().max_lines(3), self.spacing.note)
    }

    pub(super) fn tip_body(&self, key: &str, line: El, widest: f32) -> El {
        col().key(format!("{key}-content")).role("tooltip").max_w(widest).px(self.spacing.s5).py(self.spacing.s3).child(line)
    }

    /// Floats a note's `body` beside the element keyed `anchor`: 4 points under it.
    fn tip<S: 'static>(
        &self,
        key: &str,
        anchor: &str,
        placement: Placement,
        close: Close<S>,
        body: impl FnOnce(&Ui) -> El,
        layer: &mut Vec<El>,
    ) {
        self.floats(Floating { key, kind: Float::Tip, at: At::Beside(Beside::new(anchor, placement, 4.0)) }, close, body, layer);
    }
}

//! A small note anchored under an element: `ui.note("add-note", trigger, "Why", open, close, &mut layer)`,
//! and the same note under a field that says why its text isn't allowed ([`Ui::tooltip_under`]).
//! It's as wide as its text, up to a maximum, where rune-kit's `Popover` is never narrower than a
//! dialog.

use client::display::Sentence;
use rune::{El, col, icon, row};
use rune_kit::{Placement, popover, scrim};

use super::{Ground, Icon, Role, Ui, note_words};

/// How long the pointer rests on an [`explained`](Ui::explained) control before its tooltip shows.
const EXPLAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(500);
/// The widest a note gets before its text wraps; its space either side of the text is the look's
/// `s5`.
const MAX_WIDTH: f32 = 320.0;
/// The error icon of a [refusal](Ui::refusal), in points.
const ICON: f32 = 14.0;

impl Ui {
    /// How Rune draws every `.help` tooltip: the notices popover's fill, an edge that is the popover's
    /// in Light and about half as strong in Dark, and the corners and type of this file's notes, whose own edge is fainter. Told to Rune once a view
    /// (`cx.help_look(ui.help_look())`); on macOS it replaces AppKit's own tooltip.
    pub fn help_look(&self) -> rune::HelpLook {
        let ui = &*self.on(Ground::Raised);
        let k = &ui.k;
        rune::HelpLook::system(false)
            .fill(ui.raised_fill())
            .ink(k.c.text_base)
            .ring(1.0, ui.tooltip_edge())
            .radius(k.radius.md)
            .padding(self.spacing.s5, self.spacing.s3)
            .font(k.ty.text_small)
            // None: as wide as the window leaves (its width less the margins and padding), never cut; the
            // box is as wide as the text needs.
            .max_width(None)
            .gap(self.spacing.s2)
            .delay(EXPLAIN_AFTER.as_secs_f64())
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
        on_close: impl Fn(&mut S) + Clone + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let anchor = format!("{key}-trigger");
        let trigger = rune::row().key(anchor.clone()).child(trigger);
        if !open {
            return trigger;
        }
        self.float(Ground::Raised, layer, |ui, layer| {
            layer.push(scrim(format!("{key}-scrim"), on_close));
            layer.push(popover::anchored(&ui.k, ui.refusal(key, message), &anchor, Placement::Bottom, 4.0));
        });
        trigger
    }

    /// A [`refusal`](Self::refusal) under the element keyed `anchor`, drawn earlier in
    /// `layer`, that takes no presses: it goes when its owner stops drawing it (a field's on the
    /// next keystroke).
    pub fn tooltip_under(&self, key: &str, anchor: &str, message: impl Into<Sentence>, layer: &mut Vec<El>) {
        let message = message.into();
        let shown = note_words(&message);
        self.float(Ground::Raised, layer, |ui, layer| {
            let tip = ui.heard(ui.refusal(key, &shown), &shown, &message).inert();
            layer.push(popover::anchored(&ui.k, tip, anchor, Placement::BottomStart, 4.0));
        });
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
    pub fn tooltip_below(&self, key: &str, anchor: &str, message: impl Into<Sentence>, layer: &mut Vec<El>) {
        let message = message.into();
        let shown = note_words(&message);
        self.float(Ground::Raised, layer, |ui, layer| {
            let tip = ui.heard(ui.tooltip(key, &shown), &shown, &message).inert();
            layer.push(popover::anchored(&ui.k, tip, anchor, Placement::Bottom, 4.0));
        });
    }

    /// The one look of every "this text isn't allowed" note (Add's, a refused name in Rename,
    /// Move/Place, New Folder, a file's Rename…): the tooltip's surface with the error icon before
    /// its text. The text stays the text color, it says what's so; only the icon is the error's.
    fn refusal(&self, key: &str, message: &str) -> El {
        let k = &self.k;
        // The text keeps the room it had before the icon came.
        let gap = self.spacing.s3;
        let line = self.refusal_line(format!("{key}-icon"), None, message, Some(3));
        let body = col()
            .key(format!("{key}-content"))
            .role("tooltip")
            .max_w(MAX_WIDTH + ICON + gap)
            .px(self.spacing.s5)
            .py(self.spacing.s3)
            .child(line);
        popover::raised(k, body, k.radius.md).border(1.0, self.colors.border_on_page)
    }

    /// A [refusal](Self::refusal)'s line without a surface: the error icon (keyed `icon_key`) before
    /// the text (keyed `text_key`, if any), in at most `lines` lines (all it needs, if none). A setting's note under its label
    /// (`setting_row`) is this line, so a note about text that isn't allowed looks the same in a
    /// tooltip and in a row.
    pub(super) fn refusal_line(&self, icon_key: String, text_key: Option<String>, message: &str, lines: Option<usize>) -> El {
        let k = &self.k;
        let mark = icon(self.icon(Icon::Error), ICON).color(k.c.danger.icon).key(icon_key);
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

    /// The tooltip's surface: raised, in the text's own color, as wide as its text up to
    /// [`MAX_WIDTH`]. No tint and no error color: it says what's so, it isn't an alarm.
    fn tooltip(&self, key: &str, message: &str) -> El {
        let k = &self.k;
        let look = self.text(Role::Text, message);
        let message = self.signed(message, look.font(), look.ink()).max_lines(3);
        let body =
            col().key(format!("{key}-content")).role("tooltip").max_w(MAX_WIDTH).px(self.spacing.s5).py(self.spacing.s3).child(message);
        popover::raised(k, body, k.radius.md).border(1.0, self.colors.border_on_page)
    }
}

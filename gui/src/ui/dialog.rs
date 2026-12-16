//! A modal dialog over the window: `ui.dialog("clash", title, body, foot, close, on_key, &mut layer)`.
//! Its title is the question it asks; there's no message under it: what each choice does is its
//! tooltip. Its buttons are a [`DialogButtons`]: placed by role, so no dialog orders its own.

use rune::{El, KeyEvent, Tx, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, popover};

use super::Ui;

/// The widest a dialog gets.
const WIDTH: f32 = 520.0;

/// A dialog's buttons by role; [`Ui::dialog`] and [`Ui::over_sheet`] place them, so no dialog
/// orders its own. They stay together at the right: the dialog's own action (its verb: Replace, Open,
/// Move…) rightmost, where the eye ends, Cancel just left of it. Which of the two is the default (the
/// bright button, the focus, Return) is the caller's: the safe choice, which may be Cancel.
///
/// A dialog with several other actions besides its verb (the clash dialog's Replace, Use existing)
/// sets them apart as a group at the far left; one other action (New Folder…) sits left of Cancel
/// with the rest, never alone at the left, so a two-button dialog is never split in two.
pub struct DialogButtons {
    verb: El,
    cancel: Option<El>,
    others: Vec<El>,
    above: Option<El>,
}

impl DialogButtons {
    /// The dialog's own action: rightmost.
    pub fn new(verb: El) -> Self {
        Self { verb, cancel: None, others: Vec::new(), above: None }
    }

    /// Cancel, just left of the verb.
    pub fn cancel(mut self, cancel: El) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Another action, left of Cancel; with two or more, a group at the far left, in the order given.
    pub fn other(mut self, button: El) -> Self {
        self.others.push(button);
        self
    }

    /// Another action if there is one (a sheet's own).
    pub(super) fn other_all(mut self, button: Option<El>) -> Self {
        self.others.extend(button);
        self
    }

    /// `line` (a checkbox) over the row of buttons, at the left.
    pub fn above(mut self, line: Option<El>) -> Self {
        self.above = line;
        self
    }
}

impl Ui {
    /// A dialog keyed `<key>-dialog`, in `layer` (which the page hands to [`Ui::root`]): `title`,
    /// wrapped, the question it asks, then `body`, then `foot` along its bottom. It's modal: the
    /// window under it takes nothing, keys while the focus is in it go to `on_key` first, and
    /// Escape or its × calls `on_close`. In Dark it's lighter than the window, with a hairline
    /// border, so it stands out from what it covers.
    #[allow(clippy::too_many_arguments)]
    pub fn dialog<S: 'static>(
        &self,
        key: &str,
        title: &str,
        body: El,
        foot: DialogButtons,
        on_close: impl Fn(&mut S) + Clone + 'static,
        on_key: impl Fn(&mut S, &KeyEvent, &mut Tx) -> bool + 'static,
        layer: &mut Vec<El>,
    ) {
        let k = &self.k;
        let c = &k.c;
        let close = on_close.clone();
        let close_on_return = on_close.clone();
        let dismiss = IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .label("Close")
            .build(k)
            .key("close")
            .on_press(close)
            // With the focus, Return presses it, rather than the dialog's own default.
            .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                let enter = matches!(ev.key, rune::Key::Enter) && ev.mods == rune::Mods::default();
                if enter {
                    close_on_return(s);
                }
                enter
            })
            .size(self.spacing.dismiss, self.spacing.dismiss)
            .mt(-2.0)
            .mr(-2.0);
        let title = text(title.to_owned()).key(format!("{key}-title")).font(k.ty.ui_medium.lh(20.0)).color(c.text_base).wrap();
        let head =
            row().key("header").w_full().gap(self.spacing.s6).items_start().child(col().grow(1.0).min_w(0.0).child(title)).child(dismiss);
        let panel = col()
            .key(format!("{key}-dialog"))
            .role("dialog")
            .w_full()
            .max_w(WIDTH)
            .padding(self.spacing.s7)
            .gap(self.spacing.dialog_gap)
            .child(head)
            .child(body)
            .child(self.dialog_buttons(foot))
            .on_key(on_key);
        // Dark: a wash of the text's color over the raised surface, lifting it off the window.
        let panel = match self.colors.dialog_wash {
            Some(wash) => panel.radius(k.radius.lg).fill(wash),
            None => panel,
        };
        let surface = popover::raised(k, panel, k.radius.lg);
        let surface = match self.colors.dialog_fill {
            Some(fill) => surface.fill(fill),
            None => surface,
        };
        let surface = surface.border(1.0, self.colors.dialog_edge);
        let surface = surface.modal(true, on_close).modal_click_outside(false).token_motion(k.motion.overlay);
        layer.push(el().key(format!("{key}-scrim")).absolute(0.0, 0.0).w_full().h_full().fill(c.scrim).a11y_hidden());
        layer.push(el().key(format!("{key}-layer")).absolute(0.0, 0.0).w_full().h_full().padding(self.spacing.s7).center().child(surface));
    }

    /// The row of a dialog's or sheet's buttons, keyed `buttons` (its row `choices`), with the line over it, if any.
    pub(super) fn dialog_buttons(&self, b: DialogButtons) -> El {
        // Several other actions form a group at the left; one joins Cancel and the verb.
        let (apart, beside) = if b.others.len() > 1 { (b.others, Vec::new()) } else { (Vec::new(), b.others) };
        let row = row()
            .key("choices")
            .w_full()
            .gap(self.spacing.s4)
            .center_y()
            .children(apart)
            .child(el().grow(1.0).min_w(0.0))
            .children(beside)
            .children(b.cancel)
            .child(b.verb);
        col().key("buttons").w_full().gap(self.spacing.s5).children(b.above).child(row)
    }

    /// A labelled checkbox in a dialog; a press calls `on_toggle`, which flips it in the app's state.
    pub fn checkbox<S: 'static>(&self, key: &str, label: &str, on: bool, on_toggle: impl Fn(&mut S) + 'static) -> El {
        rune_kit::Checkbox::new(on).label(label).on_toggle(on_toggle).build(&self.k).key(key.to_owned())
    }

    /// How wide a line of a dialog's body is in a window of `window` (width, height), if known: the dialog
    /// is as wide as [`WIDTH`] or the window less its margin, less its own padding.
    pub fn dialog_room(&self, window: Option<(f32, f32)>) -> f32 {
        let s7 = self.spacing.s7;
        window.map_or(WIDTH, |(w, _)| WIDTH.min(w - 2.0 * s7)) - 2.0 * s7
    }

    /// A dynamic value in a dialog (a path, a name), muted, on one line in `room` points: cut when too
    /// long, with the whole value in a tooltip while it's cut. A path keeps its file name and its folder
    /// and cuts the start ([`shorten_path`](super::shorten_path)); any other text is cut in its middle.
    pub fn dialog_value(&self, value: &str, room: f32) -> El {
        let k = &self.k;
        let fits = |t: &str| self.caption_fits(t, room);
        let shown = match value.contains('/') {
            true => super::shorten_path(value, fits),
            false => super::shorten_middle(value, fits),
        };
        let line = text(shown.clone()).font(k.ty.text_small).color(k.c.text_muted).truncate_middle().shrink().min_w(0.0);
        // If rune cuts it too (the room is an estimate), its own tooltip shows the whole.
        match shown == value {
            true => line.help_when_truncated(value),
            false => line.help(value),
        }
    }

    /// `names` one to a line, each cut in the middle where it's too long for the dialog (whole on
    /// hover), then `more` under them when there is any.
    pub fn dialog_names(&self, key: &str, names: &[String], more: Option<String>) -> El {
        let room = WIDTH - 2.0 * self.spacing.s7;
        let lines = names.iter().map(|name| {
            let shown = super::shorten_middle(name, |t| self.caption_fits(t, room));
            let line = text(shown.clone()).font(self.k.ty.text_small).color(self.k.c.text_base).max_lines(1);
            if shown == *name { line } else { line.help(name.clone()) }
        });
        let more = more.map(|m| self.dialog_line(&m).key(format!("{key}-more")));
        col().key(key.to_owned()).w_full().gap(self.spacing.s2).children(lines).children(more)
    }

    /// A line of a dialog's text, muted.
    pub fn dialog_line(&self, line: &str) -> El {
        let k = &self.k;
        text(line.to_owned()).font(k.ty.text_small).color(k.c.text_muted).max_lines(1)
    }
}

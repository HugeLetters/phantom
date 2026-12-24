//! A modal dialog over the window: `ui.dialog(asks, |ui| (body, foot), close, on_key, &mut layer)`.
//! Its title is the question it asks; there's no message under it: what each choice does is its
//! tooltip. Its buttons are a [`DialogButtons`]: placed by role, so no dialog orders its own.

use std::rc::Rc;

use rune::{El, KeyEvent, Tx, col, el, row, text};

use super::Ui;
use super::surface::{Acts, Level, SurfaceData, SurfaceParts, SurfacePlace};

/// The widest a dialog gets.
const WIDTH: f32 = 520.0;

/// A dialog's buttons by role; [`Ui::dialog`] and [`Ui::over_sheet`] place them, so no dialog
/// orders its own. They stay together at the right: the dialog's own action (its verb: Replace, Open,
/// Move…) rightmost, where the eye ends, Cancel just left of it. Which of the two is the default (the
/// bright button, the focus, Return) is the caller's: the safe choice, which may be Cancel.
///
/// Actions that don't answer the dialog (New Folder…, Show in list, Use existing: they act inside it
/// or are side choices) sit apart at the far left, even a single one. The verb and Cancel are never
/// split apart.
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

    /// An action that doesn't answer the dialog, apart at the far left, in the order given.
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

/// What a dialog asks: the question, and what of the window it has.
#[derive(Clone, Copy)]
pub struct Asks<'a> {
    /// Names its elements: `<key>-dialog`.
    pub key: &'a str,
    pub title: &'a str,
    /// The file's or torrent's name in the title: what a style cuts where the title is too long.
    pub name: Option<&'a str>,
    /// The window's size, when known.
    pub window: Option<(f32, f32)>,
}

impl Asks<'_> {
    fn surface(&self) -> SurfaceData<'_> {
        SurfaceData {
            key: self.key,
            level: Level::Modal,
            place: SurfacePlace::Dialog,
            window: self.window,
            top: 0.0,
            width: WIDTH,
            title: self.title,
            name_in_title: self.name.and_then(|name| self.title.find(name).map(|at| at..at + name.len())),
            gone: 0.0,
        }
    }
}

impl Ui {
    /// A dialog, in `layer` (which the page hands to [`Ui::root`]): the question it asks, then the body
    /// and, along its bottom, the buttons `content` builds with the dialog's own `Ui`, in the look's
    /// [`super::Surface`]. It's modal: the window under it takes nothing, keys while the focus is in it
    /// go to `on_key` first, and Escape or its × calls `on_close`.
    pub fn dialog<S: 'static>(
        &self,
        asks: Asks,
        content: impl FnOnce(&Ui) -> (El, DialogButtons),
        on_close: impl Fn(&mut S) + 'static,
        on_key: impl Fn(&mut S, &KeyEvent, &mut Tx) -> bool + 'static,
        layer: &mut Vec<El>,
    ) {
        let parts = |ui: &Ui| {
            let (body, foot) = content(ui);
            SurfaceParts { body, buttons: ui.dialog_buttons(foot) }
        };
        self.surface(&asks.surface(), parts, Acts { on_close: Rc::new(on_close), on_key: Rc::new(on_key) }, layer);
    }

    /// How tall a list in a dialog's body may be before it scrolls: what the look's frame leaves of
    /// the window, less `beside` (what else is in the body), within `least` and `most`.
    pub fn dialog_list(&self, asks: Asks, beside: f32, least: f32, most: f32) -> f32 {
        asks.window.map_or(most, |(_, h)| (h - self.surface_room(&asks.surface()).taken - beside).clamp(least, most))
    }

    /// The row of a dialog's or sheet's buttons, keyed `buttons` (its row `choices`), with the line over it, if any.
    pub(super) fn dialog_buttons(&self, b: DialogButtons) -> El {
        let row = row()
            .key("choices")
            .w_full()
            .gap(self.spacing.s4)
            .center_y()
            .children(b.others)
            .child(el().grow(1.0).min_w(0.0))
            .children(b.cancel)
            .child(b.verb);
        col().key("buttons").w_full().gap(self.spacing.s5).children(b.above).child(row)
    }

    /// A labelled checkbox in a dialog ([`Ui::toggle`]); a press calls `on_toggle`, which flips it in
    /// the app's state.
    pub fn checkbox<S: 'static>(&self, key: &str, label: &str, on: bool, on_toggle: impl Fn(&mut S) + 'static) -> El {
        self.toggle(key, label, on, super::ToggleKind::Checkbox).tab_stop().on_toggle(on_toggle).build()
    }

    /// How wide a line of a dialog's body is in a window of `window` (width, height), if known:
    /// what the look's frame leaves.
    pub fn dialog_room(&self, window: Option<(f32, f32)>) -> f32 {
        self.surface_room(&Asks { key: "", title: "", name: None, window }.surface()).width
    }

    /// A dynamic value in a dialog that isn't a path (a name), muted, on one line in `room` points: cut in
    /// its middle when too long, with the whole value in a tooltip while it's cut. A path is [`Ui::path`]'s.
    pub fn dialog_value(&self, value: &str, room: f32) -> El {
        let k = &self.k;
        let shown = super::shorten_middle(value, |t| self.caption_fits(t, room));
        let line = text(shown.clone()).font(k.ty.text_small).color(k.c.text_muted).truncate_middle().shrink().min_w(0.0);
        // If rune cuts it too (the room is an estimate), its own tooltip shows the whole.
        match shown == value {
            true => line.help_when_truncated(value),
            false => line.help(value),
        }
    }

    /// Small text in a dialog, `muted` or not, one line that never shrinks.
    pub fn dialog_small(&self, s: &str, muted: bool) -> El {
        let k = &self.k;
        text(s.to_owned()).font(k.ty.text_small).color(if muted { k.c.text_muted } else { k.c.text_base })
    }

    /// `names` one to a line, each cut in the middle where it's too long for the dialog (whole on
    /// hover), then `more` under them when there is any.
    pub fn dialog_names(&self, key: &str, names: &[String], more: Option<String>, window: Option<(f32, f32)>) -> El {
        let room = self.dialog_room(window);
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

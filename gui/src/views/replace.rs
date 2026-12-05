//! The dialog Resume asks in at Files don't match (rule 4): "Replace your files with the torrent's?
//! Yours go to the Trash." (with "· 1 of 3" among several), the torrent's name under it, "Apply to
//! the remaining N" when more are to be asked, and Cancel (the default, Return) and Replace. Escape
//! or × is Cancel, which skips only this torrent. It's modal as the clash dialog is.

use client::display;
use rune::{El, KeyEvent, Tx, col, el, row};

use super::clash::return_does;
use crate::model::Phantom;
use crate::model::replacing::{answer, apply_to_rest, shown};
use crate::ui::Ui;

/// The dialog, in `layer`, while it's drawn.
pub fn overlay(s: &Phantom, ui: &Ui, layer: &mut Vec<El>) {
    let Some(ask) = shown(s) else { return };
    let [cancel, replace] = display::torrents::replace_choices();
    let title = display::moving::clash_title(display::torrents::replace_question(), ask.at(), ask.of());
    // A button with the focus takes Return itself and presses; with none, Return is Cancel.
    let presses =
        |button: El, yes: bool| button.on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer(s, yes)));
    let cancel = presses(
        ui.button("replace-cancel", cancel).primary().first_focus(true).on_press(|s: &mut Phantom| answer(s, false)).build(),
        false,
    );
    let replace = presses(ui.button("replace-replace", replace).on_press(|s: &mut Phantom| answer(s, true)).build(), true);
    let rest = (ask.remaining() > 0).then(|| {
        ui.checkbox("replace-apply-to-rest", &display::moving::clash_apply_to_remaining(ask.remaining()), ask.apply_to_rest, apply_to_rest)
    });
    let buttons = row().key("replace-choices").w_full().gap(ui.spacing().s4).center_y().child(el().grow(1.0)).child(cancel).child(replace);
    let foot = col().key("buttons").w_full().gap(ui.spacing().s5).children(rest).child(buttons);
    let body = col().key("replace-body").w_full().child(ui.dialog_line(ask.name()));
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer(s, false));
    ui.dialog("replace", &title, body, foot, |s: &mut Phantom| answer(s, false), on_key, layer);
}

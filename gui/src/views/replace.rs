//! The dialog Resume asks in at Files don't match (rule 4): "Replace your files with the torrent's?
//! Yours go to the Trash." (with "· 1 of 3" among several), under it the paths of the person's
//! files that go to the Trash (the torrent's name when none is named), "Apply to
//! the remaining N" when more are to be asked, and Cancel (the default, Return) and Replace. Escape
//! or × is Cancel, which skips only this torrent. It's modal as the clash dialog is.

use client::display;
use rune::{El, KeyEvent, Tx, col, el, row};

use super::clash::return_does;
use crate::model::Phantom;
use crate::model::replacing::{Ask, answer, apply_to_rest, explain, reveal, shown};
use crate::ui::{Icon, Ui};

/// The Reveal icons' keys, one for each path the dialog lists.
const REVEAL_KEYS: [&str; PATHS] = ["replace-reveal-0", "replace-reveal-1", "replace-reveal-2"];
/// How many paths it lists before "and N more", as the clash dialog does.
const PATHS: usize = 3;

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
    let body = body(ask, ui);
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer(s, false));
    for key in REVEAL_KEYS {
        if ask.explained == Some(key) {
            ui.tooltip_below("replace-tip", key, display::app::reveal(), layer);
        }
    }
    ui.dialog("replace", &title, body, foot, |s: &mut Phantom| answer(s, false), on_key, layer);
}

/// The person's files that go to the Trash, as the clash dialog lists its paths: up to three, one a
/// line below the folder the torrent was added into, "and N more" for the rest, a Reveal in Finder icon
/// at the end of each. The torrent's name when none is named.
fn body(ask: &Ask, ui: &Ui) -> El {
    let yours = ask.yours();
    if yours.is_empty() {
        return col().key("replace-body").w_full().child(ui.dialog_line(ask.name()));
    }
    let lines = yours.iter().take(PATHS).enumerate().map(|(i, f)| {
        let name = f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned());
        let key = REVEAL_KEYS[i];
        let button = ui.glyph_button(Icon::Reveal, &display::app::reveal_file(&name)).on_press(move |s: &mut Phantom| reveal(s, i));
        // With the focus, Return presses it, as on any button of the dialog; the tooltip is anchored
        // to the keyed element around it.
        let button = ui.glyph_el(button).on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || reveal(s, i)));
        let button = ui.explained(button, display::app::reveal(), move |s: &mut Phantom, resting| explain(s, key, resting));
        let button = el().key(key).child(button);
        let path = ui.dialog_path_line(&f.display().to_string(), ui.spacing().dismiss + ui.spacing().s4);
        row().w_full().gap(ui.spacing().s4).center_y().child(path).child(el().grow(1.0)).child(button)
    });
    let more = yours.len().saturating_sub(PATHS);
    let more = (more > 0).then(|| ui.dialog_line(&display::moving::clash_more(more)));
    col().key("replace-body").w_full().gap(ui.spacing().s1).children(lines).children(more)
}

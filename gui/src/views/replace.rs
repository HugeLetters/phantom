//! The dialog Resume asks in at Files don't match (rule 4), one of the person's files after another
//! (#1332): "Replace your poster.jpg with the torrent's? Yours goes to the Trash." (with "· 3 of 18"
//! among several), under it the file's path below the folder the torrent was added into, a Reveal in Finder
//! icon at its end (the torrent's name when the service named no file); "Apply to the remaining N" and
//! "Show all N" when more are asked about, as in the clash dialog; then, together at the right, Cancel (the
//! default, Return, the safe choice) with Replace, the dialog's own action, rightmost, and Keep yours apart
//! at the far left. Escape or × is Cancel, which skips the whole torrent. It's modal as the clash dialog is.

use client::display;
use rune::{El, KeyEvent, Tx, col};

use super::clash::{REVEAL, above, return_does, reveal_line};
use super::file_lines::{FileLine, file_lines};
use crate::model::Phantom;
use crate::model::replacing::{Answer, Ask, answer, apply_to_rest, cancel, explain, reveal, show_all, shown};
use crate::ui::{Asks, Cut, DialogButtons, Icon, ModalKind, Role, Ui};

/// The dialog, in `layer`, while it's drawn.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(ask) = shown(s) else { return };
    let [cancel_label, replace_label] = display::torrents::replace_choices();
    let [keep_help, replace_help] = display::moving::replace_help();
    let file = ask.yours().and_then(|f| f.file_name()).map(|f| f.to_string_lossy());
    let question = match &file {
        Some(file) => display::moving::replace_question_file(file),
        None => display::torrents::replace_question().to_owned(),
    };
    let title = display::moving::clash_title(&question, ask.at(), ask.of());
    let asks = Asks { key: "replace", title: &title, name: file.as_deref(), kind: Some(ModalKind::Destructive), window };
    // A button with the focus takes Return itself and presses; with none, Return is Cancel.
    let presses = |button: El, act: fn(&mut Phantom, &mut Tx)| {
        button.on_key(move |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| return_does(ev, || act(s, tx)))
    };
    let content = |ui: &Ui| {
        // What a choice does, in a tooltip under it while the pointer rests on it.
        let explained = |key: &'static str, button: El, message: &str| {
            ui.explained(button, message, move |s: &mut Phantom, resting| explain(s, key, resting))
        };
        let cancel_button = ui.button("replace-cancel", cancel_label).primary().first_focus(true).on_press(cancel).build();
        let cancel_button = presses(cancel_button, |s, _| cancel(s));
        let replace_it: fn(&mut Phantom, &mut Tx) = |s, tx| answer(s, Answer::Replace, tx);
        let keep_it: fn(&mut Phantom, &mut Tx) = |s, tx| answer(s, Answer::Keep, tx);
        let replace = presses(ui.button("replace-replace", replace_label).destructive().on_press_tx(replace_it).build(), replace_it);
        let mut foot = DialogButtons::new(explained("replace-replace", replace, replace_help)).cancel(cancel_button);
        // With no file named there's none to keep.
        if ask.yours().is_some() {
            let keep = presses(ui.button("replace-keep", display::moving::replace_keep()).on_press_tx(keep_it).build(), keep_it);
            foot = foot.other(explained("replace-keep", keep, keep_help));
        }
        let rest = (ask.remaining() > 0).then(|| {
            let label = display::moving::clash_apply_to_remaining(ask.remaining());
            ui.checkbox("replace-apply-to-rest", &label, ask.apply_to_rest, apply_to_rest)
        });
        let all = (ask.of() > 1).then(|| {
            let label = display::moving::clash_show_all(ask.of(), ask.show_all);
            presses(ui.button("replace-show-all", &label).borderless().muted().small().on_press_tx(show_all).build(), show_all)
        });
        let foot = foot.above(above(rest, all));
        let mut body = col().key("replace-body").w_full().gap(ui.spacing().s5).child(path(ask, ui, window));
        if ask.show_all {
            let listed = ask.listed();
            let lines = listed.iter().map(|l| FileLine { path: &l.path, below: &l.below, current: l.current, answer: l.answer });
            body = body.child(file_lines(ui, "replace-all", lines, asks));
        }
        (body, foot)
    };
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || cancel(s));
    ui.dialog(asks, content, cancel, on_key, layer);
    let help = [("replace-reveal", display::app::reveal()), ("replace-keep", keep_help), ("replace-replace", replace_help)];
    if let Some((key, message)) = help.into_iter().find(|(key, _)| ask.explained.as_deref() == Some(*key)) {
        ui.tooltip_below("replace-tip", key, message, layer);
    }
}

/// The person's file asked about, as the clash dialog shows its path: below the folder the torrent was
/// added into, a Reveal in Finder icon at its end. The torrent's name when none is named.
fn path(ask: &Ask, ui: &Ui, window: Option<(f32, f32)>) -> El {
    let Some(yours) = ask.yours() else {
        return ui.text(Role::Detail, ask.name()).cut(Cut::Middle).room(ui.dialog_room(window)).whole_on_hover().build();
    };
    let name = yours.file_name().map_or_else(|| yours.display().to_string(), |n| n.to_string_lossy().into_owned());
    // With the focus, Return presses it, as on any button of the dialog. The tooltip is anchored to the
    // keyed element around it, which hears the pointer rest: on the button itself, the button would
    // hear the pointer come as late.
    let button = ui
        .button("replace-reveal", "")
        .icon(Icon::Reveal)
        .accessible(&display::app::reveal_file(&name))
        .muted()
        .small()
        .tab_stop()
        .on_press(reveal)
        .on_part(|part| part.on_key(|s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || reveal(s))))
        .build();
    let button = ui.explained(button, display::app::reveal(), |s: &mut Phantom, resting| explain(s, "replace-reveal", resting));
    let room = ui.dialog_room(window) - REVEAL;
    let path = super::paths::path_of(ui, "replace-path", yours).whole(ask.folder().join(yours)).room(room).build().shrink().min_w(0.0);
    reveal_line(ui, path, button)
}

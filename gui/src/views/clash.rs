//! The clash dialog (#24, #270, #1332): a Move whose torrents have files in the new folder already asks
//! what to do with each file, one dialog after another, for each torrent of a selection. Its title is
//! the question, naming the file, with where it is among them all ("· 3 of 18"); under it the file's path,
//! one line, cut in the middle when long (the whole path in a tooltip), a small Reveal in Finder icon
//! button at its end (tooltip "Reveal in Finder", accessible label "Reveal <file name> in Finder"); with
//! more to ask, "Apply to the remaining N" and "Show all N", which unfolds a list of every file with what
//! was answered so far ([`file_lines`]); then the buttons ([`DialogButtons`]): Rename… (the default,
//! Return) at the right, Cancel left of it, which skips the whole torrent, as Escape does, and Replace
//! and Use existing, apart at the far left, each saying what it does only in its tooltip. Return presses
//! the button with the focus, and the default when none has it. At the smallest window the list gives
//! way first, to one line, so the buttons always fit.
//!
//! Rename… turns the dialog into a name field (#335's rules) and Rename: the file goes beside the one
//! there under that name; Escape goes back to the choices. A Rename that clashes asks the same (rule 7:
//! Rename follows Move), and so does a Place of files inside a torrent's own folder (#358: Move to
//! Folder…, a file's Rename…). Files of another listed torrent: "Album can't go into Films", "Another
//! torrent in the list keeps its files there:" and its path, and only Show in list (at the left; it skips
//! this torrent, as Cancel does, and selects that one in the list), Cancel and Rename… (the default), which
//! names the whole torrent.

use std::path::Path;

use client::display;
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row};

use super::file_lines::{FileLine, file_lines};
use super::sentences::note;
use crate::model::Phantom;
use crate::model::moving::{
    Clash, apply_to_rest, cancel, choose, close_name, explain, rename, reveal, show_all, show_in_list, submit_name,
};
use crate::style::Sides;
use crate::ui::{Asks, DialogButtons, Icon, ModalKind, Role, Ui};

/// What a line's Reveal in Finder button and the gap before it take (the Replace dialog's too).
pub(super) const REVEAL: f32 = 36.0;

/// The open clash dialog, in `layer`. `window` is the window's size, when known.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(clash) = crate::model::moving::shown(s) else { return };
    let [use_existing, replace, cancel_label, rename_to] = display::moving::clash_choices();
    let [use_help, replace_help, rename_help] = display::moving::clash_choice_help();
    let rename_help = if clash.other.is_some() { display::moving::clash_another_rename_help() } else { rename_help };
    // A button with the focus takes Return itself and presses, rather than the dialog's default.
    let presses = |button: El, act: fn(&mut Phantom, &mut Tx)| {
        button.on_key(move |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| return_does(ev, || act(s, tx)))
    };
    let cancel_button = |ui: &Ui| presses(ui.button("clash-cancel", cancel_label).on_press(cancel).build(), |s, _| cancel(s));
    // Over the row of buttons: with four buttons beside it, it wouldn't fit.
    let over_buttons = |ui: &Ui| {
        let rest = (clash.remaining > 0).then(|| {
            let label = display::moving::clash_apply_to_remaining(clash.remaining);
            ui.checkbox("clash-apply-to-rest", &label, clash.apply_to_rest, apply_to_rest)
        });
        let all = (clash.all.len() > 1).then(|| {
            let label = display::moving::clash_show_all(clash.all.len(), clash.show_all);
            presses(ui.button("clash-show-all", &label).borderless().muted().small().on_press_tx(show_all).build(), show_all)
        });
        above(rest, all)
    };
    if let Some(naming) = &clash.renaming {
        let [rename_it, move_it] = display::moving::clash_name_choices();
        let (what, go) = match (&clash.other, clash.files.first().and_then(|f| f.file_name())) {
            (None, Some(file)) => (file.to_string_lossy().into_owned(), rename_it),
            // The whole torrent's: with it, the torrent is asked about no more.
            _ => (clash.name.clone(), move_it),
        };
        let title = display::moving::clash_title(&display::moving::clash_new_name(&what, &clash.to), clash.at, clash.of);
        let asks = Asks { key: "clash", title: &title, name: Some(&what), kind: Some(ModalKind::Question), window };
        let content = |ui: &Ui| {
            let go = ui.button("clash-move", go).primary().tab_stop().on_press_tx(submit_name).build();
            // The torrent's own name is one torrent's: the box is hidden meanwhile.
            let above = if clash.other.is_some() { None } else { over_buttons(ui) };
            let body = col().key("clash-body").w_full().gap(ui.spacing().s5).child(name_field(ui, naming)).children(list(clash, ui, asks));
            (body, DialogButtons::new(go).cancel(cancel_button(ui)).above(above))
        };
        ui.dialog(asks, content, cancel, |_: &mut Phantom, _: &KeyEvent, _: &mut Tx| false, layer);
        // Over the dialog, under its field.
        if let Some(why) = naming.note() {
            ui.tooltip_under("clash-name-note", "clash-name-field", note(&why), layer);
        }
        return;
    }
    let question = match (&clash.other, &clash.renames) {
        (Some(_), _) => display::moving::clash_question_another(&clash.name, &clash.to),
        (None, Some(new)) => display::moving::clash_question_rename(&clash.name, new, &clash.files, &clash.to),
        (None, None) => display::moving::clash_question(&clash.name, &clash.files, &clash.to),
    };
    let title = display::moving::clash_title(&question, clash.at, clash.of);
    let name = asked_name(clash);
    let asks = Asks { key: "clash", title: &title, name: Some(&name), kind: Some(ModalKind::Question), window };
    let content = |ui: &Ui| {
        // What a choice does, in a tooltip under it while the pointer rests on it.
        let explained = |key: &'static str, button: El, message: &str| {
            ui.explained(button, message, move |s: &mut Phantom, resting| explain(s, key, resting))
        };
        let rename_button = ui.button("clash-rename", rename_to).on_press(rename).primary().first_focus(true);
        let rename_button = explained("clash-rename", presses(rename_button.build(), |s, _| rename(s)), rename_help);
        let foot = DialogButtons::new(rename_button).cancel(cancel_button(ui)).above(over_buttons(ui));
        let body = col().key("clash-body").w_full().gap(ui.spacing().s5);
        let (body, foot) = match &clash.other {
            Some(_) => {
                let show = ui.button("clash-show-in-list", display::moving::clash_show_in_list()).on_press_tx(show_in_list).build();
                let keeps = ui.text(Role::Detail, display::moving::clash_another_keeps()).build().max_lines(1);
                (body.child(keeps), foot.other(presses(show, show_in_list)))
            }
            None => {
                let replace_it: fn(&mut Phantom, &mut Tx) = |s, tx| choose(s, proto::Clash::Replace, tx);
                let use_it: fn(&mut Phantom, &mut Tx) = |s, tx| choose(s, proto::Clash::UseExisting, tx);
                let replace = ui.button("clash-replace", replace).destructive().on_press_tx(replace_it).build();
                let use_existing = ui.button("clash-use-existing", use_existing).on_press_tx(use_it).build();
                let replace = explained("clash-replace", presses(replace, replace_it), replace_help);
                let use_existing = explained("clash-use-existing", presses(use_existing, use_it), use_help);
                (body, foot.other(replace).other(use_existing))
            }
        };
        (body.child(paths(clash, ui, asks)).children(list(clash, ui, asks)), foot)
    };
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || rename(s));
    ui.dialog(asks, content, cancel, on_key, layer);
    if let Some(key) = clash.explained.as_deref().filter(|k| k.starts_with("clash-reveal-")) {
        ui.tooltip_below("clash-tip", key, display::app::reveal(), layer);
    }
    // Over the dialog, under the choice the pointer rests on.
    let help = [("clash-use-existing", use_help), ("clash-replace", replace_help), ("clash-rename", rename_help)];
    if let Some((key, message)) = help.into_iter().find(|(key, _)| clash.explained.as_deref() == Some(*key)) {
        ui.tooltip_below("clash-tip", key, message, layer);
    }
}

/// The name in the question: the file asked about, or the torrent's when it asks about several.
fn asked_name(clash: &Clash) -> String {
    match (&clash.other, clash.files.as_slice()) {
        (None, [one]) => one.file_name().map_or_else(|| one.display().to_string(), |n| n.to_string_lossy().into_owned()),
        _ => clash.name.clone(),
    }
}

/// Return, with no button of the dialog focused, is its first choice: `act`.
pub(super) fn return_does(ev: &KeyEvent, act: impl FnOnce()) -> bool {
    if matches!(ev.key, Key::Enter) && ev.mods == rune::Mods::default() {
        act();
        return true;
    }
    false
}

/// A small text button's room beside its label: it hangs out by it, so the label ends where the buttons do.
const SMALL_INSET: f32 = 10.0;

/// The line over the buttons: the checkbox at the left, "Show all N" at the right; none with neither.
pub(super) fn above(rest: Option<El>, all: Option<El>) -> Option<El> {
    if rest.is_none() && all.is_none() {
        return None;
    }
    Some(row().w_full().center_y().children(rest).child(el().grow(1.0)).children(all.map(|b| b.mr(-SMALL_INSET))))
}

/// The clashing file's path, or every one of another torrent's: one a line, cut in the middle when long,
/// in a list that scrolls past about seven lines, its edges fading while there's more under them; a
/// Reveal in Finder icon button at the end of each line. Another torrent's place with no file there yet
/// is where this one would go.
fn paths(clash: &Clash, ui: &Ui, asks: Asks) -> El {
    let place = clash.to.join(&clash.name);
    let files: Vec<&Path> = match clash.files.is_empty() {
        true => vec![place.as_path()],
        false => clash.files.iter().map(|f| f.as_ref()).collect(),
    };
    let room = ui.dialog_room(asks.window) - REVEAL;
    let lines = files.iter().enumerate().map(|(i, f)| {
        let path = super::paths::path(ui, &format!("clash-path-{i}"), f, Some(room), false).shrink().min_w(0.0);
        let name = f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned());
        let key = format!("clash-reveal-{i}");
        let tip = key.clone();
        // With the focus, Return presses it, as on any button of the dialog. The tooltip is anchored
        // to the keyed element around it, which hears the pointer rest: on the button itself, the
        // button would hear the pointer come as late.
        let button = ui
            .button(key, "")
            .icon(Icon::Reveal)
            .accessible(&display::app::reveal_file(&name))
            .muted()
            .small()
            .tab_stop()
            .on_press(move |s: &mut Phantom| reveal(s, i))
            .on_part(move |part| part.on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || reveal(s, i))))
            .build();
        let button = ui.explained(button, display::app::reveal(), move |s: &mut Phantom, resting| explain(s, &tip, resting));
        reveal_line(ui, path, button)
    });
    // The list clips; it reaches past its place by what a look draws past a Reveal button, and pads
    // its lines back to where they were.
    let room = ui.spacing().button_margin;
    let list = col()
        .key("clash-files")
        .self_stretch()
        .ml(-room.left)
        .pl(room.left)
        .mr(-room.right)
        .pr(room.right)
        .mt(-room.top)
        .pt(room.top)
        .mb(-room.bottom)
        .pb(room.bottom)
        .gap(ui.spacing().s1)
        .max_h(ui.dialog_list(asks, PATHS_BESIDE, PATHS_MIN, PATHS_MAX) + room.top + room.bottom)
        .scroll(ScrollSpec { stick_bottom: false })
        .children(lines.collect::<Vec<_>>());
    ui.scroll_ends("clash-files", list, Sides { left: 0.0, top: -room.top, right: 0.0, bottom: -room.bottom })
}

/// A path with its Reveal button at the far end. The space between them takes back its own gap, so one
/// gap is all that [`REVEAL`] holds, and a look's wider button still leaves the path its room.
pub(super) fn reveal_line(ui: &Ui, path: El, button: El) -> El {
    let gap = ui.spacing().s4;
    row().w_full().gap(gap).center_y().child(path).child(el().grow(1.0).ml(-gap)).child(button)
}

/// The tallest the list of paths grows before it scrolls (about seven lines), and at least (one), however
/// short the window; what else the dialog's body keeps clear.
const PATHS_MAX: f32 = 150.0;
const PATHS_MIN: f32 = 30.0;
const PATHS_BESIDE: f32 = 10.0;

/// The list "Show all N" unfolds.
fn list(clash: &Clash, ui: &Ui, asks: Asks) -> Option<El> {
    let lines = clash.all.iter().map(|l| FileLine { path: &l.path, below: &l.below, current: l.current, answer: l.answer.as_deref() });
    clash.show_all.then(|| file_lines(ui, "clash-all", lines, asks))
}

/// Rename…'s field: Return gives the name, Escape goes back to the choices; a name that isn't taken is
/// said in a tooltip under it ([`overlay`]), until the text changes.
fn name_field(ui: &Ui, naming: &crate::model::moving::Naming) -> El {
    let field = ui
        .text_field("clash-name-field", &naming.field, "Name")
        .refused(naming.note().is_some())
        .on_edit(|s: &mut Phantom| &mut s.moving.dialog_mut().and_then(|c| c.renaming.as_mut()).expect("Rename… is open").field)
        .on_submit(submit_name)
        .on_key(|s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| match ev.key {
            Key::Escape => {
                close_name(s);
                true
            }
            _ => false,
        })
        .build();
    col().w_full().child(field)
}

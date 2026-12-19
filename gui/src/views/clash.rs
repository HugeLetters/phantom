//! The clash dialog (#24, #270): a Move whose torrent has files in the new folder already asks what
//! to do with them, for each torrent of a selection that does, one after another. Its title is the
//! question, with where it is among several ("· 1 of 3"); under it every clashing path, one line
//! each, cut in the middle when long (the whole path in a tooltip), in a list that scrolls past about
//! seven lines, fading at an edge while more lies under it; a small Reveal in Finder icon button ends each
//! path (tooltip "Reveal in Finder", accessible label "Reveal <file name> in Finder"); with more to
//! ask, "Apply to the remaining N"; then the buttons ([`DialogButtons`]): Rename… (the default, Return) at the right, Cancel left of it, which skips
//! only this torrent, as Escape does, and Replace and Use existing, apart at the far left, each
//! saying what it does only in its tooltip. Return presses the button with the focus, and the
//! default when none has it. At the smallest window the list gives way first, to
//! one line, so the buttons always fit.
//!
//! Rename… turns the dialog into a name field (#335's rules) and Move: the torrent moves in under
//! that name; Escape goes back to the choices. A Rename that clashes asks the same (rule 7: Rename
//! follows Move), about the new name ("Album (2024) is already in Downloads"), its Rename… giving
//! another name, whose field's button is Rename. Files of another listed torrent: "Album can't go
//! into Films", "Another torrent in the list keeps its files there:" and its path, and only Show
//! in list (at the left; it skips this torrent, as Cancel does, and selects that one in the list), Cancel and
//! Rename… (the default). A Place of files inside a torrent's own folder (#358: Move to Folder…, a
//! file's Rename…) asks about the folder they go into. Its Rename… (#1019) turns the paths into a name
//! field for each clashing file, each holding a free name, the part before the extension selected:
//! "A new name for poster.jpg in Season 1", or "New names for 2 files in Season 1", scrolling when
//! they don't fit. Return sends them all (the button says Rename if a file's Rename… started it, else
//! Move), Tab goes to the next field, Escape goes back to the choices; a name not allowed is said in a
//! tooltip under its field.

use client::display;
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row};

use crate::model::Phantom;
use crate::model::moving::{
    Clash, Names, apply_to_rest, choose, close_name, explain, rename, reveal, show_in_list, submit_name, submit_names,
};
use crate::ui::{DialogButtons, Icon, Ui};

/// What a line's Reveal in Finder button and the gaps before it take (the Replace dialog's too).
pub(super) const REVEAL: f32 = 36.0;

/// The open clash dialog, in `layer`. `window` is the window's size, when known.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(clash) = crate::model::moving::shown(s) else { return };
    let [use_existing, replace, cancel, _, rename_to, move_in] = display::moving::clash_choices();
    let [use_help, replace_help, rename_help] = display::moving::clash_choice_help();
    // A Rename's: Rename… gives it another name, and the field's button renames.
    let [rename_help, move_in] = match clash.renames {
        Some(_) => display::moving::clash_renaming(),
        None => [rename_help, move_in],
    };
    // A button with the focus takes Return itself and presses, rather than the dialog's default.
    let presses = |button: El, act: fn(&mut Phantom, &mut Tx)| {
        button.on_key(move |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| return_does(ev, || act(s, tx)))
    };
    let cancel = || presses(ui.button("clash-cancel", cancel).on_press(|s: &mut Phantom| choose(s, None)).build(), |s, _| choose(s, None));
    let close = |s: &mut Phantom| choose(s, None);
    if let Some(names) = &clash.names {
        return names_dialog(clash, names, ui, window, cancel(), layer);
    }
    if clash.renaming.is_some() {
        let title = display::moving::clash_title(&display::moving::clash_new_name(&clash.name, &clash.to), clash.at, clash.of);
        let foot = DialogButtons::new(ui.button("clash-move", move_in).primary().on_press(submit_name).build()).cancel(cancel());
        let body = name_field(clash, ui);
        ui.dialog("clash", &title, body, foot, close, |_: &mut Phantom, _: &KeyEvent, _: &mut Tx| false, layer);
        // Over the dialog, under its field.
        if let Some(why) = clash.renaming.as_ref().and_then(|n| n.note()) {
            ui.tooltip_under("clash-name-note", "clash-name-field", &display::name_problem(why), layer);
        }
        return;
    }
    // Over the row of buttons, at the left: with four buttons beside it, it wouldn't fit.
    let rest = (clash.remaining > 0).then(|| {
        ui.checkbox("clash-apply-to-rest", &display::moving::clash_apply_to_remaining(clash.remaining), clash.apply_to_rest, apply_to_rest)
    });
    // What a choice does, in a tooltip under it while the pointer rests on it.
    let explained = |key: &'static str, button: El, message: &str| {
        ui.explained(button, message, move |s: &mut Phantom, resting| explain(s, key, resting))
    };
    let rename_button = |primary: bool| {
        let button = ui.button("clash-rename", rename_to).on_press(rename);
        let button = if primary { button.primary().first_focus(true) } else { button };
        explained("clash-rename", presses(button.build(), |s, _| rename(s)), rename_help)
    };
    let paths = paths(clash, ui, window);
    match &clash.other {
        Some(_) => {
            let title = display::moving::clash_title(&display::moving::clash_question_another(&clash.name, &clash.to), clash.at, clash.of);
            let keeps = ui.dialog_line(display::moving::clash_another_keeps());
            let body = col().key("clash-body").w_full().gap(ui.spacing().s3).child(keeps).child(paths);
            let show = ui.button("clash-show-in-list", display::moving::clash_show_in_list()).on_press_tx(show_in_list).build();
            let foot = DialogButtons::new(rename_button(true)).cancel(cancel()).other(presses(show, show_in_list)).above(rest);
            let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || rename(s));
            ui.dialog("clash", &title, body, foot, close, on_key, layer);
        }
        None => {
            let question = match &clash.renames {
                Some(new) => display::moving::clash_question_rename(&clash.name, new, &clash.files, &clash.to),
                None => display::moving::clash_question(&clash.name, &clash.files, &clash.to),
            };
            let title = display::moving::clash_title(&question, clash.at, clash.of);
            let replace = ui.button("clash-replace", replace).on_press(|s: &mut Phantom| choose(s, Some(proto::Clash::Replace))).build();
            let replace = presses(replace, |s, _| choose(s, Some(proto::Clash::Replace)));
            let replace = explained("clash-replace", replace, replace_help);
            let use_existing =
                ui.button("clash-use-existing", use_existing).on_press(|s: &mut Phantom| choose(s, Some(proto::Clash::UseExisting)));
            let use_existing = presses(use_existing.build(), |s, _| choose(s, Some(proto::Clash::UseExisting)));
            let use_existing = explained("clash-use-existing", use_existing, use_help);
            let body = col().key("clash-body").w_full().child(paths);
            let foot = DialogButtons::new(rename_button(true)).cancel(cancel()).other(replace).other(use_existing).above(rest);
            let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || rename(s));
            ui.dialog("clash", &title, body, foot, close, on_key, layer);
        }
    }
    if let Some(key) = clash.explained.as_deref().filter(|k| k.starts_with("clash-reveal-")) {
        ui.tooltip_below("clash-tip", key, display::app::reveal(), layer);
    }
    // Over the dialog, under the choice the pointer rests on.
    let help = [("clash-use-existing", use_help), ("clash-replace", replace_help), ("clash-rename", rename_help)];
    if let Some((key, message)) = help.into_iter().find(|(key, _)| clash.explained.as_deref() == Some(*key)) {
        ui.tooltip_below("clash-tip", key, message, layer);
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

/// Every clashing path, one a line, cut in the middle when long, in a list that scrolls past about
/// seven lines, its edges fading while there's more under them; a Reveal in Finder icon button at the
/// end of each line. Another torrent's place with no file there yet is where this one would go.
fn paths(clash: &Clash, ui: &Ui, window: Option<(f32, f32)>) -> El {
    let place = clash.to.join(&clash.name);
    let files: Vec<&std::path::Path> = match clash.files.is_empty() {
        true => vec![place.as_path()],
        false => clash.files.iter().map(|f| f.as_ref()).collect(),
    };
    let room = ui.dialog_room(window) - REVEAL;
    let lines = files.iter().enumerate().map(|(i, f)| {
        let path = ui.path(&format!("clash-path-{i}"), f, Some(room), false).shrink().min_w(0.0);
        let name = f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned());
        let key = format!("clash-reveal-{i}");
        let button = ui.glyph_button(Icon::Reveal, &display::app::reveal_file(&name)).on_press(move |s: &mut Phantom| reveal(s, i));
        // With the focus, Return presses it, as on any button of the dialog; the tooltip is
        // anchored to the keyed element around it.
        let button = ui.glyph_el(button).on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || reveal(s, i)));
        let tip = key.clone();
        let button = ui.explained(button, display::app::reveal(), move |s: &mut Phantom, resting| explain(s, &tip, resting));
        let button = el().key(key).child(button);
        row().w_full().gap(ui.spacing().s4).center_y().child(path).child(el().grow(1.0)).child(button)
    });
    crate::ui::fading(
        col()
            .key("clash-files")
            .w_full()
            .gap(ui.spacing().s1)
            .max_h(window.map_or(PATHS_MAX, |(_, h)| (h - NAMES_AROUND).clamp(PATHS_MIN, PATHS_MAX)))
            .scroll(ScrollSpec { stick_bottom: false }),
    )
    .children(lines.collect::<Vec<_>>())
}

/// The tallest the list of paths grows before it scrolls (about seven lines), and at least (one).
const PATHS_MAX: f32 = 150.0;
const PATHS_MIN: f32 = 30.0;

/// The tallest the name fields grow before they scroll, and at least, however short the window; what
/// the dialog takes around them (its title, its buttons, its padding): as the list of folders.
const NAMES_MAX: f32 = 240.0;
const NAMES_MIN: f32 = 84.0;
const NAMES_AROUND: f32 = 170.0;

/// Rename… of a Place's clashing files (#1019): the paths become a name field for each, scrolling when
/// they don't fit, with Cancel and Rename (or Move) along the bottom. Return in a field sends them all,
/// Tab goes to the next field, Escape goes back to the choices; a name not allowed is said in a
/// tooltip under its field.
fn names_dialog(clash: &Clash, names: &Names, ui: &Ui, window: Option<(f32, f32)>, cancel: El, layer: &mut Vec<El>) {
    let [.., move_in] = display::moving::clash_choices();
    let [_, rename_in] = display::moving::clash_renaming();
    let go = if names.renames { rename_in } else { move_in };
    let was: Vec<String> = names.fields.iter().map(|f| f.was.clone()).collect();
    let title = display::moving::clash_new_names(&was, &clash.to);
    let foot = DialogButtons::new(ui.button("clash-move", go).primary().on_press(submit_names).build()).cancel(cancel);
    let fields = names.fields.iter().enumerate().map(|(i, f)| {
        ui.text_field(format!("clash-name-field-{i}"), &f.field, "Name")
            .refused(f.note().is_some())
            .on_edit(move |s: &mut Phantom| {
                &mut s.moving.dialog_mut().and_then(|c| c.names.as_mut()).expect("Rename… is open").fields[i].field
            })
            .on_submit(|s: &mut Phantom, _| submit_names(s))
            .on_key(|s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| match ev.key {
                Key::Escape => {
                    close_name(s);
                    true
                }
                _ => false,
            })
            .build()
    });
    let body = col()
        .key("clash-names")
        .w_full()
        .gap(ui.spacing().s3)
        .px(2.0)
        .py(2.0)
        .max_h(window.map_or(NAMES_MAX, |(_, h)| (h - NAMES_AROUND).clamp(NAMES_MIN, NAMES_MAX)))
        .scroll(ScrollSpec { stick_bottom: false })
        .children(fields);
    ui.dialog("clash", &title, body, foot, |s: &mut Phantom| choose(s, None), |_: &mut Phantom, _: &KeyEvent, _: &mut Tx| false, layer);
    // Over the dialog, under its field.
    for (i, f) in names.fields.iter().enumerate() {
        if let Some(why) = f.note() {
            ui.tooltip_under(&format!("clash-name-note-{i}"), &format!("clash-name-field-{i}"), &why, layer);
        }
    }
}

/// Rename…'s field: Return moves the torrent in under the name, Escape goes back to the choices; a
/// name a file can't have is said in a tooltip under it ([`overlay`]), until the text changes.
fn name_field(clash: &Clash, ui: &Ui) -> El {
    let Some(naming) = &clash.renaming else { return col() };
    let field = ui
        .text_field("clash-name-field", &naming.field, "Name")
        .refused(naming.note().is_some())
        .on_edit(|s: &mut Phantom| &mut s.moving.dialog_mut().and_then(|c| c.renaming.as_mut()).expect("Rename… is open").field)
        .on_submit(|s: &mut Phantom, _| submit_name(s))
        .on_key(|s: &mut Phantom, ev: &rune::KeyEvent, _: &mut rune::Tx| match ev.key {
            rune::Key::Escape => {
                close_name(s);
                true
            }
            _ => false,
        })
        .build();
    col().w_full().child(field)
}

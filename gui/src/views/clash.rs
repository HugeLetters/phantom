//! The clash dialog (#24, #270, #1332): a Move whose torrent has files in the new folder already asks
//! what to do with each, for each torrent of a selection that does, one after another. Its title is
//! the question, with where it is among several ("· 1 of 3"). Under it a row for each clashing file:
//! its path (`Ui::path`: one line, cut in the middle, the whole path on hover), a small Reveal in
//! Finder icon button, and under it Use existing | Replace | Rename, the choice a segmented
//! control, each saying what it does in its tooltip. Rename opens the row's name field beside the
//! control, holding a free numbered name (a name not allowed is said in the shared note under it);
//! the field's line is the control's, so nothing moves when it opens. A top row, "All 18 files", sets
//! every file at once and shows nothing picked while the rows differ. The rows scroll past about
//! four, a hairline under them showing only while they can. With more torrents to ask, "Apply to
//! the remaining N" (the top row's choice goes to them); then the buttons ([`DialogButtons`]): the
//! verb (Move, or Rename for a Rename) rightmost, which is the default (Return) since every row
//! starts at Rename, nothing trashed; Cancel left of it, which skips only this torrent, as Escape
//! does. For another listed torrent's files only Show in list (at the far left; it skips this
//! torrent and selects that one) and Cancel, the default. At the smallest window the list gives way
//! first, so the buttons always fit.

use client::display;
use proto::Clash as Pick;
use rune::{El, Key, KeyEvent, Tx, col, el, row};

use crate::model::Phantom;
use crate::model::moving::{Clash, apply_to_rest, cancel, close_name, explain, pick, reveal, show_in_list, submit};
use crate::ui::{DialogButtons, Icon, OnRest, Ui};

/// What a line's Reveal in Finder button and the gaps before it take (the Replace dialog's too).
pub(super) const REVEAL: f32 = 36.0;

/// The tallest the rows grow before they scroll (about four), and at least (one), whatever the
/// window; what the dialog takes around them (title, top row, buttons, padding).
pub(super) const ROWS_MAX: f32 = 250.0;
pub(super) const ROWS_MIN: f32 = 56.0;
pub(super) const ROWS_AROUND: f32 = 250.0;

const PICKS: [Pick; 3] = [Pick::UseExisting, Pick::Replace, Pick::Rename];

/// The open clash dialog, in `layer`. `window` is the window's size, when known.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(clash) = crate::model::moving::shown(s) else { return };
    let [cancel_label, move_label, rename_label] = display::moving::clash_buttons();
    // A button with the focus takes Return itself and presses, rather than the dialog's default.
    let presses = |button: El, act: fn(&mut Phantom, &mut Tx)| {
        button.on_key(move |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| return_does(ev, || act(s, tx)))
    };
    let other = clash.other.is_some();
    let cancel_button = || {
        let button = ui.button("clash-cancel", cancel_label).on_press(cancel);
        // Another torrent's files leave nothing else to answer: Cancel is the dialog's verb and default.
        let button = if other { button.primary().first_focus(true) } else { button };
        presses(button.build(), |s, _| cancel(s))
    };
    let close = |s: &mut Phantom| cancel(s);
    let rest = (clash.remaining > 0).then(|| {
        ui.checkbox("clash-apply-to-rest", &display::moving::clash_apply_to_remaining(clash.remaining), clash.apply_to_rest, apply_to_rest)
    });
    let paths = rows(clash, ui, window);
    match &clash.other {
        Some(_) => {
            let title = display::moving::clash_title(&display::moving::clash_question_another(&clash.name, &clash.to), clash.at, clash.of);
            let keeps = ui.dialog_line(display::moving::clash_another_keeps());
            let body = col().key("clash-body").w_full().gap(ui.spacing().s3).child(keeps).child(paths);
            let show = ui.button("clash-show-in-list", display::moving::clash_show_in_list()).on_press_tx(show_in_list).build();
            let foot = DialogButtons::new(cancel_button()).other(presses(show, show_in_list)).above(rest);
            let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || cancel(s));
            ui.dialog("clash", &title, body, foot, close, on_key, layer);
        }
        None => {
            let question = match &clash.renames {
                Some(new) => display::moving::clash_question_rename(&clash.name, new, &clash.files, &clash.to),
                None => display::moving::clash_question(&clash.name, &clash.files, &clash.to),
            };
            let title = display::moving::clash_title(&question, clash.at, clash.of);
            let verb = match clash.renames.is_some() || clash.renames_file {
                true => rename_label,
                false => move_label,
            };
            let verb = ui.button("clash-move", verb).primary().first_focus(true).on_press(submit).build();
            let verb = presses(verb, |s, _| submit(s));
            let mut body = col().key("clash-body").w_full().gap(ui.spacing().s5);
            if clash.rows.len() > 1 {
                body = body.child(top_row(clash, ui));
            }
            let body = body.child(paths);
            let foot = DialogButtons::new(verb).cancel(cancel_button()).above(rest);
            let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || submit(s));
            ui.dialog("clash", &title, body, foot, close, on_key, layer);
        }
    }
    if let Some(key) = clash.explained.as_deref().filter(|k| k.starts_with("clash-reveal-")) {
        ui.tooltip_below("clash-tip", key, display::app::reveal(), layer);
    }
    // What the choice the pointer rests on does, under its control.
    let help = clash
        .explained
        .as_deref()
        .and_then(|k| k.rsplit_once(':'))
        .and_then(|(anchor, i)| Some((anchor, *display::moving::clash_pick_help().get(i.parse::<usize>().ok()?)?)));
    if let Some((anchor, help)) = help {
        ui.tooltip_below("clash-tip", anchor, help, layer);
    }
    // Over the dialog, under the name field a row's Rename opened.
    for (i, r) in clash.rows.iter().enumerate() {
        if let Some(why) = r.name.as_ref().and_then(|n| n.note()) {
            ui.tooltip_under(&format!("clash-name-note-{i}"), &format!("clash-name-field-{i}"), &display::name_problem(why), layer);
        }
    }
}

/// Return, with no button of the dialog focused, is its default: `act`.
pub(super) fn return_does(ev: &KeyEvent, act: impl FnOnce()) -> bool {
    if matches!(ev.key, Key::Enter) && ev.mods == rune::Mods::default() {
        act();
        return true;
    }
    false
}

/// The index of `pick` among the choices' segments.
fn at(pick: Pick) -> usize {
    PICKS.iter().position(|p| *p == pick).unwrap_or(0)
}

/// The top row: "All 18 files" over the three choices, which set every row; nothing picked while
/// the rows differ.
fn top_row(clash: &Clash, ui: &Ui) -> El {
    let label = ui.dialog_small(&display::moving::clash_all_files(clash.rows.len()), false).key("clash-all");
    let picks = picks(ui, "clash-top".to_owned(), clash.top().map(at), |s, p| pick(s, None, PICKS[p]));
    col().key("clash-top-row").w_full().gap(ui.spacing().s2).child(label).child(row().w_full().center_y().child(picks))
}

/// The segmented control of Use existing, Replace and Rename, `selected` showing, each segment's
/// tooltip saying what it does.
fn picks(ui: &Ui, key: String, selected: Option<usize>, on_pick: impl Fn(&mut Phantom, usize) + Clone + 'static) -> El {
    let labels = display::moving::clash_picks();
    let width = ui.choice_width(&labels);
    let tip = key.clone();
    let rest: OnRest<Phantom> = std::rc::Rc::new(move |s, i, resting| explain(s, &format!("{tip}:{i}"), resting));
    ui.choice_of(key, "Choice", &labels, &display::moving::clash_pick_help(), Some(rest), selected, false, on_pick).w(width).min_w(width)
}

/// A row for every clashing file, one under another, in a list that scrolls past about four, a
/// hairline under it while it can. Another torrent's place with no file there yet is where this
/// one would go; with another torrent's files there is no choice to make, only their paths.
fn rows(clash: &Clash, ui: &Ui, window: Option<(f32, f32)>) -> El {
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
        let line = row().w_full().gap(ui.spacing().s4).center_y().child(path).child(el().grow(1.0)).child(button);
        match clash.rows.get(i) {
            Some(r) => col().key(format!("clash-row-{i}")).w_full().gap(ui.spacing().s2).child(line).child(choice_line(
                ui,
                i,
                r,
                ui.dialog_room(window),
            )),
            None => line,
        }
    });
    let max_h = window.map_or(ROWS_MAX, |(_, h)| (h - ROWS_AROUND).clamp(ROWS_MIN, ROWS_MAX));
    ui.scrolling_rows("clash-files", max_h, window, lines.collect())
}

/// A row's second line: the choices, and, once Rename opened it, the name field in the room beside
/// them (the line is the choices' either way, so nothing moves when it opens).
fn choice_line(ui: &Ui, i: usize, r: &crate::model::moving::Row, room: f32) -> El {
    let picks = picks(ui, format!("clash-pick-{i}"), Some(at(r.pick)), move |s, p| pick(s, Some(i), PICKS[p]));
    // The field is exactly what's left of the line, so it ends where the Reveal icons do.
    let left = (room - ui.choice_width(&display::moving::clash_picks()) - ui.spacing().s4).max(0.0);
    let tail = match r.name.as_ref().filter(|_| r.pick == Pick::Rename) {
        Some(n) => ui
            .text_field(format!("clash-name-field-{i}"), &n.field, display::moving::clash_name_label())
            .on_edit(move |s: &mut Phantom| {
                &mut s
                    .moving
                    .dialog_mut()
                    .and_then(|c| c.rows.get_mut(i))
                    .and_then(|r| r.name.as_mut())
                    .expect("Rename's field is open")
                    .field
            })
            .on_submit(|s: &mut Phantom, _| submit(s))
            .on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| match ev.key {
                Key::Escape => {
                    close_name(s, i);
                    true
                }
                _ => false,
            })
            .build()
            .w(left)
            .min_w(0.0)
            .max_w(left),
        None => el().w(left),
    };
    row().w_full().gap(ui.spacing().s4).center_y().child(picks).child(tail)
}

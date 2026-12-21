//! The dialog Resume asks in at Files don't match (rule 4): "Replace your files with the torrent's?
//! Those replaced go to the Trash." (with "· 1 of 3" among several), then the clash dialog's list (#1332): a
//! row for each of the person's files, its path below the torrent's destination (the whole path on
//! hover, a Reveal icon at its end) and Keep yours | Replace under it, every row at Keep yours; a top
//! row, "All 3 files", sets them all, nothing picked while they differ. The rows scroll past about
//! four, a hairline under them while they can. "Apply to the remaining N" when more are to be
//! asked, and, together at the right, Cancel (the default, Return, the safe choice) with Replace,
//! the dialog's own action, rightmost; what's kept isn't trashed and is set Off. Escape or × is
//! Cancel, which skips only this torrent. It's modal as the clash dialog is.

use client::display;
use rune::{El, KeyEvent, Tx, col, el, row};

use super::clash::{REVEAL, ROWS_AROUND, ROWS_MAX, ROWS_MIN, return_does};
use crate::model::Phantom;
use crate::model::replacing::{Ask, answer, apply_to_rest, explain, pick, reveal, shown};
use crate::ui::{DialogButtons, Icon, OnRest, Ui};

/// The dialog, in `layer`, while it's drawn.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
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
    let foot = DialogButtons::new(replace).cancel(cancel).above(rest);
    let body = body(ask, ui, window);
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer(s, false));
    if let Some(key) = ask.explained.as_deref().filter(|k| k.starts_with("replace-reveal-")) {
        ui.tooltip_below("replace-tip", key, display::app::reveal(), layer);
    }
    let help = ask
        .explained
        .as_deref()
        .and_then(|k| k.rsplit_once(':'))
        .and_then(|(anchor, i)| Some((anchor, *display::moving::replace_pick_help().get(i.parse::<usize>().ok()?)?)));
    if let Some((anchor, help)) = help {
        ui.tooltip_below("replace-tip", anchor, help, layer);
    }
    ui.dialog("replace", &title, body, foot, |s: &mut Phantom| answer(s, false), on_key, layer);
}

/// The segmented control of Keep yours and Replace, `selected` showing.
fn picks(ui: &Ui, key: String, selected: Option<usize>, on_pick: impl Fn(&mut Phantom, usize) + Clone + 'static) -> El {
    let labels = display::moving::replace_picks();
    let width = ui.choice_width(&display::moving::clash_picks());
    let tip = key.clone();
    let rest: OnRest<Phantom> = std::rc::Rc::new(move |s, i, resting| explain(s, &format!("{tip}:{i}"), resting));
    ui.choice_of(key, "Choice", &labels, &display::moving::replace_pick_help(), Some(rest), selected, false, on_pick).w(width).min_w(width)
}

/// The person's files, as the clash dialog lists its rows: below the folder the torrent was added
/// into, a Reveal in Finder icon at the end of each path and Keep yours | Replace under it. The
/// torrent's name when none is named.
fn body(ask: &Ask, ui: &Ui, window: Option<(f32, f32)>) -> El {
    let yours = ask.yours();
    let room = ui.dialog_room(window) - REVEAL;
    if yours.is_empty() {
        return col().key("replace-body").w_full().child(ui.dialog_value(ask.name(), ui.dialog_room(window)));
    }
    let replaces = ask.replaces();
    let lines = yours.iter().enumerate().map(|(i, f)| {
        let name = f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned());
        let key = format!("replace-reveal-{i}");
        let button = ui.glyph_button(Icon::Reveal, &display::app::reveal_file(&name)).on_press(move |s: &mut Phantom| reveal(s, i));
        // With the focus, Return presses it, as on any button of the dialog; the tooltip is anchored
        // to the keyed element around it.
        let button = ui.glyph_el(button).on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || reveal(s, i)));
        let tip = key.clone();
        let button = ui.explained(button, display::app::reveal(), move |s: &mut Phantom, resting| explain(s, &tip, resting));
        let button = el().key(key).child(button);
        let path = ui.path_of(&format!("replace-path-{i}"), f).whole(ask.folder().join(f)).room(room).build().shrink().min_w(0.0);
        let line = row().w_full().gap(ui.spacing().s4).center_y().child(path).child(el().grow(1.0)).child(button);
        let chosen = replaces.get(i).map(|r| usize::from(*r));
        let choice = picks(ui, format!("replace-pick-{i}"), chosen, move |s, p| pick(s, Some(i), p == 1));
        col().key(format!("replace-row-{i}")).w_full().gap(ui.spacing().s2).child(line).child(row().w_full().child(choice))
    });
    let max_h = window.map_or(ROWS_MAX, |(_, h)| (h - ROWS_AROUND).clamp(ROWS_MIN, ROWS_MAX));
    let list = ui.scrolling_rows("replace-files", max_h, window, lines.collect());
    let mut body = col().key("replace-body").w_full().gap(ui.spacing().s5);
    if yours.len() > 1 {
        let label = ui.dialog_small(&display::moving::clash_all_files(yours.len()), false).key("replace-all");
        let top = picks(ui, "replace-top".to_owned(), ask.top().map(usize::from), |s, p| pick(s, None, p == 1));
        body = body.child(col().key("replace-top-row").w_full().gap(ui.spacing().s2).child(label).child(row().w_full().child(top)));
    }
    body.child(list)
}

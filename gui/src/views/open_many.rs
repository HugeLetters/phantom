//! The dialog that asks before many items are opened at once: "Open 12 torrents?" or "Open 300
//! files?" (more than `model::opening::OPEN_WITHOUT_ASKING`), listing the first [`NAMES`] of them
//! and "+7 more", with Cancel and "Open 12", the default (Return), rightmost. Escape or × is Cancel.
//! It's modal as the clash dialog is: the keys under it do nothing.

use client::display;
use rune::{El, KeyEvent, Tx};

use super::clash::return_does;
use crate::model::Phantom;
use crate::model::opening::{What, answer_open_many};
use crate::ui::{Asks, DialogButtons, ModalKind, Role, Ui};

/// How many names it lists before "+N more".
const NAMES: usize = 5;

/// The open dialog, in `layer`, while one is up.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(ask) = &s.open_many else { return };
    let [cancel, open] = display::app::open_many_choices(ask.items.len());
    let title = display::app::open_many_question(ask.items.len(), ask.what == What::Torrents);
    // A button with the focus takes Return itself and presses; with none, Return is Open.
    let presses = |button: El, open: bool| {
        button.on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer_open_many(s, open)))
    };
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer_open_many(s, true));
    let name = |item: &crate::model::opening::Item| {
        item.path.file_name().map_or_else(|| item.path.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
    };
    let names: Vec<String> = ask.items.iter().take(NAMES).map(name).collect();
    let rest = ask.items.len().saturating_sub(NAMES);
    let role = if ask.what == What::Torrents { Role::Name } else { Role::Text };
    let content = |ui: &Ui| {
        let cancel = presses(ui.button("open-many-cancel", &cancel).on_press(|s: &mut Phantom| answer_open_many(s, false)).build(), false);
        let open = presses(
            ui.button("open-many-open", &open).primary().first_focus(true).on_press(|s: &mut Phantom| answer_open_many(s, true)).build(),
            true,
        );
        let foot = DialogButtons::new(open).cancel(cancel);
        (ui.dialog_names("open-many-body", role, &names, (rest > 0).then(|| display::app::open_many_more(rest)), window), foot)
    };
    let asks = Asks { key: "open-many", title: &title, name: None, kind: Some(ModalKind::Question), window };
    ui.dialog(asks, content, |s: &mut Phantom| answer_open_many(s, false), on_key, layer);
}

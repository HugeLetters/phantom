//! The dialog that asks before many items are opened at once: "Open 12 torrents?" or "Open 300
//! files?" (more than `model::opening::OPEN_WITHOUT_ASKING`), with Cancel and Open, the default (Return).
//! Escape or × is Cancel. It's modal as the clash dialog is: the keys under it do nothing.

use client::display;
use rune::{El, KeyEvent, Tx, el, row};

use super::clash::return_does;
use crate::model::Phantom;
use crate::model::opening::{What, answer_open_many};
use crate::ui::Ui;

/// The open dialog, in `layer`, while one is up.
pub fn overlay(s: &Phantom, ui: &Ui, layer: &mut Vec<El>) {
    let Some(ask) = &s.open_many else { return };
    let [cancel, open] = display::app::open_many_choices();
    let title = display::app::open_many_question(ask.items.len(), ask.what == What::Torrents);
    // A button with the focus takes Return itself and presses; with none, Return is Open.
    let presses = |button: El, open: bool| {
        button.on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer_open_many(s, open)))
    };
    let cancel = presses(ui.button("open-many-cancel", cancel).on_press(|s: &mut Phantom| answer_open_many(s, false)).build(), false);
    let open = presses(
        ui.button("open-many-open", open).primary().first_focus(true).on_press(|s: &mut Phantom| answer_open_many(s, true)).build(),
        true,
    );
    let foot = row().key("buttons").w_full().gap(ui.spacing().s4).center_y().child(el().grow(1.0)).child(cancel).child(open);
    let on_key = |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || answer_open_many(s, true));
    ui.dialog("open-many", &title, el().key("open-many-body"), foot, |s: &mut Phantom| answer_open_many(s, false), on_key, layer);
}

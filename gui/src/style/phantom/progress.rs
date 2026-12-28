//! Phantom's progress bar: rune-kit's bar with the percentage beside it, rounded down, so 100% means done. With no
//! telling how far, "—": its bar full in the error colour where something is wrong, else empty. With
//! nothing to measure yet, "–" alone: a magnet can fetch for minutes, and a
//! looping animation would keep the window drawing the whole time.

use rune::{Align, El, el, row, text};
use rune_kit::Progress;

use crate::ui::{Bar, Doing, ProgressData, Role, Tone, Ui, percent};

pub fn bar(ui: &Ui, d: &ProgressData) -> El {
    let k = ui.tokens();
    // No ring around the track: Rune draws a border over the fill, and the kit's is translucent.
    let mut look = k.clone();
    look.c.border_weak = rune::Color::TRANSPARENT;
    let (fill, label) = match d.bar {
        Bar::NotYet => return ui.text(Role::Value, "–").column().quiet().in_cell(),
        Bar::Fraction(fraction) => (fraction, percent(fraction)),
        Bar::Unknown if d.doing == Doing::Failed => {
            look.c.border_active = ui.tone_color(Tone::Error);
            (1.0, "—".into())
        }
        Bar::Unknown => (0.0, "—".into()),
    };
    let track = Progress::new(Some(fill)).build(&look);
    // Such a bar says nothing a screen reader should read as a value: its "—" and the status beside it do.
    let track = if d.bar == Bar::Unknown { track.a11y_hidden() } else { track };
    row()
        .w_full()
        .gap(ui.spacing().s4)
        .center_y()
        .child(el().grow(1.0).child(track))
        .child(text(label).font(k.ty.text_small).color(k.c.text_muted).w(34.0).align(Align::End))
}

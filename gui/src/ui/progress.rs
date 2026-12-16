//! Progress bar with its percentage beside it.

use proto::Halted;
use rune::{Align, El, el, row, text};
use rune_kit::Progress;

use super::{Tone, Ui};

/// What a progress bar shows: how far, or that the torrent is halted with no number (ADR 0015,
/// rule 3), and why. Each style draws a halted one its own way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bar {
    /// From 0.0 to 1.0.
    Fraction(f32),
    Halted(Halted),
}

impl Bar {
    /// `fraction`, or halted as `status` says when there's none: a torrent's or a file's progress.
    pub fn of(fraction: Option<f32>, status: &proto::Status) -> Bar {
        match fraction {
            Some(f) => Bar::Fraction(f),
            // A Move or Delete from Unchecked has no number and no halted status: nothing known.
            None => Bar::Halted(status.halted().unwrap_or(Halted::Unchecked)),
        }
    }
}

impl Ui {
    /// `bar` as the look draws it.
    pub fn progress_bar(&self, bar: Bar) -> El {
        (self.blocks.progress_bar)(self, bar)
    }
}

/// Phantom's: the kit's bar with the percentage beside it, rounded down, so 100% means done. A
/// halted torrent shows "—": its bar empty while Unchecked, which isn't a problem, else full in
/// the error colour.
pub(super) fn phantom(ui: &Ui, bar: Bar) -> El {
    let k = &ui.k;
    // No ring around the track: Rune draws a border over the fill, and the kit's is translucent.
    let mut look = k.clone();
    look.c.border_weak = rune::Color::TRANSPARENT;
    let (fill, label) = match bar {
        Bar::Fraction(fraction) => (fraction, format!("{:.0}%", (fraction * 100.0).floor())),
        Bar::Halted(Halted::Unchecked | Halted::WaitingForDrive) => (0.0, "—".into()),
        Bar::Halted(Halted::MissingFiles | Halted::FilesDontMatch | Halted::DestinationUnavailable | Halted::Error) => {
            look.c.border_active = ui.tone_color(Tone::Error);
            (1.0, "—".into())
        }
    };
    let track = Progress::new(Some(fill)).build(&look);
    // A halted one's bar says nothing a screen reader should read as a value: its "—" and its
    // status do.
    let track = if matches!(bar, Bar::Halted(_)) { track.a11y_hidden() } else { track };
    row()
        .w_full()
        .gap(ui.spacing().s4)
        .center_y()
        .child(el().grow(1.0).child(track))
        .child(text(label).font(k.ty.text_small).color(k.c.text_muted).w(34.0).align(Align::End))
}

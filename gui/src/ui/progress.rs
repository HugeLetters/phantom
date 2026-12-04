//! Progress bar with its percentage beside it.

use proto::Stopped;
use rune::{Align, El, el, row, text};
use rune_kit::Progress;

use super::{Tone, Ui};

/// What a progress bar shows: how far, or that the torrent is stopped with no number (ADR 0015,
/// rule 3), and why. Each theme draws a stopped one its own way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bar {
    /// From 0.0 to 1.0.
    Fraction(f32),
    Stopped(Stopped),
}

impl Bar {
    /// `fraction`, or stopped as `status` says when there's none: a torrent's or a file's progress.
    pub fn of(fraction: Option<f32>, status: &proto::Status) -> Bar {
        match fraction {
            Some(f) => Bar::Fraction(f),
            // A Move or Delete from Unchecked has no number and no stopped status: nothing known.
            None => Bar::Stopped(status.stopped().unwrap_or(Stopped::Unchecked)),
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
/// stopped torrent shows "—": its bar empty while Unchecked, which isn't a problem, else full in
/// the error colour.
pub(super) fn phantom(ui: &Ui, bar: Bar) -> El {
    let k = &ui.k;
    // No ring around the track: Rune draws a border over the fill, and the kit's is translucent.
    let mut look = k.clone();
    look.c.border_weak = rune::Color::TRANSPARENT;
    let (fill, label) = match bar {
        Bar::Fraction(fraction) => (fraction, format!("{:.0}%", (fraction * 100.0).floor())),
        Bar::Stopped(Stopped::Unchecked) => (0.0, "—".into()),
        Bar::Stopped(Stopped::MissingFiles | Stopped::FilesDontMatch | Stopped::DestinationUnavailable | Stopped::Error) => {
            look.c.border_active = ui.tone_color(Tone::Error);
            (1.0, "—".into())
        }
    };
    let track = Progress::new(Some(fill)).build(&look);
    // A stopped one's bar says nothing a screen reader should read as a value: its "—" and its
    // status do.
    let track = if matches!(bar, Bar::Stopped(_)) { track.a11y_hidden() } else { track };
    row()
        .w_full()
        .gap(ui.spacing().s4)
        .center_y()
        .child(el().grow(1.0).child(track))
        .child(text(label).font(k.ty.text_small).color(k.c.text_muted).w(34.0).align(Align::End))
}

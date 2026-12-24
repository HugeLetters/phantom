//! The progress bar, the kit's part 8 (design/ui-kit.md §2): how far a torrent or a file is, or that
//! nothing is known, drawn whole by the look's slot ([`super::blocks::ProgressBar`]) from its status,
//! its value and whether its row is selected. It takes no input, so it has no wiring.

use proto::{Halted, Status};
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
    /// Nothing to show yet: the torrent's info hasn't arrived.
    NoInfo,
}

impl Bar {
    /// `fraction`, or halted as `status` says when there's none: a torrent's or a file's progress.
    pub fn of(fraction: Option<f32>, status: &Status) -> Bar {
        match fraction {
            Some(f) => Bar::Fraction(f),
            // A Move or Delete from Unchecked has no number and no halted status: nothing known.
            None => Bar::Halted(status.halted().unwrap_or(Halted::Unchecked)),
        }
    }
}

/// What the slot draws a bar from.
pub struct ProgressData<'a> {
    /// Unique in the window: what the slot's local state is keyed by ([`Ui::local`]).
    pub key: &'a str,
    pub status: &'a Status,
    pub bar: Bar,
    /// Its row is selected: it sits on the look's chosen highlight.
    pub selected: bool,
}

impl Ui {
    /// A progress bar as the look draws it.
    pub fn progress_bar(&self, data: &ProgressData) -> El {
        (self.blocks.progress_bar)(self, data)
    }
}

/// Phantom's: the kit's bar with the percentage beside it, rounded down, so 100% means done. A
/// halted torrent shows "—": its bar empty while Unchecked, which isn't a problem, else full in
/// the error colour. Before the info arrives, "–" alone: a magnet can fetch for minutes, and a
/// looping animation would keep the window drawing the whole time.
pub(super) fn phantom(ui: &Ui, d: &ProgressData) -> El {
    let k = &ui.k;
    // No ring around the track: Rune draws a border over the fill, and the kit's is translucent.
    let mut look = k.clone();
    look.c.border_weak = rune::Color::TRANSPARENT;
    let (fill, label) = match d.bar {
        Bar::NoInfo => return ui.cell_text("–", Tone::Muted, true),
        Bar::Fraction(fraction) => (fraction, percent(fraction)),
        Bar::Halted(Halted::Unchecked | Halted::WaitingForDrive) => (0.0, "—".into()),
        Bar::Halted(Halted::MissingFiles | Halted::FilesDontMatch | Halted::DestinationUnavailable | Halted::Error) => {
            look.c.border_active = ui.tone_color(Tone::Error);
            (1.0, "—".into())
        }
    };
    let track = Progress::new(Some(fill)).build(&look);
    // A halted one's bar says nothing a screen reader should read as a value: its "—" and its
    // status do.
    let track = if matches!(d.bar, Bar::Halted(_)) { track.a11y_hidden() } else { track };
    row()
        .w_full()
        .gap(ui.spacing().s4)
        .center_y()
        .child(el().grow(1.0).child(track))
        .child(text(label).font(k.ty.text_small).color(k.c.text_muted).w(34.0).align(Align::End))
}

/// `fraction` as a percentage, rounded down, so 100% means done.
pub fn percent(fraction: f32) -> String {
    format!("{:.0}%", (fraction * 100.0).floor())
}

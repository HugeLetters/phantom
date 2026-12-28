//! The progress bar, the kit's part 8 (design/ui-kit.md §2): how far something is, or that nothing is
//! known, drawn whole by the look's slot ([`super::blocks::ProgressBar`]) from what goes on with it,
//! its value and what it sits on ([`Ui::ground`]: a chosen row or not). It takes no input, so it has no wiring.

use rune::{Align, El, el, row, text};
use rune_kit::Progress;

use super::{Role, Tone, Ui};

/// What goes on with the thing a bar is about. An app says which of these each of its own statuses is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    /// It's coming in, or being made.
    Running,
    /// It goes from one place to another.
    Moving,
    Checking,
    /// It's all there, and others get it from here.
    Sharing,
    /// Its turn comes after others'.
    Queued,
    /// It goes on by itself, once it has what it needs.
    Waiting,
    Paused,
    /// It ended, all there or not.
    Done,
    /// Nobody has looked yet, which isn't a problem.
    Unknown,
    /// Something is wrong with it.
    Failed,
}

/// What a progress bar shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bar {
    /// From 0.0 to 1.0.
    Fraction(f32),
    /// No telling how far it is; its [`Doing`] says why.
    Unknown,
    /// Nothing to measure yet.
    NotYet,
}

/// What the slot draws a bar from.
pub struct ProgressData<'a> {
    /// Unique in the window: what the slot's local state is keyed by ([`Ui::local`]).
    pub key: &'a str,
    pub doing: Doing,
    /// The same in the app's own words, as beside the bar. The app may tell apart what's one [`Doing`] here, and a
    /// style that shows a change goes by the words.
    pub words: &'a str,
    pub bar: Bar,
}

impl Ui {
    /// A progress bar as the look draws it.
    pub fn progress_bar(&self, data: &ProgressData) -> El {
        (self.blocks.progress_bar)(self, data)
    }
}

/// Phantom's: the kit's bar with the percentage beside it, rounded down, so 100% means done. With no
/// telling how far, "—": its bar full in the error colour where something is wrong, else empty. With
/// nothing to measure yet, "–" alone: a magnet can fetch for minutes, and a
/// looping animation would keep the window drawing the whole time.
pub(super) fn phantom(ui: &Ui, d: &ProgressData) -> El {
    let k = &ui.k;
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

/// `fraction` as a percentage, rounded down, so 100% means done.
pub fn percent(fraction: f32) -> String {
    format!("{:.0}%", (fraction * 100.0).floor())
}

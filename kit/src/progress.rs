//! The progress bar, the kit's part 8 (design/ui-kit.md §2): how far something is, or that nothing is
//! known, drawn whole by the look's slot ([`super::blocks::ProgressBar`]) from what goes on with it,
//! its value and what it sits on ([`Ui::ground`]: a chosen row or not). It takes no input, so it has no wiring.

use rune::{El, row};

use super::Ui;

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
    /// A progress bar as the look draws it. A screen reader hears how far it is as [`percent`] says it, or, where
    /// there's no telling, the status's own word.
    pub fn progress_bar(&self, data: &ProgressData) -> El {
        let bar = row().w_full().role("progressbar").child((self.blocks.progress_bar)(self, data).a11y_hidden());
        match data.bar {
            Bar::Fraction(f) => bar.range_value(f64::from(whole_percent(f)) / 100.0, 0.0, 1.0).a11y_value(percent(f)),
            Bar::Unknown | Bar::NotYet => bar.a11y_value(data.words),
        }
    }
}

/// `fraction` as a percentage, rounded down, so 100% means done.
pub fn percent(fraction: f32) -> String {
    format!("{:.0}%", whole_percent(fraction))
}

fn whole_percent(fraction: f32) -> f32 {
    (fraction * 100.0).floor()
}

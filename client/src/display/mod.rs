//! Everything clients show people: sizes and durations, and the words for the service's typed
//! reasons (refusals, why a destination is unavailable), statuses, priorities and what an add
//! did. Shared by the CLI and the app; the service only states the facts.
//!
//! By subject, in submodules; what the CLI shows too is re-exported here.

use std::num::NonZeroU16;
use std::path::Path;
use std::time::Duration;

use proto::{
    AbsolutePath, Action, Added, Answer, CantUndo, Found, Kept, KeptWhy, LimitProblem, ListenPort, NotMoved, NotPlaced, Priority, Ratio,
    Reached, Refusal, SeedTime, ServiceError, SpeedLimit, Status, TorrentFailure, TorrentRefusal, Unavailable, UndoAction, Undoable,
    Volume, Why as AnswerWhy,
};

use crate::connection::{Cant, Lost, OsError, State, TellRefusal};
use crate::setting::ValueProblem;
use crate::{Failure, LinkProblem};

pub mod app;
pub mod connection;
#[cfg(test)]
mod disk_tests;
#[cfg(test)]
mod label_tests;
pub mod moving;
pub mod notice;
pub mod reach;
mod sentence;
pub mod settings;
#[cfg(test)]
mod tests;
pub mod torrents;
pub mod undo;

#[allow(unused_imports, reason = "each submodule reads the others' words through `super::*`")]
use self::{app::*, connection::*, moving::*, notice::*, settings::*, torrents::*, undo::*};
pub(crate) use crate::platform::words::System;
pub use crate::platform::words::TRASH;
pub(crate) use sentence::said;

// `connection_why` and `add_failure`: the pinned words of a lost connection (#780) read them here.
pub use connection::connection_why;
pub use sentence::{Piece, Sentence};
pub use settings::{
    listen_port, listen_port_in_use, ratio, records_set_aside_why, records_unreadable_why, seed_time, setting_undone, settings_reset,
    speed_limit, value_problem,
};
pub use torrents::{
    add_failure, added, command_failed_of, commands_failed, move_progress, name_problem, not_added, priority, service_error, status,
    status_reason, unavailable,
};
pub use undo::{not_back, partly_undone, undone};

const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];

/// A size, and with "/s" a speed: to one decimal, in the smallest unit that shows it below 1000, so
/// its number is never wider than "999.9". What would print as 1000 goes to the next unit:
/// 1023.9 MiB is "1.0 GiB". The largest unit takes all the rest.
pub fn bytes(n: u64) -> String {
    match unit_of(n) {
        0 => format!("{n} B"),
        unit => format!("{:.1} {}", in_unit(n, unit), UNITS[unit]),
    }
}

/// `n` more exactly than [`bytes`] shows it: whole, one unit smaller, thousands set off. "1,023 MiB"
/// for what shows as "1.0 GiB". `None` where it shows in bytes, which is exact.
pub fn bytes_finer(n: u64) -> Option<String> {
    let finer = unit_of(n).checked_sub(1)?;
    Some(format!("{} {}", thousands(in_unit(n, finer)), UNITS[finer]))
}

/// The unit [`bytes`] shows `n` in, as a place in [`UNITS`].
fn unit_of(n: u64) -> usize {
    let mut unit = 0;
    // What a unit can't show below 1000: 1000 B, and from 999.95, which one decimal rounds up.
    while unit < UNITS.len() - 1 && in_unit(n, unit) >= if unit == 0 { 1000.0 } else { 999.95 } {
        unit += 1;
    }
    unit
}

fn in_unit(n: u64, unit: usize) -> f64 {
    n as f64 / (1_u64 << (10 * unit)) as f64
}

/// A number rounded to a whole one, a comma every three digits: "10,138".
fn thousands(value: f64) -> String {
    let digits = format!("{value:.0}");
    let mut said = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

pub fn duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s / 60 % 60),
    }
}

fn paths(files: &[AbsolutePath]) -> Sentence {
    listed(files.iter().map(|f| -> &Path { f }))
}

/// `paths` one after the other: "/d/a.mkv, /d/b.mkv".
fn listed<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Sentence {
    paths.into_iter().fold(Sentence::default(), |all, path| match all.is_empty() {
        true => path.into(),
        false => said![all, ", ", path],
    })
}

/// What a menu item says of `n` selected torrents: nothing for one (or none), " 3 torrents" for more.
fn several(n: usize) -> String {
    if n <= 1 { String::new() } else { format!(" {n} torrents") }
}

/// An old and a new value, in a list: "10 MB/s → 2 MB/s".
pub fn changed(old: &str, new: &str) -> String {
    format!("{old} → {new}")
}

/// `text` without the OS's own code in its tail: "Operation not permitted (os error 1)" is
/// "Operation not permitted".
pub(crate) fn without_os_code(text: &str) -> &str {
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => &text[..at],
        _ => text,
    }
}

/// `s` with its first letter lowercase, as a sentence's tail.
fn lower(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_lowercase().chain(chars).collect())
}

/// `text` with a capital first letter. The service's and `refusal`'s wording is lowercase so it
/// composes after "error: " and in chains; a surface that shows it alone makes it a sentence.
pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

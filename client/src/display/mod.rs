//! Everything clients show people: sizes and durations, and the words for the service's typed
//! reasons (refusals, why a destination is unavailable), statuses, priorities and what an add
//! did. Shared by the CLI and the app; the service only states the facts.
//!
//! By subject, in submodules; what the CLI shows too is re-exported here.

use std::num::NonZeroU16;
use std::path::Path;
use std::time::Duration;

use proto::{
    AbsolutePath, Action, Added, Answer, CantUndo, Direction, Found, Kept, KeptWhy, LimitProblem, ListenPort, NotMoved, NotPlaced,
    Priority, Ratio, Reached, Refusal, SeedTime, SeedingLimit, ServiceError, SpeedLimit, Status, TorrentFailure, TorrentRefusal,
    Unavailable, UndoAction, Undoable, Volume, Why as AnswerWhy,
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
pub mod settings;
#[cfg(test)]
mod tests;
pub mod torrents;
pub mod undo;

#[allow(unused_imports, reason = "each submodule reads the others' words through `super::*`")]
use self::{app::*, connection::*, moving::*, notice::*, settings::*, torrents::*, undo::*};

// `connection_why` and `add_failure`: the pinned words of a lost connection (#780) read them here.
pub use connection::connection_why;
pub use settings::{
    listen_port, listen_port_in_use, ratio, records_set_aside_why, records_unreadable_why, seed_time, setting_undone, settings_reset,
    speed_limit, value_problem,
};
pub use torrents::{
    add_failure, added, command_failed_of, commands_failed, move_progress, name_problem, not_added, priority, service_error, status,
    status_reason, unavailable,
};
pub use undo::{not_back, partly_undone, undone};

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{n} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

pub fn duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s / 60 % 60),
    }
}

/// How a sentence writes a path in it: the CLI writes it whole ([`full`]), where it's copied and pasted
/// in a terminal; the app writes it as it writes a path line (`~` for home, cut in the middle).
pub type Show<'a> = &'a dyn Fn(&Path) -> String;

/// A path whole, as the operating system writes it: what the CLI shows.
pub fn full(path: &Path) -> String {
    path.display().to_string()
}

fn paths(files: &[AbsolutePath], show: Show) -> String {
    files.iter().map(|f| show(f)).collect::<Vec<_>>().join(", ")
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

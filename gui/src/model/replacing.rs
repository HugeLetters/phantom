//! Resume at Files don't match asks first (ADR 0015, rule 4): "Replace your files with the
//! torrent's? Yours go to the Trash." A Resume of a selection resumes at once the torrents that
//! aren't at Files don't match, and asks about those that are, one dialog after another in the
//! list's order, "· 1 of 3" in the title; "Apply to the remaining N" gives the rest the same
//! answer. Replace is that torrent's yes, Cancel its no (and Escape): nothing is sent for it, and it
//! stays where it was. Once every torrent is answered, one Replace goes to those that said yes (the
//! service's Replace also runs them); a torrent that isn't at Files don't match by then is refused
//! as any command is.
//!
//! Every Resume the GUI sends goes through [`resume`]: the toolbar, the menus, the palette, a row's
//! toggle and a notice's Try again.

use std::collections::VecDeque;

use proto::{Status, TorrentCommand, TorrentId};

use super::Phantom;
use crate::overlay::Overlay;

/// The dialog while it asks.
#[derive(Debug, Default)]
pub struct Replacing {
    ask: Option<Ask>,
}

/// The torrents to ask about, the first being asked now, and what's been answered yes.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// Not answered yet, with their names: the front is the one the dialog asks about.
    queue: VecDeque<(TorrentId, String)>,
    /// How many there were when it opened: the title's counter.
    of: usize,
    /// "Apply to the remaining N" is ticked.
    pub apply_to_rest: bool,
    /// Answered Replace.
    replace: Vec<TorrentId>,
}

impl Ask {
    /// The torrent asked about, by name.
    pub fn name(&self) -> &str {
        self.queue.front().map_or("", |(_, n)| n.as_str())
    }

    /// Where it is among those asked about, 1 first, and how many there are.
    pub fn at(&self) -> usize {
        self.of - self.queue.len() + 1
    }

    pub fn of(&self) -> usize {
        self.of
    }

    /// How many more are to be asked after this one.
    pub fn remaining(&self) -> usize {
        self.queue.len().saturating_sub(1)
    }
}

impl Replacing {
    pub fn dialog(&self) -> Option<&Ask> {
        self.ask.as_ref()
    }
}

/// The dialog, while it's drawn: it asks, and no other overlay is up over it.
pub fn shown(s: &Phantom) -> Option<&Ask> {
    s.replacing.dialog().filter(|_| crate::overlay::up(s) == Some(Overlay::Replace))
}

/// Resume `ids`: those at Files don't match are asked about, the others resume now.
pub fn resume(s: &mut Phantom, ids: &[TorrentId]) {
    let asks = |t: &proto::TorrentInfo| t.status == Status::FilesDontMatch;
    let (ask, now): (Vec<_>, Vec<_>) = ids.iter().filter_map(|id| s.torrents.iter().find(|t| t.id == *id)).partition(|t| asks(t));
    let now: Vec<TorrentId> = now.iter().map(|t| t.id).collect();
    let ask: Vec<(TorrentId, String)> = ask.iter().map(|t| (t.id, t.display_name().to_owned())).collect();
    if !now.is_empty() {
        super::command(&mut *s.service, &now, TorrentCommand::Resume);
    }
    if ask.is_empty() {
        return;
    }
    match &mut s.replacing.ask {
        // Already asking: these join the queue.
        Some(open) => {
            for (id, name) in ask {
                if !open.queue.iter().any(|(q, _)| *q == id) && !open.replace.contains(&id) {
                    open.queue.push_back((id, name));
                    open.of += 1;
                }
            }
        }
        None => {
            let of = ask.len();
            s.replacing.ask = Some(Ask { queue: ask.into(), of, apply_to_rest: false, replace: Vec::new() });
            crate::overlay::opening(s, Overlay::Replace);
        }
    }
}

/// Replace (`true`) or Cancel (`false`) for the torrent asked about, and with "Apply to the
/// remaining" ticked, for every one still to be asked. The last answer sends the Replace.
pub fn answer(s: &mut Phantom, replace: bool) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    let taken = if ask.apply_to_rest { ask.queue.len() } else { 1 };
    let taken: Vec<TorrentId> = ask.queue.drain(..taken.min(ask.queue.len())).map(|(id, _)| id).collect();
    if replace {
        ask.replace.extend(taken);
    }
    if !ask.queue.is_empty() {
        return;
    }
    let Some(done) = s.replacing.ask.take() else { return };
    if !done.replace.is_empty() {
        super::command(&mut *s.service, &done.replace, TorrentCommand::Replace);
    }
}

/// "Apply to the remaining N" is ticked, or not.
pub fn apply_to_rest(s: &mut Phantom) {
    if let Some(ask) = s.replacing.ask.as_mut() {
        ask.apply_to_rest = !ask.apply_to_rest;
    }
}

/// A dialog showing `names`, for a scene or a test that draws it as it is.
#[cfg(test)]
pub fn showing(names: &[&str]) -> Replacing {
    let queue: VecDeque<_> = names.iter().zip(1..).map(|(n, i)| (i, (*n).to_owned())).collect();
    Replacing { ask: Some(Ask { of: queue.len(), queue, apply_to_rest: false, replace: Vec::new() }) }
}

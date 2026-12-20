//! Resume at Files don't match asks first (ADR 0015, rule 4): "Replace your files with the
//! torrent's? Yours go to the Trash." Every Resume is sent as it is, and the service refuses those
//! that ask first: not one at Files don't match with a file changed since read, which it checks
//! (rule 2). So a Resume of a selection resumes at once what it can, and asks about the rest, one dialog after another in the
//! list's order, "· 1 of 3" in the title; "Apply to the remaining N" gives the rest the same
//! answer. Replace is that torrent's yes, Cancel its no (and Escape): nothing is sent for it, and it
//! stays where it was. Once every torrent is answered, one Replace goes to those that said yes (the
//! service's Replace also runs them); a torrent that isn't at Files don't match by then is refused
//! as any command is.
//!
//! Every Resume the GUI sends goes through [`resume`]: the toolbar, the menus, the palette, a row's
//! toggle and a notice's Try again.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use proto::{TorrentCommand, TorrentId};

use super::Phantom;
use crate::overlay::Overlay;
use crate::platform::Show;

/// The dialog while it asks.
#[derive(Debug, Default)]
pub struct Replacing {
    ask: Option<Ask>,
}

/// A torrent to ask about.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    id: TorrentId,
    name: String,
    /// The person's files that go to the Trash, as the service named them: below `folder`.
    yours: Vec<PathBuf>,
    /// The folder the torrent was added into.
    folder: PathBuf,
}

/// The torrents to ask about, the first being asked now, and what's been answered yes.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// Not answered yet: the front is the one the dialog asks about.
    queue: VecDeque<Asked>,
    /// The Reveal icon the pointer rests on, for its tooltip.
    pub explained: Option<&'static str>,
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
        self.queue.front().map_or("", |a| a.name.as_str())
    }

    /// The person's files of the torrent asked about that go to the Trash, each below the folder the
    /// torrent was added into; none when the service named none.
    pub fn yours(&self) -> &[PathBuf] {
        self.queue.front().map_or(&[], |a| a.yours.as_slice())
    }

    /// The folder the torrent asked about was added into, which [`yours`](Self::yours) are below.
    pub fn folder(&self) -> &Path {
        self.queue.front().map_or(Path::new(""), |a| a.folder.as_path())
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

/// Resume `ids`. The service decides each on its files as they are now: those it refuses as asking
/// first are asked about, in the order sent.
pub fn resume(s: &mut Phantom, ids: &[TorrentId]) {
    super::command_holding(
        &mut *s.service,
        None,
        ids,
        TorrentCommand::Resume,
        |_, _| {},
        |s, failed| {
            let asked: Vec<(TorrentId, Vec<PathBuf>)> =
                failed.iter().filter_map(|(id, e)| asks_first(e).map(|yours| (*id, yours.to_vec()))).collect();
            failed.retain(|(_, e)| asks_first(e).is_none());
            ask(s, asked);
        },
    );
}

/// The person's files it names, when the refusal is to ask first.
fn asks_first(failure: &client::Failure) -> Option<&[PathBuf]> {
    match failure {
        client::Failure::Refused(proto::Refusal::Torrent { why: proto::TorrentRefusal::AsksFirst { yours }, .. }) => Some(yours),
        _ => None,
    }
}

/// Opens the dialog about `ids`, or adds them to the one open.
fn ask(s: &mut Phantom, ids: Vec<(TorrentId, Vec<PathBuf>)>) {
    let named = |(id, yours): (TorrentId, Vec<PathBuf>)| {
        s.torrents.iter().find(|t| t.id == id).map(|t| {
            // Where it's at is the file itself or its folder: either way the folder it was added into is above.
            let folder = t.location.as_deref().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
            Asked { id, name: t.display_name().to_owned(), yours, folder }
        })
    };
    let ask: Vec<Asked> = ids.into_iter().filter_map(named).collect();
    if ask.is_empty() {
        return;
    }
    match &mut s.replacing.ask {
        // Already asking: these join the queue.
        Some(open) => {
            for asked in ask {
                if !open.queue.iter().any(|q| q.id == asked.id) && !open.replace.contains(&asked.id) {
                    open.queue.push_back(asked);
                    open.of += 1;
                }
            }
        }
        None => {
            let of = ask.len();
            s.replacing.ask = Some(Ask { queue: ask.into(), explained: None, of, apply_to_rest: false, replace: Vec::new() });
            crate::overlay::opening(s, Overlay::Replace);
        }
    }
}

/// Replace (`true`) or Cancel (`false`) for the torrent asked about, and with "Apply to the
/// remaining" ticked, for every one still to be asked. The last answer sends the Replace.
pub fn answer(s: &mut Phantom, replace: bool) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    let taken = if ask.apply_to_rest { ask.queue.len() } else { 1 };
    let taken: Vec<TorrentId> = ask.queue.drain(..taken.min(ask.queue.len())).map(|a| a.id).collect();
    if replace {
        ask.replace.extend(taken);
    }
    if !ask.queue.is_empty() {
        return;
    }
    let Some(done) = s.replacing.ask.take() else { return };
    if !done.replace.is_empty() {
        super::command(&mut *s.service, &done.replace, TorrentCommand::Replace { keep: Default::default() });
    }
}

/// "Apply to the remaining N" is ticked, or not.
pub fn apply_to_rest(s: &mut Phantom) {
    if let Some(ask) = s.replacing.ask.as_mut() {
        ask.apply_to_rest = !ask.apply_to_rest;
    }
}

/// The pointer came to rest on Reveal icon `key`, or left it: its tooltip shows while it rests.
pub fn explain(s: &mut Phantom, key: &'static str, resting: bool) {
    if let Some(ask) = s.replacing.ask.as_mut() {
        match resting {
            true => ask.explained = Some(key),
            false if ask.explained == Some(key) => ask.explained = None,
            false => {}
        }
    }
}

/// Shows the `i`th of the person's files that go to the Trash in Finder; the dialog stays open.
pub fn reveal(s: &mut Phantom, i: usize) {
    let Some(asked) = s.replacing.ask.as_ref().and_then(|a| a.queue.front()) else { return };
    let Some(yours) = asked.yours.get(i) else { return };
    let path = asked.folder.join(yours);
    crate::model::opening::show(s, &path, Show::Reveal);
}

/// A dialog showing `names`, for a scene or a test that draws it as it is.
#[cfg(test)]
pub fn showing(names: &[&str]) -> Replacing {
    showing_yours(names, &[])
}

/// A dialog showing `names`, the first with `yours` to go to the Trash, in the folder `/Downloads`.
#[cfg(test)]
pub fn showing_yours(names: &[&str], yours: &[&str]) -> Replacing {
    let queue: VecDeque<_> = names
        .iter()
        .zip(1..)
        .map(|(n, i)| Asked {
            id: i,
            name: (*n).to_owned(),
            yours: if i == 1 { yours.iter().map(PathBuf::from).collect() } else { Vec::new() },
            folder: PathBuf::from("/Downloads"),
        })
        .collect();
    Replacing { ask: Some(Ask { of: queue.len(), queue, explained: None, apply_to_rest: false, replace: Vec::new() }) }
}

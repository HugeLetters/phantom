//! Resume at Files don't match asks first (ADR 0015, rule 4): "Replace your files with the
//! torrent's? Those replaced go to the Trash." Every Resume is sent as it is, and the service refuses those
//! that ask first: not one at Files don't match with a file changed since read, which it checks
//! (rule 2). So a Resume of a selection resumes at once what it can, and asks about the rest, one dialog after another in the
//! list's order, "· 1 of 3" in the title. The dialog is the clash dialog's list (#1332): a row for each
//! of the person's files, Keep yours or Replace, at Keep yours (nothing is trashed), and a top row that
//! sets them all. "Apply to the remaining N" gives the rest the top row's choice (Keep yours unless it's
//! Replace). Cancel (and Escape) is that torrent's no: nothing is sent for it, and it stays where it
//! was. Replace is its yes: those it keeps are not trashed and set Off (`Replace { keep }`, by file
//! index, which the torrent's details give: they're watched while the dialog is open). Once every
//! torrent is answered, one Replace goes to each that said yes (the service's Replace also runs
//! them); a torrent that isn't at Files don't match by then is refused as any command is.
//!
//! Every Resume the GUI sends goes through [`resume`]: the toolbar, the menus, the palette, a row's
//! toggle and a notice's Try again.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use proto::{TorrentCommand, TorrentId};

use super::Phantom;
use crate::overlay::Overlay;
use crate::platform::Show;

/// The dialog while it asks.
#[derive(Debug, Default)]
pub struct Replacing {
    ask: Option<Ask>,
    /// A scene's: what to do to the app once the dialog opens, to show it with choices made.
    #[cfg(feature = "headless")]
    preset: Option<fn(&mut Phantom)>,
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
    /// For each of `yours`: put the torrent's over it (else it's kept). None is, at first.
    replace: Vec<bool>,
    /// The torrent's file each of `yours` is, once its details are known: what `keep` names.
    index: Vec<Option<usize>>,
}

impl Asked {
    fn new(id: TorrentId, name: String, yours: Vec<PathBuf>, folder: PathBuf) -> Self {
        let n = yours.len();
        Asked { id, name, yours, folder, replace: vec![false; n], index: vec![None; n] }
    }

    /// Which file of the torrent each of `yours` is, from its details (as the service names them:
    /// a single-file torrent's by its name, else below the torrent's folder).
    fn resolve(&mut self, details: &proto::Details) {
        let Some(name) = details.location.file_name() else { return };
        let single = details.files.len() == 1;
        let below = |f: &proto::File| if single { PathBuf::from(name) } else { Path::new(name).join(&f.path) };
        for (at, yours) in self.yours.iter().enumerate() {
            self.index[at] = details.files.iter().find(|f| below(f) == *yours).map(|f| f.index);
        }
    }

    /// What `replace` leaves the person's: the indices of the files kept, none if one's unknown.
    fn keep(&self) -> Option<BTreeSet<usize>> {
        self.replace.iter().zip(&self.index).filter(|(replace, _)| !**replace).map(|(_, index)| *index).collect()
    }
}

/// The torrents to ask about, the first being asked now, and what's been answered yes.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// Not answered yet: the front is the one the dialog asks about.
    queue: VecDeque<Asked>,
    /// The Reveal icon or choice (its key) the pointer rests on, for its tooltip.
    pub explained: Option<String>,
    /// How many there were when it opened: the title's counter.
    of: usize,
    /// "Apply to the remaining N" is ticked.
    pub apply_to_rest: bool,
    /// Answered Replace, with the files each keeps.
    replace: Vec<(TorrentId, BTreeSet<usize>)>,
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

    /// For each of [`yours`](Self::yours): the torrent's replaces it (`true`), or yours stays.
    pub fn replaces(&self) -> &[bool] {
        self.queue.front().map_or(&[], |a| a.replace.as_slice())
    }

    /// What every row chooses, `None` while they differ (or there are none).
    pub fn top(&self) -> Option<bool> {
        let replaces = self.replaces();
        let first = *replaces.first()?;
        replaces.iter().all(|r| *r == first).then_some(first)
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

    /// A scene's choices: `preset` runs on the app each time the dialog opens.
    #[cfg(feature = "headless")]
    pub fn preset(&mut self, preset: fn(&mut Phantom)) {
        self.preset = Some(preset);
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
            let mut asked = Asked::new(id, t.display_name().to_owned(), yours, folder);
            if let Some(details) = s.pane.details.as_ref().filter(|d| d.id == id) {
                asked.resolve(details);
            }
            asked
        })
    };
    let ask: Vec<Asked> = ids.into_iter().filter_map(named).collect();
    if ask.is_empty() {
        return;
    }
    let ids: Vec<TorrentId> = ask.iter().map(|a| a.id).collect();
    match &mut s.replacing.ask {
        // Already asking: these join the queue.
        Some(open) => {
            for asked in ask {
                if !open.queue.iter().any(|q| q.id == asked.id) && open.replace.iter().all(|(id, _)| *id != asked.id) {
                    open.queue.push_back(asked);
                    open.of += 1;
                }
            }
        }
        None => {
            let of = ask.len();
            s.replacing.ask = Some(Ask { queue: ask.into(), explained: None, of, apply_to_rest: false, replace: Vec::new() });
            crate::overlay::opening(s, Overlay::Replace);
            #[cfg(feature = "headless")]
            if let Some(preset) = s.replacing.preset {
                preset(s);
            }
        }
    }
    // Their files' indices come with their details, which the pane has for one torrent only.
    let mut watched = s.pane.watching.clone();
    watched.extend(ids);
    s.service.watch_details(watched);
}

/// A snapshot's details: the torrents asked about learn which file each of the person's is.
pub fn learn(s: &mut Phantom, details: &[proto::Details]) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    for asked in &mut ask.queue {
        if let Some(d) = details.iter().find(|d| d.id == asked.id) {
            asked.resolve(d);
        }
    }
}

/// Replace (`true`) or Cancel (`false`) for the torrent asked about, and with "Apply to the
/// remaining" ticked, for every one still to be asked (Replace gives them the top row's choice: all
/// replaced, or none). The last answer sends the Replaces.
pub fn answer(s: &mut Phantom, replace: bool) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    let all = ask.top() == Some(true);
    let taken = if ask.apply_to_rest { ask.queue.len() } else { 1 };
    for (at, mut asked) in ask.queue.drain(..taken.min(ask.queue.len())).enumerate() {
        if !replace {
            continue;
        }
        // The ones that follow take the top row's choice for every file.
        if at > 0 {
            asked.replace.iter_mut().for_each(|r| *r = all);
        }
        // A file kept that isn't known yet can't be kept: that torrent is left as it is.
        if let Some(keep) = asked.keep() {
            ask.replace.push((asked.id, keep));
        }
    }
    if !ask.queue.is_empty() {
        return;
    }
    let Some(done) = s.replacing.ask.take() else { return };
    s.service.watch_details(s.pane.watching.clone());
    for (id, keep) in done.replace {
        super::command(&mut *s.service, &[id], TorrentCommand::Replace { keep });
    }
}

/// A row's choice (`Some(i)`), or the top row's for every row (`None`): `replace` the torrent's
/// over the person's file, or keep it.
pub fn pick(s: &mut Phantom, row: Option<usize>, replace: bool) {
    let Some(asked) = s.replacing.ask.as_mut().and_then(|a| a.queue.front_mut()) else { return };
    match row {
        Some(i) => asked.replace.get_mut(i).into_iter().for_each(|r| *r = replace),
        None => asked.replace.iter_mut().for_each(|r| *r = replace),
    }
}

/// "Apply to the remaining N" is ticked, or not.
pub fn apply_to_rest(s: &mut Phantom) {
    if let Some(ask) = s.replacing.ask.as_mut() {
        ask.apply_to_rest = !ask.apply_to_rest;
    }
}

/// The pointer came to rest on `key` (a Reveal icon or a choice), or left it: its tooltip shows while it rests.
pub fn explain(s: &mut Phantom, key: &str, resting: bool) {
    if let Some(ask) = s.replacing.ask.as_mut() {
        match resting {
            true => ask.explained = Some(key.to_owned()),
            false if ask.explained.as_deref() == Some(key) => ask.explained = None,
            false => {}
        }
    }
}

/// Shows the `i`th of the person's files in Finder; the dialog stays open.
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
        .map(|(n, i)| {
            let yours = if i == 1 { yours.iter().map(PathBuf::from).collect() } else { Vec::new() };
            let mut asked = Asked::new(i, (*n).to_owned(), yours, PathBuf::from("/Downloads"));
            // The files' indices, as a torrent of these files has them.
            asked.index = (0..asked.yours.len()).map(Some).collect();
            asked
        })
        .collect();
    Replacing {
        ask: Some(Ask { of: queue.len(), queue, explained: None, apply_to_rest: false, replace: Vec::new() }),
        ..Default::default()
    }
}

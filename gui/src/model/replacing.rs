//! Resume at Files don't match asks first (ADR 0015, rule 4): "Replace your poster.jpg with the
//! torrent's? Yours goes to the Trash." Every Resume is sent as it is, and the service refuses those
//! that ask first: not one at Files don't match with a file changed since read, which it checks
//! (rule 2). So a Resume of a selection resumes at once what it can, and asks about the rest: each of the
//! person's files in turn (#1332), the torrents in the list's order, "· 3 of 18" in the title. Keep yours
//! or Replace is that file's answer, and "Apply to the remaining N" gives it to every one still to be
//! asked about, of every torrent. Cancel (and Escape) is that torrent's no, whatever was answered for its
//! files: nothing is sent for it, and it stays where it was. Nothing happens before every torrent is
//! answered; then one Replace goes to each not cancelled (the service's Replace also runs them). The
//! files kept are not trashed and set Off (`Replace { keep }`, by file index, which the torrent's details
//! give: they're watched while the dialog is open). A torrent that isn't at Files don't match by then is
//! refused as any command is.
//!
//! Every Resume the GUI sends goes through [`resume`]: the toolbar, the menus, the palette, a row's
//! toggle and a notice's Try again.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use client::display;
use proto::{TorrentCommand, TorrentId};
use rune::Tx;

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
    /// What was answered for `yours`, in order: the first without an answer is the one asked about.
    given: Vec<Answer>,
    /// The torrent's file each of `yours` is, once its details are known: what `keep` names.
    index: Vec<Option<usize>>,
}

/// What the person answers for one of their files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// It stays, and the torrent doesn't want it any more.
    Keep,
    /// It goes to the Trash, and the torrent's takes its place.
    Replace,
}

impl Answer {
    /// As the unfolded list says it.
    fn words(self) -> &'static str {
        match self {
            Answer::Keep => display::moving::replace_keep(),
            Answer::Replace => display::torrents::replace_choices()[1],
        }
    }
}

impl Asked {
    fn new(id: TorrentId, name: String, yours: Vec<PathBuf>, folder: PathBuf) -> Self {
        let index = vec![None; yours.len()];
        Asked { id, name, yours, folder, given: Vec::new(), index }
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

    /// The indices of the files kept, none if one's unknown.
    fn keep(&self) -> Option<BTreeSet<usize>> {
        self.given.iter().zip(&self.index).filter(|(answer, _)| **answer == Answer::Keep).map(|(_, index)| *index).collect()
    }

    /// How many questions it has: one for each file, or one when the service named none.
    fn questions(&self) -> usize {
        self.yours.len().max(1)
    }
}

/// The torrents to ask about, the first being asked now, and what's been answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// Not answered yet: the front is the one the dialog asks about.
    queue: VecDeque<Asked>,
    /// Answered, in order, and whether it goes on (Cancel: it doesn't).
    done: Vec<(Asked, bool)>,
    /// The Reveal icon or choice (its key) the pointer rests on, for its tooltip.
    pub explained: Option<String>,
    /// "Apply to the remaining N" is ticked.
    pub apply_to_rest: bool,
    /// "Show all N" is unfolded.
    pub show_all: bool,
}

/// One of the person's files in the list "Show all N" unfolds.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub path: PathBuf,
    pub below: PathBuf,
    /// The dialog asks about it now.
    pub current: bool,
    pub answer: Option<&'static str>,
}

impl Ask {
    fn new(queue: VecDeque<Asked>) -> Self {
        Ask { queue, done: Vec::new(), explained: None, apply_to_rest: false, show_all: false }
    }

    /// The torrent asked about, by name.
    pub fn name(&self) -> &str {
        self.queue.front().map_or("", |a| a.name.as_str())
    }

    /// The person's file asked about, below the folder the torrent was added into; none when the
    /// service named none of the torrent's.
    pub fn yours(&self) -> Option<&Path> {
        self.queue.front().and_then(|a| a.yours.get(a.given.len())).map(PathBuf::as_path)
    }

    /// The folder the torrent asked about was added into, which [`yours`](Self::yours) is below.
    pub fn folder(&self) -> &Path {
        self.queue.front().map_or(Path::new(""), |a| a.folder.as_path())
    }

    /// Where it is among the files asked about, 1 first, and how many there are.
    pub fn at(&self) -> usize {
        self.of() - self.remaining()
    }

    pub fn of(&self) -> usize {
        self.done.iter().map(|(a, _)| a).chain(&self.queue).map(Asked::questions).sum()
    }

    /// How many more are to be asked about after this one.
    pub fn remaining(&self) -> usize {
        let left: usize = self.queue.iter().map(|a| a.questions() - a.given.len()).sum();
        left.saturating_sub(1)
    }

    /// Every file asked about, in order, with its answer: what "Show all N" lists.
    pub fn listed(&self) -> Vec<Listed> {
        let done = self.done.iter().map(|(a, goes)| (a, false, (!goes).then(|| display::moving::replace_left())));
        let asked = self.queue.iter().enumerate().map(|(i, a)| (a, i == 0, None));
        let mut listed = Vec::new();
        for (a, now, whole) in done.chain(asked) {
            if a.yours.is_empty() {
                let answer = whole.or_else(|| (!now && !a.given.is_empty()).then(|| Answer::Replace.words()));
                listed.push(Listed { path: a.folder.join(&a.name), below: PathBuf::from(&a.name), current: now, answer });
            }
            listed.extend(a.yours.iter().enumerate().map(|(i, yours)| Listed {
                path: a.folder.join(yours),
                below: yours.clone(),
                current: now && i == a.given.len(),
                answer: whole.or_else(|| a.given.get(i).map(|answer| answer.words())),
            }));
        }
        listed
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
    send(s, ids, TorrentCommand::Resume);
}

/// Sends `command` to `ids`: those refused as asking first are asked about, in the order sent.
fn send(s: &mut Phantom, ids: &[TorrentId], command: TorrentCommand) {
    super::command_holding(
        &mut *s.service,
        None,
        ids,
        command,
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
                if !open.queue.iter().any(|q| q.id == asked.id) && open.done.iter().all(|(done, _)| done.id != asked.id) {
                    open.queue.push_back(asked);
                }
            }
        }
        None => {
            s.replacing.ask = Some(Ask::new(ask.into()));
            crate::overlay::opening(s, Overlay::Replace);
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

/// Keep yours or Replace for the file asked about, and with "Apply to the remaining" ticked, for every
/// one still to be asked about. The last answer sends the Replaces.
pub fn answer(s: &mut Phantom, answer: Answer, tx: &mut Tx) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    let rest = ask.apply_to_rest;
    while let Some(asked) = ask.queue.front_mut() {
        let left = asked.questions() - asked.given.len();
        asked.given.extend(std::iter::repeat_n(answer, if rest { left } else { 1 }));
        if asked.given.len() == asked.questions() {
            ask.done.extend(ask.queue.pop_front().map(|asked| (asked, true)));
        }
        if !rest {
            break;
        }
    }
    go_on(s);
    show_current(s, tx);
}

/// Cancel for the torrent asked about, whatever was answered for its files, and with "Apply to the
/// remaining" ticked, for every one still to be asked about.
pub fn cancel(s: &mut Phantom) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    let taken = if ask.apply_to_rest { ask.queue.len() } else { 1 };
    ask.done.extend(ask.queue.drain(..taken.min(ask.queue.len())).map(|asked| (asked, false)));
    go_on(s);
}

/// With every torrent answered, sends the Replaces of those not cancelled.
fn go_on(s: &mut Phantom) {
    if s.replacing.ask.as_ref().is_none_or(|ask| !ask.queue.is_empty()) {
        return;
    }
    let Some(done) = s.replacing.ask.take() else { return };
    s.service.watch_details(s.pane.watching.clone());
    for (asked, _) in done.done.into_iter().filter(|(_, goes)| *goes) {
        // A file kept that isn't known yet can't be kept: that torrent is left as it is.
        if let Some(keep) = asked.keep() {
            // A file that stopped matching since the dialog asked brings it back, about them all.
            let yours = (!asked.yours.is_empty()).then(|| asked.yours.clone());
            send(s, &[asked.id], TorrentCommand::Replace { keep, asked: yours });
        }
    }
}

/// "Show all N": unfolds the list of every file asked about, at the one asked about now, or folds it.
pub fn show_all(s: &mut Phantom, tx: &mut Tx) {
    if let Some(ask) = s.replacing.ask.as_mut() {
        ask.show_all = !ask.show_all;
    }
    show_current(s, tx);
}

/// The unfolded list scrolls to the file asked about.
fn show_current(s: &Phantom, tx: &mut Tx) {
    if let Some(at) = s.replacing.dialog().filter(|a| a.show_all).and_then(|a| a.listed().iter().position(|l| l.current)) {
        tx.scroll_into_view(format!("replace-all-{at}"));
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

/// Shows the person's file asked about in Finder; the dialog stays open.
pub fn reveal(s: &mut Phantom) {
    let Some(ask) = s.replacing.ask.as_ref() else { return };
    let Some(path) = ask.yours().map(|yours| ask.folder().join(yours)) else { return };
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
    Replacing { ask: Some(Ask::new(queue)) }
}

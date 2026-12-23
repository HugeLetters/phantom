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
//! give: they're watched while the dialog is open, and an answer given before they came waits for them).
//! A file that stopped matching meanwhile brings the dialog back about that file, the answers given kept. A torrent that isn't at Files don't match by then is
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
    /// Answered, with a file kept, before the details that say which it is came: sent once they do.
    waiting: Vec<Asked>,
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
    /// The answer to each question, in order: a file of `yours` each, or one for the torrent when the
    /// service named none. The first without one is asked about.
    given: Vec<Option<Answer>>,
    /// The torrent's file each of `yours` is, if it has it: what `keep` names. None till its details come.
    index: Option<Vec<Option<usize>>>,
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
    /// `before`: what was answered already, by path, for a torrent asked about again.
    fn new(id: TorrentId, name: String, yours: Vec<PathBuf>, folder: PathBuf, before: &[(PathBuf, Answer)]) -> Self {
        let answered = |path: &PathBuf| before.iter().find(|(p, _)| p == path).map(|(_, answer)| *answer);
        let mut given: Vec<_> = yours.iter().map(answered).collect();
        // Refused with nothing new to ask, or no file named: asked from the start.
        if given.iter().all(Option::is_some) {
            given = vec![None; yours.len().max(1)];
        }
        Asked { id, name, yours, folder, given, index: None }
    }

    /// Which file of the torrent each of `yours` is, from its details (as the service names them:
    /// a single-file torrent's by its name, else below the torrent's folder).
    fn resolve(&mut self, details: &proto::Details) {
        let Some(name) = details.location.file_name().filter(|_| !details.files.is_empty()) else { return };
        let single = details.files.len() == 1;
        let below = |f: &proto::File| if single { PathBuf::from(name) } else { Path::new(name).join(&f.path) };
        let index = |yours: &PathBuf| details.files.iter().find(|f| below(f) == *yours).map(|f| f.index);
        self.index = Some(self.yours.iter().map(index).collect());
    }

    /// What its answers come to; none while one keeps a file its details haven't told the index of yet.
    fn command(&self) -> Option<TorrentCommand> {
        let mut keep = BTreeSet::new();
        for at in (0..self.given.len()).filter(|&at| self.given[at] == Some(Answer::Keep)) {
            let index = match (&self.index, self.yours.is_empty()) {
                (None, false) => return None,
                (Some(index), false) => index[at],
                (_, true) => None,
            };
            match index {
                Some(index) => keep.insert(index),
                // No file of the torrent by that name (it was renamed since, or none was named): nothing
                // can be kept, so nothing is replaced. Resume asks again, about its files as they are.
                None => return Some(TorrentCommand::Resume),
            };
        }
        let asked = (!self.yours.is_empty()).then(|| self.yours.clone());
        Some(TorrentCommand::Replace { keep, asked })
    }

    /// The question asked now, by its place.
    fn at(&self) -> Option<usize> {
        self.given.iter().position(Option::is_none)
    }

    /// How many questions have no answer yet.
    fn left(&self) -> usize {
        self.given.iter().filter(|answer| answer.is_none()).count()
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
        self.queue.front().and_then(|a| a.yours.get(a.at()?)).map(PathBuf::as_path)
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
        self.done.iter().map(|(a, _)| a).chain(&self.queue).map(|a| a.given.len()).sum()
    }

    /// How many more are to be asked about after this one.
    pub fn remaining(&self) -> usize {
        self.queue.iter().map(Asked::left).sum::<usize>().saturating_sub(1)
    }

    /// Every file asked about, in order, with its answer: what "Show all N" lists.
    pub fn listed(&self) -> Vec<Listed> {
        let done = self.done.iter().map(|(a, goes)| (a, false, (!goes).then(|| display::moving::replace_left())));
        let asked = self.queue.iter().enumerate().map(|(i, a)| (a, i == 0, None));
        let mut listed = Vec::new();
        for (a, now, whole) in done.chain(asked) {
            if a.yours.is_empty() {
                let answer = whole.or_else(|| a.given[0].map(Answer::words));
                listed.push(Listed { path: a.folder.join(&a.name), below: PathBuf::from(&a.name), current: now, answer });
            }
            listed.extend(a.yours.iter().enumerate().map(|(i, yours)| Listed {
                path: a.folder.join(yours),
                below: yours.clone(),
                current: now && a.at() == Some(i),
                answer: whole.or_else(|| a.given[i].map(Answer::words)),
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
    send(s, ids, TorrentCommand::Resume, Vec::new());
}

/// Sends `command` to `ids`: those refused as asking first are asked about, in the order sent, but for
/// the files `before` has an answer for already.
fn send(s: &mut Phantom, ids: &[TorrentId], command: TorrentCommand, before: Vec<(PathBuf, Answer)>) {
    super::command_holding(
        &mut *s.service,
        None,
        ids,
        command,
        |_, _| {},
        move |s, failed| {
            let asked: Vec<(TorrentId, Vec<PathBuf>)> =
                failed.iter().filter_map(|(id, e)| asks_first(e).map(|yours| (*id, yours.to_vec()))).collect();
            failed.retain(|(_, e)| asks_first(e).is_none());
            ask(s, asked, &before);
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

/// Opens the dialog about `ids`, or adds them to the one open; the files `before` has are answered already.
fn ask(s: &mut Phantom, ids: Vec<(TorrentId, Vec<PathBuf>)>, before: &[(PathBuf, Answer)]) {
    let named = |(id, yours): (TorrentId, Vec<PathBuf>)| {
        s.torrents.iter().find(|t| t.id == id).map(|t| {
            // Where it's at is the file itself or its folder: either way the folder it was added into is above.
            let folder = t.location.as_deref().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
            let mut asked = Asked::new(id, t.display_name().to_owned(), yours, folder, before);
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
    // This question is the newer one: an answer still waiting for its torrent is dropped.
    s.replacing.waiting.retain(|w| ask.iter().all(|a| a.id != w.id));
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
    watch(s);
}

/// Has the service send the details of every torrent asked about, or answered and waiting for them: the
/// files' indices come with them, and the pane has them for one torrent only.
fn watch(s: &mut Phantom) {
    let asked = s.replacing.ask.iter().flat_map(|ask| ask.done.iter().filter(|(_, goes)| *goes).map(|(a, _)| a).chain(&ask.queue));
    let also: Vec<TorrentId> = asked.chain(&s.replacing.waiting).map(|a| a.id).collect();
    if also != s.pane.also {
        s.pane.also = also;
        s.service.watch_details(s.pane.watched());
    }
}

/// A snapshot's details: the torrents asked about learn which file each of the person's is, and an
/// answer that waited for that is sent; one whose torrent is gone from the list is dropped.
pub fn learn(s: &mut Phantom, details: &[proto::Details]) {
    let Replacing { ask, waiting } = &mut s.replacing;
    let asked = ask.iter_mut().flat_map(|ask| ask.done.iter_mut().map(|(a, _)| a).chain(&mut ask.queue));
    for asked in asked.chain(waiting.iter_mut()) {
        if let Some(d) = details.iter().find(|d| d.id == asked.id) {
            asked.resolve(d);
        }
    }
    if waiting.is_empty() {
        return;
    }
    let mut waited = std::mem::take(waiting);
    waited.retain(|w| s.torrents.iter().any(|t| t.id == w.id));
    send_answered(s, waited);
}

/// Sends what was answered for each of `answered`, or has it wait for its details.
fn send_answered(s: &mut Phantom, answered: Vec<Asked>) {
    for asked in answered {
        match asked.command() {
            Some(command) => {
                let before = asked.yours.iter().cloned().zip(asked.given.iter().copied().flatten()).collect();
                send(s, &[asked.id], command, before);
            }
            None => s.replacing.waiting.push(asked),
        }
    }
    watch(s);
}

/// Keep yours or Replace for the file asked about, and with "Apply to the remaining" ticked, for every
/// one still to be asked about. The last answer sends the Replaces.
pub fn answer(s: &mut Phantom, answer: Answer, tx: &mut Tx) {
    let Some(ask) = s.replacing.ask.as_mut() else { return };
    let count = if ask.apply_to_rest { ask.remaining() + 1 } else { 1 };
    for _ in 0..count {
        let Some(asked) = ask.queue.front_mut() else { break };
        if let Some(at) = asked.at() {
            asked.given[at] = Some(answer);
        }
        if asked.at().is_none() {
            ask.done.extend(ask.queue.pop_front().map(|asked| (asked, true)));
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

/// With every torrent answered, sends the Replaces of those not cancelled. A file that stopped matching
/// since brings the dialog back, about that file.
fn go_on(s: &mut Phantom) {
    if s.replacing.ask.as_ref().is_none_or(|ask| !ask.queue.is_empty()) {
        return;
    }
    let Some(done) = s.replacing.ask.take() else { return };
    send_answered(s, done.done.into_iter().filter(|(_, goes)| *goes).map(|(asked, _)| asked).collect());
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
            let mut asked = Asked::new(i, (*n).to_owned(), yours, PathBuf::from("/Downloads"), &[]);
            // The files' indices, as a torrent of these files has them.
            asked.index = Some((0..asked.yours.len()).map(Some).collect());
            asked
        })
        .collect();
    Replacing { ask: Some(Ask::new(queue)), waiting: Vec::new() }
}

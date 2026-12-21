//! A Move (#24): the actor's side of `lifecycle::moving`. A Move is a step on its torrent's lane
//! (#190) from the moment it comes: once it runs, it's decided on the torrent as it is, its plan is
//! made (refused with the clash, if nothing says what to do with what's in the new destination,
//! or what's there isn't what the clash was answered for),
//! the torrent is kept aside with the pieces librqbit has (its `.bitv`, as for Undo), written ahead
//! in its record, and taken out of librqbit; then its files move on blocking tasks, each reporting
//! back (`moving.rs`), and the step ends, its client answered, once it's moved or back where it was.
//! What comes for the torrent meanwhile waits its turn behind it there, shown done at once; a Remove
//! or a Delete cancels it first, as it comes. A move a restart finishes runs on no step: what comes
//! for its torrent meanwhile is held, as while librqbit samples its pieces (`steps.rs`).
//!
//! A Rename (#331) is a move within its torrent's own destination under a new name ([`Actor::begin`]
//! with a name), each file landing at its path under it: an action on the undo stack, whose part
//! runs until it's renamed or back as it was, and whose undo is a rename back. The record names
//! the new name from where it names the new destination on (`Moving::names`), so a start after a
//! crash finishes or puts back a rename as it does a move. At a new name that's taken, the
//! torrent's own files there are used as they are (#517) and anything else at its files' paths is
//! the clash dialog's, as for a Move (they share the ladder); refused before anything moves when
//! another torrent in the list keeps its files there.
//!
//! A Move or a Rename goes file by file (rule 7, [`Actor::kinds`]): the torrent's own file is carried,
//! a missing one stays missing at the new place, the person's is left where it is, and its own at
//! the new path already (moved there in Finder, #517) is used as it is. Anything else at a new path
//! is the clash dialog's. Refused while it's Unchecked (rule 5).
//!
//! Once it's over the torrent is size-checked where its files are now, then added back to librqbit
//! with the pieces it had, which librqbit samples as at a start: no full check. Unless a file of it
//! isn't the one its note names (rule 10's compare, [`notes::start_checks`]): one taken as it was in
//! the new destination (Use existing). Then it's checked in full. One edited in place before it was
//! carried has only its pieces checked again as it's added back ([`notes::edited`]).
//!
//! Each write-ahead save that the move relies on must land: one that fails before the take-out
//! refuses the move, one that fails as the files are staged fails it, restored, and one that fails
//! once they've all landed takes them back into staging, then restores it, before any original
//! goes. From that last save on (the record's `landed`) a move never goes back: a start after a
//! crash goes straight on removing the old. A file blocked
//! from its place in the end (something of the person's put at its new path) has the record name
//! the old destination again, and the move restores, always: a file deleted by hand meanwhile stays
//! deleted, its copy in the Trash, and the torrent is back where it was, Missing files. A shutdown
//! puts back a move whose files aren't in place yet; an engine restart for new settings waits for
//! it, as for any long work (ADR 0008). A move drops the stack's entries that would put files of the
//! torrent back from the Trash into its old destination: they leave as moved.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use lifecycle::gate;
use lifecycle::moving::ladder::{AtName, Go};
use lifecycle::moving::{self as stages, Stage, Task, ladder};
use proto::{AbsolutePath, Action, Answered, Choice, FileName, FilePath, NotMoved, NotPlaced, TorrentId, TorrentRefusal, UndoAction};
use tracing::warn;

use super::super::files;
use super::super::moving::{self, Restored, Stop};
use super::super::names;
use super::super::notes::{self, Identity};
use super::super::store::{Layouts, Moving, Names};
use super::super::undo::{self, Back, Entry};
use super::super::{Failure, bitv};
use super::steps::Over;
use super::work::TaskEnd;
use super::{Actor, Event, Observation, Phase, lib};
use crate::platform::{self, Same};
use librqbit::TorrentStatsState;

/// A move under way, the actor's side: the step whose part it is (none for one a restart
/// finishes), the task running of it, and what stops its copy.
#[derive(Default)]
pub(in super::super) struct Mover {
    step: Option<StepOf>,
    task: Option<Task>,
    stop: Arc<AtomicBool>,
    /// An earlier move of the torrent, which waited for a drive: what it left goes first.
    earlier: Option<moving::Plan>,
    /// The files its landing made by copy (#904), by index and inode: their notes follow them.
    copied: BTreeMap<usize, Identity>,
    /// The files it gives a name their new drive has room for, told once it's over.
    renamed: Vec<names::Renamed>,
}

/// The step a move is the part of, which ends with it: a Move's (#24), a Rename's (#331: an action
/// on the stack), or the undo of a Rename, which renames it back.
#[derive(Debug, Clone)]
pub(super) enum StepOf {
    Move(u64),
    Rename(u64),
    /// A Place's (#358): an action on the stack, its undo a Place back.
    Place(u64),
    Undo {
        seq: u64,
        of: u64,
        entry: Entry,
    },
}

/// A Place as [`Actor::plan_place`] decided it: where each file goes, and was, by index, the record's
/// maps before and after, and the move.
struct Decided {
    now: undo::Places,
    was: undo::Places,
    planned: Planned,
}

/// A move as it's decided: what moves, the record as it leaves it, and the files it gives a name the drive has
/// room for.
struct Planned {
    plan: moving::Plan,
    moved: super::Record,
    renamed: Vec<names::Renamed>,
}

impl StepOf {
    fn seq(&self) -> u64 {
        match self {
            StepOf::Move(seq) | StepOf::Rename(seq) | StepOf::Place(seq) | StepOf::Undo { seq, .. } => *seq,
        }
    }

    /// How its move is refused once it fails: a Move's, a Rename's or a Place's.
    fn kind(&self) -> Kind {
        match self {
            StepOf::Move(_) => Kind::Move,
            StepOf::Rename(_) => Kind::Rename,
            StepOf::Place(_) => Kind::Place,
            StepOf::Undo { entry, .. } => match entry.back {
                Back::Placed { .. } => Kind::Place,
                Back::Gone { .. } | Back::InList { .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Priorities { .. } => {
                    Kind::Rename
                }
            },
        }
    }
}

/// What a move does to a torrent, for how one that fails is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Move,
    Rename,
    Place,
}

/// How a move's task ended.
pub(super) enum Moved {
    Staged(Result<Vec<(usize, Identity, Option<moving::Seen>)>, Stop>),
    /// Every staged file took its place, or why not (those that had are staged again).
    Landed(Result<moving::Landed, NotMoved>),
    /// A landing that couldn't be written ahead is taken back, for this reason.
    Unlanded(NotMoved),
    /// The old removed, with what couldn't be.
    Finished(Vec<String>, BTreeMap<usize, Identity>),
    Restored(Restored),
    /// A drive of it went: it goes on once it's there ([`Actor::move_goes_on`]).
    Waits,
}

/// The test's hold on moves: the gate each copy waits at after each chunk, the gate the end waits
/// at after each file takes its place, whether a move on the same drive copies all the same,
/// whether the move's saves fail, whether the save that every file landed fails, a crash just
/// after the move is written ahead, before the torrent is taken out of librqbit, and one once the
/// old files are gone, before the record says the move is over.
#[cfg(test)]
#[derive(Default, Clone)]
pub(in super::super) struct Hold {
    pub gate: Option<super::super::trash::Gate>,
    pub finish_gate: Option<super::super::trash::Gate>,
    pub copies: bool,
    pub saves_fail: bool,
    pub landed_save_fails: bool,
    pub crash_before_take_out: Option<Arc<AtomicBool>>,
    pub crash_once_moved: Option<Arc<AtomicBool>>,
}

impl Actor {
    /// Move step `seq` of torrent `id` into `to`: its step runs until the move is over, and its
    /// client hears how it went then. Refused, or moving nowhere, it's over at once.
    pub(super) async fn start_move(&mut self, seq: u64, id: TorrentId, to: AbsolutePath, clash: Option<Answered>, name: Option<FileName>) {
        self.drop_unrecorded_stubs(id);
        // A Remove or a Delete came for it while it waited its turn: it's cancelled, as one under way.
        if self.removed_behind(seq, id) {
            let name = self.torrents.get(&id).map_or_else(|| format!("torrent {id}"), |t| name_of(&t.record));
            return self.step_ended(
                seq,
                id,
                Over::Finished(None),
                Err(Failure::torrent(id, TorrentRefusal::NotMoved { name, why: NotMoved::Cancelled })),
            );
        }
        let begun = self.begin_move(id, to, clash, name).await;
        self.begun(StepOf::Move(seq), id, begun);
    }

    /// Renames torrent `id` to `name` on disk (#331), as `step`: a Rename's part, or its undo's
    /// (which answers no clash), `clash` answering what's at its paths there as a Move's does. Its
    /// step runs until it's renamed, or back as it was. Refused, or to the name it has, it's over at
    /// once. A Rename writes ahead the name it had, which its undo gives back.
    pub(super) async fn start_rename(&mut self, id: TorrentId, name: String, clash: Option<Answered>, places: undo::Places, step: StepOf) {
        if self.removed_behind(step.seq(), id) {
            let named = self.torrents.get(&id).map_or_else(|| format!("torrent {id}"), |t| name_of(&t.record));
            return self.move_over(
                step,
                id,
                Err(Failure::torrent(id, TorrentRefusal::NotRenamed { name: named, why: NotMoved::Cancelled })),
            );
        }
        let was = self.torrents.get(&id).map(|t| (t.record.disk_name(), t.record.layout.clone()));
        if let (StepOf::Rename(seq), Some(mut running), Some((was, layout))) = (&step, self.action_part(step.seq(), id).cloned(), was)
            && let Some(renaming) = running.renaming.as_mut()
        {
            (renaming.was, renaming.layout) = (was, layout);
            self.report(super::steps::Fact::Moved(*seq, id, running));
        }
        let begun = self.begin_rename(id, name, clash.as_ref(), &places).await;
        self.begun(step, id, begun);
    }

    /// Torrent `id`'s move, the part of `step`, began (`true`: the step ends with it), or it's over at once.
    fn begun(&mut self, step: StepOf, id: TorrentId, begun: Result<bool, Failure>) {
        match begun {
            Ok(true) => {
                if let Some(mover) = self.work.mover(id) {
                    mover.step = Some(step);
                }
            }
            over @ (Ok(false) | Err(_)) => self.move_over(step, id, over),
        }
    }

    /// Step `step`'s part on torrent `id` is over: moved or renamed (`true`), nothing to do
    /// (`false`), or why not. A Rename that renamed is committed with what undoes it.
    fn move_over(&mut self, step: StepOf, id: TorrentId, outcome: Result<bool, Failure>) {
        match step {
            StepOf::Move(seq) => self.step_ended(seq, id, Over::Finished(None), outcome.map(|_| ())),
            StepOf::Rename(seq) => {
                let renaming = self.action_part(seq, id).and_then(|r| r.renaming.clone());
                let over = match (&outcome, renaming.and_then(|r| Some((r.was?, r.layout)))) {
                    (Ok(true), Some((was, layout))) => {
                        self.torrents.get(&id).map_or(Over::Failed, |t| Over::Finished(Some(renamed(t, was, &layout))))
                    }
                    (Ok(true), None) => {
                        warn!(id, "a rename without the name it had: it can't be undone");
                        Over::Failed
                    }
                    (Ok(false), _) => Over::Finished(None),
                    (Err(_), _) => Over::Failed,
                };
                self.step_ended(seq, id, over, outcome.map(|_| ()));
            }
            StepOf::Place(seq) => {
                let placing = self.action_part(seq, id).and_then(|r| r.placing.clone());
                let over = match (&outcome, placing.and_then(|p| Some((p.was?, p.to)))) {
                    (Ok(true), Some((was, now))) => {
                        self.torrents.get(&id).map_or(Over::Failed, |t| Over::Finished(Some(placed_entry(t, was, now.len()))))
                    }
                    (Ok(true), None) => {
                        warn!(id, "a place without where its files were: it can't be undone");
                        Over::Failed
                    }
                    (Ok(false), _) => Over::Finished(None),
                    (Err(_), _) => Over::Failed,
                };
                self.step_ended(seq, id, over, outcome.map(|_| ()));
            }
            StepOf::Undo { seq, of, entry } => {
                let answer = outcome.map(|_| (entry.undoable(of), Vec::new())).map_err(|failure| match failure {
                    Failure::Refused(proto::Refusal::Torrent { why, .. }) => {
                        let why = ::undo::rename_undo_refused(id, why);
                        Failure::Refused(proto::Refusal::Undo { undo: entry.undoable(of), why })
                    }
                    other @ (Failure::Refused(_) | Failure::Error(_)) => other,
                });
                self.undo_ended(seq, id, answer);
            }
        }
    }

    /// Places torrent `id`'s files at `to` (#358), as `step`: a Place's part, or its undo's (which
    /// answers no clash), `clash` answering what's at their new paths as a Move's does. Its step runs
    /// until they're placed, or back where they were. Refused, or to where they are, it's over at once.
    /// A Place writes ahead where its files were, which its undo gives back.
    pub(super) async fn start_place(&mut self, id: TorrentId, to: undo::Places, clash: Option<Answered>, step: StepOf) {
        if self.removed_behind(step.seq(), id) {
            let files = self.torrents.get(&id).map(|t| listed(&t.record, to.keys())).unwrap_or_default();
            let why = TorrentRefusal::NotPlaced { files, why: NotPlaced::Failed { why: NotMoved::Cancelled } };
            return self.move_over(step, id, Err(Failure::torrent(id, why)));
        }
        let decided = match self.plan_place(id, &to, clash.as_ref()).await {
            Ok(Some(decided)) => decided,
            Ok(None) => return self.move_over(step, id, Ok(false)),
            Err(e) => return self.move_over(step, id, Err(e)),
        };
        if let (StepOf::Place(seq), Some(mut running)) = (&step, self.action_part(step.seq(), id).cloned())
            && let Some(placing) = running.placing.as_mut()
        {
            placing.to = decided.now.clone();
            placing.was = Some(decided.was.clone());
            self.report(super::steps::Fact::Moved(*seq, id, running));
        }
        let begun = self.begin(id, decided.planned).await;
        self.begun(step, id, begun);
    }

    /// Torrent `id`'s Place of its files at `to` (#358), decided on it as it is now: where each goes
    /// (those already there left out), where each was, and the move that does it; none if nothing
    /// moves. A file's own path in another spelling, two files at one path or one on another's way
    /// (now or once placed: `proto::layout`) refuse it, and then what's at the new paths, as for a
    /// Rename (`ladder`).
    async fn plan_place(&mut self, id: TorrentId, to: &undo::Places, clash: Option<&Answered>) -> Result<Option<Decided>, Failure> {
        let refused = |why| Failure::torrent(id, why);
        if !self.torrents.contains_key(&id) {
            return Err(refused(TorrentRefusal::NotInList));
        }
        self.poll_torrent(id).await;
        self.size_check(id).await;
        self.event(id, Event::Command(Action::PlaceFiles)).await?;
        let torrent = self.torrents.get(&id).ok_or(refused(TorrentRefusal::NotInList))?;
        let (record, names) = (&torrent.record, torrent.names);
        let info = record.info.as_ref().context("a torrent with info")?;
        let not_placed = |why| refused(TorrentRefusal::NotPlaced { files: listed(record, to.keys()), why });
        let (Some(own), false) = (record.own_folder(), info.single()) else { return Err(not_placed(NotPlaced::OneFile)) };
        let (mut now, mut was, mut after) = (undo::Places::new(), undo::Places::new(), record.layout.clone());
        for (&i, path) in to {
            let f = info.files.get(i).ok_or(refused(TorrentRefusal::NoFile { index: i }))?;
            let info_path = record.info_path(f);
            // At its info's path, it's not placed.
            let new = path.clone().filter(|p| p.to_path_buf() != info_path);
            let (current, target) = (record.file_path(i, f), new.as_ref().map_or_else(|| info_path.clone(), FilePath::to_path_buf));
            if target == current {
                continue;
            }
            match names.same(&target, &current) {
                Some(Same::ButForForm) => return Err(refused(TorrentRefusal::OnlyNormalization)),
                Some(Same::ButForCase) => return Err(refused(TorrentRefusal::OnlyCase)),
                None => {}
            }
            was.insert(i, record.layout.get(&i).cloned());
            match &new {
                Some(p) => after.insert(i, p.clone()),
                None => after.remove(&i),
            };
            now.insert(i, new);
        }
        if now.is_empty() {
            return Ok(None);
        }
        // Every file's path in its own folder, padding too, as the drive compares them.
        let parts = |layout: &std::collections::BTreeMap<usize, FilePath>| -> std::collections::BTreeMap<usize, Vec<String>> {
            let at = |i: usize, f: &super::super::store::FileOf| layout.get(&i).map_or_else(|| f.path.clone(), FilePath::to_path_buf);
            let folded = |p: PathBuf| p.components().map(|c| names.key(std::path::Path::new(c.as_os_str()))).collect();
            info.files.iter().enumerate().map(|(i, f)| (i, folded(at(i, f)))).collect()
        };
        let placed: BTreeSet<usize> = now.keys().copied().collect();
        if let Err(problem) = proto::layout::check(&parts(&record.layout), &parts(&after), &placed) {
            let (proto::layout::Problem::SamePath(i) | proto::layout::Problem::OnTheWay(i)) = problem;
            let path = match after.get(&i) {
                Some(p) => p.clone(),
                None => FilePath::new(info.files[i].path.to_string_lossy()).map_err(|p| anyhow::anyhow!("its info's path: {p:?}"))?,
            };
            return Err(not_placed(match problem {
                proto::layout::Problem::SamePath(_) => NotPlaced::SamePath { path },
                proto::layout::Problem::OnTheWay(_) => NotPlaced::OnTheWay { path },
            }));
        }
        let mut moved = record.clone();
        moved.layout = after;
        let stay: BTreeSet<usize> = (0..info.files.len()).filter(|i| !placed.contains(i)).collect();
        let mut renamed = names::fit_to_its_drive(&mut moved, stay.clone());
        // Each placed file from its own path (not a stub's) to its new one, inside its destination.
        let destination = record.destination.clone();
        let own = own.strip_prefix(&destination).context("its own folder is in its destination")?.to_owned();
        let own_paths = record.own_paths();
        let olds: Vec<(usize, PathBuf)> =
            placed.iter().filter_map(|&i| Some((i, own_paths.get(i)?.strip_prefix(&destination).ok()?.to_owned()))).collect();
        let news_of = |moved: &super::Record| -> Vec<(usize, PathBuf)> {
            let at = |i: usize| own.join(moved.layout.get(&i).map_or_else(|| info.files[i].path.clone(), FilePath::to_path_buf));
            olds.iter().map(|(i, _)| (*i, at(*i))).collect()
        };
        let indices: Vec<usize> = olds.iter().map(|(i, _)| *i).collect();
        let ladder = |moved: &super::Record| -> Result<Option<Vec<ladder::File>>, Failure> {
            let news = news_of(moved);
            let absolute = |path: PathBuf| AbsolutePath::new(path).map_err(|p| anyhow::anyhow!("not an absolute path: {}", p.display()));
            let anothers = moving::anothers(&destination, &news, self.others_files(id)).map(|(path, _)| absolute(path)).transpose()?;
            let new_paths: Vec<PathBuf> = news.iter().map(|(_, new)| new.clone()).collect();
            let found = match moving::found_at_paths(&destination, &news) {
                Ok(at) => Ok(Self::kinds(record, &olds, &destination, &new_paths, at)),
                Err(path) => Err(absolute(path)?),
            };
            let asked =
                ladder::Asked { to: ladder::To::Own, name: None, at_destination: ladder::AtDestination { anothers, found, answer: clash } };
            match stages::ladder(&asked) {
                Ok(Go::Moves) => Ok(Some(asked.at_destination.found.unwrap_or_default())),
                Ok(Go::Nothing) => Ok(None),
                Err(ladder::Refused::NotAFolder(path)) => Err(not_placed(NotPlaced::Failed { why: NotMoved::NotAFolder { path } })),
                Err(ladder::Refused::Destination(reason)) => Err(Failure::Refused(proto::Refusal::Destination { reason })),
                Err(ladder::Refused::Torrent(why)) => Err(refused(why)),
            }
        };
        let Some(mut found) = ladder(&moved)? else { return Ok(None) };
        // The clashing files its answer renames (#1332) go under their new names on the way.
        if let Some(answer) = clash {
            let renaming = self.rename_clashing(id, &destination, &mut moved, &indices, &found, answer)?;
            if !renaming.is_empty() {
                renamed.extend(names::fit_to_its_drive(&mut moved, stay));
                let placed_now: BTreeSet<usize> = placed.clone();
                if let Err(problem) = proto::layout::check(&parts(&record.layout), &parts(&moved.layout), &placed_now) {
                    let (proto::layout::Problem::SamePath(i) | proto::layout::Problem::OnTheWay(i)) = problem;
                    return Err(name_taken(id, &destination, &news_of(&moved), i)?);
                }
                found = ladder(&moved)?.context("a Place that moves still moves once its files are renamed")?;
                renamed_free(id, &indices, &found, &renaming)?;
            }
        }
        for (i, new) in now.iter_mut() {
            *new = moved.layout.get(i).cloned();
        }
        let files: Vec<(usize, PathBuf, PathBuf)> =
            olds.iter().zip(news_of(&moved)).map(|((i, old), (_, new))| (*i, old.clone(), new)).collect();
        let plan = moving::plan(&destination, &destination, &record.info_hash, &files, &found, clash, true, true);
        Ok(Some(Decided { now, was, planned: Planned { plan, moved, renamed } }))
    }
    /// Starts renaming torrent `id` to `name` (#331), decided on it as it is now: whether it
    /// moves. What's at the new name is decided file by file, as for a Move, `clash` answering it.
    async fn begin_rename(
        &mut self,
        id: TorrentId,
        name: String,
        clash: Option<&Answered>,
        places: &undo::Places,
    ) -> Result<bool, Failure> {
        let refused = |why| Failure::torrent(id, why);
        if !self.torrents.contains_key(&id) {
            return Err(refused(TorrentRefusal::NotInList));
        }
        self.poll_torrent(id).await;
        self.size_check(id).await;
        self.event(id, Event::Command(Action::Rename)).await?;
        let record = &self.torrents.get(&id).ok_or(refused(TorrentRefusal::NotInList))?.record;
        let to = record.destination.clone();
        let at_name = match record.disk_name().as_deref() == Some(name.as_str()) {
            true => AtName::Own,
            false => self.at_name(id, &to, &name)?,
        };
        match self.plan_in(id, &to, ladder::To::Own, Some(&name), Some(at_name), places, clash)? {
            Some(planned) => self.begin(id, planned).await,
            None => Ok(false),
        }
    }

    /// What's at the name `name` in the folder `to` for torrent `id` (#331), as a Rename into its
    /// own destination or a Move under a new name (#270) finds it: anything at all (never merged
    /// into), the torrent itself in another spelling, or another listed torrent's place.
    fn at_name(&self, id: TorrentId, to: &std::path::Path, name: &str) -> Result<AtName, Failure> {
        let record = &self.torrents.get(&id).ok_or(Failure::torrent(id, TorrentRefusal::NotInList))?.record;
        let location = record.location().context("a torrent with info has a location")?;
        let at = to.join(name);
        let path = || AbsolutePath::new(at.clone()).map_err(|p| anyhow::anyhow!("not an absolute path: {}", p.display()));
        if let Ok(there) = crate::platform::fs::symlink_metadata(&at) {
            // The torrent itself, on a drive that doesn't tell cases apart.
            let own = crate::platform::fs::symlink_metadata(&location).ok().map(|m| Identity::of(&m));
            let had = record.disk_name().unwrap_or_default();
            return Ok(match own == Some(Identity::of(&there)) {
                true => AtName::Itself { alike: platform::Names::default().same(had.as_ref(), name.as_ref()) == Some(Same::ButForForm) },
                false => AtName::Taken(path()?),
            });
        }
        let on_drive = super::super::drives::names(to);
        let other = self.torrents.values().filter(|t| t.record.id != id).find(|t| {
            t.record.location().is_some_and(|theirs| {
                let names = if theirs.starts_with(to) { on_drive } else { platform::Names::default() };
                std::path::Path::new(&names.key(&theirs)).starts_with(names.key(&at))
            })
        });
        match other {
            Some(other) => Ok(AtName::Anothers { path: path()?, other: name_of(&other.record) }),
            None => Ok(AtName::Free),
        }
    }
    /// Whether a Remove or a Delete of torrent `id` waits behind step `seq` on its lane (a Move
    /// joins its lane at its turn, so by place, not by seq).
    fn removed_behind(&self, seq: u64, id: TorrentId) -> bool {
        self.steps.machine().removed_behind(seq, id, |r| matches!(r.action, UndoAction::Remove | UndoAction::Delete))
    }

    /// What each of `files` of `record` (by index, with its path inside its destination) is at the old
    /// place (rule 7), by its note alone (rule 1: which file): the file its note names at its path is
    /// its own; noted, with nothing at its path, it's missing; anything else is the person's (no note
    /// names it), or nothing it ever had. And at its new path in `to`, under `name` (`at`, as
    /// [`moving::found_in`] found it): whether that's the file its note names (#517). `news` is each
    /// one's new path inside `to`, in the same order.
    fn kinds(
        record: &super::Record,
        files: &[(usize, PathBuf)],
        to: &std::path::Path,
        news: &[PathBuf],
        at: Vec<Option<proto::Found>>,
    ) -> Vec<ladder::File> {
        files
            .iter()
            .zip(news)
            .zip(at)
            .map(|(((i, path), new), at_target)| {
                let note = record.notes.get(i);
                let old = record.destination.join(path);
                let at = Identity::at(&old);
                let there = match at {
                    Some(_) => gate::There::FILE,
                    None if std::fs::symlink_metadata(&old).is_ok() => gate::There::NotFile,
                    None => gate::There::Nothing,
                };
                let kind =
                    match gate::may(gate::Act::Carry, &gate::File { note: notes::noted(note, at.as_ref()), at: there, gone: false }, false)
                    {
                        gate::May::Allow => ladder::Kind::Own,
                        gate::May::Deny(gate::Status::MissingFiles) => ladder::Kind::Missing,
                        gate::May::Deny(_) => ladder::Kind::Persons,
                    };
                let new = to.join(new);
                let own_at_target = at_target.is_some() && note.zip(Identity::at(&new)).is_some_and(|(note, at)| note.file.is(&at));
                ladder::File { kind, at_target, own_at_target }
            })
            .collect()
    }

    /// Torrent `id`'s plan for a move into `to`, decided on it as it is now: whether it moves,
    /// and what takes what. Folders are told by what they are on disk, not by how they're spelled:
    /// one it's in already, or one inside its own, is refused. Nothing is changed.
    async fn plan_move(
        &mut self,
        id: TorrentId,
        to: AbsolutePath,
        name: Option<&str>,
        clash: Option<&Answered>,
    ) -> Result<Planned, Failure> {
        self.poll_torrent(id).await;
        self.size_check(id).await;
        self.event(id, Event::Command(Action::Move)).await?;
        let record = &self.torrents.get(&id).ok_or(Failure::torrent(id, TorrentRefusal::NotInList))?.record;
        let location = record.location().context("a torrent with info has a location")?;
        let into = ladder::To::Folder(match files::unavailable(&to) {
            Some(reason) => ladder::Folder::Unreachable(reason),
            None if moving::same_folder(&record.destination, &to) => ladder::Folder::Same,
            None if moving::inside(&to, &location) => ladder::Folder::Inside,
            None => ladder::Folder::Elsewhere,
        });
        let at_name = name.map(|name| self.at_name(id, &to, name)).transpose()?;
        // A file it gets that's too big for the new drive: refused before anything is copied (#1157).
        let largest = super::super::drives::names(&to).largest_file();
        let too_big = record.info.as_ref().zip(largest).and_then(|(info, largest)| {
            let big = record.normal().into_iter().find(|&i| info.files.get(i).is_some_and(|f| !f.padding && f.len > largest))?;
            let inside = record.own_paths().get(big)?.strip_prefix(&record.destination).ok()?.to_owned();
            Some((AbsolutePath::new(to.join(inside)).ok()?, largest))
        });
        if let Some((path, largest)) = too_big {
            return Err(Failure::torrent(id, TorrentRefusal::NotMoved { name: name_of(record), why: NotMoved::TooBig { path, largest } }));
        }
        match self.plan_in(id, &to, into, name, at_name, &undo::Places::new(), clash)? {
            Some(planned) => Ok(planned),
            None => Err(anyhow::anyhow!("a Move with nothing to do").into()),
        }
    }

    /// Torrent `id`'s plan for a move into `to` (`into`), under `name` there if it's given one
    /// (`at_name` saying what's at it), `clash` answering what's at its paths there: as
    /// [`stages::ladder`] decides from what's on disk now, `None` if there's nothing to do. Another
    /// torrent's file at one of its new paths is never replaced nor taken (#270), whatever the
    /// clash's answer: refused before it's asked about.
    #[allow(clippy::too_many_arguments, reason = "each is a fact the plan is made of; the engine's lints are #586's")]
    fn plan_in(
        &self,
        id: TorrentId,
        to: &AbsolutePath,
        into: ladder::To,
        name: Option<&str>,
        at_name: Option<AtName>,
        places: &undo::Places,
        clash: Option<&Answered>,
    ) -> Result<Option<Planned>, Failure> {
        let torrent = self.torrents.get(&id).ok_or(Failure::torrent(id, TorrentRefusal::NotInList))?;
        let record = &torrent.record;
        let files = inside(record);
        let (mut moved, mut renamed) = moved_to(record, to, name, places);
        let Some(mut found) = self.ladder_in(id, record, &files, to, &moved, into.clone(), at_name, clash)? else { return Ok(None) };
        // The clashing files its answer renames (#1332) go under their new names on the way, as a
        // Place puts them: one move, its new paths written ahead with it.
        if let Some(answer) = clash {
            let indices: Vec<usize> = files.iter().map(|(i, _)| *i).collect();
            let renaming = self.rename_clashing(id, to, &mut moved, &indices, &found, answer)?;
            if !renaming.is_empty() {
                renamed.extend(names::fit_to_its_drive(&mut moved, BTreeSet::new()));
                found = self.ladder_in(id, record, &files, to, &moved, into, None, clash)?.context("a move that moves still moves")?;
                renamed_free(id, &indices, &found, &renaming)?;
            }
        }
        let renames = moving::same_volume(&record.destination, to);
        #[cfg(test)]
        let renames = renames && !self.hooks.move_hold.copies;
        let files: Vec<(usize, PathBuf, PathBuf)> =
            files.into_iter().zip(inside(&moved)).map(|((i, old), (_, new))| (i, old, new)).collect();
        let plan = moving::plan(&record.destination, to, &record.info_hash, &files, &found, clash, renames, false);
        Ok(Some(Planned { plan, moved, renamed }))
    }
    /// What's at the new paths of `record`'s `files` (each by index, with its path inside its
    /// destination) once a move into `to` leaves it as `moved`, as [`stages::ladder`] decides with `clash`:
    /// what each is, if it moves; `None` if there's nothing to do.
    #[allow(clippy::too_many_arguments, reason = "each is a fact the ladder is asked; the engine's lints are #586's")]
    fn ladder_in(
        &self,
        id: TorrentId,
        record: &super::Record,
        files: &[(usize, PathBuf)],
        to: &AbsolutePath,
        moved: &super::Record,
        into: ladder::To,
        at_name: Option<AtName>,
        clash: Option<&Answered>,
    ) -> Result<Option<Vec<ladder::File>>, Failure> {
        let absolute = |path: PathBuf| AbsolutePath::new(path).map_err(|p| anyhow::anyhow!("not an absolute path: {}", p.display()));
        let news = inside(moved);
        let anothers = moving::anothers(to, &news, self.others_files(id)).map(|(path, _)| absolute(path)).transpose()?;
        let new_paths: Vec<PathBuf> = news.iter().map(|(_, new)| new.clone()).collect();
        let found = match moving::found_at_paths(to, &news) {
            Ok(at) => Ok(Self::kinds(record, files, to, &new_paths, at)),
            Err(path) => Err(absolute(path)?),
        };
        let asked = ladder::Asked { to: into, name: at_name, at_destination: ladder::AtDestination { anothers, found, answer: clash } };
        match stages::ladder(&asked) {
            Ok(Go::Moves) => Ok(Some(asked.at_destination.found.unwrap_or_default())),
            Ok(Go::Nothing) => Ok(None),
            Err(refused) => Err(match refused.named(&asked.to, || name_of(record)) {
                Ok(why) => Failure::torrent(id, why),
                Err(reason) => Failure::Refused(proto::Refusal::Destination { reason }),
            }),
        }
    }

    /// Gives each clashing file of `found` (the files `indices`, in that order) that `answer` renames
    /// (#1332) its new name in `moved`, the record a move into `to` leaves: the one given, in the folder
    /// of its new path, or its own numbered (` (2)`, ` (3)`…, as [`Actor::free_places`] numbers) till
    /// nothing holds it. Held is anything on disk, another torrent's path, or where another of the
    /// torrent's files goes, or a folder on their way: a name given that's held refuses it
    /// ([`TorrentRefusal::NameTaken`]). A file of one is the torrent: its name on disk is the one
    /// renamed. The files renamed.
    fn rename_clashing(
        &self,
        id: TorrentId,
        to: &std::path::Path,
        moved: &mut super::Record,
        indices: &[usize],
        found: &[ladder::File],
        answer: &Answered,
    ) -> Result<BTreeSet<usize>, Failure> {
        let renaming: Vec<(usize, Option<FileName>)> = indices
            .iter()
            .zip(found)
            .filter(|(_, f)| f.clashing().is_some())
            .filter_map(|(&i, _)| match answer.choice(i) {
                None => Some((i, None)),
                Some(Choice::Rename { name }) => Some((i, Some(name))),
                Some(Choice::UseExisting | Choice::Replace) => None,
            })
            .collect();
        if renaming.is_empty() {
            return Ok(BTreeSet::new());
        }
        let info = moved.info.clone().context("a torrent with info")?;
        let names = super::super::drives::names(to);
        let fold = |p: &std::path::Path| names.key(p);
        let renamed: BTreeSet<usize> = renaming.iter().map(|(i, _)| *i).collect();
        // Where its other files go, and the folders on the way to any: a renamed file takes none.
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for (i, path) in inside(moved) {
            taken.extend(path.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()).map(fold));
            if !renamed.contains(&i) {
                taken.insert(fold(&path));
            }
        }
        let others: Vec<(TorrentId, PathBuf)> = self.others_files(id).collect();
        let absolute = |path: PathBuf| AbsolutePath::new(path).map_err(|p| anyhow::anyhow!("not an absolute path: {}", p.display()));
        let single = info.single();
        for (i, name) in renaming {
            let disk_name = moved.disk_name().context("a torrent with info has a name")?;
            let current = match single {
                true => FilePath::new(disk_name.clone()),
                false => match moved.layout.get(&i) {
                    Some(path) => Ok(path.clone()),
                    None => FilePath::new(info.files[i].path.to_string_lossy()),
                },
            }
            .map_err(|p| anyhow::anyhow!("its path: {p:?}"))?;
            let own = if single { PathBuf::new() } else { PathBuf::from(&disk_name) };
            let at = |p: &FilePath| own.join(p.to_path_buf());
            let held = |p: &FilePath, taken: &BTreeSet<String>| {
                let inside = at(p);
                taken.contains(&fold(&inside))
                    || crate::platform::fs::symlink_metadata(to.join(&inside)).is_ok()
                    || moving::anothers(to, &[(i, inside)], others.iter().cloned()).is_some()
            };
            let new = match ladder::renamed(&current, name.as_ref(), |p| held(p, &taken)) {
                Ok(new) => new,
                Err(Some(path)) => return Err(Failure::torrent(id, TorrentRefusal::NameTaken { path: absolute(to.join(at(&path)))? })),
                Err(None) => return Err(anyhow::anyhow!("no free name").into()),
            };
            taken.insert(fold(&at(&new)));
            match single {
                true => moved.on_disk = Some(new.as_str().to_owned()).filter(|n| Some(n) != moved.info_name().as_ref()),
                false if new.to_path_buf() == moved.info_path(&info.files[i]) => drop(moved.layout.remove(&i)),
                false => drop(moved.layout.insert(i, new)),
            }
        }
        Ok(renamed)
    }

    /// Where every torrent in the list but `id` has its files: at their paths, and for one moving,
    /// in its old destination, its staging folder and its new one too; and those being added, or
    /// brought back by an undo ([`super::super::places`]).
    pub(super) fn others_files(&self, id: TorrentId) -> impl Iterator<Item = (TorrentId, PathBuf)> + '_ {
        self.torrents
            .iter()
            .filter(move |(other, _)| **other != id)
            .flat_map(|(other, t)| {
                let moving = t.record.phase.moving().into_iter().flat_map(|m| m.plan.paths());
                t.record.paths().into_iter().chain(moving.collect::<Vec<_>>()).map(|p| (*other, p))
            })
            .chain(self.places.others(id).into_iter().filter(|(other, _)| {
                // Not an add taken off the list meanwhile.
                self.torrents.contains_key(other) || self.places.name(*other).is_some()
            }))
    }

    /// Which of `ids` a move into `to` would find files at (`Request::Clashes`): in the order of
    /// `ids`. A torrent that can't move at all, or not there, is left out. One whose files would go
    /// where another listed torrent's are is in, with that torrent and the files there now: only a
    /// new name moves it (#270). Another listed torrent includes one an earlier id of `ids` would
    /// move there: the second of two with the same paths is told as clashing with the first.
    ///
    /// A torrent with a name in `names` (#1019) is asked about as its Move under that name would be:
    /// its files' paths are inside the name's folder, or the name itself for one file, and what's at
    /// them is what clashes.
    pub(super) async fn clashes(
        &mut self,
        ids: Vec<TorrentId>,
        to: AbsolutePath,
        names: BTreeMap<TorrentId, FileName>,
    ) -> Vec<proto::Clashing> {
        let mut found = Vec::new();
        let mut earlier: Vec<(TorrentId, PathBuf)> = Vec::new();
        for id in ids {
            let name = names.get(&id).map(FileName::as_str);
            // Its files' paths in `to`, under its name there.
            let paths = |record: &super::Record| -> Vec<(usize, PathBuf)> { inside(&moved_to(record, &to, name, &undo::Places::new()).0) };
            let own = match self.plan_move(id, to.clone(), name, None).await {
                Ok(_) => None,
                Err(Failure::Refused(proto::Refusal::Torrent { why: TorrentRefusal::Clash { files }, .. })) => Some(files),
                Err(Failure::Refused(proto::Refusal::Torrent {
                    why: TorrentRefusal::AnothersFiles { .. } | TorrentRefusal::NameOfAnother { .. },
                    ..
                })) => {
                    let Some(record) = self.torrents.get(&id).map(|t| &t.record) else { continue };
                    let Some((_, other)) = moving::anothers(&to, &paths(record), self.others_files(id)) else { continue };
                    let files = moving::found_at(&to, &paths(record));
                    found.push(proto::Clashing { id, files, other: Some(other) });
                    continue;
                }
                Err(_) => continue,
            };
            let Some(record) = self.torrents.get(&id).map(|t| &t.record) else { continue };
            let files = paths(record);
            if let Some((_, other)) = moving::anothers(&to, &files, earlier.iter().cloned()) {
                found.push(proto::Clashing { id, files: moving::found_at(&to, &files), other: Some(other) });
                continue;
            }
            earlier.extend(files.iter().map(|(_, path)| (id, to.join(path))));
            if let Some(files) = own {
                found.push(proto::Clashing { id, files, other: None });
            }
        }
        found
    }

    /// A name torrent `id` could take in the folder `to`: its own with ` (2)`, ` (3)`… added (before
    /// the extension, for a torrent of one file), the first that `at_name` finds free and no other torrent has a file at
    /// now, as a Move under that name would be: nothing at it, no other torrent's path.
    pub(super) fn free_name(&self, id: TorrentId, to: &AbsolutePath) -> Result<proto::FileName, Failure> {
        let record = &self.torrents.get(&id).ok_or(Failure::torrent(id, TorrentRefusal::NotInList))?.record;
        let name = record.disk_name().context("a torrent with info has a name")?;
        let one_file = matches!(&inside(record)[..], [(_, path)] if path.components().count() == 1);
        let (stem, extension) = match name.rfind('.') {
            Some(dot) if one_file && dot > 0 && dot + 1 < name.len() => name.split_at(dot),
            _ => (name.as_str(), ""),
        };
        for n in 2..=proto::FileName::MAX_NUMBER {
            let free = proto::FileName::numbered(stem, n, extension).context("no name fits")?;
            match self.at_name(id, to, free.as_str())? {
                AtName::Free => {}
                // Taken, or the torrent's own place spelled so: the next number.
                AtName::Own | AtName::Itself { .. } | AtName::Taken(_) | AtName::Anothers { .. } => continue,
            }
            let news = inside(&moved_to(record, to, Some(free.as_str()), &undo::Places::new()).0);
            if moving::anothers(to, &news, self.others_files(id)).is_none() {
                return Ok(free);
            }
        }
        Err(Failure::from(anyhow::anyhow!("no free name")))
    }

    /// Free paths for a Place of torrent `id`'s files `to` (#1019, `Request::FreePlaces`): each as sent
    /// unless a Place there would clash, and then numbered (` (2)`, ` (3)`…, before the extension,
    /// cut to fit [`proto::FileName::MAX_BYTES`]) till nothing holds it. Held is: anything on the disk
    /// but the file's own noted one (rule 7: its own, moved by hand, isn't a clash), another torrent's
    /// path (never a question: refused), one of the torrent's own files where it is now, or a path a
    /// file of `to` has already, those that need no number first, then the rest by index. A file sent
    /// where it is stays as sent. Nothing is started or changed.
    pub(super) fn free_places(&self, id: TorrentId, to: &BTreeMap<usize, FilePath>) -> Result<BTreeMap<usize, FilePath>, Failure> {
        let refused = |why| Failure::torrent(id, why);
        let torrent = self.torrents.get(&id).ok_or(refused(TorrentRefusal::NotInList))?;
        let (record, names) = (&torrent.record, torrent.names);
        let info = record.info.as_ref().ok_or(refused(TorrentRefusal::NoInfoYet))?;
        let not_placed = |why| refused(TorrentRefusal::NotPlaced { files: listed(record, to.keys()), why });
        let (Some(own), false) = (record.own_folder(), info.single()) else { return Err(not_placed(NotPlaced::OneFile)) };
        if let Some(&index) = to.keys().find(|&&i| i >= info.files.len()) {
            return Err(refused(TorrentRefusal::NoFile { index }));
        }
        let destination = record.destination.clone();
        let inside = own.strip_prefix(&destination).context("its own folder is in its destination")?.to_owned();
        let fold = |p: &std::path::Path| names.key(p);
        let current: Vec<PathBuf> = info.files.iter().enumerate().map(|(i, f)| record.file_path(i, f)).collect();
        let others: Vec<(TorrentId, PathBuf)> = self.others_files(id).collect();
        let mut reserved: BTreeSet<String> = BTreeSet::new();
        let held = |i: usize, path: &std::path::Path, reserved: &BTreeSet<String>| {
            if reserved.contains(&fold(path)) || current.iter().any(|c| fold(c) == fold(path)) {
                return true;
            }
            let there = own.join(path);
            if std::fs::symlink_metadata(&there).is_ok() {
                let note = record.notes.get(&i);
                let own_there = note.zip(Identity::at(&there)).is_some_and(|(note, at)| note.file.is(&at));
                if !own_there {
                    return true;
                }
            }
            moving::anothers(&destination, &[(i, inside.join(path))], others.iter().cloned()).is_some()
        };
        let mut free = BTreeMap::new();
        let mut pending = Vec::new();
        for (&i, path) in to {
            let here = fold(&current[i]) == fold(&path.to_path_buf());
            if here || !held(i, &path.to_path_buf(), &reserved) {
                if !here {
                    reserved.insert(fold(&path.to_path_buf()));
                }
                free.insert(i, path.clone());
            } else {
                pending.push((i, path));
            }
        }
        for (i, path) in pending {
            let numbered = (2..=FileName::MAX_NUMBER)
                .filter_map(|n| path.numbered(n))
                .find(|candidate| !held(i, &candidate.to_path_buf(), &reserved))
                .ok_or_else(|| Failure::from(anyhow::anyhow!("no free name")))?;
            reserved.insert(fold(&numbered.to_path_buf()));
            free.insert(i, numbered);
        }
        Ok(free)
    }

    /// Starts moving torrent `id` into `to`, decided on it as it is now ([`Actor::plan_move`]).
    async fn begin_move(
        &mut self,
        id: TorrentId,
        to: AbsolutePath,
        clash: Option<Answered>,
        name: Option<FileName>,
    ) -> Result<bool, Failure> {
        let name = name.map(String::from);
        let planned = self.plan_move(id, to, name.as_deref(), clash.as_ref()).await?;
        self.begin(id, planned).await
    }

    /// Starts moving torrent `id`'s files into the folder `to` as `plan` says, under `name` there if
    /// it's given one (its own folder's, or its one file's: a Rename is `to` its own destination), or
    /// its files placed in its own folder (a Place, #358); decided and checked by the
    /// caller (`begin_move`, `begin_rename`, `start_place`). Whether it moves.
    async fn begin(&mut self, id: TorrentId, planned: Planned) -> Result<bool, Failure> {
        let Planned { plan, moved: after, renamed } = planned;
        let refused = |why| Failure::torrent(id, why);
        let record = &self.torrents.get(&id).ok_or(refused(TorrentRefusal::NotInList))?.record;
        let to = after.destination;
        let kind = match (plan.within, moving::same_folder(&record.destination, &to)) {
            (true, _) => Kind::Place,
            (false, true) => Kind::Rename,
            (false, false) => Kind::Move,
        };
        let indices: Vec<usize> = plan.items.iter().map(|i| i.index).collect();
        let not_done = not_done(record, kind, &indices);
        // A copy that won't fit is refused at once, rather than filling the disk first.
        if !moving::room(&plan) {
            return Err(refused(not_done(NotMoved::DiskFull)));
        }
        let names = (after.on_disk != record.on_disk).then(|| Names { was: record.on_disk.clone(), now: after.on_disk });
        let layouts = (after.layout != record.layout).then(|| Layouts { was: record.layout.clone(), now: after.layout });
        // Kept aside as it is, with the pieces librqbit has: they come back with it. Written ahead:
        // one that can't be written doesn't move.
        let had = self.pieces(id);
        let stash = self.stash_of(id);
        #[cfg(test)]
        self.hooks.planned_leaves.insert(id, plan.items.iter().filter(|i| i.source.is_none()).map(|i| i.index).collect());
        let torrent = self.torrents.get_mut(&id).expect("just found");
        let earlier =
            torrent.record.phase.set_moving(Some(Moving { plan, stash: stash.clone(), placed: false, landed: false, names, layouts }));
        if let Err(e) = self.save_move() {
            let torrent = self.torrents.get_mut(&id).expect("just found");
            torrent.record.phase.set_moving(earlier);
            let why = NotMoved::Failed { detail: format!("couldn't save where it goes: {e:#}") };
            return Err(refused(not_done(why)));
        }
        // As if the process died here: written ahead, not taken out.
        #[cfg(test)]
        if let Some(crashed) = self.hooks.move_hold.crash_before_take_out.take() {
            self.session.stop().await;
            self.hooks.killed = true;
            crashed.store(true, Ordering::SeqCst);
            return Ok(true);
        }
        // One placed already is in the torrent's place: nothing of it is taken back.
        self.work.begin_move(id, Mover { earlier: earlier.filter(|m| !m.placed).map(|m| m.plan), renamed, ..Mover::default() });
        // librqbit lets go of it.
        if let Err(e) = self.event(id, Event::Observed(Observation::MoveStarted { to, stage: Stage::TakingOut })).await {
            let detail = format!("{e:?}");
            let _ = self.event(id, moved(stages::Event::Failed(NotMoved::Failed { detail }))).await;
        }
        // Its last save of the pieces lands in the stash, which shares the file.
        if let Some(stash) = stash {
            bitv::wait_for(&[(stash.bitv(), had)]).await;
        }
        Ok(true)
    }

    /// Carries out what each move under way needs next ([`stages::next`]): after every message and
    /// every end of a task.
    pub(super) fn go_on_moving(&mut self) {
        let ids: Vec<TorrentId> =
            self.torrents.iter().filter(|(_, t)| matches!(t.lifecycle.phase, Phase::Moving { .. })).map(|(id, _)| *id).collect();
        for id in ids {
            let torrent = &self.torrents[&id];
            let Phase::Moving { stage, .. } = &torrent.lifecycle.phase else { continue };
            let Some(plan) = torrent.record.phase.moving().map(|m| m.plan.clone()) else {
                warn!(id, "a torrent moving without a plan in its record");
                continue;
            };
            let hash = torrent.record.info_hash.clone();
            let out = matches!(torrent.lib, lib::Lib::Out);
            let landed = torrent.record.phase.moving().is_some_and(|m| m.landed);
            let copied = self.work.copied_sender();
            let mover = self.work.mover_or_new(id);
            let Some(todo) = stages::next(stage, stages::World { task: mover.task, out }) else { continue };
            match todo {
                stages::Do::Copy => {
                    mover.task = Some(Task::Copy { stopping: false });
                    let stop = mover.stop.clone();
                    let storage = self.factory.storage().clone();
                    let (earlier, trash, progress) = (mover.earlier.take(), self.trash.clone(), self.progress.clone());
                    #[cfg(test)]
                    let gate = self.hooks.move_hold.gate.clone();
                    self.work.tasks.spawn_blocking(move || {
                        // A write under way as librqbit let go of it, into the file wherever it goes (#1116).
                        if !storage.writes_end(&hash, &stop) {
                            return TaskEnd::Move(id, Moved::Staged(Err(Stop::Stopped)));
                        }
                        // Nothing of Phantom's holds a file that moves, on any drive (#1157).
                        storage.let_go(&hash);
                        if let Some(earlier) = earlier {
                            moving::restore(&earlier, &trash, &progress);
                        }
                        let between = || {
                            #[cfg(test)]
                            if let Some(gate) = &gate {
                                return super::super::trash::wait_at(gate, &plan.to);
                            }
                            true
                        };
                        let report = |done, total| {
                            let _ = copied.send((id, done, total));
                        };
                        TaskEnd::Move(id, Moved::Staged(moving::stage(&plan, report, &stop, &between)))
                    });
                }
                stages::Do::Stop => {
                    mover.stop.store(true, Ordering::SeqCst);
                    mover.task = Some(Task::Copy { stopping: true });
                }
                // Landed, written ahead: the old goes.
                stages::Do::Finish if landed => {
                    mover.task = Some(Task::Finish);
                    let (trash, progress) = (self.trash.clone(), self.progress.clone());
                    self.work.tasks.spawn_blocking(move || {
                        let copied = moving::copied_by_landing(&plan);
                        let finished = moving::remove_old(&plan, &trash, &progress);
                        TaskEnd::Move(id, finished.map_or(Moved::Waits, |warnings| Moved::Finished(warnings, copied)))
                    });
                }
                stages::Do::Finish => {
                    mover.task = Some(Task::Finish);
                    let (trash, progress) = (self.trash.clone(), self.progress.clone());
                    #[cfg(test)]
                    let gate = self.hooks.move_hold.finish_gate.clone();
                    self.work.tasks.spawn_blocking(move || {
                        let between = |_placed: &std::path::Path| {
                            #[cfg(test)]
                            if let Some(gate) = &gate {
                                return super::super::trash::wait_at(gate, _placed);
                            }
                            true
                        };
                        TaskEnd::Move(id, Moved::Landed(moving::land(&plan, &trash, &progress, &between)))
                    });
                }
                stages::Do::Restore => {
                    mover.task = Some(Task::Restore);
                    let (trash, progress) = (self.trash.clone(), self.progress.clone());
                    self.work.tasks.spawn_blocking(move || {
                        TaskEnd::Move(id, moving::restore(&plan, &trash, &progress).map_or(Moved::Waits, Moved::Restored))
                    });
                }
            }
        }
    }

    /// What a move's copy copied so far: the latest of each torrent's, as reports come faster than
    /// they're shown.
    pub(super) async fn move_copied(&mut self, first: (TorrentId, u64, u64)) {
        let mut latest = std::collections::BTreeMap::from([(first.0, (first.1, first.2))]);
        while let Ok((id, done, total)) = self.work.copied.try_recv() {
            latest.insert(id, (done, total));
        }
        for (id, (done, total)) in latest {
            if let Err(e) = self.event(id, moved(stages::Event::Copied { done, total })).await {
                warn!(id, error = ?e, "failed to follow a move");
            }
        }
    }

    /// A move's task ended as `ended` says: staged, the record names the new destination and what's
    /// staged of each file (written ahead: from here a start finishes the move) and the files take
    /// their places; one that failed is undone; one blocked from its place names the old one again,
    /// and is undone; once finished or undone the move is over.
    pub(super) async fn move_task_ended(&mut self, id: TorrentId, ended: Moved) {
        if let Ok(first) = self.work.copied.try_recv() {
            self.move_copied(first).await;
        }
        if let Some(mover) = self.work.mover(id) {
            mover.task = None;
        }
        let placing = matches!(
            self.torrents.get(&id).map(|t| &t.lifecycle.phase),
            Some(Phase::Moving { stage: Stage::TakingOut | Stage::Copying { .. }, .. })
        );
        let event = match ended {
            Moved::Staged(Ok(staged)) if placing => match self.placed(id, |plan| plan.staged_as(&staged), true) {
                Ok(adopted) => stages::Event::Placed { adopted },
                Err(e) => {
                    self.placed(id, |plan| plan.staged_as(&[]), false).ok();
                    stages::Event::Failed(NotMoved::Failed { detail: format!("couldn't save where it goes: {e:#}") })
                }
            },
            // Stopped already: it's restored.
            Moved::Staged(Ok(_) | Err(Stop::Stopped)) => return,
            Moved::Staged(Err(Stop::Failed(why))) => stages::Event::Failed(why),
            // Landed: written ahead before any original goes. One that can't be is taken back,
            // and the move goes back with every original there.
            Moved::Landed(Ok(landed)) => {
                let Err(e) = self.landed(id) else { return };
                let why = NotMoved::Failed { detail: format!("couldn't save that its files are in place: {e:#}") };
                let (Some(plan), Some(mover)) =
                    (self.torrents.get(&id).and_then(|t| t.record.phase.moving()).map(|m| m.plan.clone()), self.work.mover(id))
                else {
                    return;
                };
                mover.task = Some(Task::Finish);
                let (trash, progress) = (self.trash.clone(), self.progress.clone());
                self.work.tasks.spawn_blocking(move || {
                    moving::unland(&plan, &trash, &progress, &landed);
                    TaskEnd::Move(id, Moved::Unlanded(why))
                });
                return;
            }
            // The drive it goes to went: it goes on once that's there, as after a crash (rule 10).
            Moved::Landed(Err(_)) | Moved::Unlanded(_) if self.move_waits(id) => return self.move_ended(id, true).await,
            Moved::Waits => return self.move_ended(id, true).await,
            Moved::Landed(Err(why)) | Moved::Unlanded(why) => {
                if matches!(why, NotMoved::DiskFull) {
                    self.probe_space_now();
                }
                if let Err(e) = self.placed(id, |_| {}, false) {
                    warn!(id, error = %e, "couldn't save that a move goes back");
                }
                stages::Event::Blocked(why)
            }
            Moved::Restored(Restored { warnings }) => {
                for warning in warnings {
                    warn!(id, warning, "a move going back left something behind");
                }
                return self.move_ended(id, false).await;
            }
            Moved::Finished(warnings, copied) => {
                if let Some(mover) = self.work.mover(id) {
                    mover.copied = copied;
                }
                for warning in warnings {
                    warn!(id, warning, "a move left something behind");
                }
                // As if the process died here: the old files gone, the move not over in the record.
                #[cfg(test)]
                if let Some(crashed) = self.hooks.move_hold.crash_once_moved.take() {
                    self.session.stop().await;
                    self.hooks.killed = true;
                    crashed.store(true, Ordering::SeqCst);
                    return;
                }
                return self.move_ended(id, false).await;
            }
        };
        if let Err(e) = self.event(id, moved(event)).await {
            warn!(id, error = ?e, "failed to follow a move");
        }
    }

    /// Torrent `id`'s move is placed (`placed`: the record names the new destination) or not (the
    /// old one), `change` made to its plan, written ahead: the files it takes that were there
    /// already, or why the save failed.
    fn placed(&mut self, id: TorrentId, change: impl FnOnce(&mut moving::Plan), placed: bool) -> anyhow::Result<BTreeSet<usize>> {
        let torrent = self.torrents.get_mut(&id).context("moving, not in the list")?;
        let moving = torrent.record.phase.moving_mut().context("moving without a plan")?;
        change(&mut moving.plan);
        moving.placed = placed;
        let to = if placed { &moving.plan.to } else { &moving.plan.from };
        torrent.record.destination = AbsolutePath::new(to.clone()).map_err(|p| anyhow::anyhow!("a move to {}", p.display()))?;
        if let Some(names) = &moving.names {
            torrent.record.on_disk = if placed { names.now.clone() } else { names.was.clone() };
        }
        if let Some(layouts) = &moving.layouts {
            torrent.record.layout = if placed { layouts.now.clone() } else { layouts.was.clone() };
        }
        let adopted = moving.plan.adopted();
        self.save_move()?;
        Ok(adopted)
    }

    /// Every file of torrent `id`'s move landed, written ahead before any original goes: why not.
    fn landed(&mut self, id: TorrentId) -> anyhow::Result<()> {
        let moving = self.torrents.get_mut(&id).and_then(|t| t.record.phase.moving_mut()).context("moving without a plan")?;
        moving.landed = true;
        #[cfg(test)]
        let saved = if self.hooks.move_hold.landed_save_fails { Err(anyhow::anyhow!("the disk is full")) } else { self.save_move() };
        #[cfg(not(test))]
        let saved = self.save_move();
        if saved.is_err()
            && let Some(moving) = self.torrents.get_mut(&id).and_then(|t| t.record.phase.moving_mut())
        {
            moving.landed = false;
        }
        saved
    }

    /// Saves the records, a move's write-ahead: an error if it can't.
    fn save_move(&self) -> anyhow::Result<()> {
        #[cfg(test)]
        if self.hooks.move_hold.saves_fail {
            anyhow::bail!("the disk is full");
        }
        self.try_save()
    }

    /// Torrent `id`'s move is over: as it was before, where its files are now (its record says so
    /// already: [`Actor::placed`]), size-checked there first, then added back to librqbit with the pieces
    /// it had. The Move's client hears how it went: moved, or why not. A file of it not at its new path
    /// (taken by hand once the move was past its point of no return) is the size check's: Missing files
    /// (ADR 0014).
    ///
    /// One that `waits` for a drive of it keeps its plan, and the torrent is as its record says till the
    /// move goes on ([`Actor::move_goes_on`]): where it was, one not placed yet; else Destination unavailable.
    async fn move_ended(&mut self, id: TorrentId, waits: bool) {
        let mover = self.work.move_ended(id).unwrap_or_default();
        let session = self.session_folder();
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Phase::Moving { stage, .. } = &torrent.lifecycle.phase else { return };
        let kind = mover.step.as_ref().map_or(Kind::Move, StepOf::kind);
        let copied = mover.copied;
        let renamed = if matches!(stage, Stage::RemovingOld { .. }) { mover.renamed } else { Vec::new() };
        let moving = torrent.record.phase.set_moving(None);
        torrent.record.phase.set_moving(moving.clone().filter(|_| waits).map(|m| Moving { stash: None, ..m }));
        let (stash, plan) = moving.map(|m| (m.stash, m.plan)).unzip();
        let indices: Vec<usize> = plan.iter().flat_map(|p| p.items.iter().map(|i| i.index)).collect();
        let answer = match stage {
            Stage::Restoring { why } => Err(Failure::torrent(id, not_done(&torrent.record, kind, &indices)(why.clone()))),
            Stage::TakingOut | Stage::Copying { .. } | Stage::RemovingOld { .. } => Ok(()),
        };
        let plan = plan.filter(|_| !waits);
        let adopted = match stage {
            Stage::RemovingOld { adopted, .. } if !waits => adopted.clone(),
            Stage::RemovingOld { .. } | Stage::TakingOut | Stage::Copying { .. } | Stage::Restoring { .. } => BTreeSet::new(),
        };
        // Its notes follow its files to where they are now (#374): a copy is another file, the
        // torrent's as the one it was made from. Not one taken as it was there (Use existing): it's
        // checked in full, which notes what it reads. A note follows only the file it names (by
        // inode: one path is on one disk), and not to a file put at its path while it moved (#813):
        // only to the one the move left there, its source put back, or what was staged of it, landed.
        let paths = torrent.record.paths();
        let restoring = matches!(stage, Stage::Restoring { .. });
        // Each file's source, and the file the move put at its path: the source back, or what was staged.
        let sources: BTreeMap<usize, (Identity, Option<Identity>)> = plan
            .as_ref()
            .map(|plan| {
                let put = |item: &moving::Item| {
                    if restoring { item.source.map(|(ino, _)| ino) } else { copied.get(&item.index).copied().or(item.staged) }
                };
                plan.items.iter().filter_map(|item| Some((item.index, (item.source?.0, put(item))))).collect()
            })
            .unwrap_or_default();
        torrent.record.notes.retain(|i, _| !adopted.contains(i));
        for (i, note) in torrent.record.notes.iter_mut() {
            let Some((source, put)) = sources.get(i) else { continue };
            let at = paths.get(*i).and_then(|p| Identity::at(p));
            let its_own = at.zip(*put).is_some_and(|(at, put)| put.is(&at));
            if let Some(at) = at.filter(|_| source.is(&note.file) && its_own) {
                note.file = at;
            }
        }
        // Moved, a note whose file isn't at its new path, with something else at its old one, was of
        // a file the person had replaced: left there (rule 7), it's downloaded at the new place. One
        // with nothing at its old path either is missing there, and keeps its note.
        // The files it left where they were, the person's at the old place (rule 7: nothing of them
        // staged, something at the old path, and not its own at the new one already, #517): never had
        // at the new place, so downloaded there (#857), not missing.
        let mut left = BTreeSet::new();
        if let Some(plan) = plan.as_ref().filter(|_| !restoring) {
            // A Place's stubbed file (#358): its stub is the torrent's file, and the person's at its own path isn't left.
            let stubbed = |i: usize| plan.within && torrent.record.stubs.contains(&i);
            for item in plan.items.iter().filter(|item| item.staged.is_none() && !item.kept && !stubbed(item.index)) {
                let here = paths.get(item.index).and_then(|p| Identity::at(p));
                let own = torrent.record.notes.get(&item.index).zip(here).is_some_and(|(note, at)| note.file.is(&at));
                if !own && std::fs::symlink_metadata(plan.from.join(&item.path)).is_ok() {
                    left.insert(item.index);
                }
            }
            let old = |i: &usize| plan.items.iter().find(|item| item.index == *i).map(|item| plan.from.join(&item.path));
            torrent.record.notes.retain(|i, note| {
                let here = paths.get(*i).and_then(|p| Identity::at(p)).is_some_and(|at| note.file.is(&at));
                here || old(i).is_none_or(|old| std::fs::symlink_metadata(old).is_err())
            });
        }
        // Added back as at a start (rule 10, as a destination back is): with the pieces it had, unless a
        // file of it isn't the one its note names (one taken as it was there, one put back at the old place
        // meanwhile), or it left one where it was: then it's checked in full. One edited in place before it
        // was carried has only its pieces checked again as it's added (`notes::edited`). None of a file taken as it was there, or left, is had till then: what librqbit
        // said of it was of the torrent's own, or of a file that's gone (replaced by hand before the
        // Move, #857).
        let bitv = bitv::path(&session, &torrent.record.info_hash);
        if let Some(stash) = stash.flatten()
            && let Err(e) = stash.restore_pieces(&bitv)
        {
            warn!(id, error = %e, "couldn't put back the pieces of a torrent moved: it's checked in full");
        }
        for &i in adopted.iter().chain(&left) {
            if let Some(p) = torrent.polled.file_progress.get_mut(i) {
                *p = 0;
            }
        }
        let (as_kept, pieces) = self.as_kept_and_pieces(&self.torrents[&id]);
        let as_kept = left.is_empty() && as_kept;
        if notes::resumes(as_kept, pieces) != gate::May::Allow {
            bitv::forget(&bitv);
        }
        // What's where it is now, for the machine to judge as it does a destination back (#517: a
        // missing file found there, the one its note names, isn't missing). Out of reach, the size check below says so.
        let here = match self.size_checked(id) {
            Some(Observation::Files(disk)) => Some(files::Disk { as_kept, pieces, ..disk }),
            Some(_) | None => None,
        };
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let before = torrent.observed(Observation::Move(stages::Event::Ended { here, left: left.clone() }));
        super::track_uncounted(&mut torrent.polled.uncounted, &before, &torrent.lifecycle.phase);
        torrent.keep_had();
        self.tell_renamed(id, renamed, Vec::new());
        self.save();
        // The stash isn't named any more.
        self.save_undo();
        // Judged where its files are now before librqbit has it, which would make the missing ones again.
        self.size_check(id).await;
        if let Err(e) = self.carry_out(id).await {
            warn!(id, error = ?e, "couldn't add a torrent back once it moved");
        }
        match mover.step {
            Some(step) => self.move_over(step, id, answer.map(|()| true)),
            None => {
                if let Err(e) = answer {
                    warn!(id, error = ?e, "a move a start finished");
                }
            }
        }
    }

    /// Whether torrent `id`'s move waits for a drive of it.
    fn move_waits(&self, id: TorrentId) -> bool {
        self.torrents.get(&id).and_then(|t| t.record.phase.moving()).is_some_and(Moving::waits)
    }

    /// Torrent `id`'s move that waited for a drive goes on, or back, as a start would have it, once every
    /// drive it needs is there and nothing else runs of the torrent. Whether the torrent is the move's: one
    /// out of reach till then stays so, as its files aren't in its place yet.
    pub(super) async fn move_goes_on(&mut self, id: TorrentId) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let Some(moving) = torrent.record.phase.moving() else { return false };
        let goes = match torrent.lifecycle.phase {
            Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::Error { .. }
            | Phase::DestinationUnavailable { .. } => true,
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleting { .. }
            | Phase::Deleted
            | Phase::Moving { .. } => false,
        };
        if !goes || moving.waits() {
            return false;
        }
        let busy = match &torrent.lib {
            lib::Lib::In(handle) => matches!(handle.stats().state, TorrentStatsState::Initializing { .. }),
            lib::Lib::Adding(_) | lib::Lib::Resuming(_) => true,
            lib::Lib::Out => false,
        };
        if busy || !self.steps.machine().idle(id) || self.ending {
            return matches!(torrent.lifecycle.phase, Phase::DestinationUnavailable { .. });
        }
        let Ok(to) = AbsolutePath::new(moving.plan.to.clone()) else { return false };
        let stage = at_start(moving);
        // Its pieces come back with it, as they do once a Move ends.
        let had = self.pieces(id);
        let aside = self.torrents.get_mut(&id).and_then(|t| t.aside.take());
        let stash = aside.or_else(|| self.stash_of(id));
        if let Some(moving) = self.torrents.get_mut(&id).and_then(|t| t.record.phase.moving_mut()) {
            moving.stash = stash.clone();
        }
        if let Err(e) = self.save_move() {
            warn!(id, error = %e, "couldn't save that a move goes on");
            return false;
        }
        if let Err(e) = self.event(id, Event::Observed(Observation::MoveStarted { to, stage })).await {
            warn!(id, error = ?e, "failed to go on with a move");
        }
        if let Some(stash) = stash {
            bitv::wait_for(&[(stash.bitv(), had)]).await;
        }
        self.torrents.get(&id).is_some_and(|t| matches!(t.lifecycle.phase, Phase::Moving { .. }))
    }

    /// ⌘Z on a running Rename, step `seq` (#331): its rename stops, as any move cancelled, and is put
    /// back, unless its files are in place already; then it ends renamed, and is renamed back as
    /// its rollback.
    pub(super) async fn abort_renames(&mut self, seq: u64) {
        let ids: Vec<TorrentId> = self
            .work
            .moves()
            .filter(|(_, m)| matches!(m.step, Some(StepOf::Rename(s) | StepOf::Place(s)) if s == seq))
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            if let Err(e) = self.event(id, moved(stages::Event::Failed(NotMoved::Cancelled))).await {
                warn!(id, error = ?e, "failed to stop a rename");
            }
        }
        self.go_on_moving();
    }

    /// Torrent `id`'s Move that waits its turn behind another's never starts (Cancel move, a Remove
    /// or a Delete): its client hears it was cancelled. Whether one waited.
    pub(super) fn dequeue_move(&mut self, id: TorrentId, why: NotMoved) -> bool {
        let name = self.torrents.get(&id).map_or_else(|| format!("torrent {id}"), |t| name_of(&t.record));
        let Some(answers) = self.steps.dequeue(id, Failure::torrent(id, TorrentRefusal::NotMoved { name, why })) else { return false };
        self.save_undo();
        // Its row shows what it was doing again, whether or not its client has an answer yet.
        self.publish();
        self.deliver(answers);
        true
    }

    /// A Remove or a Delete came for torrent `id`: a move of it that waits its turn never starts,
    /// and one whose files aren't in place yet is cancelled first, what it moved going back, before
    /// the Remove or the Delete runs.
    pub(super) async fn cancel_move(&mut self, id: TorrentId, action: Action) {
        self.dequeue_move(id, NotMoved::Cancelled);
        if matches!(self.torrents.get(&id).map(|t| &t.lifecycle.phase), Some(Phase::Moving { .. }))
            && let Err(e) = self.event(id, Event::Command(action)).await
        {
            warn!(id, error = ?e, "failed to cancel a move");
        }
    }

    /// The service shuts down: each move whose files aren't in place yet goes back, as a start
    /// after a crash would have it, and the stop waits for it. (An engine restart for new settings
    /// waits for the moves instead, as for any long work.)
    pub(super) async fn interrupt_moves(&mut self) {
        let ids: Vec<TorrentId> = self
            .torrents
            .iter()
            .filter(|(_, t)| matches!(t.lifecycle.phase, Phase::Moving { stage: Stage::TakingOut | Stage::Copying { .. }, .. }))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let _ = self.event(id, moved(stages::Event::Failed(NotMoved::Interrupted))).await;
        }
        self.go_on_moving();
    }

    /// Whether a move is under way: the stop waits for it.
    pub(super) fn moving(&self) -> bool {
        self.torrents.values().any(|t| matches!(t.lifecycle.phase, Phase::Moving { .. }))
    }
}

fn moved(event: stages::Event) -> Event {
    Event::Observed(Observation::Move(event))
}

/// The torrent's name as clients see it, or its info hash.
/// How a move of `record`'s files, `kind`, that doesn't happen is refused: a Move's, a Rename's, or a
/// Place's of its files `indices` (#358).
fn not_done(record: &super::Record, kind: Kind, indices: &[usize]) -> impl Fn(NotMoved) -> TorrentRefusal + use<> {
    let (name, files) = (name_of(record), listed(record, indices.iter()));
    move |why| match kind {
        Kind::Rename => TorrentRefusal::NotRenamed { name: name.clone(), why },
        Kind::Move => TorrentRefusal::NotMoved { name: name.clone(), why },
        Kind::Place => TorrentRefusal::NotPlaced { files: files.clone(), why: NotPlaced::Failed { why } },
    }
}

/// `record`'s files `indices` (librqbit's), as listed: each one's path in its own folder.
fn listed<'a>(record: &super::Record, indices: impl Iterator<Item = &'a usize>) -> Vec<String> {
    let Some(info) = &record.info else { return Vec::new() };
    indices.filter_map(|&i| Some(record.file_path(i, info.files.get(i)?).display().to_string())).collect()
}

/// What undoes a Place of `count` of torrent `t`'s files (#358): back where they `was`.
fn placed_entry(t: &super::Torrent, was: undo::Places, count: usize) -> Entry {
    let record = &t.record;
    Entry {
        action: UndoAction::PlaceFiles { count },
        name: name_of(record),
        info_hash: record.info_hash.clone(),
        id: record.id,
        back: Back::Placed { was },
        put_back: Vec::new(),
        listed: None,
    }
}

fn name_of(record: &super::Record) -> String {
    record.shown_name().unwrap_or_else(|| record.info_hash.clone())
}

/// What undoes a Rename of torrent `t`, renamed from the name `was` it had on disk, its files where
/// `layout` placed them in its own folder: each the move placed elsewhere goes back.
fn renamed(t: &super::Torrent, was: String, layout: &BTreeMap<usize, FilePath>) -> Entry {
    let record = &t.record;
    let moved = layout.keys().chain(record.layout.keys()).filter(|i| layout.get(i) != record.layout.get(i));
    let placed: undo::Places = moved.map(|&i| (i, layout.get(&i).cloned())).collect();
    Entry {
        action: UndoAction::Rename,
        name: name_of(record),
        info_hash: record.info_hash.clone(),
        id: record.id,
        back: Back::Renamed { name: was, placed },
        put_back: Vec::new(),
        listed: None,
    }
}

/// `record` as a move into `to` leaves it, under `name` if it's given one, its files `places` placed
/// (a Rename's undo, which puts back what it renamed on the way): its files where the drive there has room
/// for their names, and those that go elsewhere for it.
fn moved_to(record: &super::Record, to: &AbsolutePath, name: Option<&str>, places: &undo::Places) -> (super::Record, Vec<names::Renamed>) {
    let mut moved = super::Record { destination: to.clone(), ..record.clone() };
    if let Some(name) = name {
        moved.on_disk = Some(name.to_owned()).filter(|n| Some(n) != record.info_name().as_ref());
    }
    for (i, path) in places {
        match path {
            Some(path) => moved.layout.insert(*i, path.clone()),
            None => moved.layout.remove(i),
        };
    }
    let renamed = names::fit_to_its_drive(&mut moved, BTreeSet::new());
    (moved, renamed)
}

/// Each of its files (not BEP 47's padding, never written) by index, with its path inside its
/// destination: its own folder's, under the name it has on disk, then the file's in it.
pub(super) fn inside(record: &super::Record) -> Vec<(usize, PathBuf)> {
    let Some(info) = &record.info else { return Vec::new() };
    let paths = record.paths();
    let at = |i: usize| paths.get(i).and_then(|p| p.strip_prefix(&record.destination).ok()).map(PathBuf::from);
    info.files.iter().enumerate().filter(|(_, f)| !f.padding).filter_map(|(i, _)| Some((i, at(i)?))).collect()
}

/// A start finds torrents a crash left moving: the stage each is at, from its record's move. One
/// past the point where the record names the new destination is finished; any other goes back.
pub(in super::super) fn at_start(moving: &Moving) -> Stage {
    match moving.placed {
        true => Stage::RemovingOld { adopted: moving.plan.adopted() },
        false => Stage::Restoring { why: NotMoved::Interrupted },
    }
}

/// Each file of `renamed` (of `indices`, as `found` finds them once renamed) finds nothing at its
/// new path: anything there is taken, refusing it ([`TorrentRefusal::NameTaken`]).
fn renamed_free(id: TorrentId, indices: &[usize], found: &[ladder::File], renamed: &BTreeSet<usize>) -> Result<(), Failure> {
    let taken = indices.iter().zip(found).find_map(|(i, f)| f.at_target.as_ref().filter(|_| renamed.contains(i)));
    match taken {
        Some(at) => Err(Failure::torrent(id, TorrentRefusal::NameTaken { path: at.path.clone() })),
        None => Ok(()),
    }
}

/// The refusal of a Place whose file `i`, renamed, meets another of its files (`news`: each one's
/// path inside `to`).
fn name_taken(id: TorrentId, to: &std::path::Path, news: &[(usize, PathBuf)], i: usize) -> Result<Failure, Failure> {
    let path = news.iter().find(|(at, _)| *at == i).map(|(_, p)| to.join(p)).context("a file of the Place")?;
    let path = AbsolutePath::new(path).map_err(|p| anyhow::anyhow!("not an absolute path: {}", p.display()))?;
    Ok(Failure::torrent(id, TorrentRefusal::NameTaken { path }))
}

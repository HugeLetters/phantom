//! The fake's Move (#24), on the shared lifecycle (`lifecycle::moving`) as the engine's: a Move is a
//! step on its torrent's lane, running until the move is over, which the fake's copy takes
//! [`moves_take`](MemoryService::moves_take) seconds of the app clock to do, its progress shown
//! meanwhile. What's asked of the torrent waits its turn behind it; a Remove or a Delete cancels it
//! first, and so does one waiting behind it on its lane; its destination going restores it. Refused
//! as the engine refuses it, by the same ladder (`lifecycle::moving::ladder`) over what the fake
//! knows: into the folder it's in already, or into one inside its own, say. As it
//! starts, the Moves to Trash of it leave the stack, moved (the shared rule, `::undo`). A folder
//! [`holding`](MemoryService::holding) a file of the torrent's already clashes, refused until the
//! person chooses; one a move [`fails into`](MemoryService::move_failing) fails it halfway, and it's
//! back where it was.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lifecycle::moving::ladder::{AtName, Go};
use lifecycle::moving::{self as stages, Stage, ladder};
use lifecycle::{Event, Observation, Phase};
use proto::{AbsolutePath, Action, Choice, FilePath, NotMoved, Refusal, TorrentId, TorrentRefusal};

use client::Failure;

use super::{MemoryService, Pretend};

/// A move under way: its step, where to, the files it takes there, and when it started on the
/// app clock (filled in by the first poll after it starts).
#[derive(Clone)]
pub(super) struct Moving {
    seq: u64,
    to: AbsolutePath,
    /// The name it takes there (#270), once moved.
    name: Option<String>,
    adopted: BTreeSet<usize>,
    /// The files it leaves where they are, the person's, on disk or not (as the engine's plan has
    /// them): decided as it places the files, forgotten of the check's findings once it ends.
    leaves: BTreeSet<usize>,
    since: Option<f64>,
}

impl MemoryService {
    /// Moves take `secs` on the app clock (none by default: at once, at the next poll).
    pub fn moves_take(mut self, secs: f64) -> Self {
        self.move_secs = secs;
        self
    }

    /// The answer to which torrents of a Move clash takes `secs` on the app clock (none by default:
    /// at the next poll).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn clashes_take(mut self, secs: f64) -> Self {
        self.clash_secs = secs;
        self
    }

    /// `folder` holds a file of every torrent's already: a Move into it clashes.
    pub fn holding(mut self, folder: impl Into<PathBuf>) -> Self {
        self.holding.insert(folder.into());
        self
    }

    /// `folder` holds every file of every torrent's already: a Move into it clashes, about them all.
    pub fn holding_all(mut self, folder: impl Into<PathBuf>) -> Self {
        let folder = folder.into();
        self.holding_all.insert(folder.clone());
        self.holding(folder)
    }

    /// Torrent `id`'s files are in `folder`, its destination.
    pub fn kept_in(mut self, id: TorrentId, folder: impl Into<PathBuf>) -> Self {
        self.destinations.insert(id, folder.into());
        let refresh = self.torrents.iter().any(|t| t.id == id);
        if refresh {
            self.refresh(id);
        }
        self
    }

    /// A Move into `folder` fails halfway, for `why`.
    pub fn move_failing(mut self, folder: impl Into<PathBuf>, why: NotMoved) -> Self {
        self.move_failing.insert(folder.into(), why);
        self
    }

    /// Move step `seq` of torrent `id` into `to` starts: decided as the engine decides it, refused
    /// (there already, too) it's over at once; else its files start moving.
    pub(super) fn start_move(
        &mut self,
        seq: u64,
        id: TorrentId,
        to: &AbsolutePath,
        clash: Option<&proto::Answered>,
        new_name: Option<&str>,
    ) -> Option<Option<(TorrentId, Failure)>> {
        let refused = |why| Some(Some((id, Failure::Refused(Refusal::Torrent { id, why }))));
        let t = self.torrents.iter().find(|t| t.id == id)?;
        let name = t.display_name().to_owned();
        // A Remove or a Delete waits behind it: it's cancelled, as one under way.
        if self.removed_behind(seq, id) {
            return refused(TorrentRefusal::NotMoved { name, why: NotMoved::Cancelled });
        }
        let m = self.machines.get(&id)?;
        if let Err(why) = lifecycle::decide(&m.state, &Event::Command(Action::Move)) {
            return refused(why);
        }
        let from = self.destinations.get(&id).cloned().unwrap_or_else(super::downloads);
        let into = ladder::To::Folder(match () {
            () if from == **to => ladder::Folder::Same,
            () if self.location(t).is_some_and(|location| to.starts_with(&location)) => ladder::Folder::Inside,
            () => ladder::Folder::Elsewhere,
        });
        // What the folder holds is at the torrent's own name, not a new one.
        let taken = new_name.is_none() && self.holding.contains(&**to);
        let found = if taken { self.clash_files(id, to).unwrap_or_default() } else { Vec::new() };
        let anothers = self.anothers(id, to, new_name).map(|_| AbsolutePath::new(to.join(new_name.unwrap_or(&name))).expect("absolute"));
        let asked = ladder::Asked {
            to: into,
            name: new_name.map(|new_name| self.at_name(id, to, new_name)),
            at_destination: ladder::AtDestination { anothers, found: Ok(self.files_at(id, &found)), answer: clash },
        };
        match stages::ladder(&asked) {
            Ok(Go::Moves) => {}
            Ok(Go::Nothing) => return Some(None),
            Err(why) => {
                return match why.named(&asked.to, || name.clone()) {
                    Ok(why) => refused(why),
                    Err(reason) => Some(Some((id, Failure::Refused(Refusal::Destination { reason })))),
                };
            }
        }
        let at = asked.at_destination.found.clone().unwrap_or_default();
        let mut new_name = new_name.map(String::from);
        let several = self.files.get(&id).is_some_and(|fs| fs.len() > 1);
        if let Some(answer) = clash {
            // The files its answer renames go under their new names on the way (#1332).
            let own = to.join(new_name.as_deref().unwrap_or(&name));
            let (base, news): (&Path, Vec<FilePath>) = match several {
                true => (&own, self.files.get(&id).into_iter().flatten().map(|f| written_path(&f.path)).collect()),
                false => (to, vec![FilePath::new(new_name.clone().unwrap_or(name.clone())).expect("a name")]),
            };
            let indices: Vec<usize> = self.files.get(&id).into_iter().flatten().map(|f| f.index).collect();
            let renamed = match self.renames(id, &at, &indices, &news, answer, base) {
                Ok(renamed) => renamed,
                Err(why) => return refused(why),
            };
            match several {
                true => self.set_paths(id, &renamed),
                false => new_name = renamed.into_values().next().map(|p| p.to_string()).or(new_name),
            }
        }
        // What it takes as its own: each file there that its answer says to use.
        let uses = |i: usize| clash.is_some_and(|a| a.choice(i) == Some(Choice::UseExisting));
        let indices = self.files.get(&id).into_iter().flatten().map(|f| f.index);
        let adopted = indices.zip(&at).filter(|(i, f)| f.clashing().is_some() && uses(*i)).map(|(i, _)| i).collect();
        self.moving.insert(id, Moving { seq, to: to.clone(), name: new_name, adopted, leaves: BTreeSet::new(), since: None });
        self.event(id, Event::Observed(Observation::MoveStarted { to: to.clone(), stage: Stage::TakingOut }));
        if let Some(m) = self.machines.get_mut(&id) {
            m.librqbit = Pretend::Stopped;
        }
        self.refresh(id);
        None
    }

    /// Where each clashing file of `at` (a torrent's files in order, as found at their new paths
    /// `news`, each inside `base`: its own folder, or for a torrent of one file the folder it goes
    /// to) that `answer` renames goes (#1332), as the engine places it ([`ladder::renamed`]), by
    /// index (`indices`, in that order). Held: anything on the pretend disk at a new path, or another of its files'
    /// new paths, or a folder on their way.
    pub(super) fn renames(
        &self,
        id: TorrentId,
        at: &[ladder::File],
        indices: &[usize],
        news: &[FilePath],
        answer: &proto::Answered,
        base: &Path,
    ) -> Result<BTreeMap<usize, FilePath>, TorrentRefusal> {
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        let renaming: Vec<(usize, Option<proto::FileName>)> = at
            .iter()
            .enumerate()
            .filter(|(_, f)| f.clashing().is_some())
            .filter_map(|(n, _)| match answer.choice(indices[n]) {
                None => Some((n, None)),
                Some(Choice::Rename { name }) => Some((n, Some(name))),
                Some(Choice::UseExisting | Choice::Replace) => None,
            })
            .collect();
        let mut held: BTreeSet<String> = at.iter().filter_map(|f| f.at_target.as_ref()).map(|f| lower(&f.path)).collect();
        held.extend(self.taken_on_disk.iter().map(|p| lower(p)));
        for (n, new) in news.iter().enumerate() {
            let path = base.join(new.to_path_buf());
            held.extend(path.ancestors().skip(1).filter(|a| a.starts_with(base) && *a != base).map(lower));
            if !renaming.iter().any(|(r, _)| *r == n) {
                held.insert(lower(&path));
            }
        }
        let mut renamed = BTreeMap::new();
        for (n, name) in renaming {
            let new = ladder::renamed(&news[n], name.as_ref(), |p| {
                held.contains(&lower(&base.join(p.to_path_buf())))
                        // One file's name is a place in the folder: not another torrent's.
                        || matches!(self.at_name(id, base, p.as_str()), AtName::Anothers { .. })
            })
            .map_err(|taken| {
                let path = taken.map_or_else(|| base.to_owned(), |p| base.join(p.to_path_buf()));
                TorrentRefusal::NameTaken { path: AbsolutePath::new(path).expect("absolute") }
            })?;
            held.insert(lower(&base.join(new.to_path_buf())));
            renamed.insert(indices[n], new);
        }
        Ok(renamed)
    }

    /// A name torrent `id` could take in `to`, as the engine finds one: its own with ` (2)`, ` (3)`…
    /// (before the extension, for a torrent of one file), the first `at_name` finds free and no
    /// other torrent has a path at.
    pub(super) fn free_name_for(&self, id: TorrentId, to: &AbsolutePath) -> Result<proto::FileName, Failure> {
        let gone = || Failure::Refused(Refusal::Torrent { id, why: TorrentRefusal::NotInList });
        let t = self.torrents.iter().find(|t| t.id == id).ok_or_else(gone)?;
        let name = t.display_name();
        let one_file = self.files.get(&id).is_some_and(|fs| fs.len() == 1);
        let (stem, extension) = match name.rfind('.') {
            Some(dot) if one_file && dot > 0 && dot + 1 < name.len() => name.split_at(dot),
            _ => (name, ""),
        };
        for n in 2..=proto::FileName::MAX_NUMBER {
            let free = proto::FileName::numbered(stem, n, extension).ok_or_else(gone)?;
            match self.at_name(id, to, &free) {
                AtName::Free => {}
                AtName::Own | AtName::Itself { .. } | AtName::Taken(_) | AtName::Anothers { .. } => continue,
            }
            if self.anothers(id, to, Some(&free)).is_none() {
                return Ok(free);
            }
        }
        Err(gone())
    }

    /// The torrent in the list, other than `id`, whose place is where torrent `id` would go in `to`
    /// (under `name`, if it's given one): a Move never replaces nor takes its files (#270).
    pub(super) fn anothers(&self, id: TorrentId, to: &AbsolutePath, name: Option<&str>) -> Option<TorrentId> {
        let t = self.torrents.iter().find(|t| t.id == id)?;
        let at = to.join(name.unwrap_or(t.display_name()));
        let folded = |p: &std::path::Path| p.to_string_lossy().to_lowercase();
        let theirs = |o: &&proto::TorrentInfo| o.id != id && self.location(o).is_some_and(|l| folded(&l) == folded(&at));
        self.torrents.iter().find(theirs).map(|o| o.id)
    }

    /// The torrent in the list that has the place `left`, a torrent that left it, goes back to, or is
    /// moving there: Move's rule for another torrent's place (`anothers`), as the engine's undo takes
    /// it: one of its files is at the path of one of `left`'s, in any case. With that path, as `left`
    /// spells it.
    pub(super) fn another_has(&self, left: &super::Left) -> Option<(&proto::TorrentInfo, PathBuf)> {
        let paths = |destination: &std::path::Path, name: &str, files: &[proto::File]| -> std::collections::BTreeMap<String, PathBuf> {
            let at = |f: &proto::File| match files {
                [_] => destination.join(&f.path),
                _ => destination.join(name).join(&f.path),
            };
            files.iter().map(|f| (at(f).to_string_lossy().to_lowercase(), at(f))).collect()
        };
        let ours = paths(
            &left.destination.clone().unwrap_or_else(super::downloads),
            left.info.display_name(),
            left.files.as_deref().unwrap_or_default(),
        );
        let shared = |o: &&proto::TorrentInfo| {
            let files = self.files.get(&o.id)?;
            let here = self.destinations.get(&o.id).cloned().unwrap_or_else(super::downloads);
            let there = self.moving.get(&o.id);
            let there = there.map(|m| paths(&m.to, m.name.as_deref().unwrap_or(o.display_name()), files));
            let theirs = [Some(paths(&here, o.display_name(), files)), there];
            theirs.iter().flatten().find_map(|t| ours.iter().find(|(key, _)| t.contains_key(*key)).map(|(_, path)| path.clone()))
        };
        self.torrents.iter().filter(|o| o.id != left.info.id).find_map(|o| shared(&o).map(|path| (o, path)))
    }

    /// The files of torrent `id` that a Move into `to` would find there already, if it would find
    /// any: as the fake has no disk, each the same as found every time till the folder's
    /// [`Rewritten`](super::DiskChange::Rewritten).
    pub(super) fn clash_files(&self, id: TorrentId, to: &AbsolutePath) -> Option<Vec<proto::Found>> {
        let t = self.torrents.iter().find(|t| t.id == id)?;
        // There already, or inside its own folder: refused for that, as the engine does first.
        let from = self.destinations.get(&id).cloned().unwrap_or_else(super::downloads);
        if !self.holding.contains(&**to) || from == **to || self.location(t).is_some_and(|l| to.starts_with(&l)) {
            return None;
        }
        let files: Vec<PathBuf> = match self.files.get(&id) {
            Some(fs) if self.holding_all.contains(&**to) => fs.iter().map(|f| f.path.clone()).collect(),
            fs => vec![fs.and_then(|fs| fs.first()).map(|f| f.path.clone()).unwrap_or_default()],
        };
        let several = self.files.get(&id).is_some_and(|fs| fs.len() > 1);
        let len = self.rewritten.get(&**to).copied().unwrap_or_default();
        let found = |(n, path)| proto::Found {
            index: n,
            path,
            dev: 1,
            ino: if n == 0 { id } else { id * 1000 + n as u64 },
            len,
            secs: 0,
            nanos: 0,
        };
        let paths = files.into_iter().map(|file| if several { PathBuf::from(t.display_name()).join(file) } else { file });
        Some(paths.filter_map(|inside| AbsolutePath::new(to.join(inside)).ok()).enumerate().map(found).collect())
    }

    /// Torrent `id`'s Move that waits its turn never starts (Cancel move, a Remove or a Delete): its
    /// client hears it was cancelled. Whether one waited.
    pub(super) fn dequeue_move(&mut self, id: TorrentId) -> bool {
        let Some(seq) = self.undo.waiting(id) else { return false };
        let event = ::undo::Event::Command(::undo::Command::Dequeue(id));
        let Ok(next) = ::undo::decide(&self.undo, &event) else { return false };
        self.undo = next;
        self.world.follow(&event, &self.undo);
        self.changed = true;
        let name = self.torrents.iter().find(|t| t.id == id).map(|t| t.display_name().to_owned()).unwrap_or_default();
        let why = TorrentRefusal::NotMoved { name, why: NotMoved::Cancelled };
        self.step_answered(seq, id, Some((id, Failure::Refused(Refusal::Torrent { id, why }))));
        true
    }

    /// A Remove or a Delete came for torrent `id`: a move of it that waits its turn never starts,
    /// and one under way is cancelled first.
    pub(super) fn cancel_move(&mut self, id: TorrentId, action: Action) {
        self.dequeue_move(id);
        if self.machines.get(&id).is_some_and(|m| matches!(m.state.phase, Phase::Moving { .. })) {
            self.event(id, Event::Command(action));
        }
    }

    /// Each move under way goes on at `now`: its copy's progress, then, once it's done, or failed,
    /// cancelled or its destination gone, its end.
    pub(super) fn moves_go_on(&mut self, now: f64) {
        let ids: Vec<TorrentId> = self.moving.keys().copied().collect();
        for id in ids {
            let Some(stage) = self.stage(id) else { continue };
            if let Stage::TakingOut | Stage::Copying { .. } = stage {
                let leaves = self.leaves_of_move(id);
                let mover = self.moving.get_mut(&id).expect("just found");
                mover.leaves = leaves;
                let since = *mover.since.get_or_insert(now);
                let done = if self.move_secs > 0.0 { ((now - since) / self.move_secs).min(1.0) } else { 1.0 };
                let total = self.files.get(&id).into_iter().flatten().filter_map(|f| f.progress_bytes).sum::<u64>();
                let failing = self.move_failing.get(&*mover.to).cloned();
                let adopted = mover.adopted.clone();
                let event = match (failing, done) {
                    (Some(why), d) if d >= 0.5 => stages::Event::Failed(why),
                    (_, d) if d >= 1.0 => stages::Event::Placed { adopted },
                    (_, d) => stages::Event::Copied { done: (total as f64 * d) as u64, total },
                };
                self.event(id, Event::Observed(Observation::Move(event)));
            }
            if let Some(Stage::RemovingOld { .. } | Stage::Restoring { .. }) = self.stage(id) {
                self.move_ended(id);
            }
            self.refresh(id);
        }
    }

    /// Torrent `id`'s move is over: where its files are now, as it was before; its step ends, and
    /// its client hears how it went.
    fn move_ended(&mut self, id: TorrentId) {
        let Some(mover) = self.moving.remove(&id) else { return };
        let Some(stage) = self.stage(id) else { return };
        let name = self.torrents.iter().find(|t| t.id == id).map(|t| t.display_name().to_owned()).unwrap_or_default();
        let failed = match stage {
            Stage::Restoring { why } => Some((id, Failure::Refused(Refusal::Torrent { id, why: TorrentRefusal::NotMoved { name, why } }))),
            Stage::TakingOut | Stage::Copying { .. } | Stage::RemovingOld { .. } => {
                // The person's files it left stay where they are, on the pretend disk (rule 7); not at
                // its paths, where they're downloaded.
                if let Stage::RemovingOld { .. } = &stage {
                    let from = self.destinations.get(&id).cloned().unwrap_or_else(super::downloads);
                    let (Some(m), Some(files)) = (self.machines.get_mut(&id), self.files.get(&id)) else { return };
                    for f in files.iter().filter(|f| mover.leaves.contains(&f.index)) {
                        if let Some(Some(stamp)) = m.on_disk.insert(f.index, None) {
                            self.left_behind.insert(from.join(&f.path), stamp);
                        }
                    }
                    // Every file it leaves is no longer at the torrent's paths, found or not on disk (#607).
                    for i in &mover.leaves {
                        m.theirs.remove(i);
                    }
                }
                self.destinations.insert(id, mover.to.to_path_buf());
                if let Some(name) = &mover.name {
                    self.take_name(id, name);
                }
                None
            }
        };
        self.event(id, Event::Observed(Observation::Move(stages::Event::Ended { here: None, left: Default::default() })));
        self.refresh(id);
        self.decide(::undo::Observed::Finished(mover.seq, id, None));
        self.step_answered(mover.seq, id, failed);
    }

    /// Every file torrent `id`'s move leaves where it is, as the engine's plan does (rule 7): the
    /// person's at its path.
    fn leaves_of_move(&self, id: TorrentId) -> BTreeSet<usize> {
        let Some(m) = self.machines.get(&id) else { return BTreeSet::new() };
        m.theirs.iter().copied().filter(|i| m.on_disk.get(i).is_some_and(Option::is_some)).collect()
    }

    /// Each file of torrent `id` as a Move or a Rename finds it (rule 7), on the pretend disk: gone,
    /// missing; the person's (`theirs`); else its own. At its new path, what of `found` is there. The
    /// fake has no inodes: it never finds its own there (#517).
    pub(super) fn files_at(&self, id: TorrentId, found: &[proto::Found]) -> Vec<ladder::File> {
        let Some(m) = self.machines.get(&id) else { return Vec::new() };
        let files = self.files.get(&id).into_iter().flatten();
        files
            .map(|f| {
                let kind = match m.on_disk.get(&f.index) {
                    Some(None) => ladder::Kind::Missing,
                    _ if m.theirs.contains(&f.index) => ladder::Kind::Persons,
                    Some(Some(_)) | None => ladder::Kind::Own,
                };
                let at_target = found.iter().find(|at| at.path.ends_with(&f.path)).cloned();
                ladder::File { kind, at_target, own_at_target: false }
            })
            .collect()
    }

    fn stage(&self, id: TorrentId) -> Option<Stage> {
        match &self.machines.get(&id)?.state.phase {
            Phase::Moving { stage, .. } => Some(stage.clone()),
            _ => None,
        }
    }
}

/// `path`, a file's inside its torrent's own folder, as a placed one is written.
pub(super) fn written_path(path: &Path) -> FilePath {
    let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    FilePath::new(parts.join("/")).expect("a listed file's path is one")
}

#[cfg(test)]
mod tests {
    use proto::{Content, Status, TorrentCommand, TorrentInfo};

    use super::*;
    use crate::service::Service;

    fn seeding(id: TorrentId) -> TorrentInfo {
        TorrentInfo {
            id,
            info_hash: format!("{id:040x}"),
            name: Some("Album".into()),
            status: Status::Seeding,
            content: Some(Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(1 << 30) }),
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
            actions: proto::Actions::default(),
        }
    }

    fn row(fake: &MemoryService) -> TorrentInfo {
        fake.probe().latest().expect("a snapshot").torrents.into_iter().find(|t| t.id == 0).expect("listed")
    }

    fn to(folder: &str) -> AbsolutePath {
        AbsolutePath::new(folder).unwrap()
    }

    fn send(fake: &mut MemoryService, command: TorrentCommand) {
        Service::command(fake, &[0], command, Box::new(|_, _, _| {}));
    }

    /// As the engine's: Moving with what's copied while its copy takes its time, then where it went,
    /// as it was; a Pause sent meanwhile waits its turn and applies once it's moved.
    #[test]
    fn a_move_shows_its_progress_then_the_torrent_where_it_went_as_it_was() {
        let mut fake = MemoryService::new().with_torrents(vec![seeding(0)]).moves_take(2.0);
        fake.poll(0.0);
        send(&mut fake, TorrentCommand::Move { to: to("/Films"), clash: None, name: None });
        fake.poll(0.1);
        send(&mut fake, TorrentCommand::Pause);
        fake.poll(1.1);
        let moving = row(&fake);
        assert!(matches!(moving.status, Status::Moving { done, total, .. } if done > 0 && done < total), "{:?}", moving.status);
        fake.poll(2.5);
        let moved = row(&fake);
        assert_eq!((moved.status, moved.location), (Status::Done { reached: None }, Some(to("/Films/Album"))));
    }

    /// Into a folder holding its file already, refused until the person chooses: it never moves
    /// meanwhile. One that fails halfway is back where it was; one a Remove cancels too.
    #[test]
    fn a_clash_waits_for_a_choice_and_a_move_that_fails_or_is_cancelled_stays_where_it_was() {
        let why = NotMoved::DiskFull;
        let mut fake = MemoryService::new().with_torrents(vec![seeding(0)]).moves_take(2.0).holding("/Films").move_failing("/Full", why);
        fake.poll(0.0);
        let before = row(&fake).location;
        send(&mut fake, TorrentCommand::Move { to: to("/Films"), clash: None, name: None });
        fake.poll(1.0);
        assert_eq!((row(&fake).status, row(&fake).location), (Status::Seeding, before.clone()), "refused: a clash");
        send(&mut fake, TorrentCommand::Move { to: to("/Full"), clash: None, name: None });
        fake.poll(1.1);
        fake.poll(3.0);
        assert_eq!((row(&fake).status, row(&fake).location), (Status::Seeding, before.clone()), "failed halfway: back");
        send(
            &mut fake,
            TorrentCommand::Move { to: to("/Films"), clash: Some(proto::Answered::all(proto::Clash::Replace, Vec::new())), name: None },
        );
        fake.poll(3.1);
        send(&mut fake, TorrentCommand::Remove);
        fake.poll(3.2);
        assert!(fake.probe().latest().unwrap().torrents.is_empty(), "removed, its move cancelled first");
    }

    /// A torrent removed while it moves comes back with its undo where it was, as it was before the
    /// move: not moving.
    #[test]
    fn a_torrent_removed_while_it_moves_comes_back_with_its_undo_as_before_the_move() {
        let mut fake = MemoryService::new().with_torrents(vec![seeding(0)]).moves_take(2.0);
        fake.poll(0.0);
        let before = row(&fake).location;
        send(&mut fake, TorrentCommand::Move { to: to("/Films"), clash: None, name: None });
        fake.poll(0.1);
        send(&mut fake, TorrentCommand::Remove);
        fake.poll(0.2);
        Service::undo(&mut fake, Box::new(|_, _, _| {}));
        for at in [0.3, 1.0, 5.0] {
            fake.poll(at);
            let back = row(&fake);
            assert_eq!(
                (back.status, back.location, back.actions.get(Action::Move).clone()),
                (Status::Seeding, before.clone(), proto::Answer::Does)
            );
        }
    }

    /// As the engine's: into the folder it's in, refused (it never moves). With a Move to Trash of
    /// it on the stack, it moves all the same, and that entry leaves the stack, moved: Undo has
    /// nothing left to take. A Remove right after it cancels it.
    #[test]
    fn a_move_is_refused_as_the_engines_is() {
        let mut fake = MemoryService::new().with_torrents(vec![seeding(0)]).moves_take(2.0);
        fake.poll(0.0);
        let before = row(&fake).location;
        let stays = |fake: &MemoryService, why: &str| {
            let r = row(fake);
            assert_eq!((r.status, r.location), (Status::Seeding, before.clone()), "{why}");
        };
        let downloads = AbsolutePath::new(super::super::downloads()).unwrap();
        send(&mut fake, TorrentCommand::Move { to: downloads, clash: None, name: None });
        fake.poll(0.1);
        stays(&fake, "there already");
        send(&mut fake, TorrentCommand::TrashFiles { files: vec![0] });
        fake.poll(0.2);
        fake.poll(1.0);
        let trashed = fake.probe().latest().unwrap().undo.last().map(|u| u.seq).expect("the Move to Trash, on the stack");
        assert_eq!(*row(&fake).actions.get(Action::Move), proto::Answer::Does);
        send(&mut fake, TorrentCommand::Move { to: to("/Films"), clash: None, name: None });
        fake.poll(1.1);
        fake.poll(4.0);
        assert_eq!(row(&fake).location, Some(to("/Films/Album")), "moved, files of it in the Trash or not");
        let latest = fake.probe().latest().unwrap();
        assert!(latest.undo.is_empty(), "the Move to Trash left the stack");
        assert_eq!(latest.left.last(), Some(&proto::Left { seq: trashed, why: proto::Leave::Changed }));
        send(&mut fake, TorrentCommand::Move { to: AbsolutePath::new(super::super::downloads()).unwrap(), clash: None, name: None });
        fake.poll(4.1);
        fake.poll(7.0);
        // A Remove right after a Move cancels it, and runs.
        send(&mut fake, TorrentCommand::Move { to: to("/Films"), clash: None, name: None });
        send(&mut fake, TorrentCommand::Remove);
        fake.poll(5.1);
        fake.poll(9.0);
        assert!(fake.probe().latest().unwrap().torrents.is_empty(), "removed");
    }
}

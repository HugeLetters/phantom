//! The fake's Place (#358), as the engine's: Move to Folder… and Rename… of files inside a torrent's
//! own folder. An action on the undo stack, decided as it starts and refused as the engine refuses
//! it: by its lifecycle, for a torrent of one file (its Rename is the torrent's), for a file's own
//! path in another case, for two files at one path or one on another's way, now or once placed
//! (`proto::layout`: a swap or a chain), and by the move ladder (`lifecycle::moving::ladder`)
//! for what's at a new path on the pretend disk ([`taken_on_disk`](MemoryService::taken_on_disk)):
//! a clash unless answered. Its files are placed as it starts (the fake's disk renames at once); the
//! torrent shows Moving for as long as a move takes ([`moves_take`](MemoryService::moves_take)), as
//! the engine takes it out of librqbit meanwhile. Its undo places them back, asking nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lifecycle::Event;
use lifecycle::moving::ladder::{self, Go};
use lifecycle::moving::{self as stages};
use proto::{Action, FilePath, NotMoved, NotPlaced, TorrentId, TorrentRefusal};

use super::MemoryService;

/// `path` as the record writes a placed one: its parts between `/`.
fn written(path: &Path) -> String {
    path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

/// `path`'s parts as a drive that tells neither case apart compares them.
fn folded(path: &Path) -> Vec<String> {
    path.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()
}

impl MemoryService {
    /// Places torrent `id`'s files at `to` (by index as listed, each to its path in the torrent's own
    /// folder) now, `clash` answering what's at the new paths: where each that moved was, by index;
    /// none if none moves; or why not, as the engine refuses it. Answered, what was there is the
    /// torrent's from then on: Replace sent it to the Trash, and Use existing took it, which a Check
    /// follows, as after the engine's.
    pub(super) fn place_files(
        &mut self,
        id: TorrentId,
        to: &BTreeMap<usize, FilePath>,
        clash: Option<&proto::Answered>,
    ) -> Result<Option<BTreeMap<usize, FilePath>>, TorrentRefusal> {
        let m = self.machines.get(&id).ok_or(TorrentRefusal::NotInList)?;
        lifecycle::decide(&m.state, &Event::Command(Action::PlaceFiles))?;
        let files = self.files.get(&id).ok_or(TorrentRefusal::NoInfoYet)?;
        let names: Vec<String> =
            files.iter().filter(|f| to.contains_key(&f.index)).map(|f| f.path.to_string_lossy().into_owned()).collect();
        let not_placed = |why| TorrentRefusal::NotPlaced { files: names.clone(), why };
        if files.len() < 2 {
            return Err(not_placed(NotPlaced::OneFile));
        }
        // Each that moves: where it is, and where it goes.
        let mut moves: BTreeMap<usize, (PathBuf, FilePath)> = BTreeMap::new();
        for (&index, path) in to {
            let f = files.iter().find(|f| f.index == index).ok_or(TorrentRefusal::NoFile { index })?;
            let target = path.to_path_buf();
            if target == f.path {
                continue;
            }
            // The fake's drive tells no case apart, and has no other Unicode form.
            if folded(&target) == folded(&f.path) {
                return Err(TorrentRefusal::OnlyCase);
            }
            moves.insert(index, (f.path.clone(), path.clone()));
        }
        if moves.is_empty() {
            return Ok(None);
        }
        let now: BTreeMap<usize, Vec<String>> = files.iter().map(|f| (f.index, folded(&f.path))).collect();
        let mut after = now.clone();
        after.extend(moves.iter().map(|(i, (_, new))| (*i, folded(&new.to_path_buf()))));
        let placed: BTreeSet<usize> = moves.keys().copied().collect();
        if let Err(problem) = proto::layout::check(&now, &after, &placed) {
            let (proto::layout::Problem::SamePath(i) | proto::layout::Problem::OnTheWay(i)) = problem;
            let path = moves[&i].1.clone();
            return Err(not_placed(match problem {
                proto::layout::Problem::SamePath(_) => NotPlaced::SamePath { path },
                proto::layout::Problem::OnTheWay(_) => NotPlaced::OnTheWay { path },
            }));
        }
        // What's at each new path on the pretend disk: the person's, never the torrent's own (the
        // fake has no inodes, #517).
        let folder = self.place(id);
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        let taken = |i: usize, new: &FilePath| {
            let at = folder.join(new.to_path_buf());
            let found = self.taken_on_disk.iter().any(|p| lower(p) == lower(&at));
            let path = proto::AbsolutePath::new(at).expect("absolute");
            found.then_some(proto::Found { path, dev: 1, ino: 7000 + i as u64, len: 0, secs: 0, nanos: 0 })
        };
        let own: Vec<ladder::File> = self.files_at(id, &[]);
        let indices: Vec<usize> = files.iter().map(|f| f.index).collect();
        let at: Vec<ladder::File> = moves
            .iter()
            .map(|(i, (_, new))| {
                let kind = indices.iter().position(|j| j == i).and_then(|p| own.get(p)).map_or(ladder::Kind::Own, |f| f.kind);
                ladder::File { kind, at_target: taken(*i, new), own_at_target: false }
            })
            .collect();
        let found: Vec<proto::Found> = at.iter().filter_map(|f| f.at_target.clone()).collect();
        let asked = ladder::Asked {
            to: ladder::To::Own,
            name: None,
            at_destination: ladder::AtDestination { anothers: None, found: Ok(at), answer: clash },
        };
        match stages::ladder(&asked) {
            Ok(Go::Moves) => {}
            Ok(Go::Nothing) => return Ok(None),
            Err(ladder::Refused::Torrent(why)) => return Err(why),
            Err(ladder::Refused::NotAFolder(path)) => return Err(not_placed(NotPlaced::Failed { why: NotMoved::NotAFolder { path } })),
            Err(ladder::Refused::Destination(reason)) => {
                return Err(TorrentRefusal::DestinationUnavailable { action: Action::PlaceFiles, reason });
            }
        }
        if let Some(answer) = clash {
            self.taken_on_disk.retain(|p| !found.iter().any(|f| lower(&f.path) == lower(p)));
            if answer.choice == proto::Clash::UseExisting && !found.is_empty() {
                self.event(id, Event::Command(Action::Check));
            }
        }
        let was = moves.iter().map(|(i, (old, _))| (*i, FilePath::new(written(old)).expect("a listed file's path is one"))).collect();
        self.set_paths(id, &moves.into_iter().map(|(i, (_, new))| (i, new)).collect());
        Ok(Some(was))
    }

    /// The folders on the pretend disk inside torrent `id`'s own folder (#1331), as the engine finds
    /// them: those its files are in, those [`folder_on_disk`](MemoryService::folder_on_disk) made, and
    /// those holding what's [`taken_on_disk`](MemoryService::taken_on_disk), by path, each with how
    /// many things are directly in it. The pretend disk has no symlinks or other volumes.
    pub(super) fn folders_for(&self, id: TorrentId) -> Result<Vec<proto::FolderOnDisk>, TorrentRefusal> {
        let files = self.files.get(&id).ok_or(TorrentRefusal::NotInList)?;
        if files.len() < 2 {
            return Err(TorrentRefusal::NotPlaced { files: Vec::new(), why: NotPlaced::OneFile });
        }
        let folder = self.place(id);
        let mut things: BTreeSet<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
        things.extend(
            self.taken_on_disk.iter().chain(&self.folders_on_disk).filter_map(|p| p.strip_prefix(&folder).ok()).map(Path::to_path_buf),
        );
        let mut folders: BTreeSet<PathBuf> =
            self.folders_on_disk.iter().filter_map(|p| p.strip_prefix(&folder).ok()).map(Path::to_path_buf).collect();
        for thing in &things {
            folders.extend(thing.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()).map(Path::to_path_buf));
        }
        let mut all = things.clone();
        all.extend(folders.iter().cloned());
        Ok(folders
            .iter()
            .filter_map(|f| {
                let path = FilePath::new(written(f)).ok()?;
                let items = all.iter().filter(|t| t.parent() == Some(f.as_path())).count();
                Some(proto::FolderOnDisk { path, items })
            })
            .collect())
    }

    /// Free paths for a Place of `to` (#1019), as the engine finds them: each as sent unless the pretend
    /// disk has something there, or one of the torrent's files is, or a file of `to` takes it first
    /// (by index, those needing no number before the rest): then it's numbered before its extension,
    /// ` (2)`, ` (3)`…
    pub(super) fn free_places_for(
        &self,
        id: TorrentId,
        to: &BTreeMap<usize, FilePath>,
    ) -> Result<BTreeMap<usize, FilePath>, TorrentRefusal> {
        let files = self.files.get(&id).ok_or(TorrentRefusal::NotInList)?;
        let names: Vec<String> =
            files.iter().filter(|f| to.contains_key(&f.index)).map(|f| f.path.to_string_lossy().into_owned()).collect();
        if files.len() < 2 {
            return Err(TorrentRefusal::NotPlaced { files: names, why: NotPlaced::OneFile });
        }
        if let Some(&index) = to.keys().find(|i| !files.iter().any(|f| f.index == **i)) {
            return Err(TorrentRefusal::NoFile { index });
        }
        let folder = self.place(id);
        let mut held: BTreeSet<Vec<String>> = files.iter().map(|f| folded(&f.path)).collect();
        held.extend(self.taken_on_disk.iter().filter_map(|p| p.strip_prefix(&folder).ok()).map(folded));
        let (mut free, mut pending) = (BTreeMap::new(), Vec::new());
        for (&i, path) in to {
            let here = files.iter().any(|f| f.index == i && folded(&f.path) == folded(&path.to_path_buf()));
            match here || held.insert(folded(&path.to_path_buf())) {
                true => {
                    free.insert(i, path.clone());
                }
                false => pending.push((i, path)),
            }
        }
        for (i, path) in pending {
            let (dir, name) = path.as_str().rsplit_once('/').unwrap_or(("", path.as_str()));
            let (stem, extension) = match name.rfind('.') {
                Some(dot) if dot > 0 && dot + 1 < name.len() => name.split_at(dot),
                _ => (name, ""),
            };
            let numbered = (2..=proto::FileName::MAX_NUMBER)
                .filter_map(|n| proto::FileName::numbered(stem, n, extension))
                .map(|n| FilePath::new(if dir.is_empty() { n.to_string() } else { format!("{dir}/{n}") }).expect("a path"))
                .find(|p| held.insert(folded(&p.to_path_buf())))
                .ok_or(TorrentRefusal::NotInList)?;
            free.insert(i, numbered);
        }
        Ok(free)
    }

    /// Torrent `id`'s files of `paths` are at those paths from now: each shows its info's path as
    /// its original while it's elsewhere.
    pub(super) fn set_paths(&mut self, id: TorrentId, paths: &BTreeMap<usize, FilePath>) {
        for f in self.files.get_mut(&id).into_iter().flatten() {
            let Some(new) = paths.get(&f.index) else { continue };
            let info = f.original.take().unwrap_or_else(|| f.path.clone());
            f.path = new.to_path_buf();
            f.original = (f.path != info).then_some(info);
        }
        self.refresh(id);
        self.changed = true;
    }
}

#[cfg(test)]
mod tests {
    use proto::{Content, File, Priority, Status, TorrentInfo};

    use super::*;

    fn show() -> MemoryService {
        let info = TorrentInfo {
            id: 0,
            info_hash: format!("{:040x}", 0),
            name: Some("Show".into()),
            status: Status::Seeding,
            content: Some(Content { size_bytes: 1 << 20, full_size_bytes: 1 << 20, progress_bytes: Some(1 << 20) }),
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
            actions: proto::Actions::default(),
        };
        let file = |index, path: &str| File {
            original: None,
            index,
            path: path.into(),
            size_bytes: 1 << 18,
            progress_bytes: Some(1 << 18),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
            too_big: None,
        };
        MemoryService::new().with_torrents(vec![info]).with_files(0, vec![file(0, "e01.mkv"), file(1, "e02.mkv"), file(2, "S1/e03.mkv")])
    }

    fn to(of: &[(usize, &str)]) -> BTreeMap<usize, FilePath> {
        of.iter().map(|(i, p)| (*i, FilePath::new(*p).unwrap())).collect()
    }

    fn paths(fake: &MemoryService) -> Vec<(String, Option<String>)> {
        let shown = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned());
        fake.files[&0].iter().map(|f| (f.path.to_string_lossy().into_owned(), shown(&f.original))).collect()
    }

    /// Placed, a file shows its new path, and its info's as the original; placed back there, none.
    #[test]
    fn a_placed_file_shows_its_new_path_and_its_original() {
        let mut fake = show();
        assert_eq!(fake.place_files(0, &to(&[(0, "S1/e01.mkv")]), None), Ok(Some(to(&[(0, "e01.mkv")]))));
        assert_eq!(paths(&fake)[0], ("S1/e01.mkv".into(), Some("e01.mkv".into())));
        assert_eq!(fake.place_files(0, &to(&[(0, "e01.mkv")]), None), Ok(Some(to(&[(0, "S1/e01.mkv")]))));
        assert_eq!(paths(&fake)[0], ("e01.mkv".into(), None));
        assert_eq!(fake.place_files(0, &to(&[(0, "e01.mkv")]), None), Ok(None), "where it is: nothing to do");
    }

    /// As the engine refuses it: onto another file's path or a swap (SamePath), under a file
    /// (OnTheWay), its own path in another case, and a torrent of one file. Nothing moves.
    #[test]
    fn refused_as_the_engine_refuses_it() {
        let mut fake = show();
        let same = |path: &str| TorrentRefusal::NotPlaced {
            files: vec!["e01.mkv".into()],
            why: NotPlaced::SamePath { path: FilePath::new(path).unwrap() },
        };
        assert_eq!(fake.place_files(0, &to(&[(0, "e02.mkv")]), None), Err(same("e02.mkv")));
        let swap = TorrentRefusal::NotPlaced {
            files: vec!["e01.mkv".into(), "e02.mkv".into()],
            why: NotPlaced::SamePath { path: FilePath::new("e02.mkv").unwrap() },
        };
        assert_eq!(fake.place_files(0, &to(&[(0, "e02.mkv"), (1, "e01.mkv")]), None), Err(swap), "a swap");
        let under = TorrentRefusal::NotPlaced {
            files: vec!["e01.mkv".into()],
            why: NotPlaced::OnTheWay { path: FilePath::new("e02.mkv/x.mkv").unwrap() },
        };
        assert_eq!(fake.place_files(0, &to(&[(0, "e02.mkv/x.mkv")]), None), Err(under));
        assert_eq!(fake.place_files(0, &to(&[(0, "E01.mkv")]), None), Err(TorrentRefusal::OnlyCase));
        assert_eq!(paths(&show()), paths(&fake), "nothing moved");
        let mut one = show().with_files(0, vec![fake.files[&0][0].clone()]);
        assert!(matches!(one.place_files(0, &to(&[(0, "x.mkv")]), None), Err(TorrentRefusal::NotPlaced { why: NotPlaced::OneFile, .. })));
    }

    /// Free paths: the person's file at a path numbers it, so do another of the torrent's files and
    /// a file sent to the same name before it; the rest stay as sent.
    #[test]
    fn free_places_number_what_would_clash() {
        let fake = show().taken_on_disk("/Users/me/Downloads/Show/S1/e01.mkv");
        let free = fake.free_places_for(0, &to(&[(0, "S1/e01.mkv"), (1, "S1/e01.mkv"), (2, "e01.mkv")])).unwrap();
        assert_eq!(free, to(&[(0, "S1/e01 (2).mkv"), (1, "S1/e01 (3).mkv"), (2, "e01 (2).mkv")]));
        assert_eq!(fake.free_places_for(0, &to(&[(0, "e01.mkv"), (1, "S2/e02.mkv")])), Ok(to(&[(0, "e01.mkv"), (1, "S2/e02.mkv")])));
        assert_eq!(fake.free_places_for(5, &to(&[])), Err(TorrentRefusal::NotInList));
    }

    /// Something of the person's at a new path is a clash, with what's there; answered for it, the
    /// file goes, and what was there is gone from the pretend disk.
    #[test]
    fn something_at_a_new_path_is_a_clash_until_answered() {
        let mut fake = show().taken_on_disk("/Users/me/Downloads/Show/S1/e01.mkv");
        let Err(TorrentRefusal::Clash { files }) = fake.place_files(0, &to(&[(0, "S1/e01.mkv")]), None) else { panic!("a clash") };
        assert_eq!(
            files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect::<Vec<_>>(),
            ["/Users/me/Downloads/Show/S1/e01.mkv"]
        );
        let answer = proto::Answered { choice: proto::Clash::Replace, found: files };
        assert!(matches!(fake.place_files(0, &to(&[(0, "S1/e01.mkv")]), Some(&answer)), Ok(Some(_))));
        assert!(fake.taken_on_disk.is_empty(), "Replace sent it to the Trash");
    }
}

use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::engine::Progress;
#[cfg(target_os = "macos")]
use crate::engine::tests::disk_image::SmallDisk;
use proto::{Answered, Clash};

/// Why a move isn't planned, as these tests tell it.
#[derive(Debug, Clone, PartialEq)]
enum Refused {
    Clash(Vec<Found>),
    Changed(PathBuf),
    NotAFolder(PathBuf),
}

/// A move's plan as the engine makes it: what's at its new paths ([`found_in`]), what the shared
/// ladder says of a clash about them ([`lifecycle::moving::ladder::clash`]), then the plan.
#[allow(clippy::too_many_arguments, reason = "as `super::plan`")]
fn plan(
    from: &Path,
    to: &Path,
    name: Option<&str>,
    hash: &str,
    files: &[(usize, PathBuf)],
    leaves: &BTreeSet<usize>,
    answer: Option<&Answered>,
    renames: bool,
) -> Result<Plan, Refused> {
    use lifecycle::moving::ladder::{File, Kind};
    let at = found_in(to, name, files).map_err(Refused::NotAFolder)?;
    let kind = |i: &usize| if leaves.contains(i) { Kind::Persons } else { Kind::Own };
    let found: Vec<File> =
        files.iter().zip(at).map(|((i, _), at_target)| File { kind: kind(i), at_target, own_at_target: false }).collect();
    match lifecycle::moving::ladder::clash(&found, answer) {
        Ok(()) => {}
        Err(proto::TorrentRefusal::Clash { files }) => return Err(Refused::Clash(files)),
        Err(proto::TorrentRefusal::ClashChanged { path }) => return Err(Refused::Changed(path.to_path_buf())),
        Err(other) => panic!("not a clash's: {other:?}"),
    }
    let files: Vec<(usize, PathBuf, PathBuf)> = files.iter().map(|(i, path)| (*i, path.clone(), new_path(path, name))).collect();
    Ok(super::plan(from, to, hash, &files, &found, answer, renames, false))
}
/// What the person does to a move's files after the stage's `k`th chunk (or file, renamed).
#[derive(Debug, Clone, Copy, PartialEq)]
enum During {
    /// Deletes file `n`'s staged copy, if it's staged.
    DeleteStaged(usize),
    /// Deletes the torrent's folder in the old destination, whatever's left of it.
    SourceGone,
}

/// What the person puts in the new destination once everything is staged, before the files take
/// their places.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Appears {
    /// A file at file `n`'s new path (over the person's own there, if it's theirs: another file).
    File(usize),
    /// `t/sub` becomes a link to a folder elsewhere.
    Link,
}

/// Three files of a torrent's own folder, `t/`, each of a size of its own, in `from`; and what's
/// done around the move: a file of the person's at a path one takes in `to`, one deleted from the
/// old destination before it moves, a stop, what happens during the stage, what appears before
/// the end, and a crash in the end, after which a start runs the end again.
#[derive(Debug, Clone)]
struct Case {
    renames: bool,
    /// It's given the name `u` there (#331): its own folder `t` is `u` in the new destination.
    name: bool,
    /// The new destination is the old one: a Rename (only with a name).
    same: bool,
    clash: Option<Clash>,
    /// A file of the person's at the new path of file `n`.
    theirs: Option<usize>,
    /// File `n` is gone from the old destination before it moves.
    gone: Option<usize>,
    /// It's stopped after this many chunks (then restored).
    stop_after: Option<usize>,
    during: Option<(usize, During)>,
    appears: Option<Appears>,
    /// The end is cut short after this many files took their places, and run again.
    crash_after: Option<usize>,
    /// Once everything's staged, the person puts a file of their own at file `n`'s old path, if
    /// nothing is there (it was renamed).
    old_taken: Option<usize>,
}

fn case() -> impl Strategy<Value = Case> {
    let during = prop_oneof![(0..3usize).prop_map(During::DeleteStaged), Just(During::SourceGone)];
    let appears = prop_oneof![(0..3usize).prop_map(Appears::File), Just(Appears::Link)];
    (
        (any::<bool>(), any::<bool>(), any::<bool>()),
        prop_oneof![Just(None), Just(Some(Clash::UseExisting)), Just(Some(Clash::Replace))],
        proptest::option::of(0..3usize),
        proptest::option::of(0..3usize),
        proptest::option::weighted(0.3, 1..7usize),
        proptest::option::weighted(0.4, (1..7usize, during)),
        proptest::option::weighted(0.3, appears),
        proptest::option::weighted(0.3, 0..3usize),
        proptest::option::weighted(0.3, 0..3usize),
    )
        .prop_map(|((renames, name, same), clash, theirs, gone, stop_after, during, appears, crash_after, old_taken)| Case {
            renames,
            name,
            same: same && name,
            clash,
            theirs,
            gone,
            stop_after,
            during,
            appears,
            crash_after,
            old_taken,
        })
}

fn files() -> Vec<(usize, PathBuf)> {
    vec![(0, "t/a.bin".into()), (1, "t/sub/b.bin".into()), (2, "t/c.bin".into())]
}

/// The person's `choice` for what's at the new paths of [`files`] in `to` now, as a clash found it
/// (none there: an answer for nothing).
fn answered(to: &Path, name: Option<&str>, choice: Clash) -> Answered {
    let found = match plan(Path::new("/nowhere"), to, name, "h", &files(), &BTreeSet::new(), None, true) {
        Err(Refused::Clash(found)) => found,
        Ok(_) | Err(_) => Vec::new(),
    };
    Answered::all(choice, found)
}

fn bytes(n: usize) -> Vec<u8> {
    // A chunk and a half, and a chunk of zeros in the middle of the second.
    let mut b: Vec<u8> = (0..CHUNK + CHUNK / 2 + n * 7).map(|i| (i * 13 + n) as u8 | 1).collect();
    if n == 1 {
        b[CHUNK / 4..CHUNK / 4 + CHUNK].fill(0);
    }
    b
}

fn holds(path: &Path, want: &[u8]) -> bool {
    meta(path).is_some_and(|m| m.file_type().is_file()) && std::fs::read(path).is_ok_and(|b| b == want)
}

/// Every file's bytes under `dir`, not following links.
fn all_bytes(dir: &Path) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                Ok(t) if t.is_file() => found.push(std::fs::read(e.path()).unwrap()),
                _ => {}
            }
        }
    }
    found
}

cases::proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(64),
        ..ProptestConfig::default()
    })]

    /// Whatever the case: refused with a clash exactly when something is at a new path and no
    /// choice says what to do. Else, once it's over, nothing is staged, and each file is in at most
    /// one destination with its bytes, in exactly one but for what the person deleted of it: in
    /// the new one if it moved, else in the old. What the person deleted stays deleted: a copy of
    /// it gone back is in the Trash, never in either destination. The person's file at a new path
    /// is kept (Use existing, or a move that didn't happen) or in the Trash (Replace), and the
    /// torrent's own copy of one kept is in the Trash. What appears in the new destination before
    /// the end blocks the end, which always goes back, and is never overwritten, nor anything
    /// reached through a link; a staged file deleted by hand fails the stage. A crash in the end,
    /// run again, ends as without.
    #[test]
    fn a_move_ends_in_exactly_one_destination(c in case()) {
        let dir = tempfile::tempdir().unwrap();
        let (from, to, elsewhere, trash_dir) =
            (dir.path().join("from"), dir.path().join("to"), dir.path().join("elsewhere"), dir.path().join("trash"));
        let to = if c.same { from.clone() } else { to };
        let name = c.name.then_some("u");
        let trash = trash::into(trash_dir.clone(), Arc::default(), Arc::default());
        for d in [&to, &elsewhere] {
            std::fs::create_dir_all(d).unwrap();
        }
        // Its path in the new destination: under its new name, if it's given one.
        let new_path = |n: usize| if c.name { named(&files()[n].1, "u") } else { files()[n].1.clone() };
        for (n, path) in files() {
            std::fs::create_dir_all(from.join(&path).parent().unwrap()).unwrap();
            std::fs::write(from.join(path), bytes(n)).unwrap();
        }
        let path = |n: usize| files()[n].1.clone();
        if let Some(n) = c.theirs {
            std::fs::create_dir_all(to.join(new_path(n)).parent().unwrap()).unwrap();
            std::fs::write(to.join(new_path(n)), b"theirs").unwrap();
        }
        let answer = c.clash.map(|choice| answered(&to, name, choice));
        let planned = plan(&from, &to, name, "h", &files(), &BTreeSet::new(), answer.as_ref(), c.renames);
        let mut plan = match (planned, c.theirs, c.clash) {
            (Err(Refused::Clash(taken)), Some(n), None) => {
                prop_assert_eq!(Found::paths(&taken), vec![AbsolutePath::new(to.join(new_path(n))).unwrap()]);
                return Ok(());
            }
            (Ok(plan), _, Some(_)) | (Ok(plan), None, None) => plan,
            (other, ..) => panic!("{other:?} for {c:?}"),
        };
        let kept = |n: usize| c.theirs == Some(n) && c.clash == Some(Clash::UseExisting);
        // What the person destroyed of each file: none of its bytes are left anywhere.
        let destroyed = std::cell::RefCell::new([false; 3]);
        let alive = |n: usize| holds(&from.join(path(n)), &bytes(n)) || holds(&plan.staging.join(new_path(n)), &bytes(n));
        if let Some(n) = c.gone {
            std::fs::remove_file(from.join(path(n))).unwrap();
            destroyed.borrow_mut()[n] = true;
        }
        let stop = AtomicBool::new(false);
        let chunks = std::cell::Cell::new(0);
        let deleted_staged = std::cell::Cell::new(false);
        let source_gone = std::cell::Cell::new(false);
        let between = || {
            chunks.set(chunks.get() + 1);
            if c.stop_after == Some(chunks.get()) {
                stop.store(true, Ordering::SeqCst);
            }
            match c.during {
                Some((k, During::DeleteStaged(n))) if k == chunks.get() && holds(&plan.staging.join(new_path(n)), &bytes(n)) => {
                    std::fs::remove_file(plan.staging.join(new_path(n))).unwrap();
                    deleted_staged.set(true);
                    destroyed.borrow_mut()[n] |= !alive(n);
                }
                Some((k, During::SourceGone)) if k == chunks.get() => {
                    std::fs::remove_dir_all(from.join("t")).unwrap();
                    source_gone.set(true);
                    // A copy under way goes on from the file it has open.
                    for n in 0..3 {
                        destroyed.borrow_mut()[n] |= !alive(n) && !holds_partly(&plan.staging.join(new_path(n)));
                    }
                }
                _ => {}
            }
            true
        };
        let staged = stage(&plan, |_, _| {}, &stop, &between);
        let destroyed = destroyed.into_inner();
        let stopped = stop.load(Ordering::SeqCst);
        // A file it moves gone before its turn isn't staged, and the move goes on without it (rule 7:
        // missing at the new place).
        let gone_moving = c.gone.filter(|n| !kept(*n));
        if let Some(n) = gone_moving
            && !stopped
            && c.during.is_none()
        {
            prop_assert!(matches!(&staged, Ok(found) if found.iter().all(|(i, ..)| *i != n)), "a source gone: {staged:?}");
        } else if deleted_staged.get() && !stopped && !source_gone.get() {
            prop_assert!(matches!(staged, Err(Stop::Failed(NotMoved::CopyGone { .. }))), "a staged file deleted: {staged:?}");
        }
        // How it ends: moved, or back where it was, always, whatever the person deleted meanwhile.
        let mut blocks = false;
        // What appeared, if it did: only once everything's staged.
        let mut appeared = None;
        let mut old_taken = None;
        let crashed = std::cell::Cell::new(false);
        let back = |plan: &Plan| -> Result<bool, TestCaseError> {
            let restored = restore(plan, &trash, &Progress::default());
            prop_assert_eq!(restored.unwrap().warnings, Vec::<String>::new());
            Ok(false)
        };
        let moved = match staged {
            Ok(found) if !stopped => {
                plan.staged_as(&found);
                appeared = c.appears;
                if let Some(n) = c.old_taken
                    && meta(&from.join(path(n))).is_none()
                {
                    std::fs::create_dir_all(from.join(path(n)).parent().unwrap()).unwrap();
                    std::fs::write(from.join(path(n)), b"mine").unwrap();
                    old_taken = Some(n);
                }
                // Replace sends what it found at a new path to the Trash even when nothing lands there.
                let clears = |n: usize| c.theirs == Some(n) && c.clash == Some(Clash::Replace);
                match c.appears {
                    Some(Appears::File(n)) => {
                        let at = to.join(new_path(n));
                        let _ = std::fs::remove_file(&at);
                        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                        std::fs::write(&at, b"appeared").unwrap();
                        blocks = plan.items[n].staged.is_some() || plan.items[n].kept || clears(n);
                    }
                    Some(Appears::Link) if meta(to.join(new_path(1)).parent().unwrap()).is_none() => {
                        let sub = to.join(new_path(1)).parent().unwrap().to_owned();
                        std::fs::create_dir_all(sub.parent().unwrap()).unwrap();
                        crate::platform::symlink(&elsewhere, sub).unwrap();
                        blocks = plan.items[1].staged.is_some() || clears(1);
                    }
                    Some(Appears::Link) | None => {}
                }
                let landed = std::cell::Cell::new(0);
                let crash = |_: &Path| {
                    landed.set(landed.get() + 1);
                    crashed.set(crashed.get() || c.crash_after == Some(landed.get()));
                    c.crash_after != Some(landed.get())
                };
                let mut ended = finish(&plan, &trash, &crash);
                if ended == Err(NotMoved::Interrupted) {
                    ended = finish(&plan, &trash, &|_| true);
                }
                match ended {
                    Ok(warnings) => {
                        prop_assert!(!blocks, "what appeared didn't block it");
                        prop_assert_eq!(warnings, Vec::<String>::new());
                        true
                    }
                    Err(why) => {
                        prop_assert!(blocks, "blocked for nothing: {why:?}");
                        prop_assert!(matches!(why, NotMoved::Taken { .. } | NotMoved::NotAFolder { .. }), "{why:?}");
                        back(&plan)?
                    }
                }
            }
            _ => back(&plan)?,
        };
        prop_assert!(!plan.staging.exists(), "something's left staged");
        prop_assert!(all_bytes(&elsewhere).is_empty(), "something went through the link");
        let trashed = all_bytes(&trash_dir);
        for (n, p) in files() {
            let (old, new) = (holds(&from.join(&p), &bytes(n)), holds(&to.join(new_path(n)), &bytes(n)));
            prop_assert!(!(old && new), "{p:?} in both destinations");
            // Gone back with its original deleted by hand: deleted it stays, its copy (or what was
            // copied of it) in the Trash.
            let copy_trashed = !moved && source_gone.get() && !c.renames && !destroyed[n] && !kept(n);
            // Its old path the person's now: never overwritten. Gone back, the torrent's own file
            // can't take it again, and goes to the Trash.
            if old_taken == Some(n) {
                prop_assert!(holds(&from.join(&p), b"mine"), "{:?}: the person's file at its old path, overwritten", p);
            }
            match (kept(n) && moved, destroyed[n]) {
                (false, false) if old_taken == Some(n) && !moved && plan.items[n].staged.is_some() => {
                    prop_assert!(!new && trashed.contains(&bytes(n)), "{:?}: its own file, in the Trash", p)
                }
                // Its own copy went to the Trash: the person's is the torrent's now.
                (true, _) => prop_assert!(!old && (trashed.contains(&bytes(n)) || c.gone == Some(n) || source_gone.get()), "{p:?}: its own copy"),
                (false, true) => prop_assert!(!old && !new, "{:?}, deleted by hand, stays deleted", p),
                (false, false) if copy_trashed => {
                    prop_assert!(!old && !new && trashed.iter().any(|b| bytes(n).starts_with(b)), "{:?}: its copy, in the Trash", p)
                }
                (false, false) => prop_assert!(if moved { new } else { old }, "{:?} isn't where it should be (moved {})", p, moved),
            }
        }
        if let Some(n) = c.theirs {
            let at = to.join(new_path(n));
            let replaced = moved && c.clash == Some(Clash::Replace);
            let over = appeared == Some(Appears::File(n));
            match (replaced, over) {
                (_, true) => {}
                (true, false) => prop_assert!(trashed.iter().any(|b| b == b"theirs") && !holds(&at, b"theirs"), "theirs, replaced"),
                // What a run before a crash sent to the Trash for Replace stays there, if the end is
                // then blocked: where it went is that run's.
                (false, false) if crashed.get() && c.clash == Some(Clash::Replace) => {
                    prop_assert!(holds(&at, b"theirs") || trashed.iter().any(|b| b == b"theirs"), "theirs, lost")
                }
                (false, false) => prop_assert!(holds(&at, b"theirs"), "theirs, kept"),
            }
        }
        if let Some(Appears::File(n)) = appeared {
            prop_assert!(holds(&to.join(new_path(n)), b"appeared"), "what appeared is overwritten");
        }
    }
}

/// Whether something of a copy is at `path`: the start of a copy under way.
fn holds_partly(path: &Path) -> bool {
    meta(path).is_some_and(|m| m.file_type().is_file())
}

#[test]
fn nothing_moves_through_a_link_on_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to, elsewhere) = (dir.path().join("from"), dir.path().join("to"), dir.path().join("elsewhere"));
    for d in [&from, &to, &elsewhere] {
        std::fs::create_dir_all(d).unwrap();
    }
    crate::platform::symlink(&elsewhere, to.join("t")).unwrap();
    assert_eq!(plan(&from, &to, None, "h", &files(), &BTreeSet::new(), None, true), Err(Refused::NotAFolder(to.join("t"))));
}

/// A link to the person's folder put in place of the torrent's own once its files have landed, its folders not flushed yet:
/// nothing is written or removed through it, and the torrent's files stay whole where its folder went (#1868).
#[test]
fn a_link_put_over_the_folder_just_landed_is_never_written_through() {
    for (renames, alike) in [(false, false), (false, true), (true, false), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, _) = set_up(dir.path(), None, None, renames);
        let (own, aside, mine) = (plan.to.join("t"), dir.path().join("aside"), dir.path().join("mine"));
        std::fs::create_dir_all(mine.join("sub")).unwrap();
        let theirs: &[&str] = if alike { &["a.bin", "sub/b.bin", "c.bin"] } else { &["notes.txt"] };
        theirs.iter().for_each(|name| std::fs::write(mine.join(name), b"mine").unwrap());
        staged(&mut plan);
        let _ = finish(&plan, &trash, &|landed| {
            if landed.ends_with("t/c.bin") {
                std::fs::rename(&own, &aside).unwrap();
                crate::platform::symlink(&mine, &own).unwrap();
            }
            true
        });
        let what = format!("renames {renames}, files of the same names there {alike}");
        assert!(std::fs::symlink_metadata(&own).unwrap().is_symlink(), "{what}: the link stays");
        assert_eq!(all_bytes(&mine), vec![b"mine".to_vec(); theirs.len()], "{what}: the person's files, and nothing else");
        for (n, path) in files() {
            assert!(holds(&aside.join(path.strip_prefix("t").unwrap()), &bytes(n)), "{what}: {path:?} is whole");
        }
    }
}

/// The same folder, however it's spelled: through a link, with `..`, in another case (the temp
/// dir's drive ignores case, as macOS's does by default); and inside the torrent's own folder so too.
#[test]
fn a_folder_is_told_by_what_it_is_not_by_its_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("t/sub")).unwrap();
    std::fs::create_dir_all(dir.path().join("x")).unwrap();
    crate::platform::symlink(&downloads, dir.path().join("alias")).unwrap();
    let ignores_case = dir.path().join("DOWNLOADS").exists();
    let mut spellings = vec![dir.path().join("alias"), dir.path().join("x/../downloads"), downloads.clone()];
    if ignores_case {
        spellings.push(dir.path().join("DOWNLOADS"));
    }
    for to in &spellings {
        assert!(same_folder(to, &downloads), "{} is the same folder", to.display());
        assert!(!inside(to, &downloads.join("t")), "{} isn't inside the torrent's", to.display());
        assert!(inside(&to.join("t/sub"), &downloads.join("t")), "{} is inside the torrent's", to.join("t/sub").display());
        assert!(inside(&to.join("t"), &downloads.join("t")), "{} is the torrent's own", to.join("t").display());
    }
    assert!(!same_folder(&dir.path().join("x"), &downloads));
}

/// The three files of [`files`] in `from`, `to` made: the plan of their move, with `theirs` at
/// file 0's new path if given, and the Trash of the test's own.
fn set_up(dir: &Path, clash: Option<Clash>, theirs: Option<&[u8]>, renames: bool) -> (Plan, Trash, PathBuf) {
    let (from, to, trash_dir) = (dir.join("from"), dir.join("to"), dir.join("trash"));
    std::fs::create_dir_all(&to).unwrap();
    for (n, path) in files() {
        std::fs::create_dir_all(from.join(&path).parent().unwrap()).unwrap();
        std::fs::write(from.join(path), bytes(n)).unwrap();
    }
    if let Some(theirs) = theirs {
        std::fs::create_dir_all(to.join("t")).unwrap();
        std::fs::write(to.join("t/a.bin"), theirs).unwrap();
    }
    let answer = clash.map(|choice| answered(&to, None, choice));
    let plan = plan(&from, &to, None, "h", &files(), &BTreeSet::new(), answer.as_ref(), renames).unwrap();
    (plan, trash::into(trash_dir.clone(), Arc::default(), Arc::default()), trash_dir)
}

/// [`set_up`], with a file of the person's at the new path of each of `theirs`.
fn set_up_with(dir: &Path, clash: Clash, theirs: &[usize], renames: bool) -> (Plan, Trash, PathBuf) {
    let (Plan { from, to, .. }, trash, trash_dir) = set_up(dir, None, None, renames);
    std::fs::create_dir_all(to.join("t/sub")).unwrap();
    theirs.iter().for_each(|&n| std::fs::write(to.join(&files()[n].1), b"theirs").unwrap());
    let answer = answered(&to, None, clash);
    (plan(&from, &to, None, "h", &files(), &BTreeSet::new(), Some(&answer), renames).unwrap(), trash, trash_dir)
}

/// What the actor does once every file is staged: lands them, then (that written ahead) removes
/// the old.
fn finish(plan: &Plan, trash: &Trash, between: &dyn Fn(&Path) -> bool) -> Result<Vec<String>, NotMoved> {
    land(plan, trash, &Progress::default(), between)?;
    Ok(remove_old(plan, trash, &Progress::default()).expect("its drives there"))
}

/// [`super::remove_old`], the folders its files were in being those the move leaves.
fn remove_old(plan: &Plan, trash: &Trash, progress: &Progress) -> Option<Vec<String>> {
    let paths: Vec<PathBuf> = plan.items.iter().map(|item| plan.old(item)).collect();
    let own = plan.from.join(plan.items[0].path.components().next().unwrap());
    super::remove_old(plan, &trash::Folders::new(&plan.from, &own, &paths), trash, progress)
}

fn staged(plan: &mut Plan) {
    let staged = stage(plan, |_, _| {}, &AtomicBool::new(false), &|| true).unwrap();
    plan.staged_as(&staged);
}

/// A copy whose new name can't be flushed to its drive sends the move back: its original is all that a power cut leaves.
#[cfg(windows)]
#[test]
fn a_copy_whose_name_cant_be_flushed_sends_the_move_back() {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
    staged(&mut plan);
    let held = std::cell::RefCell::new(Vec::new());
    // As a program that lets no other write the file, though rename it.
    let hold = |new: &Path| {
        held.borrow_mut().push(std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(new).unwrap());
        true
    };
    assert!(matches!(land(&plan, &trash, &Progress::default(), &hold), Err(NotMoved::Failed { .. })));
    for (n, path) in files() {
        assert!(holds(&plan.from.join(&path), &bytes(n)) && !plan.to.join(&path).exists(), "{}", path.display());
    }
    assert!(all_bytes(&trash_dir).is_empty());
}
/// The user's rule on #264: a file of the person's put at a new path sends the move back, even with
/// an original deleted by hand meanwhile. The person's file stays as it is. Copied, the copy of the
/// file they deleted goes to the Trash, and it stays deleted; renamed (the torrent's folder deleted
/// by hand, every file of it staged already), each goes back to its path, its folders made again.
#[test]
fn a_file_of_the_persons_at_a_new_path_sends_the_move_back_even_with_an_original_deleted_by_hand() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, renames);
        let (from, to) = (plan.from.clone(), plan.to.clone());
        staged(&mut plan);
        match renames {
            false => std::fs::remove_file(from.join("t/c.bin")).unwrap(),
            true => std::fs::remove_dir_all(from.join("t")).unwrap(),
        }
        std::fs::create_dir_all(to.join("t")).unwrap();
        std::fs::write(to.join("t/a.bin"), b"mine").unwrap();
        let blocked = finish(&plan, &trash, &|_| true);
        assert!(matches!(blocked, Err(NotMoved::Taken { .. })), "renames {renames}: {blocked:?}");
        assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()), "renames {renames}");

        assert_eq!(std::fs::read(to.join("t/a.bin")).unwrap(), b"mine", "renames {renames}: the person's file, untouched");
        for (n, path) in files() {
            let deleted = !renames && n == 2;
            assert_eq!(holds(&from.join(&path), &bytes(n)), !deleted, "renames {renames}: {path:?} back, unless deleted by hand");
        }
        let trashed = all_bytes(&trash_dir);
        assert_eq!(trashed, if renames { Vec::new() } else { vec![bytes(2)] }, "renames {renames}: the copy of the one deleted");
        assert!(!plan.staging.exists(), "renames {renames}: nothing staged");
    }
}

/// Replace sends to the Trash only the file the plan found at the path, which the person chose to
/// replace. One swapped in for it meanwhile (another file at that path) blocks the move and stays.
#[test]
fn replace_sends_only_the_file_it_was_chosen_for_to_the_trash() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), Some(Clash::Replace), Some(b"theirs"), renames);
        staged(&mut plan);
        let at = plan.to.join("t/a.bin");
        std::fs::write(plan.to.join("t/swapped"), b"swapped").unwrap();
        std::fs::rename(plan.to.join("t/swapped"), &at).unwrap();
        let blocked = finish(&plan, &trash, &|_| true);
        assert!(matches!(blocked, Err(NotMoved::Taken { .. })), "renames {renames}: {blocked:?}");
        assert_eq!(std::fs::read(&at).unwrap(), b"swapped", "renames {renames}: the file swapped in stays");
        assert!(all_bytes(&trash_dir).is_empty(), "renames {renames}: nothing in the Trash");
    }
}

/// Gone back, a copy whose original was deleted by hand goes to the Trash: deleted it stays. One
/// renamed whose old path holds something new (the person's) can't take it again: it goes to the
/// Trash too, and the torrent's pieces there aren't its own any more.
#[test]
fn what_cant_go_back_to_its_old_path_goes_to_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
    staged(&mut plan);
    std::fs::remove_file(plan.from.join("t/c.bin")).unwrap();
    assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()));
    assert_eq!(all_bytes(&trash_dir), [bytes(2)], "the copy, in the Trash");
    assert!(!plan.from.join("t/c.bin").exists(), "deleted it stays");

    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, true);
    staged(&mut plan);
    std::fs::write(plan.from.join("t/a.bin"), b"mine").unwrap();
    assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()));
    assert_eq!(std::fs::read(plan.from.join("t/a.bin")).unwrap(), b"mine", "the person's, untouched");
    assert_eq!(all_bytes(&trash_dir), [bytes(0)], "the torrent's, in the Trash");
    assert!(holds(&plan.from.join("t/c.bin"), &bytes(2)), "the rest, back");
}

/// Once every file has landed (and the record says so), the move never goes back: a start after a
/// crash removes the old, before any of it went or with some gone (should-fix 1a of #264's seventh
/// review), even with something at a new path by then (the person's, put there while Phantom was
/// down): the old files go all the same, and the person's stays.
#[test]
fn once_every_file_has_landed_a_crash_finishes_the_move_whatever_is_at_a_new_path() {
    for (renames, removed_first) in [(false, false), (false, true), (true, false), (true, true)] {
        let at = format!("renames {renames}, removed first {removed_first}");
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, _) = set_up(dir.path(), None, None, renames);
        staged(&mut plan);
        land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
        if removed_first {
            assert_eq!(remove_old(&plan, &trash, &Progress::default()), Some(Vec::<String>::new()), "{at}");
        }
        std::fs::remove_file(plan.to.join("t/a.bin")).unwrap();
        std::fs::write(plan.to.join("t/a.bin"), b"mine").unwrap();
        assert_eq!(remove_old(&plan, &trash, &Progress::default()), Some(Vec::<String>::new()), "{at}");
        assert_eq!(std::fs::read(plan.to.join("t/a.bin")).unwrap(), b"mine", "{at}: the person's, untouched");
        for (n, path) in files() {
            assert!(n == 0 || holds(&plan.to.join(&path), &bytes(n)), "{at}: {path:?} moved");
            assert!(!plan.from.join(&path).exists(), "{at}: {path:?} not left behind");
        }
        assert!(!plan.staging.exists(), "{at}: nothing staged");
    }
}

/// Should-fix 1b of #264's seventh review: a landing that can't be written ahead is taken back
/// before any original goes. Every file is staged again, what Replace sent to the Trash is back at
/// its path, and the move then goes back, every original where it was.
#[test]
fn a_landing_taken_back_leaves_every_original_and_what_replace_was_chosen_for() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), Some(Clash::Replace), Some(b"theirs"), renames);
        staged(&mut plan);
        let landed = land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
        assert!(holds(&plan.to.join("t/a.bin"), &bytes(0)), "renames {renames}: landed");
        unland(&plan, &trash, &Progress::default(), &landed);
        assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()), "renames {renames}");
        for (n, path) in files() {
            assert!(holds(&plan.from.join(&path), &bytes(n)), "renames {renames}: {path:?} back where it was");
        }
        assert_eq!(std::fs::read(plan.to.join("t/a.bin")).unwrap(), b"theirs", "renames {renames}: theirs, back");
        assert_eq!(all_bytes(&plan.to), [b"theirs".to_vec()], "renames {renames}: nothing else in the new destination");
        assert!(all_bytes(&trash_dir).is_empty(), "renames {renames}: nothing in the Trash");
    }
}

/// #1461: macOS's `rmdir` erases the `._*` files of a folder with nothing else in it. One the person put in a folder
/// the move made stays as it goes back.
#[test]
fn a_move_going_back_keeps_a_persons_appledouble_file_in_a_folder_it_made() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, _) = set_up(dir.path(), None, None, renames);
        staged(&mut plan);
        let landed = land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
        let theirs = plan.to.join("t/sub/._theirs");
        std::fs::write(&theirs, b"mine").unwrap();
        unland(&plan, &trash, &Progress::default(), &landed);
        assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()), "renames {renames}");
        assert_eq!(std::fs::read(&theirs).ok().as_deref(), Some(&b"mine"[..]), "renames {renames}: the person's, kept");
        for (n, path) in files() {
            assert!(holds(&plan.from.join(&path), &bytes(n)), "renames {renames}: {path:?} back where it was");
        }
    }
}

/// A nit of #264's seventh review: a file the person put in place of an original before its turn
/// to stage (another file at its path, not the one the plan found) isn't staged, and fails the move
/// (ADR 0014: a surprise takes it back). Renamed into staging, a move going back would send the
/// person's file to the Trash, as a copy whose original is gone.
#[test]
fn a_file_put_in_place_of_an_original_before_its_turn_is_left_where_it_is() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (plan, trash, trash_dir) = set_up(dir.path(), None, None, renames);
        let old = plan.from.join("t/c.bin");
        // As long as the original: only what it is tells it apart.
        let mine = vec![9; bytes(2).len()];
        std::fs::write(plan.from.join("t/mine"), &mine).unwrap();
        std::fs::rename(plan.from.join("t/mine"), &old).unwrap();
        let staged = stage(&plan, |_, _| {}, &AtomicBool::new(false), &|| true);
        // The person's now (rule 7): not carried, and nothing rolls back.
        let staged = staged.unwrap_or_else(|e| panic!("renames {renames}: {e:?}"));
        assert!(staged.iter().all(|(i, ..)| plan.items.iter().find(|it| it.index == *i).is_some_and(|it| plan.from.join(&it.path) != old)));
        assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()), "renames {renames}");
        assert_eq!(std::fs::read(&old).unwrap(), mine, "renames {renames}: the person's, where they put it");
        assert!(all_bytes(&trash_dir).is_empty(), "renames {renames}: nothing in the Trash");
    }
}

/// Use existing, and the person's file is gone by the end: the torrent's own copy takes the free
/// path, rather than going to the Trash.
#[test]
fn use_existing_with_the_persons_file_gone_by_the_end_keeps_the_torrents_own_copy() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), Some(Clash::UseExisting), Some(b"theirs"), renames);
        staged(&mut plan);
        std::fs::remove_file(plan.to.join("t/a.bin")).unwrap();
        assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()), "renames {renames}");
        assert_eq!(std::fs::read(plan.to.join("t/a.bin")).unwrap(), bytes(0), "renames {renames}: its own copy, moved");
        assert!(all_bytes(&trash_dir).is_empty(), "renames {renames}: nothing in the Trash");
        assert!(!plan.from.join("t").exists(), "renames {renames}: nothing left behind");
    }
}

/// Use existing, the person's file gone by the end, and the torrent's own copy can't take the free
/// path (here: its folder there made read-only as the last file lands): the copy stays in the old
/// destination, told as a warning; what's at the new path then is the size check's (ADR 0014).
#[test]
#[cfg_attr(windows, ignore = "a folder that may not be written can't be flushed on Windows: the move goes back")]
fn use_existing_whose_own_copy_cant_take_the_free_path_leaves_it_where_it_was() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, _) = set_up(dir.path(), Some(Clash::UseExisting), Some(b"theirs"), renames);
        staged(&mut plan);
        let folder = plan.to.join("t");
        let last = plan.arrival(&plan.items[2]);
        let locked = |at: &Path| {
            if at == last {
                std::fs::remove_file(folder.join("a.bin")).unwrap();
                crate::platform::set_mode(&folder, 0o555).unwrap();
            }
            true
        };
        let warnings = finish(&plan, &trash, &locked);
        crate::platform::set_mode(&folder, 0o755).unwrap();
        assert!(warnings.as_ref().is_ok_and(|w| w.len() == 1), "renames {renames}: {warnings:?}");
        assert_eq!(std::fs::read(plan.from.join("t/a.bin")).unwrap(), bytes(0), "renames {renames}: its own copy, where it was");
    }
}

/// A clash's answer holds for the files it was given, as they were (#270): a file put at another
/// of the torrent's paths since, another file swapped in at the path, or the file written since,
/// refuses the plan, whatever the choice, naming that path; one of them gone since is no clash.
#[test]
fn an_answer_holds_only_for_the_files_it_was_given_as_they_were() {
    type Change = (&'static str, fn(&Path));
    let changes: [Change; 4] = [
        ("a new file at another path", |to| std::fs::write(to.join("t/c.bin"), b"new").unwrap()),
        ("another file swapped in", |to| {
            std::fs::write(to.join("t/swapped"), b"theirs").unwrap();
            std::fs::rename(to.join("t/swapped"), to.join("t/a.bin")).unwrap();
        }),
        ("the file written", |to| std::fs::write(to.join("t/a.bin"), b"theirs, longer").unwrap()),
        ("the file gone", |to| std::fs::remove_file(to.join("t/a.bin")).unwrap()),
    ];
    for choice in [Clash::Replace, Clash::UseExisting] {
        for (change, make) in changes {
            let dir = tempfile::tempdir().unwrap();
            let (from, to) = (dir.path().join("from"), dir.path().join("to"));
            for (n, path) in files() {
                std::fs::create_dir_all(from.join(&path).parent().unwrap()).unwrap();
                std::fs::write(from.join(path), bytes(n)).unwrap();
            }
            std::fs::create_dir_all(to.join("t")).unwrap();
            std::fs::write(to.join("t/a.bin"), b"theirs").unwrap();
            let answer = answered(&to, None, choice);
            assert!(plan(&from, &to, None, "h", &files(), &BTreeSet::new(), Some(&answer), true).is_ok(), "{choice:?}: as asked, it moves");
            make(&to);
            let planned = plan(&from, &to, None, "h", &files(), &BTreeSet::new(), Some(&answer), true);
            match change {
                "the file gone" => assert!(planned.is_ok_and(|p| p.adopted().is_empty()), "{choice:?}, {change}"),
                "a new file at another path" => assert_eq!(planned, Err(Refused::Changed(to.join("t/c.bin"))), "{choice:?}, {change}"),
                _ => assert_eq!(planned, Err(Refused::Changed(to.join("t/a.bin"))), "{choice:?}, {change}"),
            }
        }
    }
}

/// Replace onto a hard link of the torrent's own file, on the same drive: renamed, the staged file
/// is the one at the path already. Its staged name goes, so nothing is left staged.
#[test]
fn replace_onto_a_hard_link_of_its_own_file_leaves_nothing_staged() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    for (n, path) in files() {
        std::fs::create_dir_all(from.join(&path).parent().unwrap()).unwrap();
        std::fs::write(from.join(path), bytes(n)).unwrap();
    }
    std::fs::create_dir_all(to.join("t")).unwrap();
    std::fs::hard_link(from.join("t/a.bin"), to.join("t/a.bin")).unwrap();
    let trash = trash::into(dir.path().join("trash"), Arc::default(), Arc::default());
    let mut plan = plan(&from, &to, None, "h", &files(), &BTreeSet::new(), Some(&answered(&to, None, Clash::Replace)), true).unwrap();
    staged(&mut plan);
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert!(!plan.staging.exists(), "nothing staged");
    for (n, path) in files() {
        assert!(holds(&to.join(&path), &bytes(n)), "{path:?} moved");
    }
    assert!(!from.join("t").exists(), "nothing left behind");
}

/// Something at a file's new path as the move ends that isn't what the plan found there, nor what
/// Replace was chosen for: the files that had taken their places go back into staging, and the
/// move is restored, the person's file untouched.
#[test]
fn a_file_put_at_a_new_path_during_the_copy_blocks_the_end_and_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    let trash = trash::into(dir.path().join("trash"), Arc::default(), Arc::default());
    std::fs::create_dir_all(&to).unwrap();
    for (n, path) in files() {
        std::fs::create_dir_all(from.join(&path).parent().unwrap()).unwrap();
        std::fs::write(from.join(path), bytes(n)).unwrap();
    }
    let mut plan = plan(&from, &to, None, "h", &files(), &BTreeSet::new(), None, false).unwrap();
    let staged = stage(&plan, |_, _| {}, &AtomicBool::new(false), &|| true).unwrap();
    plan.staged_as(&staged);
    std::fs::create_dir_all(to.join("t/sub")).unwrap();
    std::fs::write(to.join("t/sub/b.bin"), b"mine").unwrap();
    let blocked = finish(&plan, &trash, &|_| true);
    assert!(matches!(blocked, Err(NotMoved::Taken { .. })), "{blocked:?}");
    assert_eq!(std::fs::read(to.join("t/sub/b.bin")).unwrap(), b"mine");
    assert!(!to.join("t/a.bin").exists(), "what had taken its place went back");
    plan.staged_as(&[]);
    assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()));
    for (n, path) in files() {
        assert_eq!(std::fs::read(from.join(path)).unwrap(), bytes(n));
    }
}

/// The blocking steps of a move (landing, taking the landing back, removing the old, putting the
/// move back) count each file they go through as progress, so a stop waiting on one isn't taken for
/// one held by a call that never returns ([`crate::run::watch_stop`]).
#[test]
fn each_file_a_moves_blocking_steps_go_through_counts_as_progress() {
    for renames in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, _) = set_up(dir.path(), None, None, renames);
        staged(&mut plan);
        let n = plan.items.len() as u64;
        let progress = Progress::default();
        let step = |what: &str, before: u64| assert!(progress.so_far() - before >= n, "renames {renames}: {what} counts each of {n} files");
        let landed = land(&plan, &trash, &progress, &|_| true).unwrap();
        step("land", 0);
        let before = progress.so_far();
        unland(&plan, &trash, &progress, &landed);
        step("unland", before);
        let before = progress.so_far();
        restore(&plan, &trash, &progress);
        step("restore", before);
        staged(&mut plan);
        land(&plan, &trash, &progress, &|_| true).unwrap();
        let before = progress.so_far();
        remove_old(&plan, &trash, &progress);
        step("remove_old", before);
    }
}

pub(crate) use crate::platform::NO_EXCLUSIVE_RENAME;

/// Staged, [`set_up`]'s files on a drive with no exclusive rename.
fn staged_on_exfat(dir: &Path, theirs: Option<&[u8]>) -> (Plan, Trash) {
    let (mut plan, trash, _) = set_up(dir, None, theirs, false);
    staged(&mut plan);
    NO_EXCLUSIVE_RENAME.store(true, Ordering::SeqCst);
    (plan, trash)
}

/// #904: a drive with no exclusive rename (exFAT) takes each file by a copy made with `O_EXCL`;
/// the staged names stay until the landing is written ahead, then go with the notes.
#[test]
fn a_drive_with_no_exclusive_rename_lands_by_copy_and_ends_in_one_destination() {
    NO_EXCLUSIVE_RENAME.store(true, Ordering::SeqCst);
    assert!(excl_unsupported(&rename_excl(Path::new("p"), Path::new("q")).unwrap_err()), "the fake answers as this system does");
    NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
    assert!(!excl_unsupported(&fs::failed(Why::OtherDrive)));
    assert!(!excl_unsupported(&fs::failed(Why::Taken)));

    let dir = tempfile::tempdir().unwrap();
    let (plan, trash) = staged_on_exfat(dir.path(), None);
    let landed = land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
    NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
    assert_eq!(landed.items.len(), 3);
    assert_eq!(copied_by_landing(&plan).len(), 3, "each copy told, for the notes to follow it");
    for (n, path) in files() {
        assert!(holds(&plan.to.join(&path), &bytes(n)), "{path:?} copied");
        assert!(holds(&plan.staged(plan.items.iter().find(|i| i.index == n).unwrap()), &bytes(n)), "{path:?} still staged");
    }
    assert_eq!(remove_old(&plan, &trash, &Progress::default()), Some(Vec::<String>::new()));
    assert!(!plan.staging.exists(), "nothing staged, no note left");
    assert!(copied_by_landing(&plan).is_empty());
    assert!(!plan.from.join("t").exists(), "nothing left behind");
    for (n, path) in files() {
        assert!(holds(&plan.to.join(&path), &bytes(n)));
    }
}

/// #904, rule 7/8: a file at a new path (there when the copy starts) is never written over.
#[test]
fn a_landing_by_copy_never_overwrites_what_is_at_the_new_path() {
    let dir = tempfile::tempdir().unwrap();
    let (plan, trash) = staged_on_exfat(dir.path(), None);
    std::fs::create_dir_all(plan.to.join("t")).unwrap();
    std::fs::write(plan.to.join("t/a.bin"), b"mine").unwrap();
    let item = plan.items.iter().find(|i| i.index == 0).unwrap();
    let e = land_by_copy(&plan, item, &plan.staged(item), &plan.arrival(item), &trash).unwrap_err();
    NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
    assert_eq!(fs::why(&e), Some(Why::Taken));
    assert!(matches!(not_moved(&e, &plan.to, &plan.arrival(item)), NotMoved::Taken { .. }));
    assert_eq!(std::fs::read(plan.to.join("t/a.bin")).unwrap(), b"mine");
    assert!(!landing_note(&plan, item).exists(), "nothing of Phantom's was made, so nothing is noted");
    assert!(holds(&plan.staged(item), &bytes(0)));
    drop(trash);
}

/// #904: the file Phantom made at a new path is known as its own after a crash mid-copy (by the
/// note it wrote before the first byte): the run again, a take-back and a restore remove it, the
/// staged file whole; what another put at that path isn't removed.
#[test]
fn a_copy_a_crash_cut_short_is_removed_as_phantoms_own_and_a_persons_file_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let (plan, trash) = staged_on_exfat(dir.path(), None);
    NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
    let item = plan.items.iter().find(|i| i.index == 0).unwrap();
    let (at, new, note) = (plan.staged(item), plan.arrival(item), landing_note(&plan, item));
    make_folders(&plan.to, item.at_new(), &mut Vec::new()).unwrap();

    // Cut short mid-copy: the file is made and noted (by inode), a few bytes in.
    let cut_short = |part: &[u8]| {
        std::fs::write(&new, part).unwrap();
        let m = ino(&new).unwrap();
        std::fs::write(&note, serde_json::to_vec(&m).unwrap()).unwrap();
    };
    cut_short(&bytes(0)[..5]);
    // A start lands it again: the partial is gone, the copy whole.
    NO_EXCLUSIVE_RENAME.store(true, Ordering::SeqCst);
    land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
    NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
    assert!(holds(&new, &bytes(0)), "the partial went, the copy is whole");
    drop_landing(&plan, item, &trash, true);

    // Noted before the file was made: an empty file there is Phantom's; one with bytes isn't.
    std::fs::write(&note, "").unwrap();
    std::fs::write(&new, b"").unwrap();
    drop_landing(&plan, item, &trash, true);
    assert!(!new.exists() && !note.exists());
    std::fs::write(&note, "").unwrap();
    std::fs::write(&new, b"theirs").unwrap();
    drop_landing(&plan, item, &trash, true);
    assert_eq!(std::fs::read(&new).unwrap(), b"theirs");
    // A file another put in its place since is not the noted one.
    std::fs::write(&note, "1:2").unwrap();
    drop_landing(&plan, item, &trash, true);
    assert_eq!(std::fs::read(&new).unwrap(), b"theirs");
    assert!(!note.exists());
    assert!(holds(&at, &bytes(0)), "the staged file is whole");

    // Put back by the restore: the copy goes, and the original is where it was.
    std::fs::remove_file(&new).unwrap();
    cut_short(&bytes(0)[..5]);
    restore(&plan, &trash, &Progress::default());
    assert!(!new.exists() && !note.exists());
    assert!(holds(&plan.old(item), &bytes(0)));
}

/// #1119: a file that isn't the staged one's copy, though the inode noted is its own, may be the person's on
/// exFAT and FAT, which give a deleted file's inode to another: after a crash it stays.
#[test]
fn what_a_crashed_copys_inode_now_names_stays_if_it_isnt_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (plan, trash) = staged_on_exfat(dir.path(), None);
    let item = plan.items.iter().find(|i| i.index == 0).unwrap();
    let (at, new) = (plan.staged(item), plan.arrival(item));
    let cut_short = || {
        make_folders(&plan.to, item.at_new(), &mut Vec::new()).unwrap();
        assert!(matches!(copy_landing(&plan, item, &at, &new, &|| false).unwrap(), Err(Copy::Stopped)));
        std::fs::write(&new, b"mine").unwrap();
        assert!(is_at(&new, serde_json::from_slice(&std::fs::read(landing_note(&plan, item)).unwrap()).ok()));
    };
    cut_short();
    assert!(matches!(land(&plan, &trash, &Progress::default(), &|_| true), Err(NotMoved::Taken { .. })));
    assert_eq!(std::fs::read(&new).unwrap(), b"mine");
    std::fs::remove_file(&new).unwrap();
    cut_short();
    restore(&plan, &trash, &Progress::default());
    assert_eq!(std::fs::read(&new).unwrap(), b"mine");
    assert!(all_bytes(&dir.path().join("trash")).is_empty());
}

/// #904: a landing taken back (a later file blocked it) removes only the copies, every staged file whole.
#[test]
fn a_landing_by_copy_taken_back_removes_the_copies_and_keeps_the_staged_files() {
    let dir = tempfile::tempdir().unwrap();
    let (plan, trash) = staged_on_exfat(dir.path(), None);
    let landed = land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
    NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
    unland(&plan, &trash, &Progress::default(), &landed);
    for item in &plan.items {
        assert!(!plan.arrival(item).exists(), "{:?}", plan.arrival(item));
        assert!(holds(&plan.staged(item), &bytes(item.index)));
    }
}

/// #1119: real exFAT and FAT volumes, where a file's inode changes at its first byte: a landing's copy a
/// crash cut short is still known as Phantom's. The run again lands it, a restore removes it, and a
/// person's file put in its place stays.
#[cfg(target_os = "macos")]
#[test]
fn a_copy_a_crash_cut_short_on_exfat_or_fat_doesnt_block_the_next_try() {
    for fs in ["ExFAT", "MS-DOS FAT32"] {
        let dir = tempfile::tempdir().unwrap();
        let Some(volume) = SmallDisk::of(dir.path(), "64m", fs) else { continue };
        for then in ["land", "restore", "another's"] {
            let (mut plan, trash, _) = set_up(&volume.mount.join(then), None, None, false);
            written_long_ago(&mut plan);
            staged(&mut plan);
            let item = plan.items.iter().find(|i| i.index == 0).unwrap();
            let (at, new) = (plan.staged(item), plan.arrival(item));
            make_folders(&plan.to, item.at_new(), &mut Vec::new()).unwrap();
            let crashed = copy_landing(&plan, item, &at, &new, &|| false).unwrap();
            assert!(matches!(crashed, Err(Copy::Stopped)));
            assert_eq!(meta(&new).unwrap().len(), CHUNK as u64, "{fs}: cut short");
            match then {
                "land" => {
                    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()), "{fs}");
                    assert!(files().iter().all(|(n, path)| holds(&plan.to.join(path), &bytes(*n))), "{fs}: landed whole");
                }
                "restore" => {
                    restore(&plan, &trash, &Progress::default());
                    assert!(!new.exists() && !plan.staging.exists(), "{fs}: the partial copy is gone");
                    assert!(holds(&plan.old(item), &bytes(0)));
                }
                _ => {
                    let aside = plan.to.join("aside");
                    std::fs::write(&aside, b"mine").unwrap();
                    std::fs::rename(&aside, &new).unwrap();
                    assert!(matches!(land(&plan, &trash, &Progress::default(), &|_| true), Err(NotMoved::Taken { .. })));
                    restore(&plan, &trash, &Progress::default());
                    assert_eq!(std::fs::read(&new).unwrap(), b"mine", "{fs}");
                }
            }
        }
    }
}

/// #904: a real exFAT volume (a disk image), where `renamex_np` fails with ENOTSUP: a Move's landing
/// goes through, and a file at a new path is never replaced. Skipped where the runner can't mount it.
#[cfg(target_os = "macos")]
#[test]
fn an_exfat_volume_takes_a_move_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let Some(volume) = SmallDisk::of(dir.path(), "64m", "ExFAT") else { return };
    let mount = volume.mount.clone();

    // The real system answer is what the landing falls back on: no flag set.
    let probe = (mount.join("p"), mount.join("q"));
    std::fs::write(&probe.0, "p").unwrap();
    assert!(excl_unsupported(&rename_excl(&probe.0, &probe.1).unwrap_err()), "exFAT has no exclusive rename");
    std::fs::remove_file(&probe.0).unwrap();

    let local = dir.path().join("src");
    std::fs::create_dir(&local).unwrap();
    for (n, path) in files() {
        std::fs::create_dir_all(local.join(&path).parent().unwrap()).unwrap();
        std::fs::write(local.join(path), bytes(n)).unwrap();
    }
    let to = mount.join("dest");
    std::fs::create_dir(&to).unwrap();
    let trash = trash::into(dir.path().join("trash"), Arc::default(), Arc::default());
    // One last written before exFAT's first time, 1980: its copy there has another.
    let old = std::fs::OpenOptions::new().write(true).open(local.join("t/c.bin")).unwrap();
    old.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(5 * 365 * 24 * 3600)).unwrap();
    let mut plan = plan(&local, &to, None, "h", &files(), &BTreeSet::new(), None, true).unwrap();
    staged(&mut plan);
    // Rule 8, its coarse clock too: one edited since its copy goes to the Trash, the rest are erased.
    assert!(edit(&local.join("t/a.bin"), 0, How::InPlace));
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert_eq!(phantoms(&to), Vec::<PathBuf>::new(), "nothing staged is left");
    for (n, path) in files() {
        assert!(holds(&to.join(&path), &bytes(n)), "{path:?} moved to exFAT");
    }
    assert!(!local.join("t").exists());
    assert_eq!(all_bytes(&dir.path().join("trash")), [edited(0, How::InPlace)]);

    // Something put at a new path before its turn stays, and the move goes back.
    let from = mount.join("src2");
    let to = mount.join("dest2");
    for (n, path) in files() {
        std::fs::create_dir_all(from.join(&path).parent().unwrap()).unwrap();
        std::fs::write(from.join(path), bytes(n)).unwrap();
    }
    std::fs::create_dir_all(to.join("t")).unwrap();
    let mut plan = plan_for(&from, &to);
    staged(&mut plan);
    std::fs::write(to.join("t/a.bin"), b"mine").unwrap();
    let blocked = finish(&plan, &trash, &|_| true);
    assert!(matches!(blocked, Err(NotMoved::Taken { .. })), "{blocked:?}");
    assert_eq!(std::fs::read(to.join("t/a.bin")).unwrap(), b"mine");

    // Off it again: originals there that nobody wrote are erased.
    let mut plan = plan_for(&mount.join("dest"), &local);
    staged(&mut plan);
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert!(!mount.join("dest/t").exists());
    assert_eq!(all_bytes(&dir.path().join("trash")).len(), 1, "nothing more in the Trash");
}

#[cfg(target_os = "macos")]
fn plan_for(from: &Path, to: &Path) -> Plan {
    plan(from, to, None, "h", &files(), &BTreeSet::new(), None, false).unwrap()
}

thread_local! {
    /// Whether copies are on a drive that doesn't keep the time they're given.
    pub(super) static IGNORES_TIMES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The files of `plan` at their old paths were last written an hour ago: a copy needn't wait.
fn written_long_ago(plan: &mut Plan) {
    for item in &mut plan.items {
        let old = plan.from.join(&item.path);
        let file = std::fs::OpenOptions::new().write(true).open(&old).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        // APFS and HFS+ date its making back with it.
        item.source.as_mut().unwrap().0 = ino(&old).unwrap();
    }
}

/// What a start finds of `plan` in its record.
fn read_again(plan: &Plan) -> Plan {
    serde_json::from_str(&serde_json::to_string(plan).unwrap()).unwrap()
}

/// #1157: a crash cut short a Move on one drive, which has another number once it's plugged in again (as
/// the plan has it here): its files go back, or take their places.
#[test]
#[cfg_attr(windows, ignore = "a drive keeps its number on Windows, the serial it was formatted with")]
fn a_move_on_a_drive_renumbered_since_goes_back_or_ends() {
    for placed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, true);
        staged(&mut plan);
        if placed {
            // The first is in its place.
            let cut = land(&plan, &trash, &Progress::default(), &|_| false);
            assert_eq!(cut.unwrap_err(), NotMoved::Interrupted);
        }
        for item in &mut plan.items {
            let renumbered = [&mut item.source.as_mut().unwrap().0, item.staged.as_mut().unwrap()];
            renumbered.into_iter().for_each(|file| file.dev += 1);
        }
        let at = match placed {
            false => {
                assert_eq!(restore(&plan, &trash, &Progress::default()).unwrap().warnings, Vec::<String>::new());
                &plan.from
            }
            true => {
                assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
                &plan.to
            }
        };
        assert!(files().iter().all(|(n, path)| holds(&at.join(path), &bytes(*n))), "placed {placed}");
        assert!(all_bytes(&trash_dir).is_empty(), "placed {placed}");
        assert!(!plan.staging.exists(), "placed {placed}");
    }
}

/// #1157: the drive renumbered before a Move's files are staged: one blocked from its place sends back those
/// that had theirs, and none to the Trash.
#[test]
#[cfg_attr(windows, ignore = "a drive keeps its number on Windows, the serial it was formatted with")]
fn a_move_blocked_on_a_drive_renumbered_since_its_plan_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, true);
    plan.items.iter_mut().for_each(|item| item.source.as_mut().unwrap().0.dev += 1);
    staged(&mut plan);
    std::fs::create_dir_all(plan.to.join("t")).unwrap();
    std::fs::write(plan.to.join(&files()[2].1), b"theirs").unwrap();
    assert!(matches!(land(&plan, &trash, &Progress::default(), &|_| true), Err(NotMoved::Taken { .. })));
    restore(&plan, &trash, &Progress::default());
    assert!(files().iter().all(|(n, path)| holds(&plan.from.join(path), &bytes(*n))));
    assert!(all_bytes(&trash_dir).is_empty());
}

/// #1157: with a destination of it out of reach, a Move goes neither back nor on: nothing goes to the Trash,
/// and it does once that's there.
#[test]
fn a_move_waits_for_its_drives() {
    for (away, landed) in [("from", false), ("to", false), ("from", true), ("to", true)] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
        written_long_ago(&mut plan);
        staged(&mut plan);
        if landed {
            land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
        }
        let plan = read_again(&plan);
        let end = || match landed {
            false => restore(&plan, &trash, &Progress::default()).map(|r| r.warnings),
            true => remove_old(&plan, &trash, &Progress::default()),
        };
        let (here, unplugged) = (dir.path().join(away), dir.path().join("unplugged"));
        std::fs::rename(&here, &unplugged).unwrap();
        let other = all_bytes(&dir.path().join(if away == "to" { "from" } else { "to" }));
        assert_eq!(end(), None, "{away} away, landed {landed}");
        assert_eq!(all_bytes(&dir.path().join(if away == "to" { "from" } else { "to" })).len(), other.len(), "{away}, landed {landed}");
        std::fs::rename(&unplugged, &here).unwrap();
        assert_eq!(end(), Some(Vec::new()), "{away} back, landed {landed}");
        let (there, not) = if landed { (&plan.to, &plan.from) } else { (&plan.from, &plan.to) };
        assert!(files().iter().all(|(n, path)| holds(&there.join(path), &bytes(*n))), "{away}, landed {landed}");
        assert!(all_bytes(not).is_empty() && all_bytes(&trash_dir).is_empty(), "{away}, landed {landed}");
    }
}

/// The names of the files and folders under `dir` that Phantom made to work with.
fn phantoms(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(".phantom-") {
            found.push(e.path());
        }
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            found.extend(phantoms(&e.path()));
        }
    }
    found
}

/// When the person writes into a file of a move.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    /// After the copies' `n`th chunk.
    Chunk(usize),
    Staged,
    /// After the `n`th file landed.
    Landed(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    InPlace,
    /// Cut short, its first bytes others.
    Shorter,
    /// Another file renamed over it, as an editor saves.
    Swapped,
}

/// What [`How`] makes of file `n`.
fn edited(n: usize, how: How) -> Vec<u8> {
    let mut b = bytes(n);
    // None of its own byte there.
    b[3] = !b[3];
    if how == How::Shorter {
        b.truncate(1000);
    }
    b
}

fn edit(path: &Path, n: usize, how: How) -> bool {
    if !holds(path, &bytes(n)) {
        return false;
    }
    match how {
        How::InPlace | How::Shorter => std::fs::write(path, edited(n, how)).unwrap(),
        How::Swapped => {
            let aside = path.with_extension("saving");
            std::fs::write(&aside, edited(n, how)).unwrap();
            std::fs::rename(&aside, path).unwrap();
        }
    }
    true
}

cases::proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(128),
        ..ProptestConfig::default()
    })]

    /// Rule 8: what the person writes into a file as a Move carries it, at its old path or its new one,
    /// is at one of those once the Move is over, or in the Trash, and nothing is hidden in either
    /// destination. Whether it ends, is blocked (`blocked`), or crashes as it lands (`crash`), and
    /// whether the Trash takes files or not. With nothing edited, nothing goes to the Trash.
    #[test]
    fn an_edit_made_while_a_move_runs_is_never_erased(
        renames in any::<bool>(),
        n in 0..3usize,
        when in prop_oneof![
            (1..7usize).prop_map(When::Chunk),
            Just(When::Staged),
            (1..4usize).prop_map(When::Landed),
        ],
        how in prop_oneof![2 => Just(How::InPlace), 1 => Just(How::Shorter), 1 => Just(How::Swapped)],
        new in any::<bool>(),
        blocked in any::<bool>(),
        crash in proptest::option::weighted(0.3, 1..4usize),
        refuses in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, _, trash_dir) = set_up(dir.path(), None, None, renames);
        let path = files()[n].1.clone();
        let (old, at_new) = (plan.from.join(&path), plan.to.join(&path));
        let at = if new { at_new.clone() } else { old.clone() };
        let refusing = if refuses { vec![old.clone(), at_new.clone(), plan.staging.join(&path)] } else { Vec::new() };
        let trash = trash::into(trash_dir.clone(), Arc::new(std::sync::Mutex::new(refusing)), Arc::default());
        written_long_ago(&mut plan);
        let did = std::cell::Cell::new(false);
        let write = || if !did.get() { did.set(edit(&at, n, how)) };
        let chunks = std::cell::Cell::new(0);
        let staged = stage(&plan, |_, _| {}, &AtomicBool::new(false), &|| {
            chunks.set(chunks.get() + 1);
            if when == When::Chunk(chunks.get()) {
                write();
            }
            true
        });
        let mut over = false;
        match staged {
            Err(_) => drop(restore(&plan, &trash, &Progress::default())),
            Ok(staged) => {
                plan.staged_as(&staged);
                if when == When::Staged {
                    write();
                }
                if blocked {
                    std::fs::create_dir_all(plan.to.join("t")).unwrap();
                    std::fs::write(plan.to.join(&files()[2].1), b"theirs").unwrap();
                }
                let landed = std::cell::Cell::new(0);
                let between = |_: &Path| {
                    landed.set(landed.get() + 1);
                    if when == When::Landed(landed.get()) {
                        write();
                    }
                    crash != Some(landed.get())
                };
                let mut ended = land(&plan, &trash, &Progress::default(), &between);
                if matches!(ended, Err(NotMoved::Interrupted)) {
                    plan = read_again(&plan);
                    ended = land(&plan, &trash, &Progress::default(), &|_| true);
                }
                match ended {
                    Ok(_) => {
                        over = true;
                        drop(remove_old(&plan, &trash, &Progress::default()));
                    }
                    Err(_) => drop(restore(&plan, &trash, &Progress::default())),
                }
            }
        }
        let trashed = all_bytes(&trash_dir);
        if did.get() {
            let edited = edited(n, how);
            // What a Move going back can't put in the Trash stays staged, told as a warning.
            let kept = [&old, &at_new].into_iter().any(|p| holds(p, &edited))
                || trashed.contains(&edited)
                || (refuses && !over && holds(&plan.staging.join(&path), &edited));
            prop_assert!(kept, "the person's edit of {:?} is erased or hidden", at);
        } else {
            prop_assert!(trashed.is_empty(), "nobody wrote anything, and {} files went to the Trash", trashed.len());
            prop_assert!(!over || !plan.from.join("t").exists(), "something left behind");
        }
        if over {
            prop_assert_eq!(phantoms(dir.path()), Vec::<PathBuf>::new());
        }
    }
}

/// Rule 8: an original edited in place after its copy goes to the Trash as the move ends, and stays
/// where it is if the Trash refuses it. The rest is erased, as its copy holds it all.
#[test]
fn an_original_edited_since_its_copy_goes_to_the_trash() {
    for refuses in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, _, trash_dir) = set_up(dir.path(), None, None, false);
        let old = plan.from.join("t/a.bin");
        let refusing = if refuses { vec![old.clone()] } else { Vec::new() };
        let trash = trash::into(trash_dir.clone(), Arc::new(std::sync::Mutex::new(refusing)), Arc::default());
        written_long_ago(&mut plan);
        staged(&mut plan);
        assert!(edit(&old, 0, How::InPlace));
        let warnings = finish(&plan, &trash, &|_| true).unwrap();
        assert_eq!(warnings.len(), usize::from(refuses), "{warnings:?}");
        let kept = if refuses { plan.from.clone() } else { trash_dir };
        assert_eq!(all_bytes(&kept), [edited(0, How::InPlace)], "refuses {refuses}");
        assert_eq!(all_bytes(&plan.from).len(), usize::from(refuses), "every other original gone");
        assert!(holds(&plan.to.join("t/a.bin"), &bytes(0)), "its copy, as it was copied");
    }
}

/// Writes file `n` at `path` in place and puts its modified time back, as some tag editors do.
fn edit_keeping_time(path: &Path, n: usize) {
    let was = meta(path).unwrap();
    // Again while a coarse clock gives it the time it had.
    while fs::changed(&meta(path).unwrap()) == fs::changed(&was) {
        std::fs::write(path, edited(n, How::InPlace)).unwrap();
        std::fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(was.modified().unwrap()).unwrap();
    }
}

/// Rule 8: an original edited after its copy goes to the Trash also if its modified time was put back.
#[test]
fn an_original_edited_with_its_time_put_back_goes_to_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
    written_long_ago(&mut plan);
    staged(&mut plan);
    edit_keeping_time(&plan.from.join("t/a.bin"), 0);
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert_eq!(all_bytes(&trash_dir), [edited(0, How::InPlace)]);
    assert!(!plan.from.join("t").exists());
}

/// Reading an original, last read long ago, changes nothing of it: it's still erased.
#[test]
fn an_original_only_read_is_erased() {
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
    let long_ago = std::fs::FileTimes::new().set_accessed(SystemTime::now() - Duration::from_secs(90 * 24 * 3600));
    for (_, path) in files() {
        std::fs::OpenOptions::new().write(true).open(plan.from.join(path)).unwrap().set_times(long_ago).unwrap();
    }
    staged(&mut plan);
    assert!(files().iter().all(|(n, path)| holds(&plan.from.join(path), &bytes(*n))));
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert!(all_bytes(&trash_dir).is_empty() && !plan.from.join("t").exists());
}

/// Replace asks once whether all it sends has room in the Trash: Windows erases a bin's oldest for what's over. Without
/// it nothing goes, and the move goes back with everything as it was; so too where a start goes on with a landing a
/// crash cut short, its first file in place already.
#[test]
fn replace_sends_nothing_to_a_trash_without_room_for_all_of_it() {
    for (renames, crashed) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("renames {renames}, crashed {crashed}");
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up_with(dir.path(), Clash::Replace, &[1, 2], renames);
        staged(&mut plan);
        if crashed {
            assert_eq!(finish(&plan, &trash, &|_| false), Err(NotMoved::Interrupted), "{case}");
            assert!(plan.to.join("t/a.bin").exists(), "{case}: the first in place");
        }
        let small = trash::small(trash, &Arc::new(1.into()));
        assert_eq!(finish(&plan, &small, &|_| true), Err(NotMoved::Failed { detail: "no room".into() }), "{case}");
        assert_eq!(restore(&plan, &small, &Progress::default()), Some(Restored::default()), "{case}");
        assert!(all_bytes(&trash_dir).is_empty(), "{case}: nothing went");
        for (n, path) in files() {
            assert!(holds(&plan.from.join(&path), &bytes(n)), "{case}: {path:?} where it was");
        }
        assert!(all_bytes(&plan.to).iter().all(|b| b == b"theirs") && all_bytes(&plan.to).len() == 2, "{case}: theirs, untouched");
    }
}

/// The rest a move sends to the Trash goes there all or none too: the torrent's own copies at Use existing, copies written
/// since they landed, and copies whose originals were deleted by hand. Without room, they stay where they are.
#[test]
fn what_else_a_move_sends_to_the_trash_goes_all_or_none() {
    for (room, go) in [(1, 0), (2, 2)] {
        let small = |trash| trash::small(trash, &Arc::new(room.into()));
        let in_all = |dir: &Path| all_bytes(dir).len();

        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up_with(dir.path(), Clash::UseExisting, &[1, 2], true);
        staged(&mut plan);
        let told = finish(&plan, &small(trash), &|_| true).unwrap();
        assert_eq!((in_all(&trash_dir), in_all(&plan.from), told.len()), (go, 2 - go, 2 - go), "room {room}: its own copies, {told:?}");

        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
        written_long_ago(&mut plan);
        staged(&mut plan);
        let trash = small(trash);
        let landed = land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
        for n in [0, 2] {
            assert!(edit(&plan.to.join(&files()[n].1), n, How::InPlace));
        }
        unland(&plan, &trash, &Progress::default(), &landed);
        // The staged ones beside them: the file that's back.
        assert_eq!((in_all(&trash_dir), in_all(&plan.to)), (go, 3 - go), "room {room}: copies written since they landed");

        let dir = tempfile::tempdir().unwrap();
        let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
        staged(&mut plan);
        for n in [0, 2] {
            std::fs::remove_file(plan.from.join(&files()[n].1)).unwrap();
        }
        let told = restore(&plan, &small(trash), &Progress::default()).unwrap().warnings;
        assert_eq!((in_all(&trash_dir), in_all(&plan.to), told.len()), (go, 2 - go, 2 - go), "room {room}: of originals deleted, {told:?}");
    }
}

/// On a drive that doesn't keep the times a copy is given, originals nobody wrote don't go to the Trash.
#[test]
fn a_drive_that_keeps_no_times_puts_nothing_in_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
    written_long_ago(&mut plan);
    IGNORES_TIMES.set(true);
    staged(&mut plan);
    IGNORES_TIMES.set(false);
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert!(all_bytes(&trash_dir).is_empty() && !plan.from.join("t").exists());
}

/// A Samba share has no `F_FULLFSYNC`, a Mac's `sync_all`: a Move onto one ends all the same, by `fsync`.
#[cfg(unix)]
#[test]
fn a_drive_with_no_full_flush_takes_a_move() {
    crate::platform::NO_FULL_SYNC.store(true, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, _) = set_up(dir.path(), None, None, false);
    staged(&mut plan);
    assert_eq!(finish(&plan, &trash, &|_| true), Ok(Vec::new()));
    assert!(files().iter().all(|(n, path)| holds(&plan.to.join(path), &bytes(*n))));
}

/// A copy written while it's staged isn't erased as the move goes back.
#[test]
fn a_staged_copy_written_meanwhile_goes_to_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let (mut plan, trash, trash_dir) = set_up(dir.path(), None, None, false);
    written_long_ago(&mut plan);
    staged(&mut plan);
    assert!(edit(&plan.staging.join("t/a.bin"), 0, How::InPlace));
    assert_eq!(restore(&plan, &trash, &Progress::default()), Some(Restored::default()));
    assert_eq!(all_bytes(&trash_dir), [edited(0, How::InPlace)]);
}

/// A copy told to stop doesn't wait for a file written just now first.
#[test]
fn a_copy_told_to_stop_waits_for_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::write(&from, b"just written").unwrap();
    let mut copied = 0;
    let ended = copy(&from, &to, &mut |n| copied += n, &AtomicBool::new(true), &|| true);
    assert!(matches!(ended, Err(Copy::Stopped)));
    assert_eq!(copied, 0);
}

/// A file written as it's copied may be copied as a mix: its copy doesn't get its time, nor the one it
/// had before, so its note tells the copy for one to check, and its original isn't taken for copied.
#[test]
fn a_copy_of_a_file_written_meanwhile_has_a_time_of_its_own() {
    for time_put_back in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, _, _) = set_up(dir.path(), None, None, false);
        written_long_ago(&mut plan);
        let old = plan.from.join("t/a.bin");
        let before = meta(&old).unwrap().modified().unwrap();
        let first = std::cell::Cell::new(true);
        let stage = stage(&plan, |_, _| {}, &AtomicBool::new(false), &|| {
            if first.replace(false) {
                match time_put_back {
                    true => edit_keeping_time(&old, 0),
                    false => drop(edit(&old, 0, How::InPlace)),
                }
            }
            true
        });
        plan.staged_as(&stage.unwrap());
        let copied = meta(&plan.staged(&plan.items[0])).unwrap().modified().unwrap();
        assert_ne!(copied, before, "time put back: {time_put_back}");
        assert_ne!(copied, meta(&old).unwrap().modified().unwrap());
    }
}

/// A landing's copy that can't be noted (a full disk) leaves an empty file, which is known as Phantom's.
#[test]
fn a_copy_that_cant_be_noted_is_left_empty() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::write(&from, bytes(0)).unwrap();
    let full = |_: &std::fs::File| Err(std::io::ErrorKind::StorageFull.into());
    let ended = copy_noting(&from, &to, &mut |_| {}, &AtomicBool::new(false), &|| true, &full);
    assert!(matches!(ended, Err(Copy::Write(_))));
    assert_eq!(meta(&to).unwrap().len(), 0);
}

/// What a copy tells of the file it made is that file's, though another is saved over it meanwhile.
#[test]
fn a_file_saved_over_a_copy_under_way_isnt_told_as_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to, theirs) = (dir.path().join("from"), dir.path().join("to"), dir.path().join("theirs"));
    std::fs::write(&from, bytes(0)).unwrap();
    let told = std::cell::RefCell::new(Vec::new());
    let made = |dst: &std::fs::File| {
        told.borrow_mut().push(Identity::of(&fs::opened(dst)?));
        Ok(())
    };
    let swap = || {
        std::fs::write(&theirs, b"theirs").and_then(|()| std::fs::rename(&theirs, &to)).unwrap();
        true
    };
    assert!(copy_noting(&from, &to, &mut |_| {}, &AtomicBool::new(false), &swap, &made).is_ok());
    let told = told.into_inner();
    assert_eq!(told.len(), 2, "as it's made, and whole");
    assert!(ino(&to).is_some_and(|theirs| !told.contains(&theirs)));
}

/// #904's landing by copy, taken back: the person's edit of a copy at its new path isn't erased.
#[test]
fn an_edited_copy_of_a_landing_by_copy_isnt_erased_as_its_taken_back() {
    for how in [How::InPlace, How::Shorter] {
        let dir = tempfile::tempdir().unwrap();
        let (plan, trash) = staged_on_exfat(dir.path(), None);
        let landed = land(&plan, &trash, &Progress::default(), &|_| true).unwrap();
        NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
        assert!(edit(&plan.to.join("t/a.bin"), 0, how));
        unland(&plan, &trash, &Progress::default(), &landed);
        restore(&plan, &trash, &Progress::default());
        assert_eq!(all_bytes(&dir.path().join("trash")), [edited(0, how)]);
        for (n, path) in files() {
            assert!(holds(&plan.from.join(path), &bytes(n)));
        }
    }
}

/// Room for a copy is the free space the system shows (on the Mac, Finder's, purgeable space
/// counted), not `statfs`'s: a copy that fits by the first goes ahead, and one that fits by neither
/// doesn't.
#[test]
fn a_copy_has_room_by_the_figure_the_system_shows() {
    let dir = tempfile::tempdir().unwrap();
    let (from, purgeable, full) = (dir.path().join("from"), dir.path().join("purgeable"), dir.path().join("full"));
    std::fs::create_dir_all(from.join("t")).unwrap();
    std::fs::write(from.join("t/a.bin"), vec![1u8; 256 * 1024]).unwrap();
    for to in [&purgeable, &full] {
        std::fs::create_dir_all(to).unwrap();
    }
    crate::platform::fake_disk(&purgeable, 4096, Some(1 << 30));
    crate::platform::fake_disk(&full, 4096, None);
    let files = [(0, PathBuf::from("t/a.bin"))];
    let room = |to: &Path| super::room(&plan(&from, to, None, "hash", &files, &BTreeSet::new(), None, false).unwrap());
    assert!(room(&purgeable), "256 KiB fits the 1 GiB Finder shows, though statfs says 4 KiB");
    assert!(!room(&full), "256 KiB doesn't fit 4 KiB");
}

/// Windows: two shares of one drive have its number, as the drive itself has, but no rename goes from one to another: what
/// can't be renamed is known before the Move starts, and so needs room. By a letter a share is the same.
#[cfg(windows)]
#[test]
fn what_a_rename_cant_reach_needs_room() {
    use crate::platform::Share;
    let dir = tempfile::tempdir().unwrap();
    let [own, a, b] = ["own", "a", "b"].map(|name| dir.path().join(name));
    for folder in [&own, &a.join("t"), &b] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(a.join("t/a.bin"), vec![1u8; 256 * 1024]).unwrap();
    let (a_share, b_share) = (Share::new(&a, "a"), Share::new(&b, "b"));
    let net = |args: &[&str]| {
        let out = std::process::Command::new("net").arg("use").args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    };
    net(&["K:", a_share.path().to_str().unwrap()]);
    let upper = PathBuf::from(a_share.path().to_str().unwrap().to_uppercase()).join("t");
    let places = [own.clone(), a.clone(), a_share.path(), upper, PathBuf::from(r"K:\"), b_share.path()];
    let mut wrong = Vec::new();
    for (from, to) in places.iter().flat_map(|from| places.iter().map(move |to| (from, to))).filter(|(from, to)| from != to) {
        std::fs::write(from.join("x"), b"x").unwrap();
        let renamed = crate::platform::rename_excl(&from.join("x"), &to.join("y"));
        let _ = (std::fs::remove_file(from.join("x")), std::fs::remove_file(to.join("y")));
        if same_volume(from, to) != renamed.is_ok() {
            wrong.push((from, to, renamed));
        }
    }
    net(&["K:", "/delete", "/y"]);
    assert!(wrong.is_empty(), "{wrong:#?}");

    crate::platform::fake_disk(&b_share.path(), 4096, None);
    let files = [(0, PathBuf::from("t/a.bin"))];
    for from in [&a, &a_share.path()] {
        let to = b_share.path();
        let plan = plan(from, &to, None, "hash", &files, &BTreeSet::new(), None, same_volume(from, &to)).unwrap();
        assert!(!room(&plan), "256 KiB doesn't fit 4 KiB, from {}", from.display());
    }
}

/// A rename refused across a volume's edge (#1352) names the first folder below the root that's on another
/// volume. No folder there being one, or another failure, it isn't about a volume.
#[test]
fn a_rename_across_a_volumes_edge_names_the_folder_the_volume_is_at() {
    let crosses = fs::failed(Why::OtherDrive);
    let at = |path: &str| proto::platform::test_path(path).to_path_buf();
    let root = &at("/d/pack");
    let device = |path: &Path| Some(if path.starts_with(at("/d/pack/S1")) { 2 } else { 1 });
    let named = |e: &std::io::Error, path: &str| other_volume(e, root, &at(path), &device);
    let s1 = NotMoved::OtherVolume { path: proto::platform::test_path("/d/pack/S1") };
    assert_eq!(named(&crosses, "/d/pack/S1/x/a.bin"), Some(s1));
    assert_eq!(named(&crosses, "/d/pack/S2/a.bin"), None);
    assert_eq!(named(&std::io::ErrorKind::PermissionDenied.into(), "/d/pack/S1/a.bin"), None);
}

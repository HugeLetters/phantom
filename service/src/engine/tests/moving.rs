//! #24: a Move takes a torrent's files to a new destination, renamed on the same drive or copied
//! to another (here a copy is forced on the temp dir's one drive), and adds it back there with the
//! pieces librqbit had. Every destination is the test's own temp dir.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use super::super::actor::moving::Hold;
#[cfg(target_os = "macos")]
use super::disk_image::SmallDisk;
use super::letgo::{engine_counting, saved_pieces};
#[cfg(target_os = "macos")]
use super::renaming::rename;
use super::*;

/// Holds the engine's moves: copies even on the same drive, and each copy waits at `gate` after
/// each chunk while it's held.
pub(super) async fn holding(engine: &Engine, copies: bool, gate: Option<super::super::trash::Gate>) {
    engine.inspect(move |a| a.hooks.move_hold = Hold { gate, copies, ..Hold::default() }).await;
}

/// Waits until torrent `id` is done moving: back in librqbit, past sampling, or out of it for good.
pub(super) async fn moved(engine: &Engine, id: u64) {
    until(engine, id, |s| !matches!(s, Status::Moving { .. })).await;
    sampled(engine, id).await;
}

/// Sends `command` and waits until the engine has crashed where `crashed` was armed, as the crash
/// sets it (a Move's copy takes as long as the machine is loaded, so no deadline short of a hang).
pub(super) async fn crashes(engine: &Engine, id: u64, command: TorrentCommand, crashed: &std::sync::atomic::AtomicBool) {
    crashes_during(engine, async { drop(engine.command(id, command).await) }, crashed).await;
}

/// [`crashes`] for a command sent some other way: `ask` is it, to the end.
pub(super) async fn crashes_during(engine: &Engine, ask: impl Future<Output = ()>, crashed: &std::sync::atomic::AtomicBool) {
    let seen = async {
        while !crashed.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(120), async {
        tokio::select! { _ = seen => {}, _ = ask => {} }
    })
    .await
    .expect("it never crashed there");
    assert!(crashed.load(Ordering::SeqCst), "it crashed there");
    // Till it's gone, the records closed: the next start opens them.
    engine.kill().await;
}

pub(super) fn move_to(dir: &Path) -> TorrentCommand {
    TorrentCommand::Move { to: AbsolutePath::new(dir).unwrap(), clash: None, name: None }
}

/// The bytes of each file under `folder`, by path inside it.
pub(super) fn bytes_in(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut dirs = vec![folder.to_owned()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                _ => drop(found.insert(e.path().strip_prefix(folder).unwrap().to_owned(), std::fs::read(e.path()).unwrap())),
            }
        }
    }
    found
}

/// How many pieces each file of [`many_pieces`] has.
pub(super) const PER_FILE: usize = 20;

/// As `complete_torrent`, with [`PER_FILE`] pieces in each of its three files: librqbit's sampling
/// at a start reads one of each file and a few more (each next one less likely), so it reads far
/// fewer than all of them, where with two each it reads all six one time in six.
pub(super) async fn many_pieces(dir: &Path) -> AddSource {
    let pack = dir.join("downloads/pack");
    std::fs::create_dir_all(&pack).unwrap();
    for (i, name) in ["a.bin", "b.bin", "c.bin"].iter().enumerate() {
        let bytes: Vec<u8> = (0..PER_FILE * PIECE).map(|n| (n * 7 + i * 31 + n / PIECE) as u8).collect();
        std::fs::write(pack.join(name), bytes).unwrap();
    }
    let options = librqbit::CreateTorrentOptions {
        name: None,
        trackers: vec!["http://127.0.0.1:1/announce".into()],
        piece_length: Some(PIECE as u32),
    };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let created = librqbit::create_torrent(&pack, options, &spawner).await.unwrap();
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

/// Pinned (#24): a torrent moved keeps what it had without a full check, renamed or copied. Phantom
/// keeps librqbit's `<hash>.bitv` aside as it takes the torrent out, and puts it back before adding
/// it again: librqbit then samples a few pieces, as at a start. A librqbit that keeps its pieces
/// elsewhere, or names them otherwise, fails here: the torrent would be checked in full (every
/// piece read), or come back with nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_moved_torrent_keeps_its_progress_without_a_full_check() {
    let pieces = 3 * PER_FILE;
    // The last: a drive with no exclusive rename (exFAT, #904), each file landed by a copy whose note follows it.
    for (copies, no_exclusive) in [(false, false), (true, false), (false, true)] {
        super::super::moving::tests::NO_EXCLUSIVE_RENAME.store(no_exclusive, Ordering::SeqCst);
        let dir = temp();
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let engine = engine_counting(dir.path(), reads.clone()).await;
        holding(&engine, copies, None).await;
        let id = add(&engine, &dir.path().join("downloads"), many_pieces(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let hash = find(&engine, id).await.info_hash;
        let before = bytes_in(&dir.path().join("downloads"));
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        reads.store(0, Ordering::SeqCst);

        engine.command(id, move_to(&elsewhere)).await.unwrap();
        moved(&engine, id).await;

        wait_for(&engine, id, Status::Seeding).await;
        let t = find(&engine, id).await;
        assert_eq!(t.content.unwrap().progress_bytes, Some((pieces * PIECE) as u64), "copies {copies}: everything it had");
        assert_eq!(t.location, Some(AbsolutePath::new(elsewhere.join("pack")).unwrap()));
        assert_eq!(bytes_in(&elsewhere), before, "copies {copies}: the same bytes, in the new destination");
        assert!(!dir.path().join("downloads/pack").exists(), "copies {copies}: nothing left in the old one");
        assert_eq!(saved_pieces(dir.path(), &hash), pieces as u64, "copies {copies}: librqbit has every piece saved");
        let read = reads.load(Ordering::SeqCst);
        assert!(
            read < pieces / 2,
            "copies {copies}, no exclusive rename {no_exclusive}: sampled, not checked in full ({pieces} pieces): {read} reads"
        );
        engine.stop().await;
    }
    super::super::moving::tests::NO_EXCLUSIVE_RENAME.store(false, Ordering::SeqCst);
}

/// A Move into a destination where a file of the torrent's is already: refused with that file, and
/// nothing moved; sent again with a choice, it moves. Use existing keeps that file and checks the
/// torrent there (the person's bytes aren't its own: that file is had none of); Replace puts the
/// torrent's over it. The person's other files there stay either way.
#[tokio::test(flavor = "multi_thread")]
async fn a_clash_is_refused_with_its_files_and_each_choice_does_as_it_says() {
    for clash in [proto::Clash::UseExisting, proto::Clash::Replace] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let elsewhere = dir.path().join("elsewhere");
        let (theirs, other) = (elsewhere.join("pack/a.bin"), elsewhere.join("pack/mine.txt"));
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(&theirs, vec![9; 2 * PIECE]).unwrap();
        std::fs::write(&other, b"mine").unwrap();
        let a_bin = std::fs::read(file(dir.path(), "a.bin")).unwrap();

        let refused = engine.command(id, move_to(&elsewhere)).await;
        let (who, TorrentRefusal::Clash { files: found }) = refusal(refused) else { panic!("a clash") };
        assert_eq!((who, proto::Found::paths(&found)), (id, vec![AbsolutePath::new(&theirs).unwrap()]));
        assert!(file(dir.path(), "a.bin").exists() && find(&engine, id).await.status == Status::Seeding, "nothing moved");

        let to = AbsolutePath::new(&elsewhere).unwrap();
        engine.command(id, TorrentCommand::Move { to, clash: Some(proto::Answered::all(clash, found)), name: None }).await.unwrap();
        moved(&engine, id).await;
        until(&engine, id, |s| *s != Status::Checking).await;
        let a = index_of(&engine, id, "a.bin").await;
        let progress = engine.details(id).await.unwrap().files[a].progress_bytes;
        let trashed = bytes_in(&dir.path().join("trash")).into_values().collect::<Vec<_>>();
        match clash {
            proto::Clash::UseExisting => {
                assert_eq!(std::fs::read(&theirs).unwrap(), vec![9; 2 * PIECE], "theirs kept");
                assert_eq!(progress, None, "checked there: theirs isn't the torrent's file, so it's halted");
                assert_eq!(trashed, vec![a_bin], "its own copy in the Trash, not erased");
            }
            proto::Clash::Replace => {
                assert_eq!((progress, find(&engine, id).await.status), (Some(FULL), Status::Seeding), "the torrent's own");
                assert_eq!(trashed, vec![vec![9; 2 * PIECE]], "theirs in the Trash, not erased");
            }
            proto::Clash::Rename => unreachable!("not drawn here"),
        }
        assert_eq!(std::fs::read(&other).unwrap(), b"mine", "{clash:?}: the person's other file stays");
        assert!(!dir.path().join("downloads/pack").exists(), "{clash:?}: nothing left in the old destination");
        engine.stop().await;
    }
}

/// Blocking finding 1 of #264's review: a Move into the folder the torrent is in, spelled another
/// way (through a link, with `..`, in another case where the drive ignores case), is the same
/// folder: refused, whatever the clash choice, and nothing moves, nor is anything lost. Into a
/// folder inside its own, spelled through the link, likewise.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_into_its_own_folder_spelled_another_way_moves_nothing_and_says_so() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let before = bytes_in(&downloads);
    crate::platform::symlink(&downloads, dir.path().join("alias")).unwrap();
    std::fs::create_dir_all(dir.path().join("x")).unwrap();
    let mut spellings = vec![dir.path().join("alias"), dir.path().join("x/../downloads"), downloads.clone()];
    if dir.path().join("DOWNLOADS").exists() {
        spellings.push(dir.path().join("DOWNLOADS"));
    }
    for to in &spellings {
        for clash in [None, Some(proto::Clash::UseExisting), Some(proto::Clash::Replace)] {
            let clash = clash.map(|choice| proto::Answered::all(choice, Vec::new()));
            let to = AbsolutePath::new(to).unwrap();
            let refused = engine.command(id, TorrentCommand::Move { to: to.clone(), clash: clash.clone(), name: None }).await;
            assert_eq!(refusal(refused), (id, TorrentRefusal::AlreadyThere), "{} with {clash:?}", to.display());
        }
    }
    let inside = AbsolutePath::new(dir.path().join("alias/pack")).unwrap();
    let clash = Some(proto::Answered::all(proto::Clash::Replace, Vec::new()));
    let refused = engine.command(id, TorrentCommand::Move { to: inside, clash, name: None }).await;
    assert_eq!(refusal(refused), (id, TorrentRefusal::IntoItself));
    assert_eq!(bytes_in(&downloads), before, "nothing moved, nothing lost");
    let t = find(&engine, id).await;
    assert_eq!((t.status, t.content.unwrap().progress_bytes), (Status::Seeding, Some(3 * FULL)));
    engine.stop().await;
}

/// The user's rule on #264: a Move goes ahead while files of the torrent are in the Trash for an
/// undo. A torrent's entries are a chain (#1032): a Move of the whole torrent drops every one of
/// them as it comes, a Move to Trash's and a Rename's alike (changed), and nothing else's; the files
/// stay in the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_drops_every_undo_entry_of_its_torrent_and_nothing_else() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    let other = add(&engine, &downloads, torrent_file("other.bin"), true).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    engine.command(id, TorrentCommand::Rename { name: proto::FileName::new("New").unwrap(), clash: None }).await.unwrap();
    moved(&engine, id).await;
    engine.command(other, TorrentCommand::Remove).await.unwrap();
    let stack = super::seqs(&engine);
    let [trashed, renamed, removed] = [stack[0], stack[1], stack[2]];
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(*find(&engine, id).await.actions.get(Action::Move), proto::Answer::Does, "Move to… is on");

    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;
    assert_eq!(find(&engine, id).await.location, Some(AbsolutePath::new(elsewhere.join("New")).unwrap()));
    assert_eq!(super::seqs(&engine), [removed], "only its torrent's left");
    let left = super::left(&engine);
    for seq in [trashed, renamed] {
        assert!(left.contains(&proto::Left { seq, why: proto::Leave::Changed }), "{seq}: {left:?}");
    }
    assert_eq!(bytes_in(&dir.path().join("trash")).len(), 1, "its file, still in the Trash");
    engine.stop().await;
}

/// A move whose write-ahead can't be saved (a full internal disk) doesn't happen: refused before
/// anything moves, the torrent where it was, as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_cant_be_written_ahead_doesnt_happen() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let before = bytes_in(&dir.path().join("downloads"));
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.inspect(|a| a.hooks.move_hold.saves_fail = true).await;
    let (_, why) = refusal(engine.command(id, move_to(&elsewhere)).await);
    assert!(matches!(why, TorrentRefusal::NotMoved { why: proto::NotMoved::Failed { .. }, .. }), "{why:?}");
    assert_eq!(bytes_in(&dir.path().join("downloads")), before);
    assert!(bytes_in(&elsewhere).is_empty());
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    engine.stop().await;
}

/// A crash just after a move is written ahead, before the torrent is taken out of librqbit:
/// the next start puts it back, nothing staged, the torrent where it was with what it had.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_after_a_move_is_written_ahead_is_put_back_at_the_start() {
    let dir = temp();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let (id, before) = {
        let engine = engine(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&dir.path().join("downloads"));
        let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let hold = crashed.clone();
        engine.inspect(move |a| a.hooks.move_hold.crash_before_take_out = Some(hold)).await;
        crashes(&engine, id, move_to(&elsewhere), &crashed).await;
        (id, before)
    };
    let engine = engine(dir.path()).await;
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(bytes_in(&dir.path().join("downloads")), before, "back where it was");
    assert!(bytes_in(&elsewhere).is_empty(), "nothing in the new destination, nothing staged");
    assert_eq!(find(&engine, id).await.content.unwrap().progress_bytes, Some(3 * FULL));
    engine.stop().await;
}

/// Should-fix 1a of #264's seventh review: a crash once a move's old files are gone, before its
/// record says it's over. A file the person put at a new path while Phantom was down doesn't send
/// it back (the originals are gone): the record says every file had landed, so the next start
/// finishes it, the torrent in the new folder, the person's file taken there as replaced by hand.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_once_the_old_files_are_gone_finishes_the_move_at_the_start() {
    let dir = temp();
    let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
    std::fs::create_dir_all(&elsewhere).unwrap();
    let (id, hash, before) = {
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads);
        let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let hold = crashed.clone();
        engine.inspect(move |a| a.hooks.move_hold.crash_once_moved = Some(hold)).await;
        crashes(&engine, id, move_to(&elsewhere), &crashed).await;
        (id, find(&engine, id).await.info_hash, before)
    };
    let mine = elsewhere.join("pack/a.bin");
    std::fs::remove_file(&mine).unwrap();
    std::fs::write(&mine, b"mine").unwrap();
    let engine = engine(dir.path()).await;
    moved(&engine, id).await;
    assert_eq!(find(&engine, id).await.location, Some(AbsolutePath::new(elsewhere.join("pack")).unwrap()));
    assert!(!downloads.join("pack").exists(), "nothing back in the old folder");
    let mut want = bytes_in(&elsewhere);
    // Taken as the torrent's file there, replaced by hand: librqbit sizes it, nothing more offline.
    let a = want.remove(Path::new("pack/a.bin")).unwrap();
    assert!(a.starts_with(b"mine"), "the person's file, not one of the torrent's own");
    let mut had = before;
    had.remove(Path::new("pack/a.bin"));
    assert_eq!(want, had, "the rest moved, nothing staged");
    assert!(!elsewhere.join(format!(".phantom-moving-{hash}")).exists());
    engine.stop().await;
}

/// Should-fix 1b of #264's seventh review: a move whose files all took their places, but whose
/// record can't say so (the internal disk full by then), stops before any original goes and goes
/// back: every file where it was, nothing left in the new folder, the torrent as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_whose_landing_cant_be_written_ahead_goes_back_with_every_original() {
    for copies in [false, true] {
        let dir = temp();
        let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads);
        holding(&engine, copies, None).await;
        engine.inspect(|a| a.hooks.move_hold.landed_save_fails = true).await;
        let (_, why) = refusal(engine.command(id, move_to(&elsewhere)).await);
        assert!(matches!(why, TorrentRefusal::NotMoved { why: proto::NotMoved::Failed { .. }, .. }), "copies {copies}: {why:?}");
        moved(&engine, id).await;
        assert_eq!(bytes_in(&downloads), before, "copies {copies}: every original where it was");
        assert!(bytes_in(&elsewhere).is_empty(), "copies {copies}: nothing in the new folder");
        assert_eq!(find(&engine, id).await.location, Some(AbsolutePath::new(downloads.join("pack")).unwrap()));
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
    }
}

/// Should-fix 1c of #264's seventh review: a mark that an earlier move's files had all landed, left
/// in the staging folder, never counts for this move: its files take their places as any move's,
/// and none is left staged with its original gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_landed_mark_an_earlier_move_left_doesnt_count_for_this_one() {
    let dir = temp();
    let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let before = bytes_in(&downloads);
    let staging = elsewhere.join(format!(".phantom-moving-{}", find(&engine, id).await.info_hash));
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join(".phantom-moving-landed"), b"").unwrap();

    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;
    assert_eq!(find(&engine, id).await.location, Some(AbsolutePath::new(elsewhere.join("pack")).unwrap()));
    assert_eq!(bytes_in(&elsewhere.join("pack")), bytes_in_named(&before), "every file at its new path");
    assert!(!downloads.join("pack").exists());
    assert!(!bytes_in(&staging).keys().any(|p| p.extension().is_some_and(|e| e == "bin")), "nothing left staged");
    engine.stop().await;
}

/// ADR 0008: an engine restart for new settings waits for a move under way, which ends moved; a
/// shutdown puts one back, and its client hears it was interrupted.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_for_new_settings_waits_for_a_move_and_a_shutdown_puts_it_back() {
    for restart in [true, false] {
        let dir = temp();
        let gate = super::super::trash::Gate::default();
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let engine = engine(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&dir.path().join("downloads"));
        holding(&engine, true, Some(gate.clone())).await;
        super::super::trash::hold(&gate, true);
        let _opens = OpensTrash(gate.clone());
        let answer = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
        until(&engine, id, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
        let engine = Arc::new(engine);
        let stopping = tokio::spawn({
            let engine = engine.clone();
            async move { if restart { drop(engine.stop_to_restart().await) } else { engine.stop().await } }
        });
        stop_begun(&engine).await;
        super::super::trash::hold(&gate, false);
        stopping.await.unwrap();
        let answer = answer.await.unwrap();
        match restart {
            true => {
                answer.expect("moved: the restart waited for it");
                assert_eq!(bytes_in(&elsewhere.join("pack")), bytes_in_named(&before), "restart: moved");
                assert!(!dir.path().join("downloads/pack").exists());
            }
            false => {
                let (_, why) = refusal(answer);
                assert!(matches!(why, TorrentRefusal::NotMoved { why: proto::NotMoved::Interrupted, .. }), "{why:?}");
                assert_eq!(bytes_in(&dir.path().join("downloads")), before, "shutdown: back where it was");
                assert!(bytes_in(&elsewhere).is_empty());
            }
        }
    }
}

/// The user's rule on #264: a file of the person's put at a new path sends the move back, even with
/// an original deleted by hand meanwhile (here, during the copy, the original of the file being
/// copied). The person's file stays as it is. The deleted file stays deleted: its copy goes to the
/// Trash, not back into the old folder, and the torrent is back there Missing files, as after a
/// deletion with no move. Nothing downloads by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_the_persons_at_a_new_path_sends_the_move_back_and_a_file_deleted_by_hand_stays_deleted() {
    let dir = temp();
    let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let gate = super::super::trash::Gate::default();
    std::fs::create_dir_all(elsewhere.join("pack")).unwrap();
    holding(&engine, true, Some(gate.clone())).await;
    super::super::trash::hold(&gate, true);
    let _opens = OpensTrash(gate.clone());
    let answer = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
    until(&engine, id, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    let hash = find(&engine, id).await.info_hash;
    let copying = std::fs::read_dir(elsewhere.join(format!(".phantom-moving-{hash}/pack"))).unwrap().next().unwrap().unwrap().file_name();
    let own = std::fs::read(downloads.join("pack").join(&copying)).unwrap();
    std::fs::remove_file(downloads.join("pack").join(&copying)).unwrap();
    let other = ["a.bin", "b.bin", "c.bin"].into_iter().find(|n| *n != copying).unwrap();
    let mine = elsewhere.join("pack").join(other);
    std::fs::write(&mine, b"mine").unwrap();
    super::super::trash::hold(&gate, false);

    let (_, why) = refusal(answer.await.unwrap());
    assert!(matches!(why, TorrentRefusal::NotMoved { why: proto::NotMoved::Taken { .. }, .. }), "{why:?}");
    moved(&engine, id).await;
    holding(&engine, false, None).await;
    let t = find(&engine, id).await;
    assert_eq!((t.status, t.location), (Status::MissingFiles, Some(AbsolutePath::new(downloads.join("pack")).unwrap())));
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine", "the person's file, untouched");
    assert!(!downloads.join("pack").join(&copying).exists(), "deleted by hand, it stays deleted");
    let trashed: Vec<Vec<u8>> = bytes_in(&dir.path().join("trash")).into_values().collect();
    assert_eq!(trashed, [own], "its copy, in the Trash");
    let rest = ["a.bin", "b.bin", "c.bin"].into_iter().filter(|n| **n != *copying);
    assert!(rest.clone().all(|n| file(dir.path(), n).exists()), "the rest, back where they were");
    assert_eq!(bytes_in(&elsewhere), BTreeMap::from([(PathBuf::from("pack").join(other), b"mine".to_vec())]), "nothing else there");
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::MissingFiles, "nothing downloads by itself");
    assert!(!downloads.join("pack").join(&copying).exists());
    engine.stop().await;
}

/// A nit of the fifth review on #264: a torrent naming a file or folder as Phantom's own in a
/// destination (`.phantom-moving-…`, where a move stages its files) is refused as it's added, so it
/// never shares one: by its own name (one file, or its folder) or by a path in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_naming_phantoms_own_folders_is_refused() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let hash = "ab".repeat(20);
    let moving = format!(".phantom-moving-{hash}");
    let inside = format!("{moving}/0");
    // In any case: APFS folds it.
    let shouting = format!(".PHANTOM-Moving-{hash}");
    let sources = [&moving, &shouting].map(|name| torrent_file(name));
    for source in sources.into_iter().chain([super::multi_file_torrent(&["a.bin", &inside])]) {
        let refused = add(&engine, &downloads, source, true).await;
        assert!(
            matches!(&refused, Err(Failure::Error(proto::ServiceError::InvalidTorrentFile { detail })) if detail.contains("Phantom's own")),
            "{refused:?}"
        );
    }
    assert!(engine.listing().await.is_empty());
    let named = torrent_file(".phantom-other");
    assert!(add(&engine, &downloads, named, true).await.is_ok(), "any other name is the torrent's own");
    engine.stop().await;
}

/// The sixth review's should-fix 2 on #264: a magnet's info arrives only once it's added, so one
/// naming Phantom's own folders (here in capitals, which APFS folds) is refused then, before any
/// of its files is made: not even its first file, nor its folder. On librqbit's sessions
/// directly, with a local seeder, as the engine's tests run offline.
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_naming_phantoms_own_folders_is_refused_before_any_file_is_made() {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ListenerOptions, SessionOptions};
    let dir = temp();
    let AddSource::TorrentFile(bytes) = super::multi_file_torrent(&["a.bin", ".PHANTOM-MOVING-x/b.bin"]) else { unreachable!() };
    let hash = librqbit::torrent_from_bytes(&bytes).unwrap().info_hash.as_string();
    let quiet = |listen: bool| SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: listen.then(|| ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
        ..Default::default()
    };
    let seed = dir.path().join("seed");
    let seeder = librqbit::Session::new_with_opts(seed.clone(), quiet(true)).await.unwrap();
    let opts = AddTorrentOptions { overwrite: true, output_folder: Some(seed.to_str().unwrap().to_owned()), ..Default::default() };
    let Ok(AddTorrentResponse::Added(..)) = seeder.add_torrent(AddTorrent::from_bytes(bytes), Some(opts)).await else { panic!("seeded") };
    let leech_session = dir.path().join("leecher-session");
    let leecher = librqbit::Session::new_with_opts(leech_session, quiet(false)).await.unwrap();
    let destination = dir.path().join("downloads");
    std::fs::create_dir_all(&destination).unwrap();

    let magnet = AddTorrent::from_url(format!("magnet:?xt=urn:btih:{hash}"));
    let at = AbsolutePath::new(destination.clone()).unwrap();
    let peers = vec![seeder.listen_addr().unwrap()];
    let factory = super::super::files::Factory::default();
    let added =
        tokio::time::timeout(Duration::from_secs(20), super::super::actor::add_from(leecher.clone(), 0, magnet, at, factory, peers))
            .await
            .expect("its info arrived");
    let refused = added.err().map(|e| format!("{e:#}"));
    assert!(refused.as_deref().is_some_and(|e| e.contains("takes the name of a folder of Phantom's own")), "{refused:?}");
    let made: Vec<_> = std::fs::read_dir(&destination).unwrap().flatten().map(|e| e.path()).collect();
    assert!(made.is_empty(), "nothing made in the destination: {made:?}");
    leecher.stop().await;
    seeder.stop().await;
}

/// A file replaced by hand (another file at its path, not the one librqbit has open) is the person's: no
/// note names it, so a Move leaves it where it is (rules 1 and 7, ADR 0015) and carries the torrent's
/// own, which aren't read again.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_by_hand_is_left_where_it_is_by_a_move() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), many_pieces(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    // Paused: running, it's checked at once (rule 3, #1157).
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let a = dir.path().join("downloads/pack/a.bin");
    let anew = a.with_extension("new");
    std::fs::write(&anew, vec![1; PER_FILE * PIECE]).unwrap();
    std::fs::rename(&anew, &a).unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();

    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;

    assert_eq!(std::fs::read(&a).unwrap(), vec![1; PER_FILE * PIECE], "the person's file stays where it was");
    // Not carried: what's at its new path, if anything yet, is the torrent's download of it (#857).
    let there = std::fs::read(elsewhere.join("pack/a.bin")).ok();
    assert!(there.is_none_or(|b| b != vec![1; PER_FILE * PIECE]), "it wasn't carried");
    assert!(elsewhere.join("pack/b.bin").exists() && elsewhere.join("pack/c.bin").exists(), "the torrent's own were");
    engine.stop().await;
}

/// Q1 of step 5: a noted file edited in place is still the torrent's (its identity), so a Move
/// carries it; its time differs from its note, so it's checked there (rule 10), and its other bytes
/// stop the torrent at Files don't match (rule 2), with the bytes untouched.
#[tokio::test(flavor = "multi_thread")]
async fn a_noted_file_edited_in_place_is_carried_and_checked_there_to_files_dont_match() {
    use std::io::{Seek, Write};
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), many_pieces(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let a = dir.path().join("downloads/pack/a.bin");
    let mut file = std::fs::OpenOptions::new().write(true).open(&a).unwrap();
    file.seek(std::io::SeekFrom::Start(PIECE as u64)).unwrap();
    file.write_all(&vec![0xEE; PIECE]).unwrap();
    drop(file);
    let edited = std::fs::read(&a).unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();

    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;

    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(elsewhere.join("pack/a.bin")).unwrap(), edited, "carried, its bytes untouched");
    assert!(!a.exists(), "nothing left at the old place");
    engine.stop().await;
}

/// #517: a torrent's folder moved in Finder, then the torrent moved there: its own files are at
/// every new path, so nothing is copied, nothing is checked, and it seeds on.
#[tokio::test(flavor = "multi_thread")]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
async fn a_folder_moved_in_finder_then_the_torrent_moved_there_moves_nothing_and_seeds_unchecked() {
    use crate::platform::fs::MetadataExt;
    let pieces = 3 * PER_FILE;
    let dir = temp();
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let engine = engine_counting(dir.path(), reads.clone()).await;
    let id = add(&engine, &dir.path().join("downloads"), many_pieces(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(dir.path().join("downloads/pack"), elsewhere.join("pack")).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    let inodes = |dir: &Path| ["a.bin", "b.bin", "c.bin"].map(|n| crate::platform::fs::metadata(dir.join(n)).unwrap().ino());
    let before = inodes(&elsewhere.join("pack"));
    reads.store(0, Ordering::SeqCst);

    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;

    wait_for(&engine, id, Status::Seeding).await;
    let t = find(&engine, id).await;
    assert_eq!(t.location, Some(AbsolutePath::new(elsewhere.join("pack")).unwrap()));
    assert_eq!(t.content.unwrap().progress_bytes, Some((pieces * PIECE) as u64), "everything it had");
    assert_eq!(inodes(&elsewhere.join("pack")), before, "the same files: nothing copied");
    let read = reads.load(Ordering::SeqCst);
    assert!(read < pieces / 2, "sampled, not checked in full ({pieces} pieces): {read} reads");
    engine.stop().await;
}

/// Rule 5: a Move of a torrent Unchecked is refused until a Check, and nothing moves.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_while_unchecked_is_refused_and_nothing_moves() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = super::Opens(gate.clone());
    let engine = super::engine_gated(dir.path(), &gate).await;
    // Its first check is Phantom's own: cancelled, it's Unchecked (rule 5).
    gate.hold(true);
    let id = add(&engine, &dir.path().join("downloads"), super::valid_pack(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Checking).await;
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    gate.hold(false);
    wait_for(&engine, id, Status::Unchecked).await;
    let before = bytes_in(&dir.path().join("downloads"));
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();

    assert_eq!(refusal(engine.command(id, move_to(&elsewhere)).await), (id, TorrentRefusal::Unchecked));

    assert_eq!(bytes_in(&dir.path().join("downloads")), before, "nothing moved");
    assert!(bytes_in(&elsewhere).is_empty(), "nothing at the new place");
    assert_eq!(find(&engine, id).await.status, Status::Unchecked);
    engine.stop().await;
}
/// Rule 5, #843: the check after an undo is Phantom's, from Unchecked, so a Move or a Rename during it is
/// refused at once, as Checking, never queued behind it. The check is held at its gate, so the Move provably
/// lands during it; once it ends, the Move goes through.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_during_an_undos_check_is_refused_as_checking() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let engine = engine_gated(dir.path(), &gate).await;
    let _opens = Opens(gate.clone());
    let movies = dir.path().join("downloads/Movies");
    let id = add(&engine, &movies, complete_torrent_in(dir.path(), "downloads/Movies", 0).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let a = index_of(&engine, id, "a.bin").await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![a] }).await.unwrap();
    // The Move to Trash lets go of the file (rule 6): librqbit is then sampling the pieces it saved, and the
    // undo waits for that. Held before it's over, the sampling and so the undo would never end (#920).
    sampled(&engine, id).await;
    gate.hold(true);
    engine.undo().await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let before = bytes_in(&movies);
    assert_eq!(refusal(engine.command(id, move_to(&to)).await), (id, TorrentRefusal::Checking));
    assert_eq!(
        refusal(engine.command(id, TorrentCommand::Rename { name: proto::FileName::new("Renamed").unwrap(), clash: None }).await),
        (id, TorrentRefusal::Checking)
    );
    assert_eq!(bytes_in(&movies), before, "nothing moved");
    gate.hold(false);
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, move_to(&to)).await.expect("moved once the check is done");
    moved(&engine, id).await;
    engine.stop().await;
}

/// Waits until a step newer than `seq` has arrived.
async fn until_step_after(engine: &Engine, seq: u64) {
    for _ in 0..500 {
        if engine.inspect(|a| a.steps.machine().last_seq()).await > seq {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no step after {seq}");
}

/// The files of `bytes`, taken out of their `pack/` folder.
fn bytes_in_named(bytes: &BTreeMap<PathBuf, Vec<u8>>) -> BTreeMap<PathBuf, Vec<u8>> {
    bytes.iter().map(|(p, b)| (p.strip_prefix("pack").unwrap_or(p).to_owned(), b.clone())).collect()
}

// Several torrents (#270): the Moves of a selection run one after another, in the order asked.

/// A complete torrent called `name` of two files, in `downloads/<name>`, no two alike.
pub(super) async fn album(dir: &Path, name: &str, seed: usize) -> AddSource {
    let folder = dir.join("downloads").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let bytes: Vec<u8> = (0..2 * PIECE).map(|n| (n * 7 + seed * 31 + n / PIECE) as u8).collect();
    std::fs::write(folder.join("x.bin"), bytes.clone()).unwrap();
    std::fs::write(folder.join("y.bin"), bytes.iter().rev().copied().collect::<Vec<u8>>()).unwrap();
    // The torrent lists its files as the folder does, which tests take to be `x.bin` first: APFS
    // lists by name; elsewhere, written again the other way round if the folder lists `y.bin` first
    // (tmpfs lists the newest first).
    #[cfg(not(target_os = "macos"))]
    if std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().file_name() == "y.bin" {
        let (x, y) = (std::fs::read(folder.join("x.bin")).unwrap(), std::fs::read(folder.join("y.bin")).unwrap());
        std::fs::remove_file(folder.join("x.bin")).unwrap();
        std::fs::remove_file(folder.join("y.bin")).unwrap();
        std::fs::write(folder.join("y.bin"), y).unwrap();
        std::fs::write(folder.join("x.bin"), x).unwrap();
    }
    let options = librqbit::CreateTorrentOptions {
        name: None,
        trackers: vec!["http://127.0.0.1:1/announce".into()],
        piece_length: Some(PIECE as u32),
    };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let created = librqbit::create_torrent(&folder, options, &spawner).await.unwrap();
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

/// Three albums, seeding, in downloads: their ids, in the order they were added.
async fn three(dir: &Path, engine: &Engine) -> [u64; 3] {
    let mut ids = [0; 3];
    for (i, name) in ["A", "B", "C"].into_iter().enumerate() {
        ids[i] = add(engine, &dir.join("downloads"), album(dir, name, i).await, false).await.unwrap().id;
        wait_for(engine, ids[i], Status::Seeding).await;
    }
    ids
}

/// Moves of `ids` into `to`, asked as one: answered with those that failed.
fn moves_into(engine: &Engine, to: &Path, ids: &[u64]) -> tokio::task::JoinHandle<Result<Vec<(u64, Failure)>, Failure>> {
    let moves = ids.iter().map(|id| proto::MoveOf { id: *id, clash: None, name: None }).collect();
    tokio::spawn(engine.moves_later(AbsolutePath::new(to).unwrap(), moves))
}

fn at(dir: &Path, folder: &str, name: &str) -> PathBuf {
    dir.join(folder).join(name).join("x.bin")
}

/// Moves of three torrents, asked in this order, each into a folder of its own so the test can
/// hold the one under way: each starts only once the one before it ended, the rest saying Waiting
/// to move, which Cancel move and nothing else is offered on.
#[tokio::test(flavor = "multi_thread")]
async fn moves_run_one_after_another_in_the_order_asked_the_rest_waiting_to_move() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, c] = three(dir.path(), &engine).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    let [to_a, to_b, to_c] = ["to_a", "to_b", "to_c"].map(|n| dir.path().join(n));
    for to in [&to_a, &to_b, &to_c] {
        std::fs::create_dir_all(to).unwrap();
    }
    // The second's copy is held: the first goes through, the third can't start.
    super::super::trash::hold_under(&gate, &to_b);
    let mut answers = Vec::new();
    for (id, to) in [(a, &to_a), (b, &to_b), (c, &to_c)] {
        let before = engine.inspect(|a| a.steps.machine().last_seq()).await;
        answers.push(tokio::spawn(engine.command_later(id, move_to(to))));
        // Arrived: a step is numbered for it (a Move waiting its turn is on no lane).
        until_step_after(&engine, before).await;
    }

    until(&engine, b, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    assert!(at(dir.path(), "to_a", "A").exists() && !at(dir.path(), "downloads", "A").exists(), "the first moved");
    let (second, third) = (find(&engine, b).await, find(&engine, c).await);
    assert!(matches!(second.status, Status::Moving { .. }));
    assert!(matches!(third.status, Status::WaitingToMove { .. }), "the third waits for the second");
    assert_eq!(third.actions.get(Action::Move), &proto::Answer::Refused { why: TorrentRefusal::WaitingToMove });
    assert_eq!(third.actions.get(Action::CancelMove), &proto::Answer::Does);
    assert_eq!(second.actions.get(Action::CancelMove), &proto::Answer::Refused { why: TorrentRefusal::NotWaitingToMove });
    assert!(at(dir.path(), "downloads", "C").exists() && bytes_in(&to_c).is_empty(), "nothing of the third moved yet");

    super::super::trash::hold(&gate, false);
    for answer in answers {
        answer.await.unwrap().unwrap();
    }
    for id in [a, b, c] {
        moved(&engine, id).await;
    }
    assert!(["to_a", "to_b", "to_c"].iter().zip(["A", "B", "C"]).all(|(to, n)| at(dir.path(), to, n).exists()));
    assert!(!at(dir.path(), "downloads", "C").exists(), "the last moved too");
    engine.stop().await;
}

/// Cancel move takes a waiting Move out of the queue: its torrent stays where it is, its Move is
/// answered cancelled, the others go on; one that runs is no one's to cancel.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_waiting_move_takes_it_out_of_the_queue_and_the_others_go_on() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, c] = three(dir.path(), &engine).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let answers = moves_into(&engine, &to, &[a, b, c]);
    until(&engine, a, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    until(&engine, c, |s| matches!(s, Status::WaitingToMove { .. })).await;

    let (id, why) = refusal(engine.command(a, TorrentCommand::CancelMove).await);
    assert_eq!((id, why), (a, TorrentRefusal::NotWaitingToMove), "it runs");
    engine.command(b, TorrentCommand::CancelMove).await.unwrap();
    let cancelled = find(&engine, b).await;
    assert_eq!(cancelled.status, Status::Seeding, "back to what it was doing");
    assert_eq!(cancelled.actions.get(Action::Move), &proto::Answer::Does);

    super::super::trash::hold(&gate, false);
    let failed = answers.await.unwrap().unwrap();
    let [(who, Failure::Refused(proto::Refusal::Torrent { why, .. }))] = &failed[..] else { panic!("only B failed: {failed:?}") };
    assert_eq!(*who, b);
    assert!(matches!(why, TorrentRefusal::NotMoved { why: proto::NotMoved::Cancelled, .. }), "{why:?}");
    for id in [a, c] {
        moved(&engine, id).await;
    }
    assert!(at(dir.path(), "elsewhere", "A").exists() && at(dir.path(), "elsewhere", "C").exists());
    assert!(at(dir.path(), "downloads", "B").exists() && !at(dir.path(), "elsewhere", "B").exists(), "B stayed");
    engine.stop().await;
}

/// A Remove of a waiting torrent takes its Move out of the queue as it comes: it doesn't wait for
/// the moves before it.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_of_a_waiting_torrent_doesnt_wait_for_the_moves_before_it() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, _] = three(dir.path(), &engine).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let answers = moves_into(&engine, &to, &[a, b]);
    until(&engine, b, |s| matches!(s, Status::WaitingToMove { .. })).await;
    engine.command(b, TorrentCommand::Remove).await.unwrap();
    assert!(engine.listing().await.iter().all(|t| t.id != b), "removed while the first still moves");
    super::super::trash::hold(&gate, false);
    let failed = answers.await.unwrap().unwrap();
    assert_eq!(failed.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [b], "its Move was cancelled; the first moved");
    engine.stop().await;
}

/// ADR 0008: a shutdown puts back the move under way, and those not started don't happen: every
/// file is where it was, and each client hears why.
#[tokio::test(flavor = "multi_thread")]
async fn a_shutdown_puts_back_the_move_under_way_and_the_waiting_ones_never_start() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, c] = three(dir.path(), &engine).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    super::super::trash::hold(&gate, true);
    let _opens = OpensTrash(gate.clone());
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let answers = moves_into(&engine, &to, &[a, b, c]);
    until(&engine, a, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    until(&engine, c, |s| matches!(s, Status::WaitingToMove { .. })).await;
    let engine = Arc::new(engine);
    let stopping = tokio::spawn({
        let engine = engine.clone();
        async move { engine.stop().await }
    });
    stop_begun(&engine).await;
    super::super::trash::hold(&gate, false);
    stopping.await.unwrap();

    let failed = answers.await.unwrap().unwrap();
    assert_eq!(failed.len(), 3, "every client hears why: {failed:?}");
    for (id, failure) in &failed {
        match (*id == a, failure) {
            (
                true,
                Failure::Refused(proto::Refusal::Torrent {
                    why: TorrentRefusal::NotMoved { why: proto::NotMoved::Interrupted, .. }, ..
                }),
            ) => {}
            (false, Failure::Refused(proto::Refusal::Stopping)) => {}
            other => panic!("torrent {id}: {other:?}"),
        }
    }
    assert!(["A", "B", "C"].iter().all(|n| at(dir.path(), "downloads", n).exists()), "every file where it was");
    assert!(bytes_in(&to).is_empty(), "nothing left in the new folder");
}

/// One whose Move is refused at its turn (it's in that folder already) doesn't hold the queue: the
/// others move, and its client hears why.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_fails_at_its_turn_lets_the_rest_go_on() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, _, c] = three(dir.path(), &engine).await;
    let there = dir.path().join("there");
    std::fs::create_dir_all(&there).unwrap();
    let source = album(dir.path(), "D", 7).await;
    std::fs::rename(dir.path().join("downloads/D"), there.join("D")).unwrap();
    let b = add(&engine, &there, source, false).await.unwrap().id;
    wait_for(&engine, b, Status::Seeding).await;
    let failed = moves_into(&engine, &there, &[a, b, c]).await.unwrap().unwrap();
    let [(who, Failure::Refused(proto::Refusal::Torrent { why, .. }))] = &failed[..] else { panic!("only B failed: {failed:?}") };
    assert_eq!((*who, why), (b, &TorrentRefusal::AlreadyThere));
    for id in [a, c] {
        moved(&engine, id).await;
    }
    assert!(at(dir.path(), "there", "A").exists() && at(dir.path(), "there", "C").exists());
    engine.stop().await;
}

/// A clash is decided for each torrent before anything moves (`Request::Clashes`): those that
/// clash, in the order asked, each with its files; each Move then takes its own choice, and a
/// torrent whose clash isn't answered is refused at its turn without holding the others.
#[tokio::test(flavor = "multi_thread")]
async fn a_clash_is_found_for_each_torrent_and_each_move_takes_its_own_choice() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, c] = three(dir.path(), &engine).await;
    let elsewhere = dir.path().join("elsewhere");
    let (theirs_a, theirs_c) = (at(dir.path(), "elsewhere", "A"), at(dir.path(), "elsewhere", "C"));
    for theirs in [&theirs_a, &theirs_c] {
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(theirs, vec![9; 2 * PIECE]).unwrap();
    }
    let to = AbsolutePath::new(&elsewhere).unwrap();
    let found = engine.clashes(vec![a, b, c], to.clone(), Default::default()).await.unwrap();
    let paths = |found: &[proto::Clashing]| found.iter().map(|c| (c.id, proto::Found::paths(&c.files))).collect::<Vec<_>>();
    let files = |p: &PathBuf| vec![AbsolutePath::new(p).unwrap()];
    assert_eq!(paths(&found), [(a, files(&theirs_a)), (c, files(&theirs_c))], "A and C, not B");
    assert!([a, b, c].iter().all(|id| at(dir.path(), "downloads", ["A", "B", "C"][*id as usize - a as usize]).exists()), "nothing moved");

    let moves = vec![
        proto::MoveOf { id: a, clash: Some(proto::Answered::all(proto::Clash::Replace, found[0].files.clone())), name: None },
        proto::MoveOf { id: b, clash: None, name: None },
        proto::MoveOf { id: c, clash: None, name: None },
    ];
    let failed = engine.moved(to.clone(), moves).await.unwrap();
    let [(who, Failure::Refused(proto::Refusal::Torrent { why, .. }))] = &failed[..] else { panic!("only C failed: {failed:?}") };
    assert_eq!((*who, why), (c, &TorrentRefusal::Clash { files: found[1].files.clone() }), "unanswered, refused at its turn");
    for id in [a, b] {
        moved(&engine, id).await;
    }
    assert_ne!(std::fs::read(&theirs_a).unwrap(), vec![9; 2 * PIECE], "A's own over theirs");
    assert_eq!(std::fs::read(&theirs_c).unwrap(), vec![9; 2 * PIECE], "C's untouched");
    assert!(at(dir.path(), "downloads", "C").exists(), "C stayed");
    engine.stop().await;
}

/// `Clashes` for a Move under new names (#1019): what's at the name's paths in the folder clashes (as
/// the Move would be refused unanswered at its turn), a name that nothing is at doesn't, another listed
/// torrent's place is told with that torrent, and two torrents given one name clash with each other.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_under_a_new_name_clashes_with_what_is_at_that_name() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, c] = three(dir.path(), &engine).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let to = AbsolutePath::new(&elsewhere).unwrap();
    engine.command(c, move_to(&elsewhere)).await.unwrap();
    moved(&engine, c).await;
    let theirs = at(dir.path(), "elsewhere", "A (2)");
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, vec![9; 2 * PIECE]).unwrap();
    let named = |of: &[(u64, &str)]| {
        of.iter().map(|(id, n)| (*id, proto::FileName::new(*n).unwrap())).collect::<std::collections::BTreeMap<_, _>>()
    };
    let paths = |found: &[proto::Clashing]| found.iter().map(|c| (c.id, proto::Found::paths(&c.files), c.other)).collect::<Vec<_>>();

    let found = engine.clashes(vec![a], to.clone(), named(&[(a, "A (2)")])).await.unwrap();
    assert_eq!(paths(&found), [(a, vec![AbsolutePath::new(&theirs).unwrap()], None)], "something at the new name");
    assert!(engine.clashes(vec![a], to.clone(), named(&[(a, "A (3)")])).await.unwrap().is_empty(), "a free name");
    assert!(engine.clashes(vec![a], to.clone(), Default::default()).await.unwrap().is_empty(), "no name: its own, free");

    let found = engine.clashes(vec![a], to.clone(), named(&[(a, "C")])).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id, found[0].other), (a, Some(c)), "another torrent's place");

    let found = engine.clashes(vec![a, b], to.clone(), named(&[(a, "X"), (b, "X")])).await.unwrap();
    assert_eq!(found.iter().map(|f| (f.id, f.other)).collect::<Vec<_>>(), [(b, Some(a))], "the second is told as clashing with the first");

    // Asked as the Move is sent: nothing at the name is replaced unanswered, and the answer holds.
    let moves = vec![proto::MoveOf { id: a, clash: None, name: Some(proto::FileName::new("A (2)").unwrap()) }];
    let failed = engine.moved(to, moves).await.unwrap();
    assert!(matches!(only_failed(&failed, a), TorrentRefusal::Clash { .. }), "unanswered, refused at its turn");
    assert_eq!(std::fs::read(&theirs).unwrap(), vec![9; 2 * PIECE], "theirs untouched");
    engine.stop().await;
}

// A clash answer holds for what the person was shown (#270's review, blocking 1): what's in the new
// folder when a Move's turn comes is compared with what `Clashes` found when the person was asked.

/// The Moves of `ids` into `to`, sent as one, each answered `choice` for what `Clashes` finds now:
/// what a client sends once its dialogs are answered.
async fn answered_moves(
    engine: &Engine,
    to: &Path,
    ids: &[u64],
    choice: proto::Clash,
) -> tokio::task::JoinHandle<Result<Vec<(u64, Failure)>, Failure>> {
    let to = AbsolutePath::new(to).unwrap();
    let found = engine.clashes(ids.to_vec(), to.clone(), Default::default()).await.unwrap();
    let moves = ids
        .iter()
        .map(|id| proto::MoveOf {
            id: *id,
            clash: found.iter().find(|c| c.id == *id).map(|c| proto::Answered::all(choice, c.files.clone())),
            name: None,
        })
        .collect();
    tokio::spawn(engine.moves_later(to, moves))
}

/// Torrent `id`'s Move failed for `why`, and every other torrent's moved.
fn only_failed(failed: &[(u64, Failure)], id: u64) -> TorrentRefusal {
    let [(who, Failure::Refused(proto::Refusal::Torrent { why, .. }))] = failed else { panic!("only {id} failed: {failed:?}") };
    assert_eq!(*who, id);
    why.clone()
}

/// The reviewer's first probe: B clashes on `B/x.bin` and is answered Replace while A's copy runs;
/// meanwhile a file of the person's appears at `B/y.bin`. At B's turn it's refused with that path,
/// and nothing of the person's goes to the Trash: neither the new file nor the one Replace was
/// chosen for. B stays where it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_put_in_the_new_folder_while_a_move_waits_refuses_its_answered_clash() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, _] = three(dir.path(), &engine).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    let (theirs, appears) = (at(dir.path(), "elsewhere", "B"), dir.path().join("elsewhere/B/y.bin"));
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, b"theirs").unwrap();
    let answers = answered_moves(&engine, &to, &[a, b], proto::Clash::Replace).await;
    until(&engine, a, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    until(&engine, b, |s| matches!(s, Status::WaitingToMove { .. })).await;
    std::fs::write(&appears, b"new").unwrap();
    super::super::trash::hold(&gate, false);

    let failed = answers.await.unwrap().unwrap();
    assert_eq!(only_failed(&failed, b), TorrentRefusal::ClashChanged { path: AbsolutePath::new(&appears).unwrap() });
    moved(&engine, a).await;
    assert_eq!((std::fs::read(&theirs).unwrap(), std::fs::read(&appears).unwrap()), (b"theirs".to_vec(), b"new".to_vec()), "both stay");
    assert!(bytes_in(&dir.path().join("trash")).values().all(|b| b != b"theirs" && b != b"new"), "nothing of theirs in the Trash");
    assert!(at(dir.path(), "downloads", "B").exists(), "B stayed");
    assert_eq!(find(&engine, b).await.status, Status::Seeding);
    engine.stop().await;
}

/// Two torrents whose files take the same paths (two `A/`), both clashing with an old `A/x.bin`
/// and both answered with the same choice ("Apply to the remaining"). The first moves in; at the
/// second's turn what's there is the first's, not what the person was asked about, so it's
/// refused: Replace never sends the first's freshly moved files to the Trash, and Use existing
/// never takes them as the second's to check and write into. The first seeds its own bytes.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_never_replaces_or_takes_the_files_an_earlier_move_put_at_its_paths() {
    for choice in [proto::Clash::Replace, proto::Clash::UseExisting] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let other = dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        let first = album(dir.path(), "A", 1).await;
        std::fs::rename(dir.path().join("downloads/A"), other.join("A")).unwrap();
        let first = add(&engine, &other, first, false).await.unwrap().id;
        let second = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 2).await, false).await.unwrap().id;
        for id in [first, second] {
            wait_for(&engine, id, Status::Seeding).await;
        }
        let ours = bytes_in(&other.join("A"));
        let to = dir.path().join("elsewhere");
        let old = at(dir.path(), "elsewhere", "A");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, vec![9; 2 * PIECE]).unwrap();

        let failed = answered_moves(&engine, &to, &[first, second], choice).await.await.unwrap().unwrap();
        let why = only_failed(&failed, second);
        let paths = [old.clone(), to.join("A/y.bin")].map(|p| AbsolutePath::new(p).unwrap());
        assert!(matches!(&why, TorrentRefusal::AnothersFiles { path } if paths.contains(path)), "{choice:?}: {why:?}");
        moved(&engine, first).await;
        until(&engine, first, |s| *s != Status::Checking).await;
        let here = bytes_in(&to.join("A"));
        match choice {
            proto::Clash::Replace => assert_eq!(here, ours, "the first's own, untouched"),
            proto::Clash::Rename => unreachable!("not drawn here"),
            proto::Clash::UseExisting => {
                assert_eq!(here.get(Path::new("y.bin")), ours.get(Path::new("y.bin")), "the first's own, untouched");
                assert_eq!(here.get(Path::new("x.bin")), Some(&vec![9; 2 * PIECE]), "the old one it kept, not written by the second");
            }
        }
        assert_eq!(bytes_in(&dir.path().join("downloads/A")).len(), 2, "{choice:?}: the second stayed");
        assert_eq!(find(&engine, second).await.status, Status::Seeding, "{choice:?}");
        engine.stop().await;
    }
}

/// The re-review's case (#270, blocking 1): two `A/` torrents, and an old `elsewhere/A` holding an
/// exact copy of every file of the first. The first is answered Use existing and takes them as its
/// own, unchanged (the same inode, length and time as when the second was asked about them). At
/// the second's turn they're the first's files, so its Move is refused, whether it was answered
/// Replace or Use existing: nothing of the first's goes to the Trash, nor is taken as the second's
/// to write into. The first seeds its own bytes there and the second stays where it was; asked
/// again, its clash names the first, and its old answer is still refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_never_replaces_or_takes_the_files_an_earlier_move_took_as_they_were() {
    for choice in [proto::Clash::Replace, proto::Clash::UseExisting] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let other = dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        let first = album(dir.path(), "A", 1).await;
        std::fs::rename(dir.path().join("downloads/A"), other.join("A")).unwrap();
        let first = add(&engine, &other, first, false).await.unwrap().id;
        let second = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 2).await, false).await.unwrap().id;
        for id in [first, second] {
            wait_for(&engine, id, Status::Seeding).await;
        }
        let (ours, theirs) = (bytes_in(&other.join("A")), bytes_in(&dir.path().join("downloads/A")));
        let to = dir.path().join("elsewhere");
        std::fs::create_dir_all(to.join("A")).unwrap();
        for (path, bytes) in &ours {
            std::fs::write(to.join("A").join(path), bytes).unwrap();
        }
        let to_abs = AbsolutePath::new(&to).unwrap();
        let found = engine.clashes(vec![first, second], to_abs.clone(), Default::default()).await.unwrap();
        let answer = |i: usize, choice| Some(proto::Answered::all(choice, found[i].files.clone()));
        let moves = vec![
            proto::MoveOf { id: first, clash: answer(0, proto::Clash::UseExisting), name: None },
            proto::MoveOf { id: second, clash: answer(1, choice), name: None },
        ];

        let failed = engine.moved(to_abs.clone(), moves).await.unwrap();
        let why = only_failed(&failed, second);
        let paths = ["x.bin", "y.bin"].map(|f| AbsolutePath::new(to.join("A").join(f)).unwrap());
        assert!(matches!(&why, TorrentRefusal::AnothersFiles { path } if paths.contains(path)), "{choice:?}: {why:?}");
        moved(&engine, first).await;
        until(&engine, first, |s| *s != Status::Checking).await;
        assert_eq!(bytes_in(&to.join("A")), ours, "{choice:?}: the first's own, untouched");
        assert_eq!(find(&engine, first).await.status, Status::Seeding, "{choice:?}");
        assert_eq!(bytes_in(&dir.path().join("downloads/A")), theirs, "{choice:?}: the second stayed");
        assert_eq!(find(&engine, second).await.status, Status::Seeding, "{choice:?}");
        assert!(
            bytes_in(&dir.path().join("trash")).values().all(|b| !theirs.values().any(|t| t == b)),
            "{choice:?}: nothing of the second's in the Trash"
        );

        let asked = engine.clashes(vec![second], to_abs.clone(), Default::default()).await.unwrap();
        assert_eq!(asked.iter().map(|c| (c.id, c.other)).collect::<Vec<_>>(), [(second, Some(first))], "{choice:?}: the first's files");
        let again = engine.moved(to_abs, vec![proto::MoveOf { id: second, clash: answer(1, choice), name: None }]).await.unwrap();
        assert!(matches!(only_failed(&again, second), TorrentRefusal::AnothersFiles { .. }), "{choice:?}");
        engine.stop().await;
    }
}

/// The third review's case (#270, should fix 2): the first torrent's files, in `other/A`, were
/// deleted by hand, so nothing is at its paths. The second, which has the same paths, is moved
/// into `other` all the same: refused, as turning the first's files back on or checking it again
/// would write into the second's. The second stays where it was, seeding.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_never_lands_at_the_paths_of_another_torrent_whose_files_are_gone() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let first = album(dir.path(), "A", 1).await;
    std::fs::rename(dir.path().join("downloads/A"), other.join("A")).unwrap();
    let first = add(&engine, &other, first, false).await.unwrap().id;
    let second = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 2).await, false).await.unwrap().id;
    for id in [first, second] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    let theirs = bytes_in(&dir.path().join("downloads/A"));
    for file in ["x.bin", "y.bin"] {
        std::fs::remove_file(other.join("A").join(file)).unwrap();
    }

    let to = AbsolutePath::new(&other).unwrap();
    let failed = engine.moved(to, vec![proto::MoveOf { id: second, clash: None, name: None }]).await.unwrap();
    let why = only_failed(&failed, second);
    let paths = ["x.bin", "y.bin"].map(|f| AbsolutePath::new(other.join("A").join(f)).unwrap());
    assert!(matches!(&why, TorrentRefusal::AnothersFiles { path } if paths.contains(path)), "{why:?}");
    assert_eq!(bytes_in(&dir.path().join("downloads/A")), theirs, "the second stayed");
    assert_eq!(bytes_in(&other.join("A")).len(), 0, "nothing was put at the first's paths");
    assert_eq!(find(&engine, second).await.status, Status::Seeding);
    engine.stop().await;
}

/// The fourth review's case (#270, should fix 1): `Z`'s folder, `elsewhere/Z`, was deleted by hand,
/// so it isn't on disk. A plain Move of `z` into `elsewhere` is refused all the same: its paths are
/// `Z`'s on a drive that ignores case, however the folder is spelled.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_never_lands_at_the_paths_of_another_torrent_whose_folder_is_gone_in_another_case() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let z = album(dir.path(), "Z", 5).await;
    std::fs::rename(dir.path().join("downloads/Z"), elsewhere.join("Z")).unwrap();
    let z = add(&engine, &elsewhere, z, false).await.unwrap().id;
    let lower = add(&engine, &dir.path().join("downloads"), album(dir.path(), "z", 2).await, false).await.unwrap().id;
    for id in [z, lower] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    engine.command(z, TorrentCommand::Pause).await.unwrap();
    std::fs::remove_dir_all(elsewhere.join("Z")).unwrap();

    let to = AbsolutePath::new(&elsewhere).unwrap();
    let failed = engine.moved(to, vec![proto::MoveOf { id: lower, clash: None, name: None }]).await.unwrap();
    if tells_cases(dir.path()) {
        assert!(failed.is_empty() && elsewhere.join("z").exists(), "another folder: {failed:?}");
        return engine.stop().await;
    }
    let why = only_failed(&failed, lower);
    assert!(matches!(why, TorrentRefusal::AnothersFiles { .. }), "{why:?}");
    assert!(!elsewhere.join("z").exists(), "nothing was put there");
    assert_eq!(find(&engine, lower).await.status, Status::Seeding);
    engine.stop().await;
}

/// The re-review's probe (#270, 2): B is answered Use existing for `B/x.bin` in the new folder,
/// and while its other file copies, the person swaps that file for another. The Move doesn't take
/// the new one as B's: it goes back as a failed Move does, B where it was with its own files, and
/// nothing goes to the Trash, neither B's own `x.bin` nor the new file, which stays as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_file_swapped_while_the_move_copies_sends_the_move_back() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [_, b, _] = three(dir.path(), &engine).await;
    let ours = bytes_in(&dir.path().join("downloads/B"));
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    let kept = at(dir.path(), "elsewhere", "B");
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, b"theirs").unwrap();
    let answers = answered_moves(&engine, &to, &[b], proto::Clash::UseExisting).await;
    until(&engine, b, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    let swapped = dir.path().join("swapped");
    std::fs::write(&swapped, b"another").unwrap();
    std::fs::rename(&swapped, &kept).unwrap();
    super::super::trash::hold(&gate, false);

    let failed = answers.await.unwrap().unwrap();
    let why = proto::NotMoved::Taken { path: AbsolutePath::new(&kept).unwrap() };
    assert!(matches!(only_failed(&failed, b), TorrentRefusal::NotMoved { why: w, .. } if w == why), "{failed:?}");
    moved(&engine, b).await;
    assert_eq!(std::fs::read(&kept).unwrap(), b"another", "the new file, untouched");
    assert_eq!(bytes_in(&dir.path().join("downloads/B")), ours, "B back with its own files");
    assert!(bytes_in(&dir.path().join("trash")).is_empty(), "nothing in the Trash");
    assert_eq!(find(&engine, b).await.status, Status::Seeding);
    engine.stop().await;
}

/// The reviewer's probe for #270's review, 3: a Move waiting its turn holds no lane. B waits behind
/// A's copy; a Pause of B is carried out at once, not after A, and B still says Waiting to move.
/// Once A is over, B's Move runs, on the torrent as the Pause left it: paused where it's moved.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_for_a_torrent_waiting_to_move_is_carried_out_at_once() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, _] = three(dir.path(), &engine).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let answers = moves_into(&engine, &to, &[a, b]);
    until(&engine, a, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    until(&engine, b, |s| matches!(s, Status::WaitingToMove { .. })).await;

    let paused = tokio::time::timeout(Duration::from_secs(10), engine.command(b, TorrentCommand::Pause)).await;
    assert!(matches!(paused, Ok(Ok(()))), "answered while A still copies: {paused:?}");
    assert!(engine.inspect(move |actor| actor.steps.machine().idle(b)).await, "nothing left on B's lane");
    let waiting = find(&engine, b).await;
    assert!(matches!(waiting.status, Status::WaitingToMove { .. }), "{:?}", waiting.status);
    assert_eq!(waiting.actions.get(Action::Resume), &proto::Answer::Does, "paused already");

    super::super::trash::hold(&gate, false);
    assert!(answers.await.unwrap().unwrap().is_empty(), "both moved");
    moved(&engine, b).await;
    assert_eq!(find(&engine, b).await.actions.get(Action::Resume), &proto::Answer::Does, "moved as the Pause left it: stopped");
    assert!(at(dir.path(), "elsewhere", "B").exists());
    engine.stop().await;
}

/// #270's review, 2: an engine restart for new settings waits only for the Move under way (ADR
/// 0008). A moves, B and C wait their turn: the restart ends once A has moved, B and C still where
/// they were; a Cancel move of C meanwhile is answered at once, by the engine stopping. The next
/// engine runs B in its turn, and the Moves' client hears once it's moved, of C only, cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_for_new_settings_waits_only_for_the_move_under_way_and_the_next_engine_runs_the_rest() {
    let dir = temp();
    let old = engine(dir.path()).await;
    let [a, b, c] = three(dir.path(), &old).await;
    let gate = super::super::trash::Gate::default();
    holding(&old, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let answers = moves_into(&old, &to, &[a, b, c]);
    until(&old, a, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    until(&old, c, |s| matches!(s, Status::WaitingToMove { .. })).await;
    let old = Arc::new(old);
    let stopping = tokio::spawn({
        let old = old.clone();
        async move { old.stop_to_restart().await }
    });
    stop_begun(&old).await;
    let cancelled = tokio::time::timeout(Duration::from_secs(10), old.command(c, TorrentCommand::CancelMove)).await;
    assert!(matches!(cancelled, Ok(Ok(()))), "Cancel move while it restarts: {cancelled:?}");
    super::super::trash::hold(&gate, false);
    let carried = stopping.await.unwrap();
    assert!(at(dir.path(), "elsewhere", "A").exists(), "the one under way moved");
    assert!(at(dir.path(), "downloads", "B").exists() && !to.join("B").exists(), "B didn't start");
    assert!(!answers.is_finished(), "the Moves' client still waits, for B");
    drop(old);

    let next = engine(dir.path()).await;
    next.resume(carried).await;
    let failed = tokio::time::timeout(Duration::from_secs(30), answers).await.expect("answered once B moved").unwrap().unwrap();
    assert!(matches!(only_failed(&failed, c), TorrentRefusal::NotMoved { why: proto::NotMoved::Cancelled, .. }));
    moved(&next, b).await;
    assert!(at(dir.path(), "elsewhere", "B").exists() && !at(dir.path(), "downloads", "B").exists(), "B moved in the next engine");
    assert!(at(dir.path(), "downloads", "C").exists() && !to.join("C").exists(), "C stayed");
    next.stop().await;
}

/// #270's review, mutation 3: a Move is judged again on its torrent as it is at its turn. B's
/// destination goes away while B waits behind A's copy: at its turn B's Move is refused as its
/// destination isn't there, and nothing of it moves; A's goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_whose_destination_went_while_it_waited_is_refused_at_its_turn() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, _, _] = three(dir.path(), &engine).await;
    let (own, away) = (dir.path().join("own"), dir.path().join("own.away"));
    crate::platform::removable(&own);
    std::fs::create_dir_all(&own).unwrap();
    let source = album(dir.path(), "D", 7).await;
    std::fs::rename(dir.path().join("downloads/D"), own.join("D")).unwrap();
    let b = add(&engine, &own, source, false).await.unwrap().id;
    wait_for(&engine, b, Status::Seeding).await;
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold(&gate, true);
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    let answers = moves_into(&engine, &to, &[a, b]);
    until(&engine, a, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
    until(&engine, b, |s| matches!(s, Status::WaitingToMove { .. })).await;
    std::fs::rename(&own, &away).unwrap();
    let gone =
        move |a: &mut super::super::actor::Actor| matches!(a.torrents[&b].lifecycle.phase, lifecycle::Phase::DestinationUnavailable { .. });
    for _ in 0..500 {
        if engine.inspect(move |a| gone(a)).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.inspect(move |a| gone(a)).await, "its destination's gone, seen while it waits");
    super::super::trash::hold(&gate, false);

    let failed = tokio::time::timeout(Duration::from_secs(30), answers).await.expect("both answered").unwrap().unwrap();
    assert!(matches!(only_failed(&failed, b), TorrentRefusal::DestinationUnavailable { action: Action::Move, .. }));
    moved(&engine, a).await;
    assert!(!to.join("D").exists(), "nothing of B moved");
    assert_eq!(bytes_in(&away.join("D")).len(), 2, "B's files where they were");
    engine.stop().await;
}

// A clash's Rename… (#270, after #331): a Move under a new name lands at `to/name`, its own folder
// named so, checked at its turn as a Rename is.

/// Torrent `id`'s Move into `to` under `name`.
fn move_named(to: &Path, name: &str) -> TorrentCommand {
    let name = Some(proto::FileName::new(name).unwrap());
    TorrentCommand::Move { to: AbsolutePath::new(to).unwrap(), clash: None, name }
}

/// A's Move is held while B's waits behind it, under a new name: at B's turn B lands at
/// `elsewhere/B 2`, its files in it, and is listed by that name, the info's as its original one.
/// Nothing is left at its old place, nor made at its old name in the new folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_move_under_a_new_name_lands_at_that_name() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, _] = three(dir.path(), &engine).await;
    let ours = bytes_in(&dir.path().join("downloads/B"));
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    let (to_a, elsewhere) = (dir.path().join("to_a"), dir.path().join("elsewhere"));
    for to in [&to_a, &elsewhere] {
        std::fs::create_dir_all(to).unwrap();
    }
    super::super::trash::hold_under(&gate, &to_a);
    let first = tokio::spawn(engine.command_later(a, move_to(&to_a)));
    until(&engine, a, |s| matches!(s, Status::Moving { .. })).await;
    let second = tokio::spawn(engine.command_later(b, move_named(&elsewhere, "B 2")));
    until(&engine, b, |s| matches!(s, Status::WaitingToMove { .. })).await;

    super::super::trash::hold(&gate, false);
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    moved(&engine, b).await;
    assert_eq!(bytes_in(&elsewhere.join("B 2")), ours, "its own files, under the new name");
    assert!(!elsewhere.join("B").exists() && !dir.path().join("downloads/B").exists());
    let t = find(&engine, b).await;
    assert_eq!((t.name.as_deref(), t.original_name.as_deref()), (Some("B 2"), Some("B")));
    assert_eq!(t.status, Status::Seeding);
    engine.stop().await;
}

/// The new name is checked at the Move's turn, as a Rename's is: the person's file put at one of B's
/// paths under `elsewhere/B 2` while B waits is a clash then, unanswered: B's Move is refused with
/// it, and nothing is merged into the folder; B stays where it was, seeding.
#[tokio::test(flavor = "multi_thread")]
async fn something_put_at_the_new_name_while_the_move_waits_refuses_it_at_its_turn() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let [a, b, _] = three(dir.path(), &engine).await;
    let ours = bytes_in(&dir.path().join("downloads/B"));
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    let (to_a, elsewhere) = (dir.path().join("to_a"), dir.path().join("elsewhere"));
    for to in [&to_a, &elsewhere] {
        std::fs::create_dir_all(to).unwrap();
    }
    super::super::trash::hold_under(&gate, &to_a);
    let first = tokio::spawn(engine.command_later(a, move_to(&to_a)));
    until(&engine, a, |s| matches!(s, Status::Moving { .. })).await;
    let second = tokio::spawn(engine.command_later(b, move_named(&elsewhere, "B 2")));
    until(&engine, b, |s| matches!(s, Status::WaitingToMove { .. })).await;
    std::fs::create_dir_all(elsewhere.join("B 2")).unwrap();
    std::fs::write(elsewhere.join("B 2/x.bin"), b"theirs").unwrap();

    super::super::trash::hold(&gate, false);
    first.await.unwrap().unwrap();
    let (who, why) = refusal(second.await.unwrap());
    let path = AbsolutePath::new(elsewhere.join("B 2/x.bin")).unwrap();
    assert!(who == b && matches!(&why, TorrentRefusal::Clash { files } if proto::Found::paths(files) == [path]), "{why:?}");
    assert_eq!(bytes_in(&elsewhere.join("B 2")), BTreeMap::from([(PathBuf::from("x.bin"), b"theirs".to_vec())]), "nothing merged");
    assert_eq!(bytes_in(&dir.path().join("downloads/B")), ours, "B stayed");
    assert_eq!(find(&engine, b).await.status, Status::Seeding);
    engine.stop().await;
}

/// The fourth review's probe (#270): C's Move under the name `Q` into `elsewhere` is copying, so
/// its new paths, `elsewhere/Q/…`, are C's. D, already in `elsewhere`, is renamed `Q` meanwhile: it
/// is refused with C's path, nothing is made there for D.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_never_takes_the_paths_another_torrents_move_is_copying_to() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let d = album(dir.path(), "D", 4).await;
    std::fs::rename(dir.path().join("downloads/D"), elsewhere.join("D")).unwrap();
    let d = add(&engine, &elsewhere, d, false).await.unwrap().id;
    let c = add(&engine, &dir.path().join("downloads"), album(dir.path(), "C", 2).await, false).await.unwrap().id;
    for id in [c, d] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    let ours = bytes_in(&elsewhere.join("D"));
    let gate = super::super::trash::Gate::default();
    holding(&engine, true, Some(gate.clone())).await;
    let _opens = OpensTrash(gate.clone());
    super::super::trash::hold_under(&gate, &elsewhere);
    let copying = tokio::spawn(engine.command_later(c, move_named(&elsewhere, "Q")));
    until(&engine, c, |s| matches!(s, Status::Moving { .. })).await;

    let rename = TorrentCommand::Rename { name: proto::FileName::new("Q").unwrap(), clash: None };
    let why = refusal(engine.command(d, rename).await).1;
    // Which of C's files is named first depends on the drive's directory order (APFS sorts, ext4 doesn't).
    assert!(
        matches!(&why, TorrentRefusal::AnothersFiles { path: p }
            if p.parent() == Some(elsewhere.join("Q").as_path()) && ["x.bin", "y.bin"].iter().any(|f| p.file_name().is_some_and(|n| n == *f))),
        "{why:?}"
    );
    assert_eq!(bytes_in(&elsewhere.join("D")), ours, "D stayed");

    super::super::trash::hold(&gate, false);
    copying.await.unwrap().unwrap();
    assert_eq!(find(&engine, d).await.status, Status::Seeding);
    engine.stop().await;
}

/// The fourth review's nit (#270): two `A/` torrents of one selection, moved into an empty folder.
/// `Clashes` tells the second as clashing with the first's files-to-be, so the dialog offers it
/// Rename… and Cancel up front; the first isn't in it. Without a name the second is still refused
/// at its turn, after the first.
#[tokio::test(flavor = "multi_thread")]
async fn two_torrents_of_one_selection_with_the_same_paths_are_told_as_clashing() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    let target = dir.path().join("target");
    std::fs::create_dir_all(&target).unwrap();
    let second = album(dir.path(), "A", 2).await;
    std::fs::rename(dir.path().join("downloads/A"), dir.path().join("a2")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::rename(dir.path().join("a2"), other.join("A")).unwrap();
    let first = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 1).await, false).await.unwrap().id;
    let second = add(&engine, &other, second, false).await.unwrap().id;
    for id in [first, second] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    let to = AbsolutePath::new(&target).unwrap();

    let found = engine.clashes(vec![first, second], to.clone(), Default::default()).await.unwrap();
    assert_eq!(found.iter().map(|c| (c.id, c.other)).collect::<Vec<_>>(), [(second, Some(first))]);

    let moves = [first, second].map(|id| proto::MoveOf { id, clash: None, name: None }).to_vec();
    let failed = engine.moved(to, moves).await.unwrap();
    assert!(matches!(only_failed(&failed, second), TorrentRefusal::AnothersFiles { .. }));
    engine.stop().await;
}

/// The fourth review's nit (#270): Rename…'s field opens with a name that nothing is at in the
/// folder and no other torrent has a path at, as the disk is when it opens: `A (2)` is a folder
/// there, and another torrent's place is `A (3)`, so `A (4)`.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_name_skips_what_is_at_the_folder_and_what_other_torrents_have() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(other.join("A")).unwrap();
    std::fs::create_dir_all(other.join("A (2)")).unwrap();
    let third = album(dir.path(), "A (3)", 3).await;
    std::fs::rename(dir.path().join("downloads/A (3)"), other.join("A (3)")).unwrap();
    add(&engine, &other, third, false).await.unwrap();
    let a = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 1).await, false).await.unwrap().id;
    wait_for(&engine, a, Status::Seeding).await;

    let name = engine.free_name(a, AbsolutePath::new(&other).unwrap()).await.unwrap();
    assert_eq!(name.as_str(), "A (4)");
    engine.stop().await;
}

/// A torrent of one file gets its number before the extension.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_name_for_a_single_file_counts_before_the_extension() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("one (2).bin"), b"x").unwrap();
    let id = add(&engine, &dir.path().join("downloads"), super::renaming::one_file(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;

    let name = engine.free_name(id, AbsolutePath::new(&other).unwrap()).await.unwrap();
    assert_eq!(name.as_str(), "one (3).bin");
    engine.stop().await;
}

/// A one-file .torrent called `name`, written into the download dir: complete once added.
async fn one_file_named(dir: &Path, name: &str) -> AddSource {
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let bytes: Vec<u8> = (0..2 * PIECE).map(|n| (n * 13) as u8).collect();
    std::fs::write(downloads.join(name), bytes).unwrap();
    let options = librqbit::CreateTorrentOptions {
        name: None,
        trackers: vec!["http://127.0.0.1:1/announce".into()],
        piece_length: Some(PIECE as u32),
    };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let created = librqbit::create_torrent(&downloads.join(name), options, &spawner).await.unwrap();
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

/// The fifth review's blocking item (#270): `FreeName` for a torrent whose name ` (2)` pushes past
/// 255 bytes answers, with the stem cut to fit, rather than counting for ever. The request runs
/// under a timeout, so a loop fails the test and doesn't hang it.
async fn free_name_within(engine: &Engine, id: u64, to: &Path) -> Result<proto::FileName, Failure> {
    let ask = engine.free_name(id, AbsolutePath::new(to).unwrap());
    tokio::time::timeout(std::time::Duration::from_secs(10), ask).await.expect("FreeName never answered")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_free_name_for_a_long_folder_name_is_cut_to_fit() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let long = "L".repeat(252);
    let id = add(&engine, &dir.path().join("downloads"), album(dir.path(), &long, 1).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    std::fs::create_dir_all(other.join(&long)).unwrap();

    let name = free_name_within(&engine, id, &other).await.unwrap();
    assert_eq!(name.as_str(), format!("{} (2)", "L".repeat(251)));
    assert!(name.len() <= proto::FileName::MAX_BYTES);
    engine.stop().await;
}

/// A single file keeps its extension: the stem is what is cut.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_name_for_a_long_file_name_keeps_the_extension() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let long = format!("{}.bin", "f".repeat(251));
    assert_eq!(long.len(), 255);
    let id = add(&engine, &dir.path().join("downloads"), one_file_named(dir.path(), &long).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    std::fs::write(other.join(&long), b"x").unwrap();

    let name = free_name_within(&engine, id, &other).await.unwrap();
    assert_eq!(name.as_str(), format!("{} (2).bin", "f".repeat(247)));
    assert_eq!(name.len(), 255);
    engine.stop().await;
}

/// The cut falls on a character's edge: a name of two-byte letters is cut by a whole one.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_name_for_a_long_multibyte_name_is_cut_on_a_char_boundary() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let long = "é".repeat(126); // 252 bytes
    let id = add(&engine, &dir.path().join("downloads"), album(dir.path(), &long, 1).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    std::fs::create_dir_all(other.join(&long)).unwrap();

    let name = free_name_within(&engine, id, &other).await.unwrap();
    assert_eq!(name.as_str(), format!("{} (2)", "é".repeat(125)));
    assert!(name.len() <= proto::FileName::MAX_BYTES);
    engine.stop().await;
}

/// With every number up to the cap taken there is no suggestion, and it says so at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_name_gives_up_past_the_cap() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(other.join("A")).unwrap();
    for n in 2..=proto::FileName::MAX_NUMBER {
        std::fs::create_dir_all(other.join(format!("A ({n})"))).unwrap();
    }
    let id = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 1).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;

    assert!(free_name_within(&engine, id, &other).await.is_err());
    engine.stop().await;
}

/// The fifth review's probe (#270): a torrent whose folder is gone, spelled decomposed (`Cafe` and
/// U+0301), still holds its place against one spelled composed (`café`).
// macOS only: APFS keeps one name for both Unicode forms; Linux's drives tell them apart.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_gone_folder_is_the_same_place_in_another_unicode_form() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let nfd = "Cafe\u{301}";
    let first = album(dir.path(), nfd, 5).await;
    std::fs::rename(dir.path().join("downloads").join(nfd), elsewhere.join(nfd)).unwrap();
    let gone = add(&engine, &elsewhere, first, false).await.unwrap().id;
    let nfc = add(&engine, &dir.path().join("downloads"), album(dir.path(), "caf\u{e9}", 2).await, false).await.unwrap().id;
    for id in [gone, nfc] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    engine.command(gone, TorrentCommand::Pause).await.unwrap();
    std::fs::remove_dir_all(elsewhere.join(nfd)).unwrap();

    let to = AbsolutePath::new(&elsewhere).unwrap();
    let failed = engine.moved(to, vec![proto::MoveOf { id: nfc, clash: None, name: None }]).await.unwrap();
    assert!(matches!(only_failed(&failed, nfc), TorrentRefusal::AnothersFiles { .. }));
    engine.stop().await;
}

/// Two `A/` torrents: the first's files are in `other/A`. `Clashes` for a Move of the second into
/// `other` names the first, whose files are there; Replace and Use existing are refused as ever,
/// and a new name moves it in beside them, the first's files untouched.
#[tokio::test(flavor = "multi_thread")]
async fn another_torrents_files_are_told_with_that_torrent_and_a_new_name_moves_beside_them() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let first = album(dir.path(), "A", 1).await;
    std::fs::rename(dir.path().join("downloads/A"), other.join("A")).unwrap();
    let first = add(&engine, &other, first, false).await.unwrap().id;
    let second = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 2).await, false).await.unwrap().id;
    for id in [first, second] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    let (ours, theirs) = (bytes_in(&other.join("A")), bytes_in(&dir.path().join("downloads/A")));
    let to = AbsolutePath::new(&other).unwrap();

    let found = engine.clashes(vec![second], to.clone(), Default::default()).await.unwrap();
    let [proto::Clashing { id, files, other: whose }] = &found[..] else { panic!("one clash: {found:?}") };
    assert_eq!((*id, *whose), (second, Some(first)), "the first's files are there");
    assert!(!files.is_empty());
    for choice in [proto::Clash::Replace, proto::Clash::UseExisting] {
        let clash = Some(proto::Answered::all(choice, files.clone()));
        let failed = engine.moved(to.clone(), vec![proto::MoveOf { id: second, clash, name: None }]).await.unwrap();
        assert!(matches!(only_failed(&failed, second), TorrentRefusal::AnothersFiles { .. }), "{choice:?}");
    }

    let name = Some(proto::FileName::new("A (2)").unwrap());
    let failed = engine.moved(to, vec![proto::MoveOf { id: second, clash: None, name }]).await.unwrap();
    assert!(failed.is_empty(), "{failed:?}");
    moved(&engine, second).await;
    assert_eq!(bytes_in(&other.join("A (2)")), theirs, "the second's own, under its new name");
    assert_eq!(bytes_in(&other.join("A")), ours, "the first's untouched");
    let t = find(&engine, second).await;
    assert_eq!((t.name.as_deref(), t.status), (Some("A (2)"), Status::Seeding));
    assert_eq!(find(&engine, first).await.status, Status::Seeding);
    engine.stop().await;
}

/// #863, a replay that fails on master: a hard link of the person's, made at a file's new path
/// while a Move runs (after the plan found nothing there, before the file takes its place), is the
/// person's name, and stays. Here it's a link of the staged file itself (a Move on one drive renames
/// its files into staging, so the person's link of their own file is one of it), and a later file's
/// path is taken, which sends the move back. `moving::place` takes the link for the file landed
/// already and drops the staged name; the move going back then takes the person's name.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_hard_link_put_at_a_new_path_during_a_move_stays_when_the_move_goes_back() {
    let dir = temp();
    let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
    std::fs::create_dir_all(elsewhere.join("pack")).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    let mut names = ["a.bin", "b.bin", "c.bin"];
    let mut order = Vec::new();
    for name in names {
        order.push((index_of(&engine, id, name).await, name));
    }
    order.sort();
    names = [order[0].1, order[1].1, order[2].1];
    let gate = super::super::trash::Gate::default();
    super::super::trash::hold(&gate, true);
    let _opens = OpensTrash(gate.clone());
    let held = gate.clone();
    engine.inspect(move |a| a.hooks.move_hold = Hold { finish_gate: Some(held), ..Hold::default() }).await;

    let answer = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
    // Held just after the first file took its place: the other two are staged, not yet placed.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !super::super::trash::waiting(&gate) {
        assert!(!answer.is_finished(), "the move ended before it placed a file");
        assert!(std::time::Instant::now() < deadline, "the move never placed a file");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let staging = elsewhere.join(format!(".phantom-moving-{hash}/pack"));
    assert!(elsewhere.join("pack").join(names[0]).exists() && staging.join(names[1]).exists() && staging.join(names[2]).exists());
    // The person links the second file at its new path, and puts a file of their own at the third's.
    let link = elsewhere.join("pack").join(names[1]);
    std::fs::hard_link(staging.join(names[1]), &link).unwrap();
    let linked = std::fs::read(&link).unwrap();
    let mine = elsewhere.join("pack").join(names[2]);
    std::fs::write(&mine, b"mine").unwrap();
    super::super::trash::hold(&gate, false);

    let (_, why) = refusal(answer.await.unwrap());
    assert!(matches!(why, TorrentRefusal::NotMoved { why: proto::NotMoved::Taken { .. }, .. }), "{why:?}");
    moved(&engine, id).await;
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine", "the person's file, untouched");
    assert!(std::fs::read(&link).is_ok_and(|b| b == linked), "the person's hard link, still at its path");
    assert!(names.iter().all(|n| file(dir.path(), n).exists()), "the torrent's files, back where they were");
    engine.stop().await;
}

/// Rule 8: the person edits the torrent's files in place as a Move to another drive copies the first of
/// them. The edits are all kept: the first's original goes to the Trash, the others are copied edited.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_made_while_a_move_copies_is_never_erased() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    holding(&engine, true, Some(gate.clone())).await;
    let id = add(&engine, &dir.path().join("downloads"), many_pieces(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    super::super::trash::hold(&gate, true);
    let moving = engine.sent(id, move_to(&elsewhere)).await;
    held_at_the_gate(&gate).await;
    for name in ["a.bin", "b.bin", "c.bin"] {
        let file = std::fs::File::options().write(true).open(file(dir.path(), name)).unwrap();
        crate::platform::fs::FileExt::write_all_at(&file, &[0xee; 100], 50).unwrap();
    }
    let edited = bytes_in(&dir.path().join("downloads/pack"));
    super::super::trash::hold(&gate, false);
    moving.await.unwrap();
    moved(&engine, id).await;
    let (trashed, carried) = (bytes_in(&dir.path().join("trash")), bytes_in(&elsewhere.join("pack")));
    for (name, bytes) in &edited {
        assert!(trashed.values().chain(carried.values()).any(|b| b == bytes), "{name:?}: the edit is kept");
    }
    assert_eq!(trashed.len(), 1, "the one copied before its edit: {:?}", trashed.keys());
    assert!(!dir.path().join("downloads/pack").exists(), "nothing left in the old one");
    engine.stop().await;
}

/// #1157: a Move on one drive cut short by a crash, as its files are staged or as they take their places, waits
/// for the drive a start doesn't find: then it goes back, or ends, with every file.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_cut_short_waits_for_its_drive() {
    for placing in [false, true] {
        let dir = temp_taken_out();
        let (drive, unplugged) = (dir.path().join("drive"), dir.path().join("unplugged"));
        let (downloads, elsewhere) = (drive.join("downloads"), drive.join("elsewhere"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let (id, before) = {
            let gate = super::super::trash::Gate::default();
            let engine = engine(dir.path()).await;
            let id = add_to(&engine, complete_torrent(&drive).await, false, &downloads).await.unwrap().id;
            wait_for(&engine, id, Status::Seeding).await;
            let before = bytes_in(&downloads);
            let held = gate.clone();
            match placing {
                false => holding(&engine, false, Some(held)).await,
                true => engine.inspect(move |a| a.hooks.move_hold.finish_gate = Some(held)).await,
            }
            super::super::trash::hold(&gate, true);
            let moving = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
            held_at_the_gate(&gate).await;
            engine.kill().await;
            super::super::trash::abandon(&gate);
            let _ = moving.await;
            (id, before)
        };
        std::fs::rename(&drive, &unplugged).unwrap();
        let engine = engine(dir.path()).await;
        size_checks(&engine, 2).await;
        assert!(matches!(find(&engine, id).await.status, Status::DestinationUnavailable { .. }), "placing {placing}");
        std::fs::rename(&unplugged, &drive).unwrap();
        wait_for(&engine, id, Status::Seeding).await;
        let (there, not) = if placing { (&elsewhere, &downloads) } else { (&downloads, &elsewhere) };
        assert!(bytes_in(there) == before, "placing {placing}: {:?}", bytes_in(there).keys());
        assert!(bytes_in(not).is_empty(), "placing {placing}: {:?}", bytes_in(not).keys());
        assert!(bytes_in(&dir.path().join("trash")).is_empty(), "placing {placing}");
        engine.stop().await;
    }
}

/// #1157: the drive a Move copies to goes meanwhile: the torrent goes on where it was, and what was copied goes
/// once the drive is back, or as the torrent is moved there again, if that's sooner (no size check yet).
#[tokio::test(flavor = "multi_thread")]
async fn what_a_move_copied_to_a_drive_that_went_goes_once_its_back() {
    for at_once in [false, true] {
        let dir = temp_taken_out();
        let (drive, unplugged) = (dir.path().join("drive"), dir.path().join("unplugged"));
        let (downloads, elsewhere) = (dir.path().join("downloads"), drive.join("elsewhere"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let engine = engine_size_checking_every(dir.path(), if at_once { Duration::from_secs(3600) } else { SIZE_CHECK_EVERY }).await;
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads);
        let gate = super::super::trash::Gate::default();
        holding(&engine, true, Some(gate.clone())).await;
        super::super::trash::hold(&gate, true);
        let moving = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
        held_at_the_gate(&gate).await;
        assert!(!bytes_in(&elsewhere).is_empty(), "copying");
        std::fs::rename(&drive, &unplugged).unwrap();
        super::super::trash::hold(&gate, false);
        assert!(moving.await.unwrap().is_err(), "not moved");
        wait_for(&engine, id, Status::Seeding).await;
        std::fs::rename(&unplugged, &drive).unwrap();
        if !at_once {
            until_actor(&engine, "what was copied goes", move |a| a.torrents[&id].record.phase.moving().is_none()).await;
            assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
            wait_for(&engine, id, Status::Seeding).await;
        }
        engine.command(id, move_to(&elsewhere)).await.unwrap();
        wait_for(&engine, id, Status::Seeding).await;
        assert!(bytes_in(&elsewhere) == before, "at once {at_once}: {:?}", bytes_in(&elsewhere).keys());
        assert!(bytes_in(&dir.path().join("trash")).is_empty(), "at once {at_once}");
        engine.stop().await;
    }
}

/// #1932: a drive with no exclusive rename (exFAT) takes every file twice, its staged copy and the one
/// landed from it, even within the drive: a Move or a Rename that fits once and not twice is refused
/// before anything is copied, and goes once twice fits.
// macOS only: the disk is an image `hdiutil` makes.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_move_onto_exfat_needs_room_for_every_file_twice() {
    let dir = temp();
    let Some(disk) = SmallDisk::of(dir.path(), "16m", "ExFAT") else { return };
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), many_pieces(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let size = (3 * PER_FILE * PIECE) as u64;
    let elsewhere = disk.mount.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let filler = disk.mount.join("filler");
    // Leaves room for the torrent once and a half.
    let fill = |disk: &SmallDisk| {
        std::fs::write(&filler, vec![1; (disk.free() - size * 3 / 2) as usize]).unwrap();
    };
    let full = |refused: Result<_, _>| {
        let (_, why) = refusal(refused);
        let (TorrentRefusal::NotMoved { why, .. } | TorrentRefusal::NotRenamed { why, .. }) = why else { panic!("{why:?}") };
        assert_eq!(why, proto::NotMoved::DiskFull);
    };

    // Whether it got past the room check, to copy.
    let began = async |engine: &Engine| engine.inspect(move |a| a.hooks.planned_leaves.remove(&id).is_some()).await;
    fill(&disk);
    full(engine.command(id, move_to(&elsewhere)).await);
    assert!(!began(&engine).await, "refused before anything is copied");
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing copied, nothing left of the try");

    std::fs::remove_file(&filler).unwrap();
    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;

    // Within the drive too: nothing there can be renamed into staging.
    fill(&disk);
    began(&engine).await;
    full(engine.command(id, rename("other")).await);
    assert!(!began(&engine).await, "refused before anything is copied");
    // No staging folder left of the try: `._pack` is macOS's own, on exFAT.
    let mut left: Vec<_> = std::fs::read_dir(&elsewhere).unwrap().map(|e| e.unwrap().file_name()).collect();
    left.retain(|name| !name.to_string_lossy().starts_with("._"));
    assert_eq!(left, ["pack"]);

    std::fs::remove_file(&filler).unwrap();
    engine.command(id, rename("other")).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert!(elsewhere.join("other/a.bin").is_file());
    engine.stop().await;
}

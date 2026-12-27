//! #374, gate PR 6: the gate denies by default. A file at a torrent's path is opened for writing only
//! if its note names it, nothing was there and it's made now, it's empty with no note, the check that
//! opened it found enough of it, or the person chose Replace. Anything else stops the
//! torrent in Files don't match, and nothing writes into it. One named test per case, against a real
//! engine and a local seeder.

use super::super::notes::Why;
use super::checks::{as_it_is, bytes, pack};
use super::*;

const PIECE: usize = 16384;

/// The torrent's `file` (three pieces), with its first piece only and the person's bytes after it.
fn one_piece_of(file: &[u8]) -> Vec<u8> {
    [&file[..PIECE], &bytes(2 * PIECE, 0xa5)].concat()
}

async fn notes(engine: &Engine, id: u64) -> std::collections::BTreeMap<usize, super::super::notes::Note> {
    engine.inspect(move |a| a.torrents[&id].record.notes.clone()).await
}

/// Each file's (path, missing, mismatched), by path.
async fn marks(engine: &Engine, id: u64) -> Vec<(String, bool, bool)> {
    let mut marks: Vec<_> =
        engine.details(id).await.unwrap().files.iter().map(|f| (f.path.to_string_lossy().into_owned(), f.missing, f.mismatched)).collect();
    marks.sort();
    marks
}

/// The files the trash in `dir` holds, by their bytes.
pub(super) fn trashed(dir: &Path) -> Vec<Vec<u8>> {
    let mut found = Vec::new();
    let mut folders = vec![dir.join("trash")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => folders.push(entry.path()),
                Ok(_) => found.push(std::fs::read(entry.path()).unwrap()),
                Err(_) => {}
            }
        }
    }
    found
}

/// An add over the person's files of the torrent's size, none of their pieces the torrent's: Files
/// don't match, both marked, and nothing is written, after a Check too; a Resume asks first (rule 4).
#[tokio::test(flavor = "multi_thread")]
async fn an_add_over_files_that_dont_match_stops_and_writes_nothing() {
    let dir = temp();
    let (_seeder, source, _, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    for name in ["a.bin", "b.bin"] {
        std::fs::write(downloads.join("pack").join(name), bytes(3 * PIECE, 0x5a)).unwrap();
    }
    let was = [as_it_is(&file(dir.path(), "a.bin")), as_it_is(&file(dir.path(), "b.bin"))];
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(marks(&engine, id).await, [("a.bin".into(), false, true), ("b.bin".into(), false, true)]);
    assert!(notes(&engine, id).await.is_empty(), "neither is noted");
    for command in [TorrentCommand::Check, TorrentCommand::Resume] {
        let sent = engine.command(id, command.clone()).await;
        match command {
            TorrentCommand::Resume => assert!(matches!(refusal_of(sent.unwrap_err()), TorrentRefusal::AsksFirst { .. }), "it asks first"),
            _ => sent.unwrap(),
        }
        wait_for(&engine, id, Status::FilesDontMatch).await;
        settled(&engine).await;
        assert_eq!([as_it_is(&file(dir.path(), "a.bin")), as_it_is(&file(dir.path(), "b.bin"))], was, "{command:?}: as they were");
    }
    engine.stop().await;
}

/// The gate's first case: the file its note names is written. Noted Matched by the check that read
/// it whole, it seeds; downloaded, the one it made is noted Made and written as it runs.
#[tokio::test(flavor = "multi_thread")]
async fn the_gate_writes_the_file_its_note_names() {
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (ia, ib) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let noted = notes(&engine, id).await;
    assert_eq!((noted[&ia].why, noted[&ib].why), (Why::Matched, Why::Made), "a read whole, b made");
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a && std::fs::read(file(dir.path(), "b.bin")).unwrap() == b);
    engine.stop().await;
}

/// An engine whose adds reach the actor only once librqbit's first check of them is over, as on a
/// loaded machine, where a small torrent's check can end before the actor first sees it.
async fn engine_seeing_adds_checked(dir: &Path) -> Engine {
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: SIZE_CHECK_EVERY,
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.join("trash"), Default::default(), Default::default()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto = Arc::new(|session, id, add, destination, factory| {
        Box::pin(async move {
            let added = super::super::actor::add_into(session, id, add, destination, factory).await?;
            if let librqbit::AddTorrentResponse::Added(_, handle) = &added.0 {
                let deadline = std::time::Instant::now() + Duration::from_secs(20);
                while matches!(handle.stats().state, librqbit::TorrentStatsState::Initializing { .. }) {
                    assert!(std::time::Instant::now() < deadline, "librqbit's check never ended");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            Ok(added)
        })
    });
    Engine::start_with(config, add_into, Default::default(), super::super::Probes::real()).await.unwrap()
}

/// An add whose check librqbit ended before the actor first saw it (its info arrives with the check
/// over) notes the files that check read, as any check's end does: the torrent's own complete files
/// are written, and it seeds, rather than its files not matching.
#[tokio::test(flavor = "multi_thread")]
async fn an_add_whose_check_ended_before_the_actor_saw_it_notes_the_files_it_read() {
    let dir = temp();
    let source = complete_torrent(dir.path()).await;
    let engine = engine_seeing_adds_checked(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let noted = notes(&engine, id).await;
    assert!(noted.len() == 3 && noted.values().all(|n| n.why == Why::Matched), "each read whole: {noted:?}");
    engine.stop().await;
}

/// An engine that never polls librqbit (once an hour): it learns of a check's end from librqbit alone.
async fn engine_never_polling(dir: &Path) -> Engine {
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: SIZE_CHECK_EVERY,
        poll_every: Duration::from_secs(3600),
        trash: super::super::trash::into(dir.join("trash"), Default::default(), Default::default()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto =
        Arc::new(|session, id, add, destination, factory| Box::pin(super::super::actor::add_into(session, id, add, destination, factory)));
    Engine::start_with(config, add_into, Default::default(), super::super::Probes::real()).await.unwrap()
}

/// Whether torrent `id` was started in librqbit with each of its files noted Matched.
async fn started_matched(engine: &Engine, id: u64, starts: u32) -> bool {
    engine
        .inspect(move |a| {
            let t = &a.torrents[&id];
            t.started >= starts && t.record.notes.len() == 3 && t.record.notes.values().all(|n| n.why == Why::Matched)
        })
        .await
}

/// The class behind four bugs: the files a check reads are noted as librqbit's check ends, not as the
/// actor sees the torrent go from Checking to done, which a small torrent's check on a fast disk can
/// be over before. With no poll to see either, each check (an add's first, a Check, one librqbit runs
/// by itself as nothing of the torrent is saved at a start) notes the torrent's own complete files,
/// and it's let run.
#[tokio::test(flavor = "multi_thread")]
async fn every_check_notes_what_it_read_as_librqbit_ends_it_unseen() {
    let dir = temp();
    let source = complete_torrent(dir.path()).await;
    let engine = engine_never_polling(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    started(&engine, id, 1).await;
    // Noted again from nothing: a Check notes each file it reads.
    engine.inspect(move |a| a.torrents.get_mut(&id).unwrap().record.notes.clear()).await;
    engine.command(id, TorrentCommand::Check).await.unwrap();
    started(&engine, id, 2).await;
    let hash = engine.inspect(move |a| a.torrents[&id].record.info_hash.clone()).await;
    engine.stop().await;
    // Nothing of it saved at the next start: librqbit checks it by itself.
    super::super::bitv::forget(&super::super::bitv::path(&dir.path().join("data/session"), &hash));
    let engine = engine_never_polling(dir.path()).await;
    started(&engine, id, 1).await;
    engine.stop().await;
}

/// Waits until torrent `id` was started in librqbit `starts` times, with each of its files noted
/// Matched.
async fn started(engine: &Engine, id: u64, starts: u32) {
    for _ in 0..2000 {
        if started_matched(engine, id, starts).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never started with its files noted (start {starts})");
}

/// Rules 6 and 10, #961: a check notes what it read as it was before it read, a new torrent's first
/// check at its add too. A file whose time changes while the check ends is noted with the time it had
/// when the check began, so the next start compares it with its note, finds it differs, and checks the
/// torrent. Noted as the write left it, nothing would ever see the write. Its bytes are left as they
/// were: librqbit samples pieces at random as it resumes, which would find an edited one by chance.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_written_while_a_check_ends_differs_from_its_note_at_the_next_start() {
    side_by_side(2, [false, true], |at_add| async move {
        let case = format!("at its add {at_add}");
        let dir = temp();
        let (_seeder, source, a, b) = pack(dir.path()).await;
        let downloads = dir.path().join("downloads");
        std::fs::create_dir_all(downloads.join("pack")).unwrap();
        std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
        std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
        // Made two minutes ago, so the write below moves its time forward and still into the past. Set back
        // past its birth, APFS would move that too: another file, which the running engine checks at once.
        let made = std::fs::OpenOptions::new().write(true).open(downloads.join("pack/a.bin")).unwrap();
        made.set_modified(std::time::SystemTime::now() - Duration::from_secs(120)).unwrap();
        let engine = engine(dir.path()).await;
        engine.inspect(move |a| a.hooks.noting_held = at_add).await;
        let id = add(&engine, &downloads, source, false).await.unwrap().id;
        if !at_add {
            wait_for(&engine, id, Status::Seeding).await;
            engine.inspect(|a| a.hooks.noting_held = true).await;
            engine.command(id, TorrentCommand::Check).await.unwrap();
        }
        for _ in 0..2000 {
            if engine.inspect(move |a| a.check_over_unnoted(id)).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(engine.inspect(move |a| a.check_over_unnoted(id)).await, "librqbit's check never ended, {case}");
        // Written after it read, before it's noted. A time in the past: one ahead of the clock is never kept.
        let written = std::fs::OpenOptions::new().write(true).open(file(dir.path(), "a.bin")).unwrap();
        written.set_modified(written.metadata().unwrap().modified().unwrap() + Duration::from_secs(60)).unwrap();
        let (noted, noting) = std::sync::mpsc::channel();
        engine.inspect(move |a| a.release_noting(id, move || noted.send(()).unwrap())).await;
        noting.recv().unwrap();
        // What the running engine makes of the write has been made by the stop: a size check sees it, and a
        // check that starts has ended. An edit in place is left to the next start (rule 10).
        size_checks(&engine, 1).await;
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
        let gate = Arc::new(super::super::files::Gate::default());
        gate.hold(true);
        let again = super::start::engine_at(dir.path(), &gate, super::start::Ticks::Usual).await;
        // The start's check reads, and waits at the gate: the event it means. Not the row's Checking, which a
        // loaded runner showed late or not before the gate opened (#1209).
        for _ in 0..3000 {
            if gate.waiting() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(gate.waiting(), "the start never checked the torrent, {case}");
        gate.hold(false);
        wait_for(&again, id, Status::Seeding).await;
        again.stop().await;
    })
    .await;
}

/// A check ends with librqbit writing a file (its slot busy) as the person's file takes its place:
/// what's at the path now isn't the file the check read, so it's neither noted nor found not the
/// torrent's. The next check must clear the bar: holding one piece of three, it doesn't match, and
/// nothing writes into it.
///
/// The person's file takes its place in the step that ends the check, and no regular size check runs:
/// one that came first saw the file replaced and checked it, a check that waits for the busy file,
/// so the end of the first was never noted and the test waited for it forever (#1266).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_busy_as_a_check_ends_is_judged_by_the_next_check() {
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let engine = engine_size_checking_every(dir.path(), Duration::from_secs(3600)).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.inspect(|a| a.hooks.noting_held = true).await;
    engine.command(id, TorrentCommand::Check).await.unwrap();
    for _ in 0..2000 {
        if engine.inspect(move |a| a.check_over_unnoted(id)).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.inspect(move |a| a.check_over_unnoted(id)).await, "librqbit's check never ended");
    let storage = engine.inspect(move |a| (a.factory.storage().clone(), a.torrents[&id].record.info_hash.clone())).await;
    let (writing, held) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let busy = std::thread::spawn(move || {
        storage.0.writing(&storage.1, || {
            writing.send(()).unwrap();
            let _ = released.recv();
        })
    });
    held.recv().unwrap();
    let (path, theirs) = (file(dir.path(), "a.bin"), dir.path().join("theirs.bin"));
    std::fs::write(&theirs, one_piece_of(&a)).unwrap();
    // Noted with the file still busy, which librqbit lets go of right after. The end of the check is
    // told first: the watcher's news of the file comes after it.
    let at = path.clone();
    engine
        .inspect(move |a| {
            a.release_noting(id, move || {
                let _ = release.send(());
            });
            std::fs::rename(&theirs, &at).unwrap();
        })
        .await;
    let was = as_it_is(&path);
    busy.join().unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    polls(&engine, 2).await;
    assert_eq!(as_it_is(&path), was, "the person's file as it was");
    engine.stop().await;
}

/// The gate's second case: nothing at its path, the file is made there (`O_EXCL`), noted Made, and
/// downloaded into.
#[tokio::test(flavor = "multi_thread")]
async fn the_gate_makes_a_file_where_none_is() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let ia = index_of(&engine, id, "a.bin").await;
    assert_eq!(notes(&engine, id).await[&ia].why, Why::Made);
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a);
    engine.stop().await;
}

/// The gate's third case: an empty file at its path, with no note, is no one's yet (ADR 0015, rule 2): the
/// check takes it for the torrent's, and it's downloaded into: noted Made, as Phantom lengthened it (#1407).
#[tokio::test(flavor = "multi_thread")]
async fn the_gate_downloads_into_an_empty_file_with_no_note() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), []).unwrap();
    let ino = as_it_is(&file(dir.path(), "a.bin")).unwrap().0;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let ia = index_of(&engine, id, "a.bin").await;
    assert_eq!(as_it_is(&file(dir.path(), "a.bin")).unwrap().0, ino, "the same file, written");
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a);
    assert_eq!(notes(&engine, id).await[&ia].why, Why::Made);
    engine.stop().await;
}

/// Rule 2 (ADR 0015): a file at its path with a piece of the torrent's and other bytes after it isn't
/// the torrent's, though that piece matches: Files don't match, and nothing is written into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_a_piece_of_the_torrents_and_other_bytes_doesnt_match() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), one_piece_of(&a)).unwrap();
    let was = as_it_is(&file(dir.path(), "a.bin"));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(as_it_is(&file(dir.path(), "a.bin")), was, "as the person left it");
    let ia = index_of(&engine, id, "a.bin").await;
    assert!(!notes(&engine, id).await.contains_key(&ia), "not noted");
    engine.stop().await;
}

/// A piece made of zero bytes alone proves nothing of whose a file is: any file of zeros holds it
/// (ADR 0015, Q2: it counts as zeros, not as a match). The person's file of zeros at the path of a
/// torrent's file whose first piece is zeros: the check finds that piece hashing, but it doesn't
/// count, so the file doesn't match (Z1), and nothing writes into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_of_zeros_doesnt_match_a_torrent_with_a_piece_of_zeros() {
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let a = [vec![0; PIECE], bytes(2 * PIECE, 3)].concat();
    std::fs::write(seeded.join("a.bin"), &a).unwrap();
    std::fs::write(seeded.join("b.bin"), bytes(3 * PIECE, 5)).unwrap();
    let (_seeder, torrent, _, _) = seed(dir.path(), &seeded, PIECE as u32).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), vec![0; 3 * PIECE]).unwrap();
    let was = as_it_is(&file(dir.path(), "a.bin"));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(as_it_is(&file(dir.path(), "a.bin")), was, "the person's file of zeros as it was");
    assert_eq!(marks(&engine, id).await[0], ("a.bin".into(), false, true));
    engine.stop().await;
}

/// A file replaced by hand, once the torrent had it whole, by one with a piece of the torrent's and other
/// bytes after it: Files don't match (rule 2), though that piece matches, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_by_one_holding_other_bytes_doesnt_match() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let new = dir.path().join("new.bin");
    std::fs::write(&new, one_piece_of(&a)).unwrap();
    std::fs::rename(&new, file(dir.path(), "a.bin")).unwrap();
    let was = as_it_is(&file(dir.path(), "a.bin"));
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert!(matches!(refusal_of(engine.command(id, TorrentCommand::Resume).await.unwrap_err()), TorrentRefusal::AsksFirst { .. }));
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(as_it_is(&file(dir.path(), "a.bin")), was, "as the person left it");
    assert_eq!(marks(&engine, id).await[0], ("a.bin".into(), false, true));
    engine.stop().await;
}

/// Rule 2 and Q1 (ADR 0015): librqbit writes a piece 16 KiB at a time, so a download put back leaves a
/// piece half-written, a block of zeros in it: not downloaded yet, not other bytes. With pieces of 64
/// KiB, a file with piece 0 whole and piece 1 half written resumes: noted Matched, and the rest is
/// downloaded into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_half_downloaded_file_put_back_resumes_with_pieces_of_several_blocks() {
    const BIG: usize = 4 * PIECE;
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let a = [bytes(BIG, 3), bytes(BIG, 4)].concat();
    std::fs::write(seeded.join("a.bin"), &a).unwrap();
    std::fs::write(seeded.join("b.bin"), bytes(2 * BIG, 5)).unwrap();
    let (_seeder, torrent, _, _) = seed(dir.path(), &seeded, BIG as u32).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    // Piece 0 whole, piece 1 two blocks of four.
    let half = [&a[..BIG + 2 * PIECE], &vec![0; 2 * PIECE][..]].concat();
    std::fs::write(downloads.join("pack/a.bin"), half).unwrap();
    let ino = as_it_is(&file(dir.path(), "a.bin")).unwrap().0;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let ia = index_of(&engine, id, "a.bin").await;
    assert_eq!(notes(&engine, id).await[&ia].why, Why::Matched);
    assert_eq!(as_it_is(&file(dir.path(), "a.bin")).unwrap().0, ino, "the same file, written");
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a, "downloaded into");
    engine.stop().await;
}

/// A torrent checked at a start because files not its own sit at its paths, which leave before its
/// check ends: the check found nothing there, so nothing is had of them and nothing names them, and
/// it downloads its own into the empty paths, as after any check (ADR 0014: Check decides; the gate
/// makes a file where none is). Missing files is for a file had and gone as no check has read it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_check_of_files_not_its_own_that_leave_before_it_ends_downloads_its_own_into_the_empty_paths() {
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
    drop(engine);
    for name in ["a.bin", "b.bin"] {
        let (path, theirs) = (file(dir.path(), name), dir.path().join("theirs.bin"));
        std::fs::write(&theirs, bytes(3 * PIECE, 0x5a)).unwrap();
        std::fs::rename(&theirs, &path).unwrap();
    }
    let (trash, checks) = (super::super::trash::Gate::default(), Arc::new(super::super::files::Gate::default()));
    checks.hold(true);
    let engine = engine_held(dir.path(), &trash, &checks).await;
    for _ in 0..2000 {
        if checks.waiting() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(checks.waiting(), "never checked at the start");
    for name in ["a.bin", "b.bin"] {
        std::fs::remove_file(file(dir.path(), name)).unwrap();
    }
    checks.hold(false);
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a && std::fs::read(file(dir.path(), "b.bin")).unwrap() == b);
    let noted = notes(&engine, id).await;
    assert!(noted.values().all(|n| n.why == Why::Made), "made anew: {noted:?}");
    engine.stop().await;
}

/// The gate's fifth case: Replace moves the person's file to the Trash, whole, makes an
/// empty one in its place noted Chosen, and the torrent downloads its own into it. Then it's refused:
/// its files match.
#[tokio::test(flavor = "multi_thread")]
async fn replace_moves_the_persons_file_to_the_trash_and_downloads_the_torrents() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let theirs = bytes(3 * PIECE, 0x5a);
    std::fs::write(downloads.join("pack/a.bin"), &theirs).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let ia = index_of(&engine, id, "a.bin").await;
    engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
    assert_eq!(trashed(dir.path()), [theirs], "the person's, whole, in the Trash");
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a);
    assert_eq!(notes(&engine, id).await[&ia].why, Why::Chosen);
    let again = engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap_err();
    assert_eq!(refusal_of(again), TorrentRefusal::NothingToReplace);
    engine.stop().await;
}

/// Replace keeps the person's files in `keep` (#1332): not trashed, set Off, so the torrent doesn't stop
/// for them (rule 6) and seeds the rest; the others go to the Trash as ever.
#[tokio::test(flavor = "multi_thread")]
async fn replace_keeps_the_files_it_is_told_to_and_sets_them_off() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let (theirs_a, theirs_b) = (bytes(3 * PIECE, 0x5a), bytes(3 * PIECE, 0x6b));
    std::fs::write(downloads.join("pack/a.bin"), &theirs_a).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &theirs_b).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let (ia, ib) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    engine.command(id, TorrentCommand::Replace { keep: [ib].into(), asked: None }).await.unwrap();
    assert_eq!(trashed(dir.path()), [theirs_a], "only the one not kept in the Trash");
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a, "the torrent's own downloaded");
    assert_eq!(std::fs::read(file(dir.path(), "b.bin")).unwrap(), theirs_b, "the kept one untouched");
    let files = engine.details(id).await.unwrap().files;
    assert_eq!((files[ia].priority, files[ib].priority), (proto::Priority::Normal, proto::Priority::Off), "the kept one set Off");
    assert_eq!(notes(&engine, id).await[&ia].why, Why::Chosen);
    engine.stop().await;
}

/// Replace names the files the person was asked about: one that stopped matching since refuses it,
/// naming them all again, and nothing goes to the Trash, the kept one isn't set Off either.
#[tokio::test(flavor = "multi_thread")]
async fn replace_refuses_a_file_nobody_was_asked_about() {
    let dir = temp();
    let (_seeder, source, _, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let theirs = bytes(3 * PIECE, 0x5a);
    std::fs::write(downloads.join("pack/a.bin"), &theirs).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let asked = vec![std::path::PathBuf::from("pack/a.bin")];
    let later = bytes(4 * PIECE, 0x6b);
    std::fs::write(downloads.join("pack/b.bin"), &later).unwrap();
    let keep = [index_of(&engine, id, "a.bin").await].into();
    let (_, why) = refusal(engine.command(id, TorrentCommand::Replace { keep, asked: Some(asked) }).await);
    let TorrentRefusal::AsksFirst { yours } = why else { panic!("asks again: {why:?}") };
    assert_eq!(yours.len(), 2, "both, the new one too: {yours:?}");
    assert!(trashed(dir.path()).is_empty(), "nothing gone");
    assert_eq!(std::fs::read(downloads.join("pack/b.bin")).unwrap(), later);
    let files = engine.details(id).await.unwrap().files;
    assert!(files.iter().all(|f| f.priority == proto::Priority::Normal), "nothing set Off");
    engine.stop().await;
}

/// #1032: a torrent's undo entries are a chain, and Replace ends it: as it comes, it drops every entry
/// of its torrent (changed), and nothing else's.
#[tokio::test(flavor = "multi_thread")]
async fn replace_drops_every_undo_entry_of_its_torrent_and_nothing_else() {
    let dir = temp();
    let (_seeder, source, _, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), bytes(3 * PIECE, 0x5a)).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    let other = add(&engine, &downloads, torrent_file("other.bin"), true).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let ib = index_of(&engine, id, "b.bin").await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![ib] }).await.unwrap();
    engine.command(other, TorrentCommand::Remove).await.unwrap();
    let stack = super::seqs(&engine);
    assert_eq!(stack.len(), 2, "the Move to Trash and the Remove");
    let [trashed, removed] = [stack[0], stack[1]];
    wait_for(&engine, id, Status::FilesDontMatch).await;

    engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
    assert_eq!(super::seqs(&engine), [removed], "only its torrent's left");
    let left = super::left(&engine);
    assert!(left.contains(&proto::Left { seq: trashed, why: proto::Leave::Changed }), "{left:?}");
    engine.stop().await;
}

/// Resume at Files don't match asks first (rule 4): a bare Resume is refused with `AsksFirst`, whatever
/// is wanted, and moves nothing; Replace, which answers yes, also sets it running: one the person paused
/// downloads the torrent's files, where a Replace used to keep it paused.
#[tokio::test(flavor = "multi_thread")]
async fn resume_at_files_dont_match_asks_first_and_replace_runs_it() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let theirs = bytes(3 * PIECE, 0x5a);
    std::fs::write(downloads.join("pack/a.bin"), &theirs).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let asked = engine.command(id, TorrentCommand::Resume).await.unwrap_err();
    assert_eq!(
        refusal_of(asked),
        TorrentRefusal::AsksFirst { yours: vec!["pack/a.bin".into()] },
        "it names the person's file below the folder the torrent was added into"
    );
    settled(&engine).await;
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), theirs, "nothing moved");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
    assert_eq!(trashed(dir.path()), [theirs], "theirs, whole, in the Trash");
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a, "it was paused, and runs");
    engine.stop().await;
}

/// An engine whose Trash waits at `trash` while it's held, and whose checks wait at `checks` before
/// each read while it's held.
async fn engine_held(dir: &Path, trash: &super::super::trash::Gate, checks: &Arc<super::super::files::Gate>) -> Engine {
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: SIZE_CHECK_EVERY,
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.join("trash"), Default::default(), trash.clone()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto =
        Arc::new(|session, id, add, destination, factory| Box::pin(super::super::actor::add_into(session, id, add, destination, factory)));
    let factory = super::super::files::Factory::default().with_gate(super::super::files::At::Read, checks.clone());
    Engine::start_with(config, add_into, factory, super::super::Probes::real()).await.unwrap()
}

/// Waits until something waits at the Trash's `gate`.
async fn trash_waits(gate: &super::super::trash::Gate) {
    for _ in 0..2000 {
        if super::super::trash::waiting(gate) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing reached the Trash");
}

/// Replace runs off the actor: while its trashing waits at a slow Trash, the engine answers
/// as ever, and once it's over the torrent downloads its own.
#[tokio::test(flavor = "multi_thread")]
async fn replace_leaves_the_engine_free_while_it_trashes() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), bytes(3 * PIECE, 0x5a)).unwrap();
    let (gate, checks) = (super::super::trash::Gate::default(), Arc::new(super::super::files::Gate::default()));
    let engine = engine_held(dir.path(), &gate, &checks).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    super::super::trash::hold(&gate, true);
    let over = engine.sent(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await;
    trash_waits(&gate).await;
    let answered = tokio::time::timeout(Duration::from_secs(10), engine.inspect(|_| ())).await;
    super::super::trash::hold(&gate, false);
    assert!(answered.is_ok(), "the actor was held up by the Trash");
    over.await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a);
    engine.stop().await;
}

/// The person puts a file at a path again as Replace took theirs to the Trash: it can't be
/// made again there, so it's still not the torrent's, and a Delete before the check ends leaves it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replace_couldnt_make_again_is_left_by_a_delete() {
    let dir = temp();
    let (_seeder, source, _, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), bytes(3 * PIECE, 0x5a)).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let (gate, checks) = (super::super::trash::Gate::default(), Arc::new(super::super::files::Gate::default()));
    let _opens = super::Opens(checks.clone());
    let engine = engine_held(dir.path(), &gate, &checks).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    super::super::trash::hold(&gate, true);
    checks.hold(true);
    let over = engine.sent(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await;
    trash_waits(&gate).await;
    let again = bytes(PIECE, 0x33);
    std::fs::write(file(dir.path(), "a.bin"), &again).unwrap();
    super::super::trash::hold(&gate, false);
    over.await.unwrap();
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), again, "the person's stays");
    assert!(!file(dir.path(), "b.bin").exists(), "its own went");
    checks.hold(false);
    engine.stop().await;
}

/// Two torrents whose files share a path: the second's, added over the first's, doesn't match, and its
/// Replace is refused, naming the first, whose file it is (its note names it). Nothing
/// moves: the first's file stays, and it still seeds. Replace with that file kept is carried out.
#[tokio::test(flavor = "multi_thread")]
async fn replace_a_file_another_torrent_uses_is_refused_naming_it() {
    let dir = temp();
    let (_seeder, first, a, _) = pack(dir.path()).await;
    let other = dir.path().join("other/pack");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("a.bin"), bytes(3 * PIECE, 0x77)).unwrap();
    std::fs::write(other.join("c.bin"), bytes(PIECE, 0x79)).unwrap();
    let (_other_seeder, second, _, _) = seed(&dir.path().join("other"), &other, PIECE as u32).await;
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let first = add(&engine, &downloads, first, false).await.unwrap().id;
    wait_for(&engine, first, Status::Seeding).await;
    let second = add(&engine, &downloads, AddSource::TorrentFile(second), false).await.unwrap().id;
    wait_for(&engine, second, Status::FilesDontMatch).await;
    let why = engine.command(second, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap_err();
    let name = find(&engine, first).await.name.unwrap();
    let path = proto::AbsolutePath::new(file(dir.path(), "a.bin")).unwrap();
    assert_eq!(refusal_of(why), TorrentRefusal::UsedBy { other: proto::Named { id: first, name }, path });
    assert!(trashed(dir.path()).is_empty(), "nothing moved");
    assert!(std::fs::read(file(dir.path(), "a.bin")).unwrap() == a, "the first's file as it was");
    assert_eq!(find(&engine, second).await.status, Status::FilesDontMatch);
    assert_eq!(find(&engine, first).await.status, Status::Seeding);
    // Kept, it goes nowhere: nothing to refuse (#1332).
    let keep = [index_of(&engine, second, "a.bin").await].into();
    engine.command(second, TorrentCommand::Replace { keep, asked: None }).await.unwrap();
    settled(&engine).await;
    assert!(trashed(dir.path()).is_empty() && std::fs::read(file(dir.path(), "a.bin")).unwrap() == a, "still the first's");
    assert_eq!(find(&engine, first).await.status, Status::Seeding);
    engine.stop().await;
}

/// Delete of a torrent whose files don't match moves to the Trash only its own files, those noted: the
/// person's stays where it is (#361's decision, #374).
#[tokio::test(flavor = "multi_thread")]
async fn delete_of_a_torrent_whose_files_dont_match_leaves_the_persons() {
    let dir = temp();
    let (_seeder, source, _, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let theirs = bytes(3 * PIECE, 0x5a);
    std::fs::write(downloads.join("pack/a.bin"), &theirs).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(engine.listing().await.iter().all(|t| t.id != id), "deleted");
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), theirs, "the person's stays");
    assert!(!file(dir.path(), "b.bin").exists(), "its own went");
    assert_eq!(trashed(dir.path()), [b], "only its own, in the Trash");
    engine.stop().await;
}

pub(super) fn refusal_of(failure: Failure) -> TorrentRefusal {
    match failure {
        Failure::Refused(proto::Refusal::Torrent { why, .. }) => why,
        other => panic!("not refused: {other:?}"),
    }
}

/// A Delete moves only the files whose note names the file at their path (#374), whatever came
/// before it. Here the person's file replaced one of the torrent's by hand, and was set Off while the
/// Check that read it was under way: that check found too little of it, but as it's Off it didn't
/// stop the torrent, which was Ready again. The Delete still leaves the person's file where it is.
/// That an Off landing after the check ended left it, and one landing before trashed the folder
/// whole, made `a_file_not_its_own_set_off_stops_it_no_more_and_a_delete_still_leaves_it` flaky.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_leaves_a_file_set_off_as_the_check_that_found_it_not_its_own_ran() {
    let temp = temp();
    let dir = temp.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated(dir, &gate).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let theirs = bytes(2 * PIECE, 0x5a);
    let a = file(dir, "a.bin");
    std::fs::remove_file(&a).unwrap();
    std::fs::write(&a, &theirs).unwrap();
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    let ia = index_of(&engine, id, "a.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![ia], priority: Priority::Off }).await.unwrap();
    gate.hold(false);
    until(&engine, id, |s| *s != Status::Checking).await;
    settled(&engine).await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(std::fs::read(&a).ok().as_ref() == Some(&theirs), "the person's file stays where it was");
    assert!(!trashed(dir).contains(&theirs), "nothing of the person's in the Trash");
    assert!(!file(dir, "b.bin").exists() && !file(dir, "c.bin").exists(), "the torrent's own files went");
    engine.stop().await;
}

/// As above, with the person's file put where a.bin went missing: the torrent was Missing files for
/// it, and the check that read it in full began with it returning, so it ended still missing. Set Off, it isn't missing any more, and the torrent is Ready again; the Delete still
/// leaves the person's file where it is. That a missing file was judged by none of the check, Off or
/// not, made `a_delete_leaves_a_file_set_off_as_the_check_that_found_it_not_its_own_ran` flaky on a
/// loaded Mac, where a size check caught the file half written.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_leaves_a_file_set_off_that_was_missing_as_the_check_that_found_it_not_its_own_ran() {
    let temp = temp();
    let dir = temp.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated(dir, &gate).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let theirs = bytes(2 * PIECE, 0x5a);
    let a = file(dir, "a.bin");
    std::fs::remove_file(&a).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    put_whole(&a, &theirs);
    gate.hold(true);
    // Its own size check finds the file back, which makes the check due with it returning.
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    let ia = index_of(&engine, id, "a.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![ia], priority: Priority::Off }).await.unwrap();
    gate.hold(false);
    until(&engine, id, |s| *s != Status::Checking).await;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(std::fs::read(&a).ok().as_ref() == Some(&theirs), "the person's file stays where it was");
    assert!(!trashed(dir).contains(&theirs), "nothing of the person's in the Trash");
    assert!(!file(dir, "b.bin").exists() && !file(dir, "c.bin").exists(), "the torrent's own files went");
    engine.stop().await;
}

/// A seeding torrent whose a.bin the person deleted by hand: Missing files for it. Then the person's
/// bytes land at its path, and the check their return sets off reads them
/// in full and finds none of it the torrent's: Files don't match, as after a restart (ADR 0014 step
/// 4). The engine, the torrent and the person's bytes.
async fn missing_with_the_persons_file_checked(dir: &Path) -> (Engine, u64, Vec<u8>) {
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let theirs = bytes(2 * PIECE, 0x5a);
    let a = file(dir, "a.bin");
    std::fs::remove_file(&a).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    put_whole(&a, &theirs);
    judged(&engine, id).await;
    assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "the person's a.bin isn't its own");
    (engine, id, theirs)
}

/// A Delete leaves the file put at a missing one's path that a check read and found not its own, as it
/// does one set Off (#607): only the torrent's own go to the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_leaves_the_persons_file_put_where_one_went_missing() {
    let temp = temp();
    let dir = temp.path();
    let (engine, id, theirs) = missing_with_the_persons_file_checked(dir).await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(engine.listing().await.iter().all(|t| t.id != id), "deleted");
    assert!(std::fs::read(file(dir, "a.bin")).ok().as_ref() == Some(&theirs), "the person's file stays where it was");
    assert!(!trashed(dir).contains(&theirs), "nothing of the person's in the Trash");
    assert!(!file(dir, "b.bin").exists() && !file(dir, "c.bin").exists(), "the torrent's own files went");
    engine.stop().await;
}

/// As above, with a Move (rule 7): the torrent's own files move, the person's stays where it was, and
/// the torrent's own is downloaded at the new place, never had: checked there, nothing of it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_leaves_the_persons_file_put_where_one_went_missing() {
    let temp = temp();
    let dir = temp.path();
    let (engine, id, theirs) = missing_with_the_persons_file_checked(dir).await;
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.command(id, super::moving::move_to(&elsewhere)).await.unwrap();
    super::moving::moved(&engine, id).await;
    assert!(std::fs::read(file(dir, "a.bin")).ok().as_ref() == Some(&theirs), "the person's file stays where it was");
    assert!(std::fs::read(elsewhere.join("pack/a.bin")).ok().as_ref() != Some(&theirs), "the person's didn't move");
    assert!(elsewhere.join("pack/b.bin").exists() && elsewhere.join("pack/c.bin").exists(), "its own moved");
    wait_for(&engine, id, Status::Downloading).await;
    let files = engine.details(id).await.unwrap().files;
    let a = files.iter().find(|f| f.path.ends_with("a.bin")).unwrap();
    assert_eq!(a.progress_bytes, Some(0), "none of a.bin had there");
    engine.stop().await;
}

/// After a Move left the person's file where it was, the person's bytes land at that path in the new
/// destination: no note names them, so a Delete leaves them (rules 1 and 8, ADR 0015), and takes the
/// torrent's own.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_after_a_move_that_left_the_persons_file_leaves_what_landed_at_its_path() {
    let temp = temp();
    let dir = temp.path();
    let (engine, id, theirs) = missing_with_the_persons_file_checked(dir).await;
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.command(id, super::moving::move_to(&elsewhere)).await.unwrap();
    super::moving::moved(&engine, id).await;
    // The person's, put at a path it gets that's missing there, which no check reads: longer than the
    // torrent's file can be, so it's no file put back (`Gone::fits`) and doesn't match (#903). One that
    // fits would be checked as it came, and found the person's (ADR 0014 step 4), racing the Delete.
    let extra = bytes(8 * PIECE, 0x33);
    // Whole at once: a file created empty and then written is one a check may meet while it still fits
    // (#736), as the person's in `missing_with_the_persons_file_checked` is looked at.
    let staged = dir.join("extra-staged");
    std::fs::write(&staged, &extra).unwrap();
    std::fs::rename(&staged, elsewhere.join("pack/a.bin")).unwrap();
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(engine.listing().await.iter().all(|t| t.id != id), "deleted");
    assert_eq!(std::fs::read(elsewhere.join("pack/a.bin")).unwrap(), extra, "what landed at its path stays");
    assert!(!trashed(dir).contains(&extra), "nothing of the person's in the Trash");
    assert!(!elsewhere.join("pack/b.bin").exists() && !elsewhere.join("pack/c.bin").exists(), "its own went");
    assert!(std::fs::read(file(dir, "a.bin")).ok().as_ref() == Some(&theirs), "the person's file stays where the Move left it");
    engine.stop().await;
}

/// Two Moves to Trash undone one after the other: the first's check is under way, its files opened
/// before the second puts its file back and has it got again. That check found nothing at the file's
/// path, but the file there as it ends is the one noted (Phantom made it): it keeps its note, and the
/// next check takes it for the torrent's own, though it holds no piece yet. With the note dropped, a
/// file of zeros is no one's proof (#374), and the torrent stopped in Files don't match: what made
/// `restore::any_undoable_actions_then_as_many_undos_restore_the_start` flaky under load.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_put_back_while_the_check_before_runs_keeps_its_note() {
    let temp = temp();
    let dir = temp.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated(dir, &gate).await;
    let id = add_made(&engine, &dir.join("downloads"), multi_file_torrent(&["a.bin", "b.bin"]), true).await.unwrap().id;
    let (ia, ib) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let made = notes(&engine, id).await;
    assert!(made.contains_key(&ia) && made.contains_key(&ib), "both made: {made:?}");
    engine.command(id, TorrentCommand::TrashFiles { files: vec![ia] }).await.unwrap();
    engine.command(id, TorrentCommand::TrashFiles { files: vec![ib] }).await.unwrap();
    gate.hold(true);
    engine.undo().await.unwrap();
    for _ in 0..2000 {
        if gate.waiting() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(gate.waiting(), "b.bin's check reads");
    engine.undo().await.unwrap();
    assert!(file(dir, "a.bin").exists(), "a.bin back while that check runs");
    gate.hold(false);
    until(&engine, id, |s| *s != Status::Checking).await;
    settled(&engine).await;
    // Its time is kept once it's settled, whenever that is.
    let note = |notes: &std::collections::BTreeMap<usize, super::super::notes::Note>| {
        notes.get(&ia).map(|n| (n.file, n.why, n.kept.map(|kept| kept.len)))
    };
    assert_eq!(note(&notes(&engine, id).await), note(&made), "a.bin keeps its note");
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| *s != Status::Checking).await;
    assert_eq!(find(&engine, id).await.status, Status::Paused, "its own files");
    engine.stop().await;
}

/// Removed, then added again: the torrent is new, with no notes, and its first check decides. Its own
/// complete files, left by the Remove, are read whole, taken for its own (Matched) and seeded,
/// untouched.
#[tokio::test(flavor = "multi_thread")]
async fn removed_and_added_again_its_complete_files_are_its_own() {
    let dir = temp();
    let (_seeder, source, _, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source.clone(), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    let was = [as_it_is(&file(dir.path(), "a.bin")), as_it_is(&file(dir.path(), "b.bin"))];
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let noted = notes(&engine, id).await;
    assert!(noted.len() == 2 && noted.values().all(|n| n.why == Why::Matched), "each read whole: {noted:?}");
    assert_eq!([as_it_is(&file(dir.path(), "a.bin")), as_it_is(&file(dir.path(), "b.bin"))], was, "only read");
    engine.stop().await;
}

/// Removed, then added again over what was there: a file partly downloaded, with a piece that checks,
/// is taken for its own (Matched); one of its full length with none that does isn't, and the torrent
/// stops in Files don't match, writing into neither.
#[tokio::test(flavor = "multi_thread")]
async fn removed_and_added_again_a_partly_downloaded_file_is_its_own_and_a_full_one_with_no_piece_isnt() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source.clone(), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    // a.bin as a download cut short leaves it: its first piece, the rest not written yet. b.bin of
    // its length, none of it the torrent's.
    std::fs::write(file(dir.path(), "a.bin"), [&a[..PIECE], &vec![0; 2 * PIECE]].concat()).unwrap();
    std::fs::write(file(dir.path(), "b.bin"), bytes(3 * PIECE, 0x5a)).unwrap();
    let was = [as_it_is(&file(dir.path(), "a.bin")), as_it_is(&file(dir.path(), "b.bin"))];
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(marks(&engine, id).await, [("a.bin".into(), false, false), ("b.bin".into(), false, true)]);
    let (ia, ib) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let noted = notes(&engine, id).await;
    assert_eq!(noted.get(&ia).map(|n| n.why), Some(Why::Matched), "a piece of it checks: its own");
    assert!(!noted.contains_key(&ib), "none of it checks: not its own");
    assert_eq!([as_it_is(&file(dir.path(), "a.bin")), as_it_is(&file(dir.path(), "b.bin"))], was, "neither written");
    engine.stop().await;
}

/// The pack with the person's file at a.bin's path and its own b.bin, Files don't match: the engine,
/// the torrent, the person's bytes and b.bin's.
async fn not_matching(dir: &Path) -> (Arc<librqbit::Session>, Engine, u64, Vec<u8>, Vec<u8>, Vec<u8>) {
    let (seeder, source, a, b) = pack(dir).await;
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let theirs = bytes(3 * PIECE, 0x5a);
    std::fs::write(downloads.join("pack/a.bin"), &theirs).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let engine = engine(dir).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    (seeder, engine, id, theirs, a, b)
}

/// A Move of a torrent whose files don't match takes only its own (rule 7): the person's file stays
/// where it is, and the torrent's own is downloaded at the new place.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_of_a_torrent_whose_files_dont_match_leaves_the_persons_file() {
    let dir = temp();
    let (_seeder, engine, id, theirs, a, b) = not_matching(dir.path()).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.command(id, super::moving::move_to(&elsewhere)).await.unwrap();
    super::moving::moved(&engine, id).await;
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), theirs, "the person's stays where it was");
    assert!(std::fs::read(elsewhere.join("pack/b.bin")).unwrap() == b, "its own moved");
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(elsewhere.join("pack/a.bin")).unwrap() == a, "downloaded there");
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), theirs);
    engine.stop().await;
}

/// A Rename (a Move within its destination under a new name) of a torrent whose files don't match
/// takes only its own too (rule 7): the person's file stays at the old name, where they put it, and
/// it's checked under the new one. Its undo, a Rename back, finds the person's file at the old name:
/// refused "path taken" (Q2 of ADR 0015's step 5), nothing moves, and the person's file is as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_of_a_torrent_whose_files_dont_match_leaves_the_persons_file_at_the_old_name() {
    let dir = temp();
    let (_seeder, engine, id, theirs, _, b) = not_matching(dir.path()).await;
    let downloads = dir.path().join("downloads");
    engine.command(id, TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None }).await.unwrap();
    super::moving::moved(&engine, id).await;
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), theirs, "the person's stays at the old name");
    assert!(std::fs::read(downloads.join("renamed/b.bin")).unwrap() == b, "its own renamed");
    until(&engine, id, |s| !matches!(s, Status::Checking | Status::Moving { .. })).await;
    let refused = engine.undo().await.unwrap_err();
    let Failure::Refused(proto::Refusal::Undo { why, .. }) = refused else { panic!("{refused:?}") };
    assert!(matches!(why, proto::CantUndo::PathTaken { .. }), "{why:?}");
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), theirs, "the person's as it was");
    assert!(std::fs::read(downloads.join("renamed/b.bin")).unwrap() == b, "nothing moved");
    engine.stop().await;
}

/// As above, with a Check before ⌘Z, a.bin downloaded under the new name by then: the Rename back is
/// refused for what's at the old name, the person's file: the path is taken. Nothing moves.
#[tokio::test(flavor = "multi_thread")]
async fn a_renames_undo_after_a_check_is_refused_for_the_persons_file_at_the_old_name() {
    let dir = temp();
    let (_seeder, engine, id, theirs, _, b) = not_matching(dir.path()).await;
    let downloads = dir.path().join("downloads");
    engine.command(id, TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None }).await.unwrap();
    super::moving::moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    let refused = engine.undo().await.unwrap_err();
    let Failure::Refused(proto::Refusal::Undo { why, .. }) = refused else { panic!("{refused:?}") };
    assert!(matches!(why, proto::CantUndo::PathTaken { .. }), "{why:?}");
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), theirs, "the person's as it was");
    assert!(std::fs::read(downloads.join("renamed/b.bin")).unwrap() == b, "nothing moved");
    engine.stop().await;
}

/// A crash once a Move of a torrent whose files don't match has moved its own, before the record
/// says it's over: the start finishes it as it was planned, the person's file left where it was, and
/// the torrent's own downloaded at the new place.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_mid_move_of_a_torrent_whose_files_dont_match_leaves_the_persons_file() {
    let dir = temp();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let (_seeder, id, theirs, a, b) = {
        let (seeder, engine, id, theirs, a, b) = not_matching(dir.path()).await;
        let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let hold = crashed.clone();
        engine.inspect(move |a| a.hooks.move_hold.crash_once_moved = Some(hold)).await;
        super::moving::crashes(&engine, id, super::moving::move_to(&elsewhere), &crashed).await;
        (seeder, id, theirs, a, b)
    };
    let engine = engine(dir.path()).await;
    super::moving::moved(&engine, id).await;
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), theirs, "the person's stays where it was");
    assert!(std::fs::read(elsewhere.join("pack/b.bin")).unwrap() == b);
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(elsewhere.join("pack/a.bin")).unwrap() == a, "downloaded there");
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), theirs);
    engine.stop().await;
}

/// `bytes` put at `path` whole at once, as a file saved beside it and renamed over: no size check sees
/// it empty or half written (an empty or short file where one was had doesn't match, #903).
fn put_whole(path: &Path, bytes: &[u8]) {
    let staged = path.with_extension("staged");
    std::fs::write(&staged, bytes).unwrap();
    std::fs::rename(&staged, path).unwrap();
}

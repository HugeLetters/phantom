//! Which of a torrent's files Phantom has open (#374, #1157): those it runs, once each; nothing of one
//! paused or that librqbit doesn't have, so its drive can be ejected and its folders renamed.

use super::super::storage::open_on;
use super::*;

const NAMES: [&str; 3] = ["a.bin", "b.bin", "c.bin"];

/// How often each of the files is open, at its path in `pack` now.
fn opens(pack: &Path) -> impl Fn() -> [usize; 3] + use<> {
    let open = NAMES.map(|name| open_on(&pack.join(name)));
    move || open.each_ref().map(|open| open())
}

/// Waits for librqbit, which lets go of a torrent a little after it's asked to.
async fn become_open(open: impl Fn() -> [usize; 3], want: usize, what: &str) {
    for _ in 0..1000 {
        if open() == [want; 3] {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(open(), [want; 3], "{what}");
}

async fn seeding(dir: &Path) -> (Engine, u64) {
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    (engine, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn each_file_is_open_once_while_it_runs_and_not_while_paused_nor_after_a_remove() {
    let dir = temp();
    let (engine, id) = seeding(dir.path()).await;
    let open = opens(&dir.path().join("downloads/pack"));
    become_open(&open, 1, "seeding").await;
    for _ in 0..3 {
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
        become_open(&open, 0, "paused").await;
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        wait_for(&engine, id, Status::Seeding).await;
        // Opened again once it's used: no peer asks for a piece here.
        assert!(open().iter().all(|n| *n <= 1), "resumed: {:?}", open());
    }
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(open().iter().all(|n| *n <= 1), "checked: {:?}", open());
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    become_open(&open, 0, "removed").await;
    engine.stop().await;
}

/// Taken out while a check reads it: the check ends later, and leaves nothing open either.
#[tokio::test(flavor = "multi_thread")]
async fn no_file_is_open_after_a_remove_during_a_check() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let engine = engine_gated(dir.path(), &gate).await;
    let _opens = Opens(gate.clone());
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let open = opens(&dir.path().join("downloads/pack"));
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    gate.hold(false);
    become_open(&open, 0, "removed").await;
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_torrents_files_are_open_once_where_they_went() {
    let dir = temp();
    let (engine, id) = seeding(dir.path()).await;
    let to = dir.path().join("elsewhere");
    std::fs::create_dir(&to).unwrap();
    let before = opens(&dir.path().join("downloads/pack"));
    let to = AbsolutePath::new(to).unwrap();
    engine.command(id, TorrentCommand::Move { to: to.clone(), clash: None, name: None }).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    // A rename on one volume: the same files.
    let after = opens(&to.join("pack"));
    become_open(&after, 1, "moved").await;
    assert_eq!(before(), [1; 3]);
    engine.stop().await;
}

/// As a drive that's ejected: its folder goes, and nothing keeps a file on it open; back, the files are
/// opened again.
#[tokio::test(flavor = "multi_thread")]
async fn no_file_is_open_while_the_destination_is_away() {
    for paused in [false, true] {
        let dir = temp();
        let (engine, id) = seeding(dir.path()).await;
        if paused {
            engine.command(id, TorrentCommand::Pause).await.unwrap();
            until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
        }
        let (here, away) = (dir.path().join("downloads"), dir.path().join("away"));
        let open = opens(&here.join("pack"));
        std::fs::rename(&here, &away).unwrap();
        until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
        become_open(&open, 0, "away").await;
        std::fs::rename(&away, &here).unwrap();
        until(&engine, id, |s| if paused { matches!(s, Status::Done { .. }) } else { *s == Status::Seeding }).await;
        become_open(&open, usize::from(!paused), "back").await;
        engine.stop().await;
    }
}

/// A file replaced by hand while the torrent is paused, by another of its size: the Resume finds it
/// isn't the file it had open (#374), so it's checked, which opens, reads and judges the one there,
/// has none of its pieces, and changes none of it: its files don't match. Failed on Linux CI (#649,
/// #861), never on btrfs or APFS: the old file's freed inode number went to a file opened later,
/// which `open_on` now rules out.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_by_hand_while_paused_is_checked_at_the_resume() {
    let dir = temp();
    let (engine, id) = seeding(dir.path()).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
    let was = open_on(&file(dir.path(), "b.bin"));
    let theirs = vec![9u8; FULL as usize];
    std::fs::write(dir.path().join("theirs"), &theirs).unwrap();
    std::fs::rename(dir.path().join("theirs"), file(dir.path(), "b.bin")).unwrap();
    let now = open_on(&file(dir.path(), "b.bin"));
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    // Let go of as it was paused (#1157); the check opens the one there for each read, and closes it after.
    assert_eq!((was(), now()), (0, 0), "checked");
    let had: Vec<Option<u64>> = files_on(&engine, id).await.into_iter().map(|f| f.1).collect();
    assert_eq!(had, [None; 3], "halted, Files don't match: no number");
    assert_eq!(std::fs::read(file(dir.path(), "b.bin")).unwrap(), theirs, "a check changes none of it");
    engine.stop().await;
}

/// Rule 3 (#1157): a file replaced by hand while the torrent seeds, by another of its size, is found by the
/// next size check and checked: its files don't match, and the one put there is as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_by_hand_while_it_seeds_is_checked() {
    let dir = temp();
    let (engine, id) = seeding(dir.path()).await;
    let theirs = vec![9u8; FULL as usize];
    std::fs::write(dir.path().join("theirs"), &theirs).unwrap();
    std::fs::rename(dir.path().join("theirs"), file(dir.path(), "b.bin")).unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(file(dir.path(), "b.bin")).unwrap(), theirs, "a check changes none of it");
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_file_is_open_after_a_stop_and_each_once_after_the_next_start() {
    let dir = temp();
    let (engine, id) = seeding(dir.path()).await;
    let open = opens(&dir.path().join("downloads/pack"));
    engine.stop().await;
    drop(engine);
    become_open(&open, 0, "stopped").await;
    let engine = super::engine(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    become_open(&open, 1, "started").await;
    engine.stop().await;
}

/// #835, #1145, #1136: a Pause, and the engine's stop, let go of the files off the actor: a drive that
/// doesn't answer as they're closed holds up neither, and they're closed once it answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_and_a_stop_let_go_of_the_files_off_the_actor() {
    use super::super::drives;
    for stop in [false, true] {
        let dir = temp();
        let (engine, id) = seeding(dir.path()).await;
        let open = opens(&dir.path().join("downloads/pack"));
        become_open(&open, 1, "seeding").await;
        let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(60) };
        let silence = drives::silence(&dir.path().join("downloads"), patience);
        let answered = tokio::time::timeout(Duration::from_secs(10), async {
            match stop {
                false => {
                    engine.command(id, TorrentCommand::Pause).await.unwrap();
                    until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
                }
                true => engine.stop().await,
            }
        })
        .await;
        let outside = silence.outside();
        silence.answers(true);
        assert!(answered.is_ok(), "answered, stop {stop}");
        assert_eq!(outside, 0, "nothing of the drive asked on the actor, stop {stop}");
        become_open(&open, 0, "let go of once the drive answers").await;
        drop(silence);
        if !stop {
            engine.stop().await;
        }
    }
}

/// Waits until a let-go of torrent `hash`'s files waits for the reads under way, at most 10 s: whether it did.
async fn letting_go(storage: &super::super::storage::Storage, hash: &str) -> bool {
    for _ in 0..1000 {
        if storage.letting_go(hash) > 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

/// #1157, W1: before a Move or a Delete moves a torrent's files, nothing of Phantom's holds one, on any drive:
/// it waits for the reads under way as it begins, librqbit having let go of the torrent. Each is held once
/// it moved its first file.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_and_a_delete_wait_for_the_reads_under_way_and_hold_no_file_they_move() {
    for delete in [false, true] {
        let dir = temp();
        let gate = super::super::trash::Gate::default();
        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Arc::default(), gate.clone()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let (storage, hash) = engine.inspect(move |a| (a.factory.storage().clone(), a.torrents[&id].record.info_hash.clone())).await;
        let open = opens(&dir.path().join("downloads/pack"));
        let to = dir.path().join("elsewhere");
        std::fs::create_dir(&to).unwrap();
        if !delete {
            // Renamed, not copied: a copy holds the file it reads, and the gate is after each file moved.
            super::moving::holding(&engine, false, Some(gate.clone())).await;
        }
        // Both let go as the test ends, if it fails first: the engine's end waits for what they hold.
        struct Opens(super::super::trash::Gate, Arc<super::super::files::Gate>);
        impl Drop for Opens {
            fn drop(&mut self) {
                super::super::trash::hold(&self.0, false);
                self.1.hold(false);
            }
        }
        let read = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone(), read.clone());
        super::super::trash::hold(&gate, true);
        read.hold(true);
        let reading = std::thread::spawn({
            let (storage, hash, read) = (storage.clone(), hash.clone(), read.clone());
            move || storage.reading(&hash, || read.wait())
        });
        let command = if delete { TorrentCommand::Delete } else { super::moving::move_to(&to) };
        let going = tokio::spawn(engine.command_later(id, command));
        let waited = letting_go(&storage, &hash).await;
        read.hold(false);
        reading.join().unwrap();
        assert!(waited, "waits for the reads under way, delete {delete}");
        held_at_the_gate(&gate).await;
        let held = open();
        super::super::trash::hold(&gate, false);
        assert_eq!(held, [0; 3], "nothing held as it goes, delete {delete}");
        going.await.unwrap().unwrap();
        engine.stop().await;
    }
}

/// How many of this process's open files are regular files under `dir`: the torrents' (under its
/// downloads), librqbit's pieces files (`.bitv`), and the rest.
fn held_under(dir: &Path) -> [usize; 3] {
    use std::os::unix::fs::MetadataExt;
    let mut kinds = std::collections::HashMap::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(at) = dirs.pop() {
        for e in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
            if meta.is_dir() {
                dirs.push(e.path());
            } else if meta.is_file() {
                let kind = match () {
                    () if e.path().starts_with(dir.join("downloads")) => 0,
                    () if e.path().extension().is_some_and(|x| x == "bitv") => 1,
                    () => 2,
                };
                kinds.insert((meta.dev(), meta.ino()), kind);
            }
        }
    }
    let mut held = [0; 3];
    // SAFETY: `fstat` only writes into `stat`, and fails on a number that isn't open.
    let max = unsafe { libc::getdtablesize() };
    for fd in 0..max {
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut stat) } == 0
            && let Some(kind) = kinds.get(&(stat.st_dev as u64, stat.st_ino as u64))
        {
            held[*kind] += 1;
        }
    }
    held
}

/// Runs the test `name` again in a process of its own whose limit on open files is 256, as a Mac app starts
/// the service, and nothing raises it: whether this is that process. The test passes if it does.
fn under_256(name: &str) -> bool {
    const CHILD: &str = "PHANTOM_UNDER_256";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let _spawning = crate::spawn_lock::spawning();
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg("ulimit -Sn 256; exec \"$0\" --exact \"$1\" --nocapture")
        .arg(std::env::current_exe().unwrap())
        .arg(format!("engine::tests::open_files::{name}"))
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    false
}

/// A torrent of `files` files of `len` bytes each, made in `folder` of `dir`'s downloads, with nothing else.
async fn made_of(dir: &Path, folder: &str, files: usize, len: usize) -> AddSource {
    let pack = dir.join("downloads").join(folder);
    std::fs::create_dir_all(&pack).unwrap();
    for n in 0..files {
        std::fs::write(pack.join(format!("{n:04}.bin")), vec![(n % 251) as u8 + 1; len]).unwrap();
    }
    let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(PIECE as u32) };
    let created = librqbit::create_torrent(&pack, options, &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

/// #1157: under a limit of 256, a torrent of 2,000 files is checked, seeds, pauses, resumes and is checked
/// again: what's open at once is what's in use, capped. It went to Error at file 235.
#[test]
fn a_torrent_of_2000_files_runs_under_a_limit_of_256() {
    if !under_256("a_torrent_of_2000_files_runs_under_a_limit_of_256") {
        return;
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
        let dir = temp();
        let source = made_of(dir.path(), "many", 2000, 4096).await;
        let engine = engine(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
        engine.command(id, TorrentCommand::Check).await.unwrap();
        until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
    });
}

/// #1157: under a limit of 256, 100 torrents are checked and seed, and Phantom's files take half of it at
/// most, the other half left to peers and everything else: each torrent's pieces file, which librqbit
/// holds open while it has the torrent, and the files in use, which share what those leave.
#[test]
fn a_hundred_torrents_hold_half_a_limit_of_256_at_most() {
    if !under_256("a_hundred_torrents_hold_half_a_limit_of_256_at_most") {
        return;
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let mut ids = Vec::new();
        for n in 0..100 {
            let source = made_of(dir.path(), &format!("t{n:03}"), 2, PIECE).await;
            ids.push(add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id);
        }
        for id in ids {
            wait_for(&engine, id, Status::Seeding).await;
        }
        let held = held_under(dir.path());
        eprintln!("HELD torrents' files, pieces files, rest: {held:?}");
        assert!(held.iter().sum::<usize>() <= 128, "half the limit at most: {held:?}");
        engine.stop().await;
    });
}

/// #1157's figures: opens a second and speed for a full-speed download, a check and seeding, of a torrent
/// of `PHANTOM_MEASURE_FILES` 1 MiB files (400 by default: librqbit's own seeder here holds every one open) from and to a local librqbit. Prints one
/// line per stage. `cargo test -p service --bin phantom-service -- --ignored --nocapture measure_files_in_use`.
#[test]
#[ignore = "a measurement"]
fn measure_files_in_use() {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, ListenerOptions, SessionOptions};
    let count: usize = std::env::var("PHANTOM_MEASURE_FILES").ok().and_then(|n| n.parse().ok()).unwrap_or(400);
    let quiet = |dir: PathBuf| async move {
        let options = SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
            ..Default::default()
        };
        librqbit::Session::new_with_opts(dir, options).await.unwrap()
    };
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
        let dir = temp();
        let seed = dir.path().join("seed/pack");
        std::fs::create_dir_all(&seed).unwrap();
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        for n in 0..count {
            let bytes: Vec<u8> = (0..1 << 20)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x as u8
                })
                .collect();
            std::fs::write(seed.join(format!("{n:04}.bin")), bytes).unwrap();
        }
        let total = (count << 20) as f64 / (1 << 20) as f64;
        let (seeder, leecher) = (quiet(dir.path().join("seeder")).await, quiet(dir.path().join("leecher")).await);
        let trackers = vec![tracker(seeder.listen_addr().unwrap().port()), tracker(leecher.listen_addr().unwrap().port())];
        let options = CreateTorrentOptions { name: None, trackers, piece_length: Some(256 * 1024) };
        let created = librqbit::create_torrent(&seed, options, &librqbit::spawn_utils::BlockingSpawner::new(2)).await.unwrap();
        let bytes = created.as_bytes().unwrap().to_vec();
        let opts = AddTorrentOptions { overwrite: true, output_folder: Some(seed.to_str().unwrap().into()), ..Default::default() };
        seeder.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(opts)).await.unwrap();
        let engine = engine(dir.path()).await;
        let stage = |what: &str, began: std::time::Instant, opens: u64| {
            let secs = began.elapsed().as_secs_f64();
            let opened = super::super::in_use::OPENS.load(std::sync::atomic::Ordering::Relaxed) - opens;
            eprintln!("MEASURE {what}: {:.1} s, {:.0} MB/s, {opened} opens, {:.0} opens/s", secs, total / secs, opened as f64 / secs);
        };
        let opens = || super::super::in_use::OPENS.load(std::sync::atomic::Ordering::Relaxed);
        let (began, was) = (std::time::Instant::now(), opens());
        let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(bytes.clone()), false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        stage("download", began, was);
        seeder.stop().await;
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
        let (began, was) = (std::time::Instant::now(), opens());
        engine.command(id, TorrentCommand::Check).await.unwrap();
        until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
        stage("check", began, was);
        let leech = dir.path().join("leech");
        std::fs::create_dir_all(&leech).unwrap();
        let opts = AddTorrentOptions { output_folder: Some(leech.to_str().unwrap().into()), ..Default::default() };
        let Ok(AddTorrentResponse::Added(_, leeching)) = leecher.add_torrent(AddTorrent::from_bytes(bytes), Some(opts)).await else {
            panic!("added")
        };
        let (began, was) = (std::time::Instant::now(), opens());
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        while !leeching.stats().finished {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        stage("seeding", began, was);
        engine.stop().await;
        leecher.stop().await;
    });
}

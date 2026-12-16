//! High and Low (#10): the order a torrent's files download in. An order only: which files it gets, what's
//! checked and what's written hang on none of it. Against a real engine, and a local seeder where
//! something downloads.

use super::*;

/// The order librqbit has for torrent `id`'s files, as file names, if it was told one; `None`: librqbit
/// doesn't have the torrent.
async fn order(engine: &Engine, id: u64) -> Option<Vec<String>> {
    let order = engine.inspect(move |a| a.torrents[&id].lib.torrent().map(|h| h.file_order().unwrap_or_default())).await?;
    let files = engine.details(id).await.unwrap().files;
    Some(order.iter().map(|i| files.iter().find(|f| f.index == *i).unwrap().path.to_string_lossy().into_owned()).collect())
}

/// Waits up to 10 seconds for librqbit to have torrent `id`'s files in the order `want`: added again (by a
/// check, or a start), it's told once it's done reading the pieces it saved, when its row is as ever already.
async fn until_order(engine: &Engine, id: u64, want: &[&str], when: &str) {
    let mut now = None;
    for _ in 0..1000 {
        now = order(engine, id).await;
        if now.as_ref().is_some_and(|now| now == want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{when}: {now:?}, not {want:?}");
}

fn set(files: &[usize], priority: Priority) -> TorrentCommand {
    TorrentCommand::SetPriority { files: files.to_vec(), priority }
}

/// Set High and Low, a torrent's files show it, and librqbit has the order, at once, kept over a pause, a
/// check (one set during it too) and a restart. Nothing is checked or added again for it.
#[tokio::test(flavor = "multi_thread")]
async fn the_order_is_kept_over_a_pause_a_check_and_a_restart() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated(dir.path(), &gate).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let [a, b, c] = [index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await, index_of(&engine, id, "c.bin").await];
    assert_eq!(order(&engine, id).await, Some(vec![]), "none High or Low: librqbit's own, by name");
    let added = librqbit_torrent(&engine, id).await;

    engine.command(id, set(&[b], Priority::High)).await.unwrap();
    engine.command(id, set(&[a], Priority::Low)).await.unwrap();
    let first = ["b.bin", "c.bin", "a.bin"];
    until_order(&engine, id, &first, "as it seeds").await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    wait_for(&engine, id, Status::Done { reached: None }).await;
    until_order(&engine, id, &first, "paused").await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    until_order(&engine, id, &first, "resumed").await;
    assert_eq!(librqbit_torrent(&engine, id).await, added, "never added again, so never checked");

    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    until_order(&engine, id, &first, "while it's checked").await;
    engine.command(id, set(&[a], Priority::High)).await.unwrap();
    assert_eq!(find(&engine, id).await.status, Status::Checking, "still");
    let second = ["a.bin", "b.bin", "c.bin"];
    until_order(&engine, id, &second, "set while it's checked").await;
    gate.hold(false);
    wait_for(&engine, id, Status::Seeding).await;
    until_order(&engine, id, &second, "checked").await;
    engine.stop().await;

    let engine = super::engine(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    let mut want = [(a, Priority::High), (b, Priority::High), (c, Priority::Normal)];
    want.sort();
    assert_eq!(priorities(&engine, id).await, want.map(|(_, p)| p), "shown, after a restart");
    until_order(&engine, id, &second, "after a restart").await;
    engine.stop().await;
}

/// ⌘Z of a priority change, and of a Move to Trash, gives each file back High or Low, as it had; set Off
/// and Normal again without it, it's Normal.
#[tokio::test(flavor = "multi_thread")]
async fn undo_gives_high_and_low_back() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let [a, b, c] = [index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await, index_of(&engine, id, "c.bin").await];
    let now = async || {
        let all = priorities(&engine, id).await;
        [all[a], all[b], all[c]]
    };
    engine.command(id, set(&[a], Priority::High)).await.unwrap();
    engine.command(id, set(&[b], Priority::Low)).await.unwrap();
    let mixed = [Priority::High, Priority::Low, Priority::Normal];
    assert_eq!(now().await, mixed);

    engine.command(id, set(&[a, b, c], Priority::Off)).await.unwrap();
    assert_eq!(now().await, [Priority::Off; 3]);
    engine.undo().await.unwrap();
    assert_eq!(now().await, mixed, "each as it had");

    engine.command(id, TorrentCommand::TrashFiles { files: vec![a, b] }).await.unwrap();
    assert_eq!(now().await, [Priority::Off, Priority::Off, Priority::Normal]);
    engine.undo().await.unwrap();
    assert_eq!(now().await, mixed, "back from the Trash too");
    wait_for(&engine, id, Status::Seeding).await;
    until_order(&engine, id, &["a.bin", "c.bin", "b.bin"], "back from the Trash").await;

    engine.command(id, set(&[a], Priority::Off)).await.unwrap();
    engine.command(id, set(&[a], Priority::Normal)).await.unwrap();
    assert_eq!(now().await, [Priority::Normal, Priority::Low, Priority::Normal], "Off forgets High");
    engine.command(id, set(&[b], Priority::Normal)).await.unwrap();
    until_order(&engine, id, &[], "all Normal: librqbit's own order again").await;
    engine.undo().await.unwrap();
    assert_eq!(now().await, [Priority::Normal, Priority::Low, Priority::Normal]);

    // Gone meanwhile, whatever they're set back to: downloaded from nothing, none missing (rule 6).
    engine.command(id, set(&[a], Priority::High)).await.unwrap();
    engine.command(id, set(&[a, b, c], Priority::Off)).await.unwrap();
    for name in ["a.bin", "b.bin", "c.bin"] {
        std::fs::remove_file(file(dir.path(), name)).unwrap();
    }
    settled(&engine).await;
    engine.undo().await.unwrap();
    wait_for(&engine, id, Status::Downloading).await;
    assert_eq!(now().await, mixed);
    assert!(eventually(10, || ["a.bin", "b.bin", "c.bin"].iter().all(|name| file(dir.path(), name).exists())).await);
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Downloading);
    until_order(&engine, id, &["a.bin", "c.bin", "b.bin"], "downloading again").await;
    engine.stop().await;
}

/// The High file downloads first, the Low one last, against the order of their names.
#[tokio::test(flavor = "multi_thread")]
async fn a_high_file_downloads_first_and_a_low_one_last() {
    /// Each file's length.
    const LEN: u64 = 1 << 20;
    /// How much of the next file may come before a file is whole: pieces in flight at once end in any order.
    const AHEAD: u64 = LEN / 4;
    let dir = temp();
    let pack = dir.path().join("seed/pack");
    std::fs::create_dir_all(&pack).unwrap();
    for (n, name) in ["a.bin", "b.bin", "c.bin"].into_iter().enumerate() {
        std::fs::write(pack.join(name), super::checks::bytes(LEN as usize, n as u8 + 3)).unwrap();
    }
    let (seeder, torrent, _, _) = seed(dir.path(), &pack, PIECE as u32).await;
    // Held slow until the High file has started: the moment between it and the Low file is there for as long
    // as the test needs, not for a sampling tick to catch.
    seeder.ratelimits.set_upload_bps(std::num::NonZeroU32::new(64 << 10));
    let engine = engine(dir.path()).await;
    let id = add_made(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let [a, b, c] = [index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await, index_of(&engine, id, "c.bin").await];
    engine.command(id, set(&[c], Priority::High)).await.unwrap();
    engine.command(id, set(&[a], Priority::Low)).await.unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until(&engine, id, |s| *s == Status::Downloading).await;
    let progress =
        async || engine.inspect(move |t| t.torrents[&id].lib.torrent().map(|h| h.stats().file_progress).unwrap_or_default()).await;
    let check = |had: &[u64]| {
        assert!(had[b] <= AHEAD || had[c] == LEN, "Normal waits for High: {had:?}");
        assert!(had[a] <= AHEAD || had[b] == LEN, "Low waits for Normal: {had:?}");
    };
    let mut had = progress().await;
    for _ in 0..2000 {
        if had.len() == 3 && had[c] > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        had = progress().await;
    }
    assert!(had.len() == 3 && had[c] > 0, "the High file started: {had:?}");
    check(&had);
    // The seeder is still held: the Low file can't be whole.
    assert!(had[a] < LEN, "seen as it downloaded: {had:?}");
    seeder.ratelimits.set_upload_bps(None);
    while find(&engine, id).await.status == Status::Downloading {
        let had = progress().await;
        if had.len() == 3 {
            check(&had);
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}

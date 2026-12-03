//! Evidence for a question about librqbit (the pinned fork): a seeder holds every piece, file `b` is then set Off
//! (`update_only_files`) and deleted from disk; a peer asks for a piece that lies only in `b`.
//! No Phantom code: two to three librqbit sessions on localhost.
use std::collections::HashSet;
use std::time::{Duration, Instant};

use librqbit::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, ManagedTorrent, Session, SessionOptions};

const PIECE: usize = 16 * 1024;

async fn by(mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

async fn session(dir: &std::path::Path) -> std::sync::Arc<Session> {
    let options = SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
        ..Default::default()
    };
    Session::new_with_opts(dir.join("session"), options).await.unwrap()
}

fn describe(name: &str, t: &ManagedTorrent) {
    let s = t.stats();
    let peers = s.live.as_ref().map(|l| format!("{:?}", l.snapshot.peer_stats));
    println!("{name}: state={} error={:?} finished={} file_progress={:?} peers={peers:?}", s.state, s.error, s.finished, s.file_progress);
}

/// The file is unlinked: librqbit still holds it open, so the read succeeds from the unlinked inode.
#[tokio::test]
async fn deleted() {
    run(false).await;
}

/// The file is emptied in place: the open handle reads past the end.
#[tokio::test]
async fn emptied() {
    run(true).await;
}

async fn run(empty: bool) {
    let dir = tempfile::tempdir().unwrap();
    let seed = dir.path().join("seed");
    let pack = seed.join("pack");
    std::fs::create_dir_all(&pack).unwrap();
    // Two files of 4 whole pieces each: no piece spans both.
    let content = |salt: u8| (0..4 * PIECE).map(|i| (i as u8).wrapping_mul(31).wrapping_add(salt)).collect::<Vec<u8>>();
    std::fs::write(pack.join("a"), content(1)).unwrap();
    std::fs::write(pack.join("b"), content(2)).unwrap();
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let options = CreateTorrentOptions { piece_length: Some(PIECE as u32), ..Default::default() };
    let torrent = librqbit::create_torrent(&pack, options, &spawner).await.unwrap().as_bytes().unwrap().to_vec();

    let seeder = session(&seed).await;
    let add = AddTorrentOptions { overwrite: true, output_folder: Some(pack.to_str().unwrap().into()), ..Default::default() };
    let sh = seeder.add_torrent(AddTorrent::from_bytes(torrent.clone()), Some(add)).await.unwrap().into_handle().unwrap();
    let _ = by(|| sh.stats().finished).await;
    describe("seeder start", &sh);
    assert!(by(|| sh.stats().finished && sh.live().is_some()).await, "the seeder has everything");

    // b Off, then b gone.
    seeder.update_only_files(&sh, &HashSet::from([0])).await.unwrap();
    describe("seeder after Off", &sh);
    if empty {
        std::fs::OpenOptions::new().write(true).open(pack.join("b")).unwrap().set_len(0).unwrap();
    } else {
        std::fs::remove_file(pack.join("b")).unwrap();
    }
    let addr = seeder.listen_addr().unwrap();

    let leech = |name: &'static str, files: usize| {
        let (torrent, base) = (torrent.clone(), dir.path().join(name));
        async move {
            std::fs::create_dir_all(&base).unwrap();
            let s = session(&base).await;
            let o = AddTorrentOptions {
                overwrite: true,
                output_folder: Some(base.to_str().unwrap().into()),
                only_files: Some(vec![files]),
                initial_peers: Some(vec![addr]),
                ..Default::default()
            };
            let h = s.add_torrent(AddTorrent::from_bytes(torrent), Some(o)).await.unwrap().into_handle().unwrap();
            (s, h)
        }
    };
    let (_s1, wants_b) = leech("wants_b", 1).await;
    let (_s2, wants_a) = leech("wants_a", 0).await;

    // The other file is still served: an event, not a sleep.
    assert!(by(|| wants_a.stats().finished).await, "a is served");
    // Then b's leecher has had the seeder as long as a's: has it got anything?
    let got_b = by(|| wants_b.stats().file_progress.get(1).copied().unwrap_or(0) > 0).await;
    describe("seeder", &sh);
    describe("leecher wanting a", &wants_a);
    describe("leecher wanting b", &wants_b);
    println!("leecher got any of b: {got_b}");
    assert!(sh.live().is_some(), "the seeder is still live");
    assert!(sh.stats().error.is_none());
}

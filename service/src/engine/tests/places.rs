//! librqbit's limits on a drive (#1135, #1407): 8 reads and writes, and 3 torrents checked. An add takes none
//! of them, so reads that hang on a drive hold up no command.

use std::collections::HashSet;
use std::sync::Mutex;

use super::super::drives;
use super::super::files::{Factory, Gate};
use super::super::stream::Reading;
use super::*;

#[cfg(target_os = "linux")]
type Mounts = crate::platform::Pretend;
/// On macOS two folders outside `/Volumes` are two drives as they are.
#[cfg(not(target_os = "linux"))]
type Mounts = ();

/// A whole torrent that's paused.
const DONE: Status = Status::Done { reached: None };

/// The reads of some torrents wait while it's held.
struct Disk {
    gate: Arc<Gate>,
    /// The torrents whose reads wait, by info hash.
    hung: Arc<Mutex<HashSet<String>>>,
    /// The torrent of each read that waits.
    waiting: Arc<Mutex<Vec<String>>>,
    /// Lets the reads go however the test ends.
    _opens: Opens,
}

impl Disk {
    async fn engine(dir: &Path) -> (Engine, Self) {
        let gate = Arc::new(Gate::default());
        gate.hold(true);
        let hung = Arc::new(Mutex::new(HashSet::<String>::new()));
        let waiting = Arc::new(Mutex::new(Vec::new()));
        let (at, of, now) = (gate.clone(), hung.clone(), waiting.clone());
        let factory = Factory::default().holding_reads_of(Arc::new(move |hash: &str, _: &dyn Fn() -> bool| {
            if of.lock().unwrap().contains(hash) && at.is_held() {
                now.lock().unwrap().push(hash.to_owned());
                at.wait();
            }
        }));
        let disk = Self { _opens: Opens(gate.clone()), gate, hung, waiting };
        (engine_factory(dir, factory).await, disk)
    }

    fn waiting(&self) -> usize {
        self.waiting.lock().unwrap().len()
    }
}

/// Writes `<name>/a.mkv` and `<name>/b.bin` into `downloads` and returns a .torrent of them, complete once added.
async fn on_disk(downloads: &Path, name: &str) -> AddSource {
    let folder = downloads.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    for (file, by) in [("a.mkv", 3), ("b.bin", 5)] {
        std::fs::write(folder.join(file), super::checks::bytes(2 * PIECE, by)).unwrap();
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

/// Two folders under `dir`, each a drive of its own.
fn two_drives(dir: &Path) -> (PathBuf, PathBuf, Mounts) {
    let (downloads, other) = (dir.join("downloads"), dir.join("other"));
    for folder in [&downloads, &other] {
        std::fs::create_dir_all(folder).unwrap();
    }
    #[cfg(target_os = "linux")]
    let mounts = {
        let mounts = crate::platform::pretend(dir);
        mounts.set(&[&downloads, &other], &[&downloads, &other]);
        mounts
    };
    #[cfg(not(target_os = "linux"))]
    let mounts = ();
    assert_ne!(drives::name(&downloads), drives::name(&other));
    (downloads, other, mounts)
}

/// Every place of a drive's reads held by a stuck one: eight streams of a torrent there.
struct Stuck {
    engine: Engine,
    disk: Disk,
    _streams: Vec<Reading>,
    _mounts: Mounts,
    /// Paused, its files whole, on the stuck drive.
    film: u64,
    /// On the other drive, paused.
    elsewhere: u64,
}

impl Stuck {
    /// With `before` done to `film` while the drive answers.
    async fn new(dir: &Path, before: Option<TorrentCommand>) -> Self {
        let (downloads, other, mounts) = two_drives(dir);
        let (engine, disk) = Disk::engine(dir).await;
        let played = add(&engine, &downloads, on_disk(&downloads, "played").await, false).await.unwrap().id;
        wait_for(&engine, played, Status::Seeding).await;
        let video = index_of(&engine, played, "a.mkv").await;
        let film = add(&engine, &downloads, on_disk(&downloads, "film").await, false).await.unwrap().id;
        wait_for(&engine, film, Status::Seeding).await;
        engine.command(film, TorrentCommand::Pause).await.unwrap();
        wait_for(&engine, film, DONE).await;
        let elsewhere = add(&engine, &other, torrent_file("c.bin"), true).await.unwrap().id;
        wait_for(&engine, elsewhere, Status::Paused).await;
        if let Some(command) = before {
            engine.command(film, command).await.unwrap();
        }

        let hash = find(&engine, played).await.info_hash;
        disk.hung.lock().unwrap().insert(hash);
        let mut streams = Vec::new();
        for _ in 0..8 {
            streams.push(engine.stream(played, video).await.unwrap().expect("it streams").read(0..PIECE as u64));
        }
        assert!(eventually(20, || disk.waiting() == 8).await, "{} reads hang", disk.waiting());
        Self { engine, disk, _streams: streams, _mounts: mounts, film, elsewhere }
    }

    async fn answered<T>(&self, answer: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(10), answer).await.expect("answered while the drive's places are held")
    }

    /// A command to the torrent on the other drive is answered and done.
    async fn another_drive_goes_on(&self) {
        self.answered(self.engine.command(self.elsewhere, TorrentCommand::Resume)).await.unwrap();
        wait_for(&self.engine, self.elsewhere, Status::Downloading).await;
    }

    /// The reads end, and `film` is added back whole.
    async fn ends(self) {
        assert_eq!(self.disk.waiting(), 8, "the places were held throughout");
        self.disk.gate.hold(false);
        wait_for(&self.engine, self.film, DONE).await;
        self.engine.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_on_a_drive_whose_places_are_all_held_is_answered() {
    let dir = temp();
    let stuck = Stuck::new(dir.path(), None).await;
    stuck.answered(stuck.engine.command(stuck.film, TorrentCommand::Check)).await.unwrap();
    stuck.another_drive_goes_on().await;
    assert_eq!(find(&stuck.engine, stuck.film).await.status, Status::Checking, "its check waits for a place");
    stuck.ends().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undo_on_a_drive_whose_places_are_all_held_is_answered() {
    let dir = temp();
    let stuck = Stuck::new(dir.path(), Some(TorrentCommand::Remove)).await;
    stuck.answered(stuck.engine.undo()).await.unwrap();
    stuck.another_drive_goes_on().await;
    stuck.ends().await;
}

/// librqbit's limit on a drive's checks, which the adds no longer pass through.
#[tokio::test(flavor = "multi_thread")]
async fn three_torrents_of_a_drive_are_checked_at_once_at_most() {
    let dir = temp();
    let (downloads, other, _mounts) = two_drives(dir.path());
    let (engine, disk) = Disk::engine(dir.path()).await;
    let mut ids = Vec::new();
    for name in ["one", "two", "three", "four", "five"] {
        let source = on_disk(&downloads, name).await;
        let AddSource::TorrentFile(bytes) = &source else { unreachable!() };
        let torrent = librqbit::torrent_from_bytes(bytes).unwrap();
        disk.hung.lock().unwrap().insert(torrent.info_hash.as_string());
        ids.push(add(&engine, &downloads, source, true).await.unwrap().id);
    }
    assert!(eventually(20, || disk.waiting() == 3).await, "{} checks read", disk.waiting());
    // One added since, on another drive, is checked whole: the two left over had their turn to start.
    let apart = add(&engine, &other, on_disk(&other, "apart").await, true).await.unwrap().id;
    wait_for(&engine, apart, DONE).await;
    let reading: HashSet<String> = disk.waiting.lock().unwrap().iter().cloned().collect();
    assert_eq!((disk.waiting(), reading.len()), (3, 3));
    for &id in &ids {
        assert_eq!(find(&engine, id).await.status, Status::Checking);
    }
    disk.gate.hold(false);
    for id in ids {
        wait_for(&engine, id, DONE).await;
    }
    engine.stop().await;
}

//! #1116: a write its drive doesn't answer. Pause waits for it 2 s at most, and then the drive counts as
//! one that doesn't answer (#835) until it ends; whatever moves, deletes or trashes the torrent's files
//! waits for it first, off the actor.

use crate::platform::fs::MetadataExt as _;
use std::time::Instant;

use proto::{Action, FileName, FilePath, Unavailable};

use super::super::drives;
use super::moving::{bytes_in, move_to};
use super::*;

/// How long a drive is silent before it's unavailable: soon, or only after a test has acted.
const SOON: drives::Patience = drives::Patience { wait: drives::PATIENCE.wait, unavailable_after: Duration::from_secs(1) };
const LATER: drives::Patience = drives::Patience { wait: drives::PATIENCE.wait, unavailable_after: Duration::from_secs(60) };

/// An engine with torrent `film` (`a.bin` and `b.bin`, which a seeder of the test's has) on a drive with
/// `pack`, seeding, and a torrent on another drive. Writes wait at the gate, their file locked, while it's
/// held.
struct Drive {
    engine: Arc<Engine>,
    gate: Arc<super::super::files::Gate>,
    /// Holds each write before it begins.
    begins: Arc<super::super::files::Gate>,
    /// Holds a grant as it's about to write into a file.
    grants: Arc<super::super::files::Gate>,
    /// Lets them all go however the test ends.
    _opens: [Opens; 3],
    /// Keeps the drive's patience.
    _patience: drives::Silence,
    _seeder: Arc<librqbit::Session>,
    downloads: PathBuf,
    film: u64,
    hash: String,
    pack: u64,
    elsewhere: u64,
    whole: [Vec<u8>; 2],
}

/// [`Drive`], `film` added paused.
async fn drive(dir: &Path, patience: drives::Patience) -> Drive {
    let seeded = dir.join("seed/film");
    std::fs::create_dir_all(&seeded).unwrap();
    let whole = [super::checks::bytes(8 * PIECE, 3), super::checks::bytes(2 * PIECE, 5)];
    for (name, bytes) in ["a.bin", "b.bin"].iter().zip(&whole) {
        std::fs::write(seeded.join(name), bytes).unwrap();
    }
    let (seeder, torrent, hash, _) = seed(dir, &seeded, PIECE as u32).await;
    let [gate, begins, grants]: [Arc<super::super::files::Gate>; 3] = Default::default();
    let opens = [Opens(gate.clone()), Opens(begins.clone()), Opens(grants.clone())];
    let (writing, beginning, growing) = (gate.clone(), begins.clone(), grants.clone());
    let hook = Arc::new(move |at| match at {
        super::super::files::At::Begin => beginning.wait(),
        super::super::files::At::Writing => writing.wait(),
        super::super::files::At::Growing => growing.wait(),
        _ => {}
    });
    let engine = engine_factory(dir, super::super::files::Factory::default().with_hook(hook)).await;
    let (downloads, other) = (dir.join("downloads"), dir.join("other"));
    let pack = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, pack, Status::Seeding).await;
    let elsewhere = add(&engine, &other, torrent_file("c.bin"), true).await.unwrap().id;
    wait_for(&engine, elsewhere, Status::Paused).await;
    let film = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, film, Status::Paused).await;
    let held = drives::silence(&downloads, patience);
    held.answers(true);
    Drive {
        engine: Arc::new(engine),
        gate,
        begins,
        grants,
        _opens: opens,
        _patience: held,
        _seeder: seeder,
        downloads,
        film,
        hash,
        pack,
        elsewhere,
        whole,
    }
}

impl Drive {
    /// Runs `film` until a write of it is under way that doesn't end.
    async fn sticks(&self) {
        self.gate.hold(true);
        self.engine.command(self.film, TorrentCommand::Resume).await.unwrap();
        assert!(eventually(20, || self.gate.waiting()).await, "nothing is written");
    }

    /// Waits until something waits for the write to end, to act on `film`'s files.
    async fn waits(&self) {
        let hash = self.hash.clone();
        until_actor(&self.engine, "waits for the write", move |a| a.factory.waits(&hash)).await;
    }

    /// The drive answers.
    fn answers(&self) {
        self.gate.hold(false);
    }

    fn cant_open(&self) -> Status {
        let path = AbsolutePath::new(&self.downloads).unwrap();
        Status::DestinationUnavailable { reason: Unavailable::CantOpen { path } }
    }

    /// `command` of `film`, answered soon.
    async fn command(&self, command: TorrentCommand) -> Result<(), Failure> {
        let soon = Instant::now();
        let answer = tokio::time::timeout(Duration::from_secs(15), self.engine.command(self.film, command)).await;
        answer.unwrap_or_else(|_| panic!("not answered in {:?}", soon.elapsed()))
    }

    /// `film`'s files in the folder `at` are whole, once it's downloaded and runs: it says Seeding before that, while
    /// what was kept aside of them is still being written in (#1634).
    async fn downloads_whole(&self, engine: &Engine, at: &Path, names: [&str; 2]) {
        wait_for(engine, self.film, Status::Seeding).await;
        for (name, bytes) in names.iter().zip(&self.whole) {
            assert!(std::fs::read(at.join(name)).unwrap() == *bytes, "{name} is whole");
        }
    }

    /// The drive answers the film's drive again: what was refused meanwhile isn't any more.
    async fn back(&self) {
        let path = self.downloads.clone();
        let answered = eventually(20, || drives::ask(&path, || ()).is_ok());
        assert!(answered.await, "the drive answers");
    }
}

/// A Pause is answered though a write doesn't end; then every torrent on its drive is Can't open the
/// folder, and no other, and nothing starts there, until the write ends: they're back by themselves.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_over_a_stuck_write_is_answered_and_its_drive_is_unavailable_till_it_ends() {
    let dir = temp();
    let d = drive(dir.path(), SOON).await;
    d.sticks().await;
    size_checks(&d.engine, 2).await;
    assert_eq!(find(&d.engine, d.pack).await.status, Status::Seeding, "nothing's different till it's paused");
    d.command(TorrentCommand::Pause).await.unwrap();
    for id in [d.film, d.pack] {
        wait_for(&d.engine, id, d.cant_open()).await;
    }
    assert!(d.gate.waiting(), "the write's still under way");
    assert_eq!(find(&d.engine, d.elsewhere).await.status, Status::Paused, "another drive carries on");
    d.engine.command(d.elsewhere, TorrentCommand::Resume).await.unwrap();
    assert!(d.command(TorrentCommand::Resume).await.is_err(), "nothing starts there");
    d.answers();
    wait_for(&d.engine, d.film, Status::Paused).await;
    wait_for(&d.engine, d.pack, Status::Seeding).await;
    d.command(TorrentCommand::Resume).await.unwrap();
    d.downloads_whole(&d.engine, &d.downloads.join("film"), ["a.bin", "b.bin"]).await;
    d.engine.stop().await;
}

/// A drive of a running service that goes silent answers a command with Waiting for drive during its first
/// seconds, as the start's does (#1267); the row holds what it last found (rule 3).
#[tokio::test(flavor = "multi_thread")]
async fn a_command_in_a_drives_first_seconds_of_silence_is_told_it_is_waiting() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    d.sticks().await;
    d.command(TorrentCommand::Pause).await.unwrap();
    let resume = d.command(TorrentCommand::Resume).await;
    assert_eq!(
        refusal(resume),
        (d.film, TorrentRefusal::DestinationUnavailable { action: Action::Resume, reason: Unavailable::WaitingForDrive })
    );
    assert_eq!(find(&d.engine, d.pack).await.status, Status::Seeding, "the row holds what it last found");
    d.answers();
    d.engine.stop().await;
}

/// Where `film`'s two files are once a command is over, from the test's folder; none: not there.
type After = Option<(&'static str, [&'static str; 2])>;

/// A command, given which file `a.bin` is.
type Make = Box<dyn Fn(usize) -> TorrentCommand + Send>;

/// `command`, over a write of `film` that doesn't end (`first` done before it, paused), does nothing to
/// any file until it ends, while the engine answers; then it's done as ever.
async fn waits(dir: &Path, first: Option<Make>, command: Option<Make>, after: After) {
    let d = drive(dir, LATER).await;
    let a = index_of(&d.engine, d.film, "a.bin").await;
    if let Some(first) = first {
        // Its files there, and stopped.
        d.command(TorrentCommand::Resume).await.unwrap();
        wait_for(&d.engine, d.film, Status::Seeding).await;
        d.command(TorrentCommand::Pause).await.unwrap();
        std::fs::write(d.downloads.join("film/a.bin"), vec![0; 8 * PIECE]).unwrap();
        d.command(TorrentCommand::Check).await.unwrap();
        wait_for(&d.engine, d.film, Status::Paused).await;
        d.command(first(a)).await.unwrap();
    }
    d.sticks().await;
    let before = paths(dir);
    let answer = match command {
        Some(command) => {
            let asked = d.engine.command_later(d.film, command(a));
            tokio::spawn(asked)
        }
        None => {
            let asked = d.engine.undo_later();
            tokio::spawn(async move { asked.await.map(|_| ()) })
        }
    };
    d.waits().await;
    d.engine.command(d.elsewhere, TorrentCommand::Resume).await.unwrap();
    assert!(!answer.is_finished() && d.gate.waiting());
    assert_eq!(paths(dir), before, "nothing moved");
    d.answers();
    tokio::time::timeout(STATUS_WITHIN, answer).await.expect("it ends").unwrap().unwrap();
    d.back().await;
    match after {
        Some((at, names)) => {
            let at = dir.join(at);
            d.downloads_whole(&d.engine, &at, names).await;
            assert_eq!(bytes_in(&dir.join("downloads")).len() + bytes_in(&dir.join("to")).len(), 3 + 2, "nothing left behind");
        }
        None => assert!(!d.downloads.join("film").exists(), "in the Trash"),
    }
    d.engine.stop().await;
}

/// Every file of the test's downloads, the place it moves to and the Trash.
fn paths(dir: &Path) -> Vec<PathBuf> {
    ["downloads", "to", "trash"]
        .iter()
        .flat_map(|f| bytes_in(&dir.join(f)).into_keys().map(|p| Path::new(f).join(p)).collect::<Vec<_>>())
        .collect()
}

fn rename(_: usize) -> TorrentCommand {
    TorrentCommand::Rename { name: FileName::new("movie").unwrap(), clash: None }
}

/// `film`'s `a.bin` into a folder: file 0 or 1, as the .torrent lists them.
fn place(a: usize) -> TorrentCommand {
    TorrentCommand::PlaceFiles { to: [(a, FilePath::new("sub/a.bin").unwrap())].into(), clash: None }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_waits_for_a_stuck_write() {
    let dir = temp();
    let to = dir.path().join("to");
    std::fs::create_dir_all(&to).unwrap();
    waits(dir.path(), None, Some(Box::new(move |_| move_to(&to))), Some(("to/film", ["a.bin", "b.bin"]))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rename_and_its_undo_wait_for_a_stuck_write() {
    let (dir, again) = (temp(), temp());
    tokio::join!(
        waits(dir.path(), None, Some(Box::new(rename)), Some(("downloads/movie", ["a.bin", "b.bin"]))),
        waits(again.path(), Some(Box::new(rename)), None, Some(("downloads/film", ["a.bin", "b.bin"]))),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_and_its_undo_wait_for_a_stuck_write() {
    let (dir, again) = (temp(), temp());
    tokio::join!(
        waits(dir.path(), None, Some(Box::new(place)), Some(("downloads/film", ["sub/a.bin", "b.bin"]))),
        waits(again.path(), Some(Box::new(place)), None, Some(("downloads/film", ["a.bin", "b.bin"]))),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delete_waits_for_a_stuck_write() {
    let dir = temp();
    waits(dir.path(), None, Some(Box::new(|_| TorrentCommand::Delete)), None).await;
}

/// ⌘Z of a Delete that waits for the write: nothing goes, and the torrent's back.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_of_a_delete_that_waits_for_a_stuck_write_waits_too() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    d.sticks().await;
    let before = paths(dir.path());
    let deleted = tokio::spawn(d.engine.command_later(d.film, TorrentCommand::Delete));
    d.waits().await;
    let undone = tokio::spawn(d.engine.undo_later());
    d.engine.inspect(|_| ()).await;
    assert_eq!(paths(dir.path()), before, "nothing moved");
    d.answers();
    let (_, undone) = (deleted.await.unwrap(), undone.await.unwrap());
    undone.unwrap();
    assert_eq!(paths(dir.path()), before, "nothing went");
    d.back().await;
    d.downloads_whole(&d.engine, &d.downloads.join("film"), ["a.bin", "b.bin"]).await;
    d.engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_trash_waits_for_a_stuck_write() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    d.sticks().await;
    let a = index_of(&d.engine, d.film, "a.bin").await;
    let before = paths(dir.path());
    let trashed = tokio::spawn(d.engine.command_later(d.film, TorrentCommand::TrashFiles { files: vec![a] }));
    d.waits().await;
    d.engine.command(d.elsewhere, TorrentCommand::Resume).await.unwrap();
    assert_eq!(paths(dir.path()), before, "nothing moved");
    d.answers();
    tokio::time::timeout(STATUS_WITHIN, trashed).await.expect("it ends").unwrap().unwrap();
    assert!(!d.downloads.join("film/a.bin").exists(), "in the Trash");
    let went = bytes_in(&dir.path().join("trash"));
    assert_eq!(went.len(), 1);
    d.back().await;
    d.engine.undo().await.unwrap();
    d.downloads_whole(&d.engine, &d.downloads.join("film"), ["a.bin", "b.bin"]).await;
    d.engine.stop().await;
}

/// Pieces of `a.bin` that came as it was in the Trash are kept aside, and ⌘Z's check counts them (#1634): it says
/// Seeding from then on, but runs only once they're written into the file. One that comes before it goes is
/// kept aside too since it was set Off, and forgotten as it goes (ADR 0014): it's downloaded again (#1800).
#[tokio::test(flavor = "multi_thread")]
async fn pieces_that_came_as_a_file_was_in_the_trash_are_in_it_before_its_torrent_runs() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    d.sticks().await;
    // The rest comes only once `a.bin` is in the Trash.
    d.begins.hold(true);
    let (film, a) = (d.film, index_of(&d.engine, d.film, "a.bin").await);
    let trashed = tokio::spawn(d.engine.command_later(film, TorrentCommand::TrashFiles { files: vec![a] }));
    d.waits().await;
    // Holds the actor, which would let go of the file, until all of both has come: later, it would take the seeder being
    // connected to again.
    let (begun, begins) = tokio::sync::oneshot::channel();
    let (engine, hash) = (d.engine.clone(), d.hash.clone());
    let came = tokio::spawn(async move {
        let all_came = move |x: &mut super::super::actor::Actor| {
            begun.send(()).unwrap();
            let handle = x.torrents[&film].lib.torrent().unwrap();
            let began = Instant::now();
            tokio::task::block_in_place(|| {
                while handle.stats().file_progress.iter().sum::<u64>() < 10 * PIECE as u64 {
                    assert!(began.elapsed() < Duration::from_secs(20), "the rest doesn't come");
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            x.factory.storage().torrent(&hash).slots.parts().bytes(a)
        };
        engine.inspect(all_came).await
    });
    begins.await.unwrap();
    d.answers();
    let folder = d.downloads.join("film");
    let at = folder.join("a.bin");
    assert!(eventually(20, move || !at.exists()).await, "a.bin doesn't go to the Trash");
    d.begins.hold(false);
    assert!(came.await.unwrap() > 0, "nothing came once a.bin was in the Trash");
    trashed.await.unwrap().unwrap();
    d.back().await;
    // It runs again, for `b.bin` alone.
    wait_for(&d.engine, film, Status::Seeding).await;
    d.grants.hold(true);
    let undone = tokio::spawn(d.engine.undo_later());
    let grants = d.grants.clone();
    assert!(eventually(20, move || grants.waiting()).await, "nothing is written in");
    until(&d.engine, film, |s| *s == Status::Seeding).await;
    assert!(std::fs::read(folder.join("a.bin")).unwrap() != d.whole[0], "not written in yet");
    assert!(!librqbit_live(&d.engine, film).await, "nothing is offered to peers yet");
    let written_in = async {
        polls(&d.engine, 1).await;
        d.grants.hold(false);
    };
    tokio::join!(d.downloads_whole(&d.engine, &folder, ["a.bin", "b.bin"]), written_in);
    undone.await.unwrap().unwrap();
    d.engine.stop().await;
}

/// ⌘Z of a Move to Trash, its file downloaded again since: the new copy goes to the Trash only once a write
/// into it ends, then the old one's back.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_of_a_move_to_trash_waits_for_a_stuck_write_into_the_new_copy() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    let (a, film) = (index_of(&d.engine, d.film, "a.bin").await, d.downloads.join("film"));
    d.command(TorrentCommand::Resume).await.unwrap();
    wait_for(&d.engine, d.film, Status::Seeding).await;
    let old = crate::platform::fs::metadata(film.join("a.bin")).unwrap().ino();
    d.command(TorrentCommand::TrashFiles { files: vec![a] }).await.unwrap();
    d.gate.hold(true);
    d.command(TorrentCommand::SetPriority { files: vec![a], priority: Priority::Normal }).await.unwrap();
    assert!(eventually(20, || d.gate.waiting()).await, "nothing is written");
    // The priority first: the file's Off again, its new copy where it is.
    d.engine.undo().await.unwrap();
    let before = paths(dir.path());
    let undone = tokio::spawn(d.engine.undo_later());
    d.waits().await;
    assert_eq!(paths(dir.path()), before, "nothing moved");
    assert_ne!(crate::platform::fs::metadata(film.join("a.bin")).unwrap().ino(), old);
    d.answers();
    let undone = tokio::time::timeout(STATUS_WITHIN, undone).await.expect("it ends").unwrap().unwrap();
    assert!(undone.stayed.is_empty(), "{:?}", undone.stayed);
    assert_eq!(crate::platform::fs::metadata(film.join("a.bin")).unwrap().ino(), old, "the old one's back");
    assert_eq!(bytes_in(&dir.path().join("trash")).len(), 1, "the new one's in the Trash");
    d.back().await;
    d.downloads_whole(&d.engine, &film, ["a.bin", "b.bin"]).await;
    d.engine.stop().await;
}

/// A Remove is done at once, and leaves the files as they are; the stub it deletes goes once the write ends.
/// Added back by ⌘Z then, the torrent is whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_over_a_stuck_write_touches_no_file_till_it_ends() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    let film = d.film;
    let stub = d.engine.inspect(move |a| a.torrents[&film].record.stub_path(1).unwrap()).await;
    d.sticks().await;
    std::fs::create_dir_all(stub.parent().unwrap()).unwrap();
    std::fs::write(&stub, "a stub").unwrap();
    let before = paths(dir.path());
    d.command(TorrentCommand::Remove).await.unwrap();
    assert!(d.engine.listing().await.iter().all(|t| t.id != film));
    assert_eq!(paths(dir.path()), before, "nothing went");
    d.answers();
    assert!(eventually(20, || !stub.exists()).await, "the stub goes");
    d.back().await;
    d.engine.undo().await.unwrap();
    d.downloads_whole(&d.engine, &d.downloads.join("film"), ["a.bin", "b.bin"]).await;
    d.engine.stop().await;
}

/// A Check reads no file while a write is under way, and reads them all once it ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_over_a_stuck_write_reads_the_files_once_it_ends() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    d.sticks().await;
    d.command(TorrentCommand::Check).await.unwrap();
    wait_for(&d.engine, d.film, Status::Checking).await;
    let film = d.film;
    size_checks(&d.engine, 2).await;
    assert!(d.engine.inspect(move |a| a.torrents[&film].lib.torrent().is_none()).await, "librqbit hasn't got it");
    d.answers();
    d.downloads_whole(&d.engine, &d.downloads.join("film"), ["a.bin", "b.bin"]).await;
    d.engine.stop().await;
}

/// A Quit while a Move waits for the write ends too: nothing moved.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_while_a_move_waits_for_a_stuck_write_moves_nothing() {
    let dir = temp();
    let d = drive(dir.path(), LATER).await;
    std::fs::create_dir_all(dir.path().join("to")).unwrap();
    d.sticks().await;
    let before = paths(dir.path());
    let moved = tokio::spawn(d.engine.command_later(d.film, move_to(&dir.path().join("to"))));
    d.waits().await;
    tokio::time::timeout(STATUS_WITHIN, d.engine.stop()).await.expect("it stops");
    assert!(moved.await.unwrap().is_err(), "interrupted");
    assert!(d.gate.waiting(), "the write's still under way");
    assert_eq!(paths(dir.path()), before, "nothing moved");
}

/// A Quit ends though a write doesn't, and so does a restart for new settings: the next engine starts
/// nothing on the drive till the write ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_over_a_stuck_write_ends_and_the_next_start_waits_for_it() {
    let dir = temp();
    let d = drive(dir.path(), SOON).await;
    d.sticks().await;
    tokio::time::timeout(STATUS_WITHIN, d.engine.stop()).await.expect("it stops");
    assert!(d.gate.waiting(), "the write's still under way");
    let next = engine(dir.path()).await;
    for id in [d.film, d.pack] {
        wait_for(&next, id, d.cant_open()).await;
        assert!(next.inspect(move |a| a.torrents[&id].lib.torrent().is_none()).await, "librqbit hasn't got it");
    }
    d.answers();
    wait_for(&next, d.pack, Status::Seeding).await;
    d.downloads_whole(&next, &d.downloads.join("film"), ["a.bin", "b.bin"]).await;
    next.stop().await;
}

/// librqbit's reads, the `n`th from now waiting at the gate while it's held.
#[derive(Default)]
struct Reads {
    gate: super::super::files::Gate,
    left: std::sync::atomic::AtomicUsize,
}

impl Reads {
    /// An engine whose reads these are.
    async fn engine(self: &Arc<Self>, dir: &Path) -> Engine {
        let reads = self.clone();
        let hook = Arc::new(move |at| {
            let count = |left: usize| left.checked_sub(1);
            let order = std::sync::atomic::Ordering::SeqCst;
            if at == super::super::files::At::Reading && reads.left.try_update(order, order, count) == Ok(1) {
                reads.gate.wait();
            }
        });
        engine_factory(dir, super::super::files::Factory::default().with_hook(hook)).await
    }

    fn hold(&self, n: usize) {
        self.gate.hold(true);
        self.left.store(n, std::sync::atomic::Ordering::SeqCst);
    }

    /// Lets it go, and waits until librqbit's torrent it read, `old`, is gone.
    async fn end(&self, old: std::sync::Weak<librqbit::ManagedTorrent>) {
        assert!(self.gate.waiting() && old.strong_count() > 0, "still reading");
        self.gate.hold(false);
        assert!(eventually(20, || old.strong_count() == 0).await, "its reader is gone");
    }
}

async fn librqbits(engine: &Engine, id: u64) -> std::sync::Weak<librqbit::ManagedTorrent> {
    engine.inspect(move |a| Arc::downgrade(a.torrents[&id].lib.torrent().unwrap())).await
}

/// The file that holds the pieces librqbit saved of the torrent, held open: none made since is given its inode.
fn saved(dir: &Path, hash: &str) -> super::super::bitv::Saved {
    super::super::bitv::Saved::at(&saved_at(dir, hash)).expect("its pieces, saved")
}

fn saved_at(dir: &Path, hash: &str) -> PathBuf {
    super::super::bitv::path(&dir.join("data/session"), hash)
}

/// A check whose last read ends only once it was cancelled, and the torrent added back, saves nothing
/// over what that one has.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_ends_after_it_was_cancelled_saves_nothing() {
    let dir = temp();
    let reads = Arc::new(Reads::default());
    let engine = reads.engine(dir.path()).await;
    let source = super::renaming::one_file(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    // Of its two pieces.
    reads.hold(2);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    assert!(eventually(20, || reads.gate.waiting()).await, "nothing is read");
    let old = librqbits(&engine, id).await;
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    let before = saved(dir.path(), &hash);
    reads.end(old).await;
    assert!(before.is_at(&saved_at(dir.path(), &hash)), "what it has saved is its own");
    engine.stop().await;
}

/// Nor does what reads the pieces it saved, as it's added back, drop them once it's been added again.
#[tokio::test(flavor = "multi_thread")]
async fn a_sampling_that_ends_after_the_torrent_was_taken_out_drops_nothing() {
    let dir = temp_taken_out();
    let downloads = dir.path().join("downloads");
    let (id, hash) = {
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
        (id, find(&engine, id).await.info_hash)
    };
    let reads = Arc::new(Reads::default());
    reads.hold(1);
    let engine = reads.engine(dir.path()).await;
    assert!(eventually(20, || reads.gate.waiting()).await, "nothing is read");
    let old = librqbits(&engine, id).await;
    std::fs::rename(&downloads, dir.path().join("away")).unwrap();
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    std::fs::rename(dir.path().join("away"), &downloads).unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    let before = saved(dir.path(), &hash);
    reads.end(old).await;
    assert!(before.is_at(&saved_at(dir.path(), &hash)), "what it has saved is its own");
    engine.stop().await;
}

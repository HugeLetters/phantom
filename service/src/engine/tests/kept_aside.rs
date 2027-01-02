//! Rule 6's kept-aside bytes of a stopped torrent (#1640, #1634): once a file is its own again, they're written into it
//! though the torrent stays stopped, so one that says Done has whole files. Never into a file a person changed.

use std::sync::atomic::{AtomicBool, Ordering};

use super::super::drives;
use super::super::files::{At, Gate};
use super::checks::bytes;
use super::*;

/// Of four blocks: a file added with blocks of zeros in a piece is one not downloaded yet, not another file.
const PIECE: usize = 65536;
/// a.bin's part of the piece it shares with b.bin.
const SHARED: usize = 23 * 1024;

/// A stopped torrent of a.bin and b.bin, b.bin whole. a.bin is Off, all of it on disk but its part of the piece it shares
/// with b.bin, which came with b.bin's and is kept aside. It says Done, as it gets only b.bin.
struct Stopped {
    engine: Engine,
    id: u64,
    a: usize,
    path: PathBuf,
    whole: Vec<u8>,
    torrent: Vec<u8>,
    hash: String,
    /// Holds a grant as it's about to write into a file.
    writes: Opens,
}

async fn stopped(dir: &Path) -> Stopped {
    let gate = Arc::new(Gate::default());
    let engine = engine_gated_at(dir, At::Growing, &gate).await;
    stopped_on(engine, gate, dir, false).await
}

/// [`stopped`] on `engine`; `seeds`: it isn't paused.
async fn stopped_on(engine: Engine, gate: Arc<Gate>, dir: &Path, seeds: bool) -> Stopped {
    let seeded = dir.join("seed/pack");
    let whole = bytes(2 * PIECE + SHARED, 3);
    std::fs::create_dir_all(&seeded).unwrap();
    std::fs::write(seeded.join("a.bin"), &whole).unwrap();
    std::fs::write(seeded.join("b.bin"), bytes(2 * PIECE - SHARED, 5)).unwrap();
    let (seeder, torrent, hash, _) = seed(dir, &seeded, PIECE as u32).await;
    // The piece they share is in the middle: a.bin's end if it comes first, else its start.
    let at = |name: &[u8]| torrent.windows(name.len()).position(|w| w == name).unwrap();
    let mut partly = whole.clone();
    let hole = if at(b"a.bin") < at(b"b.bin") { 2 * PIECE..whole.len() } else { 0..SHARED };
    partly[hole].fill(0);
    let path = file(dir, "a.bin");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, &partly).unwrap();
    let id = add(&engine, &dir.join("downloads"), AddSource::TorrentFile(torrent.clone()), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let a = index_of(&engine, id, "a.bin").await;
    set(&engine, id, a, Priority::Off).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    // From here nothing can be downloaded again.
    seeder.stop().await;
    if !seeds {
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        wait_for(&engine, id, Status::Done { reached: None }).await;
    }
    let made = Stopped { engine, id, a, path, whole, torrent, hash, writes: Opens(gate) };
    assert_eq!(made.kept().await, SHARED as u64, "kept aside of a.bin");
    assert!(made.on_disk() == partly, "a.bin set Off isn't written into");
    made
}

async fn set(engine: &Engine, id: u64, file: usize, priority: Priority) {
    engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority }).await.unwrap();
}

impl Stopped {
    async fn kept(&self) -> u64 {
        let (hash, a) = (self.hash.clone(), self.a);
        self.engine.inspect(move |x| x.factory.storage().torrent(&hash).slots.parts().bytes(a)).await
    }

    fn on_disk(&self) -> Vec<u8> {
        std::fs::read(&self.path).unwrap()
    }

    async fn normal(&self) {
        set(&self.engine, self.id, self.a, Priority::Normal).await;
    }

    async fn status(&self) -> Status {
        find(&self.engine, self.id).await.status
    }

    /// It says Done in the end, and a.bin is whole as soon as it does.
    async fn done_once_whole(&self, says: &str) {
        for _ in 0..2000 {
            if matches!(self.status().await, Status::Done { .. }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(matches!(self.status().await, Status::Done { .. }), "{says}: {:?}", self.status().await);
        assert!(self.on_disk() == self.whole, "{says}: Done over a hole");
        assert_eq!(self.kept().await, 0, "{says}: kept aside no more");
        settled(&self.engine).await;
        assert!(matches!(self.status().await, Status::Done { .. }), "{says}: stays Done");
        assert!(!librqbit_live(&self.engine, self.id).await, "{says}: stays stopped");
        let hash = self.hash.clone();
        let open = self.engine.inspect(move |x| x.factory.storage().torrent(&hash).slots.held_open()).await;
        assert_eq!(open, 0, "{says}: its files are let go of");
    }

    /// The engine gone, and another started in its place.
    async fn again(&mut self, dir: &Path, crash: bool) {
        match crash {
            true => self.engine.kill().await,
            false => self.engine.stop().await,
        }
        self.writes.0.hold(false);
        self.engine = engine_gated_at(dir, At::Growing, &self.writes.0).await;
    }
}

/// Every way a stopped torrent's file becomes its own again.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// Set Normal again: #1640.
    Normal,
    /// ⌘Z of its Off.
    UndoneOff,
    /// The service quits, or dies, before the bytes are in the file.
    Quits,
    Dies,
    /// A Move, asked at once with the Normal.
    Moved,
    /// A Remove, asked at once with the Normal, and its ⌘Z.
    RemovedAndBack,
    /// Removed as a.bin was Off, and added again over its files.
    AddedAgain,
    /// The seeding limit stopped it, not a Pause.
    Limit,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_torrent_is_done_only_once_its_files_are_whole() {
    use Route::*;
    let routes = [Normal, UndoneOff, Quits, Dies, Moved, RemovedAndBack, AddedAgain, Limit];
    side_by_side(4, routes, |route| async move {
        let dir = temp();
        let mut t = match route {
            Limit => {
                let gate = Arc::new(Gate::default());
                let t = stopped_on(engine_gated_at(dir.path(), At::Growing, &gate).await, gate, dir.path(), true).await;
                let time = Some((Duration::from_millis(1), proto::SeedTime::new(1).unwrap()));
                t.engine.set_seeding(lifecycle::seeding::Limits { time, ..Default::default() }).await;
                until(&t.engine, t.id, |s| matches!(s, Status::Done { reached: Some(_) })).await;
                t
            }
            Normal | UndoneOff | Quits | Dies | Moved | RemovedAndBack | AddedAgain => stopped(dir.path()).await,
        };
        match route {
            Normal | Limit => t.normal().await,
            UndoneOff => drop(t.engine.undo().await.unwrap()),
            Quits | Dies => {
                let _patience = patient(dir.path());
                t.writes.0.hold(true);
                t.normal().await;
                let gate = t.writes.0.clone();
                assert!(eventually(20, move || gate.waiting()).await, "{route:?}: nothing is written in");
                assert_eq!(t.status().await, Status::Paused, "{route:?}: not Done while the bytes aren't in it");
                match route {
                    Dies => t.again(dir.path(), true).await,
                    _ => t.again(dir.path(), false).await,
                }
            }
            Moved => {
                let to = dir.path().join("elsewhere");
                std::fs::create_dir_all(&to).unwrap();
                let command = TorrentCommand::Move { to: AbsolutePath::new(to.clone()).unwrap(), clash: None, name: None };
                let normal = t.engine.sent(t.id, TorrentCommand::SetPriority { files: vec![t.a], priority: Priority::Normal }).await;
                let moved = t.engine.sent(t.id, command).await;
                normal.await.unwrap();
                moved.await.unwrap();
                t.path = to.join("pack/a.bin");
            }
            RemovedAndBack => {
                let normal = t.engine.sent(t.id, TorrentCommand::SetPriority { files: vec![t.a], priority: Priority::Normal }).await;
                let removed = t.engine.sent(t.id, TorrentCommand::Remove).await;
                normal.await.unwrap();
                removed.await.unwrap();
                assert!(t.on_disk() == t.whole, "a Remove leaves a hole");
                t.engine.undo().await.unwrap();
            }
            AddedAgain => {
                t.engine.command(t.id, TorrentCommand::Remove).await.unwrap();
                let source = AddSource::TorrentFile(t.torrent.clone());
                t.id = add(&t.engine, &dir.path().join("downloads"), source, true).await.unwrap().id;
            }
        }
        t.done_once_whole(&format!("{route:?}")).await;
        t.engine.stop().await;
    })
    .await;
}

/// The drive of the files in `dir`, held by a test for as long as it takes.
fn patient(dir: &Path) -> drives::Silence {
    let patience = drives::Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(60) };
    let silence = drives::silence(&dir.join("downloads"), patience);
    silence.answers(true);
    silence
}

/// A Remove waits till the bytes are in the file, and the service's stop waits for both.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_waits_for_the_bytes_kept_aside_and_so_does_a_quit_after_it() {
    side_by_side(2, [false, true], |quits| async move {
        let dir = temp();
        let t = stopped(dir.path()).await;
        let patience = patient(dir.path());
        t.writes.0.hold(true);
        t.normal().await;
        let gate = t.writes.0.clone();
        assert!(eventually(20, move || gate.waiting()).await, "nothing is written in");
        let mut removed = std::pin::pin!(t.engine.sent(t.id, TorrentCommand::Remove).await);
        assert!(unanswered(&mut removed).await, "a Remove over a hole");
        let opens = async {
            if quits {
                stop_begun(&t.engine).await;
            }
            // It answers from here, however slow the machine: a stop waits no longer for one that doesn't.
            patience.waited_for(drives::Patience { wait: Duration::from_secs(20), unavailable_after: Duration::from_secs(60) });
            t.writes.0.hold(false);
        };
        let stops = async {
            if quits {
                t.engine.stop().await;
            }
        };
        let (_, _, removed) = tokio::join!(stops, opens, removed);
        assert!(removed.is_ok(), "{removed:?}");
        assert!(t.on_disk() == t.whole, "quits {quits}: a Remove leaves a hole");
        if !quits {
            t.engine.stop().await;
        }
    })
    .await;
}

/// How a service ends while a Remove waits for the bytes kept aside, its drive too slow to take them in time.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ends {
    Quits,
    /// The drive is known not to answer by then, as another torrent's step found.
    QuitsSilent,
    /// For new settings.
    Restarts,
    Dies,
}

/// #1918: the Remove isn't done. Its torrent is in the list at the next start, which writes the bytes in.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_the_bytes_kept_aside_are_too_slow_for_isnt_done_as_the_service_ends() {
    side_by_side(4, [Ends::Quits, Ends::QuitsSilent, Ends::Restarts, Ends::Dies], |ends| async move {
        let dir = temp();
        let mut t = stopped(dir.path()).await;
        let patience = patient(dir.path());
        patience.waited_for(drives::Patience { wait: Duration::from_secs(20), unavailable_after: Duration::from_secs(60) });
        t.writes.0.hold(true);
        t.normal().await;
        let gate = t.writes.0.clone();
        assert!(eventually(20, move || gate.waiting()).await, "{ends:?}: nothing is written in");
        let removed = t.engine.sent(t.id, TorrentCommand::Remove).await;
        t.engine.inspect(|_| ()).await;
        // It's too slow only from the stop on, however slow the machine: till then it's waited for.
        let begins = Opens(t.engine.stop_gate());
        begins.0.hold(true);
        let too_slow = async {
            stop_begun(&t.engine).await;
            patience.waited_for(drives::Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_secs(60) });
            if ends == Ends::QuitsSilent {
                let downloads = dir.path().join("downloads");
                let asked = tokio::task::spawn_blocking(move || drives::ask(&downloads, || ())).await.unwrap();
                assert!(asked.is_err(), "the write holds it up");
            }
            begins.0.hold(false);
        };
        let stops = async {
            match ends {
                Ends::Quits | Ends::QuitsSilent => t.engine.stop().await,
                Ends::Restarts => drop(t.engine.stop_to_restart().await),
                Ends::Dies => t.engine.kill().await,
            }
        };
        tokio::join!(stops, too_slow);
        if ends != Ends::Dies {
            let why = proto::TorrentRefusal::DestinationUnavailable {
                action: proto::Action::Remove,
                reason: proto::Unavailable::WaitingForDrive,
            };
            let removed = removed.await;
            assert_eq!(format!("{removed:?}"), format!("{:?}", Err::<(), _>(Failure::torrent(t.id, why))), "{ends:?}");
        }
        assert!(t.on_disk() != t.whole, "{ends:?}: the write is held still");
        t.writes.0.hold(false);
        drop(patience);
        t.engine = engine_gated_at(dir.path(), At::Growing, &t.writes.0).await;
        // Once it has started, and so ended what was cut short.
        t.engine.inspect(|_| ()).await;
        assert_eq!(t.engine.listing().await.len(), 1, "{ends:?}: a Remove leaves a hole");
        t.done_once_whole(&format!("{ends:?}")).await;
        // ⌘Z is of what came before it: the file set Normal. A crash leaves none.
        match ends {
            Ends::Dies => {}
            Ends::Quits | Ends::QuitsSilent | Ends::Restarts => {
                let undone = t.engine.undo().await.unwrap().undo.action;
                assert_eq!(undone, proto::UndoAction::SetPriority { count: 1 }, "{ends:?}");
                assert!(t.on_disk() == t.whole, "{ends:?}: set Off again, it's left as it is");
            }
        }
        t.engine.stop().await;
    })
    .await;
}
/// What's of a stopped torrent with bytes kept aside of a.bin, set Normal, as the service starts with them still to be
/// written in, and a Remove comes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Finds {
    /// Sent with the start, librqbit still taking the torrent back.
    AtOnce,
    /// Sent once librqbit has it, stopped.
    Taken,
    /// Resumed right before.
    Runs,
    /// Nothing can be written into a.bin: it may not be, the person changed it, it has another name, it's gone, its
    /// destination is, or its drive stops answering.
    ReadOnly,
    Edited,
    Linked,
    Gone,
    Away,
    Silent,
}

/// A start's first look at a torrent's files says nothing of them if librqbit was taking it back meanwhile: a Remove has
/// another come, and waits for it, but not for the next size check, which is a minute away here. Whatever that finds, or
/// with none to come, the Remove is over.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_after_a_start_has_the_bytes_kept_aside_written_in_and_never_waits_for_good() {
    use Finds::*;
    let cases = [AtOnce, Taken, Runs, ReadOnly, Edited, Linked, Gone, Away, Silent];
    let each = cases.into_iter().flat_map(|finds| [(finds, false), (finds, true)]);
    side_by_side(4, each, |(finds, quits)| async move {
        let says = format!("{finds:?}, quits {quits}");
        let dir = temp();
        let mut t = stopped(dir.path()).await;
        // Another name keeps them out of it till the start.
        let another = dir.path().join("another");
        std::fs::hard_link(&t.path, &another).unwrap();
        t.normal().await;
        t.engine.stop().await;
        if finds != Linked {
            std::fs::remove_file(&another).unwrap();
        }
        let hole = t.on_disk();
        assert!(hole != t.whole, "{says}: nothing is left to write in");
        match finds {
            AtOnce | Taken | Runs | Linked | Silent => {}
            ReadOnly => crate::platform::set_mode(&t.path, 0o444).unwrap(),
            Edited => edit_in_place(&t.path, &vec![7; hole.len()]),
            Gone => std::fs::remove_file(&t.path).unwrap(),
            Away => std::fs::rename(dir.path().join("downloads"), dir.path().join("elsewhere")).unwrap(),
        }
        let start = || {
            let factory = super::super::files::Factory::default();
            let trash = super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default());
            engine_checking_sizes(dir.path(), factory, trash, Duration::from_secs(60))
        };
        t.engine = start().await;
        let id = t.id;
        if finds == Taken {
            until_actor(&t.engine, "librqbit has it", move |x| x.torrents[&id].stopped() && !x.torrents[&id].looks()).await;
        }
        let silence = (finds == Silent).then(|| {
            let patience = drives::Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_secs(60) };
            drives::silence(&dir.path().join("downloads"), patience)
        });
        if finds == Runs {
            drop(t.engine.sent(id, TorrentCommand::Resume).await);
        }
        let removed = t.engine.sent(id, TorrentCommand::Remove).await;
        if quits {
            t.engine.stop().await;
        }
        let removed = tokio::time::timeout(Duration::from_secs(20), removed).await;
        let removed = removed.unwrap_or_else(|_| panic!("{says}: the Remove waits for good"));
        if matches!(finds, AtOnce | Taken | Runs) && removed.is_ok() {
            assert!(t.on_disk() == t.whole, "{says}: a Remove leaves a hole");
        }
        if !quits {
            assert!(removed.is_ok(), "{says}: {removed:?}");
            t.engine.stop().await;
            return;
        }
        drop(silence);
        t.engine = start().await;
        let listed = t.engine.listing().await.len();
        assert_eq!(listed, usize::from(removed.is_err()), "{says}: {removed:?}");
        t.engine.stop().await;
    })
    .await;
}

/// What keeps the bytes out of a stopped torrent's file: it never says Done, and the file stays as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Keeps {
    /// The person changed it since it was set Off, or it has another name too: written into, that would change with it.
    Edited,
    Linked,
    /// It may not be written into.
    ReadOnly,
    /// Changed as Phantom is about to open it, after the look it went by.
    EditedLate,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_isnt_as_phantom_left_it_isnt_written_into() {
    side_by_side(4, [Keeps::Edited, Keeps::Linked, Keeps::ReadOnly, Keeps::EditedLate], |keeps| async move {
        let dir = temp();
        let gate = Arc::new(Gate::default());
        let at = if keeps == Keeps::EditedLate { At::Granting } else { At::Growing };
        let t = stopped_on(engine_gated_at(dir.path(), at, &gate).await, gate, dir.path(), false).await;
        let mine = || {
            let mut mine = t.on_disk();
            mine[PIECE + 5..PIECE + 9].copy_from_slice(b"mine");
            edit_in_place(&t.path, &mine);
        };
        match keeps {
            Keeps::Edited => mine(),
            Keeps::Linked => std::fs::hard_link(&t.path, dir.path().join("another")).unwrap(),
            Keeps::ReadOnly => crate::platform::set_mode(&t.path, 0o444).unwrap(),
            Keeps::EditedLate => {}
        }
        let before = t.on_disk();
        if keeps == Keeps::EditedLate {
            let _patience = patient(dir.path());
            t.writes.0.hold(true);
            t.normal().await;
            let gate = t.writes.0.clone();
            assert!(eventually(20, move || gate.waiting()).await, "never about to be written into");
            mine();
            t.writes.0.hold(false);
        } else {
            t.normal().await;
        }
        if keeps == Keeps::ReadOnly {
            until(&t.engine, t.id, |s| matches!(s, Status::Error { .. })).await;
        }
        settled(&t.engine).await;
        let status = t.status().await;
        match keeps {
            Keeps::ReadOnly => assert!(matches!(status, Status::Error { .. }), "{keeps:?}: {status:?}"),
            Keeps::Linked => assert_eq!(status, Status::Paused, "{keeps:?}"),
            Keeps::Edited | Keeps::EditedLate => assert!(!matches!(status, Status::Done { .. }), "{keeps:?}: {status:?}"),
        }
        if keeps == Keeps::EditedLate {
            assert_eq!(&t.on_disk()[PIECE + 5..PIECE + 9], b"mine", "{keeps:?}");
        } else {
            assert!(t.on_disk() == before, "{keeps:?}: written into");
        }
        assert_ne!(t.on_disk(), t.whole);
        if keeps == Keeps::ReadOnly {
            // Looked at again and again, it never shows anything else, till it may be written into.
            for _ in 0..100 {
                assert!(matches!(t.status().await, Status::Error { .. }), "{:?}", t.status().await);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            crate::platform::set_mode(&t.path, 0o644).unwrap();
            t.done_once_whole("may be written into again").await;
        }
        t.engine.stop().await;
    })
    .await;
}

/// #1730: a file with only what's kept aside of it had, and no note, as someone's was put at its path while it was checked.
/// That one goes as the torrent starts, so Phantom makes its own, on a drive that hangs right then. A file set Off and gone
/// is set Normal: a check is due, so librqbit is without the torrent, and only a poll notes the file made. What's shown had
/// of it follows at once, not at the next size check.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_given_up_grant_made_is_shown_as_soon_as_a_poll_notes_it() {
    const LEN: usize = PIECE * 3 / 2;
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let mut files = [("a.bin", 3), ("b.bin", 5), ("c.bin", 7)];
    for (name, k) in files {
        std::fs::write(seeded.join(name), bytes(LEN, k)).unwrap();
    }
    let (seeder, torrent, _, _) = seed(dir.path(), &seeded, PIECE as u32).await;
    // Whatever order they come in, the first two share a piece, and the last has its own.
    files.sort_by_key(|(name, _)| torrent.windows(name.len()).position(|w| w == name.as_bytes()));
    let [_, (own, k), (last, k_last)] = files;
    let (path, kept) = (file(dir.path(), own), PIECE / 2);

    let made = Arc::new(Gate::default());
    // Someone's file: put at its path at the next read, or taken from there as Phantom is about to make its own.
    let (comes, goes) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (holds, coming, going) = (made.clone(), comes.clone(), goes.clone());
    let (theirs, taken) = (path.clone(), dir.path().join("taken"));
    let hook = move |now| match now {
        At::Read if coming.swap(false, Ordering::SeqCst) => std::fs::write(&theirs, [9; LEN]).unwrap(),
        At::Making if going.swap(false, Ordering::SeqCst) => std::fs::rename(&theirs, &taken).unwrap(),
        At::Made => holds.wait(),
        _ => {}
    };
    let factory = super::super::files::Factory::default().with_hook(Arc::new(hook));
    let trash = super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default());
    let engine = engine_checking_sizes(dir.path(), factory, trash, Duration::from_secs(60)).await;
    let _opens = Opens(made.clone());

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, [vec![0; kept], bytes(LEN, k)[kept..].to_vec()].concat()).unwrap();
    std::fs::write(file(dir.path(), last), bytes(LEN, k_last)).unwrap();
    let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let (own, last_index) = (index_of(&engine, id, own).await, index_of(&engine, id, last).await);
    set(&engine, id, own, Priority::Off).await;
    set(&engine, id, last_index, Priority::Off).await;
    std::fs::remove_file(file(dir.path(), last)).unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&engine, "the file gone is let go of", move |x| x.torrents[&id].record.stubs.contains(&last_index)).await;
    wait_for(&engine, id, Status::Seeding).await;
    seeder.stop().await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    wait_for(&engine, id, Status::Done { reached: None }).await;

    // Another name keeps the bytes kept aside out of it.
    std::fs::hard_link(&path, dir.path().join("another")).unwrap();
    set(&engine, id, own, Priority::Normal).await;
    until(&engine, id, |s| *s == Status::Paused).await;
    std::fs::remove_file(&path).unwrap();
    comes.store(true, Ordering::SeqCst);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until_actor(&engine, "it's checked, and the file has no note", move |x| {
        let t = &x.torrents[&id];
        t.lib.torrent().is_some() && t.lifecycle.phase == lifecycle::Phase::Ready && !t.record.notes.contains_key(&own)
    })
    .await;
    let had = async || engine.details(id).await.unwrap().files[own].progress_bytes;
    assert_eq!(had().await, Some(kept as u64), "what's kept aside of it");

    let patience = patient(dir.path());
    goes.store(true, Ordering::SeqCst);
    made.hold(true);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    let gate = made.clone();
    assert!(eventually(20, move || gate.waiting()).await, "it's never made");
    set(&engine, id, last_index, Priority::Normal).await;
    until_actor(&engine, "it's out of librqbit", move |x| x.torrents[&id].lib.torrent().is_none()).await;
    assert_eq!(had().await, Some(kept as u64), "no note says the file seen there is another");
    // Recorded, its drive hangs before the slice is over.
    patience.answers(false);
    made.hold(false);
    until_actor(&engine, "it's noted", move |x| x.torrents[&id].record.notes.contains_key(&own)).await;
    let (published, now) = engine.inspect(|x| (x.published.borrow().snapshot.clone(), x.snapshot())).await;
    assert_eq!(published, now, "shown late");
    assert_eq!(had().await, Some(0), "none of the file just made is read yet");
    patience.answers(true);
    engine.stop().await;
}
/// A relay to the peer on local `port`: its port. Once a piece is asked for, which `asked` says, nothing more of the
/// peer's gets through till `open`.
async fn relay(port: u16, asked: Arc<AtomicBool>, open: Arc<tokio::sync::Notify>) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = relay.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = relay.accept().await {
            let Ok(mut to) = TcpStream::connect(("127.0.0.1", port)).await else { continue };
            let (asked, open) = (asked.clone(), open.clone());
            tokio::spawn(async move {
                let ((mut asks, mut gets), (mut gives, mut told)) = (from.split(), to.split());
                let ask = async {
                    let (mut all, mut buf) = (Vec::new(), [0; 4096]);
                    while let Ok(n @ 1..) = asks.read(&mut buf).await {
                        all.extend_from_slice(&buf[..n]);
                        // BEP 3's request: its length, 13, then its id, 6. Said before the peer can answer.
                        if all.windows(5).any(|w| w == [0, 0, 0, 13, 6]) {
                            asked.store(true, Ordering::SeqCst);
                        }
                        if told.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                let give = async {
                    let mut buf = [0; 4096];
                    while let Ok(n @ 1..) = gives.read(&mut buf).await {
                        if asked.load(Ordering::SeqCst) {
                            open.notified().await;
                            open.notify_one();
                        }
                        if gets.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::select! {
                    () = ask => {}
                    () = give => {}
                }
            });
        }
    });
    at
}

/// #1634: a piece of `a.bin` on its way as a Move to Trash took the file comes aside. Back in its place, by ⌘Z or put back
/// by hand and set Normal, the file gets those bytes, though the torrent is stopped by then.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_that_comes_as_its_file_goes_to_the_trash_is_in_it_once_its_back() {
    side_by_side(2, [false, true], |by_hand| async move {
        let dir = temp();
        let (seeded, film) = (dir.path().join("seed/film"), dir.path().join("downloads/film"));
        let whole = bytes(4 * PIECE, 3);
        // On disk but for its second piece; b.bin whole.
        let half = [&whole[..PIECE], &vec![0; PIECE], &whole[2 * PIECE..]].concat();
        for (folder, a) in [(&seeded, &whole), (&film, &half)] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("a.bin"), a).unwrap();
            std::fs::write(folder.join("b.bin"), bytes(2 * PIECE, 5)).unwrap();
        }
        let (_seeder, torrent, hash, port) = seed(dir.path(), &seeded, PIECE as u32).await;
        let (asked, open) = (Arc::new(AtomicBool::new(false)), Arc::new(tokio::sync::Notify::new()));
        let announce = tracker(relay(port, asked.clone(), open.clone()).await);
        let info = torrent.windows(6).position(|w| w == b"4:info").unwrap();
        let torrent = [format!("d8:announce{}:{announce}", announce.len()).as_bytes(), &torrent[info..]].concat();
        let trash = super::super::trash::Gate::default();
        let _opens = OpensTrash(trash.clone());
        let factory = super::super::files::Factory::default();
        let engine = super::letgo::engine_factory(dir.path(), factory, trash.clone()).await;
        let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), false).await.unwrap().id;
        assert!(eventually(20, || asked.load(Ordering::SeqCst)).await, "the piece is asked for");
        let a = index_of(&engine, id, "a.bin").await;
        super::super::trash::hold(&trash, true);
        let trashing = engine.sent(id, TorrentCommand::TrashFiles { files: vec![a] }).await;
        held_at_the_gate(&trash).await;
        open.notify_one();
        let aside = move |x: &super::super::actor::Actor| x.factory.storage().torrent(&hash).slots.parts().bytes(a) == PIECE as u64;
        until_actor(&engine, "the piece comes, aside", aside).await;
        super::super::trash::hold(&trash, false);
        trashing.await.unwrap();
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        wait_for(&engine, id, Status::Done { reached: None }).await;
        let path = film.join("a.bin");
        if by_hand {
            let went = std::fs::read_dir(dir.path().join("trash")).unwrap().next().unwrap().unwrap().path();
            std::fs::rename(went, &path).unwrap();
            set(&engine, id, a, Priority::Normal).await;
        } else {
            engine.undo().await.unwrap();
        }
        wait_for(&engine, id, Status::Done { reached: None }).await;
        assert!(std::fs::read(&path).unwrap() == whole, "by hand {by_hand}: Done over a hole");
        engine.stop().await;
    })
    .await;
}

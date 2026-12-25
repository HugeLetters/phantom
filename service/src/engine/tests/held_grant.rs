//! #1407: a torrent's files are granted (made, or opened to write) a slice at a time on their drive's own
//! thread, as it starts or as its priorities change while it runs, so a slow or hung drive holds up no
//! torrent on another.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;

use super::super::drives;
use super::super::files::{At, Factory, Gate};
use super::*;

/// How long a command is given: a held grant answers it in no time.
const ANSWERED_WITHIN: Duration = Duration::from_secs(15);

/// Files `f0`, `f1`, … of the torrent granted: more than one slice has.
fn names(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("f{n}")).collect()
}

fn torrent_of(count: usize) -> AddSource {
    multi_file_torrent(&names(count).iter().map(String::as_str).collect::<Vec<_>>())
}

/// An engine with a Seeding torrent elsewhere and one on the drive of `downloads`, where a grant waits at a gate.
struct Held {
    engine: Engine,
    elsewhere: u64,
    beside: u64,
    downloads: PathBuf,
    gate: Opens,
    /// Keeps the drive's patience.
    _patience: drives::Silence,
}

/// How long the drive is silent before it's unavailable: only after a test has acted.
const LATER: Duration = Duration::from_secs(60);

async fn engine_holding(dir: &Path, at: At, unavailable_after: Duration) -> Held {
    let gate = Arc::new(Gate::default());
    let engine = engine_factory(dir, Factory::new(Arc::new(super::super::files::init_in)).with_gate(at, gate.clone())).await;
    let downloads = dir.join("downloads");
    let elsewhere = add(&engine, &dir.join("other"), complete_torrent_in(dir, "other", 7).await, false).await.unwrap().id;
    let beside = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
    for id in [elsewhere, beside] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    let patience = drives::silence(&downloads, drives::Patience { wait: Duration::from_millis(500), unavailable_after });
    patience.answers(true);
    Held { engine, elsewhere, beside, downloads, gate: Opens(gate), _patience: patience }
}

impl Held {
    async fn waits(&self) {
        assert!(eventually(10, || self.gate.0.waiting()).await, "nothing is granted");
    }

    /// `command` of torrent `id`, answered while the grant is held.
    async fn answered(&self, id: u64, command: TorrentCommand) -> Result<(), Failure> {
        let answer = tokio::time::timeout(ANSWERED_WITHIN, self.engine.command(id, command.clone())).await;
        let held = self.gate.0.waiting();
        if answer.is_err() {
            self.gate.0.hold(false);
        }
        assert!(held, "the grant is still held");
        answer.unwrap_or_else(|_| panic!("{command:?} of torrent {id} isn't answered"))
    }

    /// A torrent elsewhere is paused, and so is one on the same drive: neither waits for the grant.
    async fn others_go_on(&self) {
        for id in [self.elsewhere, self.beside] {
            self.answered(id, TorrentCommand::Pause).await.unwrap();
            wait_for(&self.engine, id, Status::Done { reached: None }).await;
        }
    }
}

/// A grant that hangs as a torrent starts holds up no other.
#[tokio::test(flavor = "multi_thread")]
async fn a_starts_held_grant_holds_up_no_other_torrent() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Making, LATER).await;
    held.gate.0.hold(true);
    let id = add(&held.engine, &held.downloads, torrent_of(3), false).await.unwrap().id;
    held.waits().await;
    held.others_go_on().await;
    held.gate.0.hold(false);
    until_actor(&held.engine, "it starts", move |a| a.torrents[&id].started == 1).await;
    held.engine.stop().await;
}

/// Torrent `id`, stopped, runs with its files made, all but the first set Off: set Normal, they're granted as it runs.
async fn runs_with_the_first(engine: &Engine, id: u64, count: usize) {
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    starts(engine, id).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let rest = (1..count).collect();
    engine.command(id, TorrentCommand::SetPriority { files: rest, priority: Priority::Off }).await.unwrap();
    // Added back by it, the files set Off closed: one granted before stays open for writing till then.
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(engine, id, Status::Paused).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(engine, "it runs again", move |a| a.torrents[&id].started == 2).await;
}

/// Nor one of files set Normal as their torrent runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_set_prioritys_held_grant_holds_up_no_other_torrent() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Growing, LATER).await;
    let id = add(&held.engine, &held.downloads, torrent_of(3), true).await.unwrap().id;
    runs_with_the_first(&held.engine, id, 3).await;
    held.gate.0.hold(true);
    let set = TorrentCommand::SetPriority { files: vec![1, 2], priority: Priority::Normal };
    let chosen = tokio::spawn(held.engine.sent(id, set).await);
    held.waits().await;
    held.others_go_on().await;
    held.gate.0.hold(false);
    chosen.await.unwrap().unwrap();
    until_actor(&held.engine, "librqbit gets them", move |a| a.torrents[&id].chosen_running == 1).await;
    held.engine.stop().await;
}

/// A torrent of `f0`, `f1`, `f2` between two slices of granting them, one a slice, as it starts: `f0` is made.
struct Between {
    engine: Engine,
    id: u64,
    elsewhere: u64,
    pack: PathBuf,
    gate: Opens,
}

async fn between(dir: &Path) -> Between {
    let engine = engine(dir).await;
    let elsewhere = add_to(&engine, complete_torrent_in(dir, "other", 7).await, false, &dir.join("other")).await.unwrap().id;
    wait_for(&engine, elsewhere, Status::Seeding).await;
    let downloads = dir.join("downloads");
    let id = add(&engine, &downloads, torrent_of(3), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let gate = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.between_grants.clone()
        })
        .await;
    gate.hold(true);
    let gate = Opens(gate);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    assert!(eventually(10, || gate.0.waiting()).await, "its files are granted in one go");
    let pack = downloads.join("pack");
    assert_eq!(in_pack(&pack), [("f0".into(), PIECE as u64)], "one a slice");
    Between { engine, id, elsewhere, pack, gate }
}

/// What's in `pack`, with each one's length; none if it isn't there.
fn in_pack(pack: &Path) -> Vec<(String, u64)> {
    let mut files: Vec<_> = std::fs::read_dir(pack)
        .into_iter()
        .flatten()
        .map(|f| f.unwrap())
        .map(|f| (f.file_name().into_string().unwrap(), f.metadata().unwrap().len()))
        .collect();
    files.sort();
    files
}

fn full(names: &[&str]) -> Vec<(String, u64)> {
    names.iter().map(|n| (n.to_string(), PIECE as u64)).collect()
}

/// Bytes of the person's, of a file's length.
fn mine() -> Vec<u8> {
    vec![0x5a; PIECE]
}

async fn starts(engine: &Engine, id: u64) {
    until_actor(engine, "it starts", move |a| a.torrents.get(&id).is_some_and(|t| t.started > 0)).await;
}

/// What's asked of a torrent between two slices of its grant is done: the grant ends, or goes on with the files
/// as they are then. Another torrent goes on too.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrents_own_commands_between_slices_are_done() {
    side_by_side(4, 0..7, |n: usize| async move {
        let dir = temp();
        let Between { engine, id, elsewhere, pack, gate } = between(dir.path()).await;
        let to = dir.path().join("to");
        std::fs::create_dir_all(&to).unwrap();
        let commands = [
            TorrentCommand::Pause,
            TorrentCommand::SetPriority { files: vec![2], priority: Priority::Off },
            TorrentCommand::Remove,
            TorrentCommand::Delete,
            super::moving::move_to(&to),
            TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None },
            TorrentCommand::TrashFiles { files: vec![0] },
        ];
        let command = commands[n].clone();
        let sent = tokio::spawn(engine.sent(id, command.clone()).await);
        // Its priorities are set, as it runs or not, with the grant still to go on.
        if n < 3 {
            tokio::time::timeout(ANSWERED_WITHIN, engine.inspect(|_| ())).await.expect("the actor goes on");
        }
        let checked = tokio::time::timeout(ANSWERED_WITHIN, engine.command(elsewhere, TorrentCommand::Pause)).await;
        assert!(matches!(checked, Ok(Ok(()))), "{command:?}: a torrent elsewhere: {checked:?}");
        assert!(gate.0.waiting(), "{command:?}: between slices still");
        gate.0.hold(false);
        sent.await.unwrap().unwrap_or_else(|e| panic!("{command:?}: {e:?}"));
        match n {
            0 => {
                settled(&engine).await;
                assert_eq!(find(&engine, id).await.status, Status::Paused);
                assert_eq!(in_pack(&pack), full(&["f0"]), "a paused torrent makes no more");
                engine.command(id, TorrentCommand::Resume).await.unwrap();
                starts(&engine, id).await;
                assert_eq!(in_pack(&pack), full(&["f0", "f1", "f2"]));
            }
            1 => {
                starts(&engine, id).await;
                assert_eq!(in_pack(&pack), full(&["f0", "f1"]));
            }
            2 => {
                settled(&engine).await;
                assert_eq!(in_pack(&pack), full(&["f0"]), "none made once it's removed");
                engine.undo_later().await.unwrap();
                starts(&engine, id).await;
                assert_eq!(in_pack(&pack), full(&["f0", "f1", "f2"]), "⌘Z: its own file is taken up");
            }
            3 => {
                settled(&engine).await;
                assert_eq!(in_pack(&pack), [], "none left, and none made after");
            }
            4 | 5 => {
                let now = if n == 4 { to.join("pack") } else { pack.with_file_name("renamed") };
                starts(&engine, id).await;
                assert_eq!((in_pack(&pack), in_pack(&now)), (Vec::new(), full(&["f0", "f1", "f2"])), "{command:?}");
            }
            _ => {
                starts(&engine, id).await;
                assert_eq!(in_pack(&pack), full(&["f1", "f2"]), "not made again");
            }
        }
        engine.stop().await;
    })
    .await;
}

/// What a slice made comes back from the watcher, and polls go on: none of it looks at every file of the torrent
/// again before the next slice, which looks itself. Of 20,000 files, that took ten times what granting them did.
#[tokio::test(flavor = "multi_thread")]
async fn between_slices_the_torrents_files_are_looked_at_by_no_poll_or_change() {
    let dir = temp();
    let engine = engine_size_checking_every(dir.path(), Duration::from_secs(3600)).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(3), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let gate = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.between_grants.clone()
        })
        .await;
    gate.hold(true);
    let gate = Opens(gate);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    assert!(eventually(10, || gate.0.waiting()).await, "its files are granted in one go");
    let looked = async || engine.inspect(|a| a.looked.load(std::sync::atomic::Ordering::SeqCst)).await;
    let before = looked().await;
    let made = downloads.join("pack/f0");
    engine.send_later(move |_: tokio::sync::oneshot::Sender<()>| Message::FilesChanged(vec![made])).await.unwrap_err();
    polls(&engine, 2).await;
    assert_eq!(looked().await, before);
    gate.0.hold(false);
    starts(&engine, id).await;
    engine.stop().await;
}

/// A drive silent as a file is about to be made: the torrent's own commands are answered, those that touch files
/// refused, and nothing is made once it answers but for the torrent as it then is.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrents_own_commands_during_a_held_grant_are_answered() {
    side_by_side(4, 0..8, |n: usize| async move {
        let dir = temp();
        let held = engine_holding(dir.path(), At::Making, LATER).await;
        held.gate.0.hold(true);
        let id = add(&held.engine, &held.downloads.join("in"), torrent_of(3), false).await.unwrap().id;
        held.waits().await;
        until_actor(&held.engine, "the actor waits no more", |a| a.torrents.len() == 3).await;
        std::fs::create_dir_all(dir.path().join("to")).unwrap();
        let (command, done) = [
            (TorrentCommand::Pause, true),
            (TorrentCommand::SetPriority { files: vec![2], priority: Priority::Off }, true),
            (TorrentCommand::Remove, true),
            (TorrentCommand::Check, false),
            (TorrentCommand::Delete, false),
            (super::moving::move_to(&dir.path().join("to")), false),
            (TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None }, false),
            (TorrentCommand::TrashFiles { files: vec![0] }, false),
        ][n]
            .clone();
        let answer = held.answered(id, command.clone()).await;
        assert_eq!(answer.is_ok(), done, "{command:?}: {answer:?}");
        let pack = held.downloads.join("in/pack");
        assert_eq!(in_pack(&pack), []);
        held.gate.0.hold(false);
        match n {
            0 | 2 => {
                settled(&held.engine).await;
                assert!(!pack.exists(), "{command:?}: nothing is made late, no folder either");
            }
            1 => {
                starts(&held.engine, id).await;
                assert_eq!(in_pack(&pack), full(&["f0", "f1"]));
            }
            _ => {
                starts(&held.engine, id).await;
                assert_eq!(in_pack(&pack), full(&["f0", "f1", "f2"]), "{command:?}");
            }
        }
        held.engine.stop().await;
    })
    .await;
}

/// The hazard of a grant given up on: its drive answers only once the torrent is removed. What it had just made
/// stays as good as empty, never a blank file of the full length, nothing more is made, and what the person put
/// there meanwhile stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_grant_that_ends_after_its_torrent_was_removed_changes_nothing() {
    let cases = [At::Made, At::Growing].into_iter().flat_map(|at| (0..3).map(move |by| (at, by)));
    side_by_side(3, cases, |(at, by)| async move {
        let dir = temp();
        let held = engine_holding(dir.path(), at, LATER).await;
        held.gate.0.hold(true);
        let downloads = held.downloads.join("in");
        let id = add(&held.engine, &downloads, torrent_of(3), false).await.unwrap().id;
        held.waits().await;
        held.answered(id, TorrentCommand::Remove).await.unwrap();
        let pack = downloads.join("pack");
        let theirs = match by {
            0 => None,
            // At the path of the file just made, then at the next one's.
            1 => {
                std::fs::remove_file(pack.join("f0")).unwrap();
                Some("f0")
            }
            _ => Some("f1"),
        };
        if let Some(name) = theirs {
            std::fs::write(pack.join(name), mine()).unwrap();
        }
        held.gate.0.hold(false);
        assert!(eventually(20, || drives::ask(&downloads, || ()).is_ok()).await, "the grant is over");
        settled(&held.engine).await;
        for (name, len) in in_pack(&pack) {
            match Some(name.as_str()) == theirs {
                true => assert_eq!(std::fs::read(pack.join(&name)).unwrap(), mine(), "{at:?} {by}: the person's"),
                false => assert!(name == "f0" && len < 2, "{at:?} {by}: {name} of {len} bytes"),
            }
        }
        // Added again, an empty file is the torrent's to take (rule 2).
        if at == At::Made && by == 0 {
            let id = add(&held.engine, &downloads, torrent_of(3), false).await.unwrap().id;
            starts(&held.engine, id).await;
            assert_eq!(in_pack(&pack), full(&["f0", "f1", "f2"]));
        }
        held.engine.stop().await;
    })
    .await;
}

/// A stop or a crash between two slices, or while one hangs: the next start takes up what was made as the
/// torrent's own, and makes the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_or_a_crash_as_files_are_granted_loses_none() {
    let cases = [None, Some(At::Making), Some(At::Made), Some(At::Growing)].into_iter().flat_map(|at| [(at, false), (at, true)]);
    side_by_side(4, cases, |(at, crash)| async move {
        let dir = temp();
        let (old, id, pack, gate, _patience) = match at {
            None => {
                let Between { engine, id, pack, gate, .. } = between(dir.path()).await;
                (engine, id, pack, gate, None)
            }
            Some(at) => {
                let held = engine_holding(dir.path(), at, LATER).await;
                held.gate.0.hold(true);
                let id = add(&held.engine, &held.downloads.join("in"), torrent_of(3), false).await.unwrap().id;
                held.waits().await;
                (held.engine, id, held.downloads.join("in/pack"), held.gate, Some(held._patience))
            }
        };
        let ending = async {
            match crash {
                true => old.kill().await,
                false => old.stop().await,
            }
        };
        tokio::time::timeout(ANSWERED_WITHIN, ending).await.expect("it waits for the grant");
        drop(old);
        gate.0.hold(false);
        let next = engine(dir.path()).await;
        starts(&next, id).await;
        assert_eq!(in_pack(&pack), full(&["f0", "f1", "f2"]), "{at:?}, crash: {crash}");
        next.stop().await;
    })
    .await;
}

/// What a person does between two slices to a file granted already, or not yet.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Theirs {
    Edited,
    Deleted,
    Replaced,
    Folder,
    /// At the path of one still to be made.
    Made,
    MadeFolder,
}

/// It's seen before the torrent runs, and what's theirs stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_changed_between_slices_stays_as_the_person_has_it() {
    use Theirs::*;
    side_by_side(3, [Edited, Deleted, Replaced, Folder, Made, MadeFolder], |theirs| async move {
        let dir = temp();
        let Between { engine, id, pack, gate, .. } = between(dir.path()).await;
        let at = pack.join(if matches!(theirs, Made | MadeFolder) { "f2" } else { "f0" });
        if matches!(theirs, Deleted | Replaced | Folder) {
            std::fs::remove_file(&at).unwrap();
        }
        match theirs {
            Deleted => {}
            Folder | MadeFolder => std::fs::create_dir(&at).unwrap(),
            Edited | Replaced | Made => std::fs::write(&at, mine()).unwrap(),
        }
        gate.0.hold(false);
        match theirs {
            // The same file, as one edited while its torrent is paused.
            Edited => starts(&engine, id).await,
            Deleted => wait_for(&engine, id, Status::MissingFiles).await,
            Folder | MadeFolder => until(&engine, id, |s| matches!(s, Status::MissingFiles | Status::FilesDontMatch)).await,
            Replaced | Made => wait_for(&engine, id, Status::FilesDontMatch).await,
        }
        settled(&engine).await;
        match theirs {
            Deleted => assert!(!at.exists(), "not made again"),
            Folder | MadeFolder => assert!(at.is_dir()),
            Edited | Replaced | Made => assert_eq!(std::fs::read(&at).unwrap(), mine()),
        }
        if theirs != Edited {
            assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, 0, "{theirs:?}: it never ran");
        }
        engine.stop().await;
    })
    .await;
}

/// How a destination goes between two slices.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Goes {
    Away,
    Silent,
    /// Another folder is there instead.
    Replaced,
}

/// It's waited for, and granted once it's back; nothing is made in another folder at its place.
#[tokio::test(flavor = "multi_thread")]
async fn a_destination_that_goes_between_slices_is_waited_for() {
    side_by_side(3, [Goes::Away, Goes::Silent, Goes::Replaced], |goes| async move {
        let dir = temp();
        let Between { engine, id, elsewhere, pack, gate } = between(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_millis(500) };
        let silence = (goes == Goes::Silent).then(|| drives::silence(&downloads, patience));
        if goes != Goes::Silent {
            take_away(&downloads);
        }
        if goes == Goes::Replaced {
            std::fs::create_dir(&downloads).unwrap();
        }
        gate.0.hold(false);
        if goes == Goes::Replaced {
            wait_for(&engine, id, Status::MissingFiles).await;
            settled(&engine).await;
            assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 0, "nothing is made there");
            return engine.stop().await;
        }
        until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
        let paused = tokio::time::timeout(ANSWERED_WITHIN, engine.command(elsewhere, TorrentCommand::Pause)).await;
        assert!(matches!(paused, Ok(Ok(()))), "a torrent elsewhere: {paused:?}");
        match &silence {
            Some(silence) => {
                assert_eq!(silence.outside(), 0, "asked on the drive's thread alone");
                silence.answers(true);
            }
            None => bring_back(&downloads),
        }
        starts(&engine, id).await;
        assert_eq!(in_pack(&pack), full(&["f0", "f1", "f2"]));
        engine.stop().await;
    })
    .await;
}

/// An engine whose storage runs `hook` at each [`At`].
async fn engine_hooked(dir: &Path, hook: impl Fn(At) + Send + Sync + 'static) -> Engine {
    engine_factory(dir, Factory::new(Arc::new(super::super::files::init_in)).with_hook(Arc::new(hook))).await
}

/// The drive of `downloads` is waited for half a second, not two, and isn't unavailable for a minute.
fn impatient(downloads: &Path) -> drives::Silence {
    let patience = drives::silence(downloads, drives::Patience { wait: Duration::from_millis(500), unavailable_after: LATER });
    patience.answers(true);
    patience
}

/// How many of torrent `id`'s files are held open now.
async fn held_open(engine: &Engine, id: u64) -> usize {
    engine.inspect(move |a| a.factory.storage().torrent(&a.torrents[&id].record.info_hash).slots.held_open()).await
}

/// What was kept aside of a file takes longer to write into it than the actor waits for its drive: it's written
/// once, and the torrent starts. Given up at that wait, it was written again at every try, for good.
#[tokio::test(flavor = "multi_thread")]
async fn kept_bytes_slow_to_write_into_their_file_are_written_once() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(1), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let _patience = impatient(&downloads);
    keeps(&engine, id, &[1; 4], 1).await;
    let (writes, slow) = &super::super::parts::WRITTEN_IN;
    slow.store(1500, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    starts(&engine, id).await;
    slow.store(0, SeqCst);
    assert_eq!(writes.load(SeqCst), 1, "written once");
    let path = first_path(&engine, id).await;
    assert_eq!(std::fs::read(path).unwrap()[..4], [1; 4], "in the file");
    let kept = engine.inspect(move |a| a.factory.storage().torrent(&a.torrents[&id].record.info_hash).slots.parts().has(0)).await;
    assert!(!kept, "and kept aside no more");
    engine.stop().await;
}

/// What was kept aside of a file takes longer to write into it than its drive may be silent, so its torrent is taken
/// out and the grant dropped meanwhile: it's written once all the same, and the torrent starts once it's over.
#[tokio::test(flavor = "multi_thread")]
async fn kept_bytes_slower_to_write_than_a_drive_may_be_silent_are_written_once() {
    let dir = temp();
    let swarm = Swarm::start(dir.path()).await;
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, swarm.source(), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_millis(1000) };
    let patience = drives::silence(&downloads, patience);
    patience.answers(true);
    let path = first_path(&engine, id).await;
    let piece = swarm.files[path.file_name().unwrap().to_str().unwrap()][..PIECE].to_vec();
    keeps(&engine, id, &piece, 1).await;
    let (writes, slow) = &super::super::parts::WRITTEN_IN;
    slow.store(2500, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    starts(&engine, id).await;
    assert_eq!(writes.load(SeqCst), 1, "written once");
    assert!(std::fs::read(path).unwrap()[..PIECE] == piece, "in the file");
    engine.stop().await;
}

/// Where torrent `id`'s first file is.
async fn first_path(engine: &Engine, id: u64) -> PathBuf {
    engine.inspect(move |a| a.torrents[&id].record.paths()[0].clone()).await
}

/// `bytes`, `times` over one after another, kept aside of torrent `id`'s first file.
async fn keeps(engine: &Engine, id: u64, bytes: &[u8], times: u64) {
    let bytes = bytes.to_vec();
    engine
        .inspect(move |a| {
            let slots = a.factory.storage().torrent(&a.torrents[&id].record.info_hash).slots.clone();
            for n in 0..times {
                slots.parts().keep(0, n * bytes.len() as u64, &[&bytes], 1 << 30).unwrap();
            }
        })
        .await;
}

/// Torrent `id`, on a drive where granting its file takes longer than one may be silent, starts, and `beside`, on
/// the same drive, seeds all along: the drive answers in between.
async fn starts_while_another_seeds(held: &Held, id: u64) {
    held.engine.command(id, TorrentCommand::Resume).await.unwrap();
    let began = std::time::Instant::now();
    while held.engine.inspect(move |a| a.torrents[&id].started).await == 0 {
        assert_eq!(find(&held.engine, held.beside).await.status, Status::Seeding, "after {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_secs(20), "it starts");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(began.elapsed() > SILENT_FOR, "no faster than a drive may be silent: {:?}", began.elapsed());
}

/// How long a drive may be silent in the tests of steps, each of a fifth of a second, that take longer in all.
const SILENT_FOR: Duration = Duration::from_millis(2000);
const STEPS: u64 = (1 << 20) / super::super::storage::STEP;

/// A drive that writes zeros into a file as it's lengthened (FAT) takes long over a big one: it's lengthened a step
/// at a time.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_slow_to_lengthen_leaves_its_drives_other_torrents_running() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Making, SILENT_FOR).await;
    let id = add(&held.engine, &held.downloads, torrent_of_len(1, 1 << 20), true).await.unwrap().id;
    wait_for(&held.engine, id, Status::Paused).await;
    super::super::storage::ZEROS_TAKE.store(200, SeqCst);
    starts_while_another_seeds(&held, id).await;
    assert_eq!(std::fs::metadata(first_path(&held.engine, id).await).unwrap().len(), 1 << 20);
    held.engine.stop().await;
}

/// And so are many bytes kept aside of a file written into it.
#[tokio::test(flavor = "multi_thread")]
async fn many_kept_bytes_slow_to_write_leave_their_drives_other_torrents_running() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Making, SILENT_FOR).await;
    let id = add(&held.engine, &held.downloads, torrent_of_len(1, 1 << 20), true).await.unwrap().id;
    wait_for(&held.engine, id, Status::Paused).await;
    let step = vec![3; super::super::storage::STEP as usize];
    keeps(&held.engine, id, &step, STEPS).await;
    let (writes, slow) = &super::super::parts::WRITTEN_IN;
    slow.store(200, SeqCst);
    starts_while_another_seeds(&held, id).await;
    assert_eq!(writes.load(SeqCst), STEPS, "each once");
    assert!(std::fs::read(first_path(&held.engine, id).await).unwrap() == vec![3; 1 << 20]);
    held.engine.stop().await;
}

/// A torrent paused as the file just made for it is given its first byte, which gives it another inode on exFAT and
/// FAT: what's recorded of it after that is noted by a quit right then, or the next start would take it for a
/// person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_notes_a_file_as_it_is_after_its_first_byte() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Lasting, LATER).await;
    held.gate.0.hold(true);
    let id = add(&held.engine, &held.downloads, torrent_of(1), false).await.unwrap().id;
    held.waits().await;
    held.answered(id, TorrentCommand::Pause).await.unwrap();
    let (gate, at) = (held.gate.0.clone(), held.downloads.clone());
    let (storage, hash) = held
        .engine
        .inspect(move |a| {
            // In one turn of the actor's, so no size check notes it first.
            gate.hold(false);
            while drives::ask(&at, || ()).is_err() {
                std::thread::sleep(Duration::from_millis(1));
            }
            (a.factory.storage().clone(), a.torrents[&id].record.info_hash.clone())
        })
        .await;
    held.engine.stop().await;
    assert!(storage.take_made(&hash).is_empty(), "noted");
}

/// Looks at 150 files a note names that take 5 ms each: more in all than the actor waits for their drive, half a
/// second here. They're made a slice at a time, a tenth of a second here, each going on where the last stopped,
/// so the torrent starts.
#[tokio::test(flavor = "multi_thread")]
async fn slow_looks_at_many_noted_files_are_made_a_slice_at_a_time() {
    let dir = temp();
    let slow = Arc::new(AtomicBool::new(false));
    let is_slow = slow.clone();
    let looks = move |now| {
        if now == At::Looking && is_slow.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let engine = engine_hooked(dir.path(), looks).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(150), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let _patience = impatient(&downloads);
    engine.inspect(|a| a.hooks.slice = Some(Duration::from_millis(100))).await;
    // Made, each is noted.
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    starts(&engine, id).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    wait_for(&engine, id, Status::Paused).await;
    slow.store(true, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&engine, "it starts again", move |a| a.torrents[&id].started == 2).await;
    engine.stop().await;
}

/// A torrent paused while its only file is still being lengthened, on a drive slower than the actor waits: the
/// slice ends with every file granted, and none stays open, as the torrent isn't to run.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_paused_as_its_last_slice_answers_late_keeps_no_file_open() {
    let dir = temp();
    let slow = |now| {
        if now == At::Grown {
            std::thread::sleep(Duration::from_millis(1500));
        }
    };
    let engine = engine_hooked(dir.path(), slow).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(1), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let _patience = impatient(&downloads);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let at = downloads.clone();
    assert!(eventually(20, || drives::ask(&at, || ()).is_ok()).await, "the slice is over");
    settled(&engine).await;
    let path = first_path(&engine, id).await;
    assert_eq!(std::fs::metadata(path).unwrap().len(), PIECE as u64, "granted");
    assert_eq!(held_open(&engine, id).await, 0);
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, 0);
    assert_eq!(find(&engine, id).await.status, Status::Paused);
    engine.stop().await;
}

/// How a grant whose first slice opened a file ends, its torrent not let run by it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ends {
    Paused,
    /// Taken out, to be checked.
    TakenOut,
    Removed,
    Stopped,
    Silent,
    /// Refused: another file at a later one's path, a folder, none can be made there, one in use.
    Another,
    Folder,
    CantBeMade,
    Busy,
    /// A file granted is gone at the end's look.
    Gone,
}

/// However it ends, no file is left open.
#[tokio::test(flavor = "multi_thread")]
async fn a_grant_that_ends_without_letting_its_torrent_run_leaves_no_file_open() {
    use Ends::*;
    use std::os::unix::fs::PermissionsExt;
    let all = [Paused, TakenOut, Removed, Stopped, Silent, Another, Folder, CantBeMade, Busy, Gone];
    side_by_side(4, all, |ends| async move {
        let dir = temp();
        let Between { engine, id, pack, gate, .. } = between(dir.path()).await;
        let open = super::super::storage::open_on(&pack.join("f0"));
        assert_eq!(open(), 1, "{ends:?}: open between slices");
        let downloads = dir.path().join("downloads");
        let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_millis(500) };
        let silence = (ends == Silent).then(|| drives::silence(&downloads, patience));
        let (free, held) = std::sync::mpsc::channel::<()>();
        match ends {
            Paused => engine.command(id, TorrentCommand::Pause).await.unwrap(),
            TakenOut => {
                engine.command(id, TorrentCommand::Pause).await.unwrap();
                engine.command(id, TorrentCommand::Check).await.unwrap();
            }
            Removed => engine.command(id, TorrentCommand::Remove).await.unwrap(),
            Stopped => engine.stop().await,
            Silent => {}
            Another => std::fs::write(pack.join("f2"), mine()).unwrap(),
            Folder => std::fs::create_dir(pack.join("f2")).unwrap(),
            CantBeMade => std::fs::set_permissions(&pack, std::fs::Permissions::from_mode(0o555)).unwrap(),
            Busy => {
                let (storage, hash) =
                    engine.inspect(move |a| (a.factory.storage().clone(), a.torrents[&id].record.info_hash.clone())).await;
                let (using, used) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    storage.in_use(&hash, || {
                        using.send(()).unwrap();
                        let _ = held.recv();
                    })
                });
                used.recv().unwrap();
            }
            Gone => std::fs::remove_file(pack.join("f0")).unwrap(),
        }
        gate.0.hold(false);
        if let Some(silence) = &silence {
            until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
            silence.answers(true);
        }
        match ends {
            // Its grant begins again once it's back: open again, if it did by now.
            Silent => starts(&engine, id).await,
            _ => assert!(eventually(15, || open() == 0).await, "{ends:?}: still open"),
        }
        if ends == Stopped {
            return;
        }
        if ends != Silent {
            let started = engine.inspect(move |a| a.torrents.get(&id).map_or(0, |t| t.started)).await;
            assert_eq!(started, 0, "{ends:?}: it never ran");
        }
        std::fs::set_permissions(&pack, std::fs::Permissions::from_mode(0o755)).unwrap();
        drop(free);
        engine.stop().await;
        assert!(eventually(15, || open() == 0).await, "{ends:?}: open once it stopped");
    })
    .await;
}

/// Nor does one of files set Normal as their torrent runs, once that's paused.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_torrent_paused_as_files_are_granted_to_it_leaves_no_file_open() {
    let dir = temp();
    let engine = Arc::new(engine(dir.path()).await);
    let id = add(&engine, &dir.path().join("downloads"), torrent_of(3), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    runs_with_the_first(&engine, id, 3).await;
    one_file_a_slice(&engine).await;
    let gate = Opens(engine.inspect(|a| a.hooks.between_grants.clone()).await);
    gate.0.hold(true);
    let set = tokio::spawn(engine.sent(id, TorrentCommand::SetPriority { files: vec![1, 2], priority: Priority::Normal }).await);
    assert!(eventually(10, || gate.0.waiting()).await, "they're granted in one go");
    assert!(held_open(&engine, id).await > 0);
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    gate.0.hold(false);
    set.await.unwrap().unwrap();
    settled(&engine).await;
    let mut open = held_open(&engine, id).await;
    for _ in 0..500 {
        if open == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        open = held_open(&engine, id).await;
    }
    assert_eq!(open, 0);
    engine.stop().await;
}

/// A file refused ends the grant with the slice that found it: no later slice makes a file. Set Off after that,
/// it stops nothing, and the rest are made.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_refused_ends_the_grant_with_its_slice() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let pack = downloads.join("pack");
    let (armed, f0) = (Arc::new(AtomicBool::new(false)), pack.join("f0"));
    let is_armed = armed.clone();
    // As its grant comes to it, the person puts a folder where `f0` is: not the torrent's to write.
    let folder = move |now| {
        if now == At::Granting && is_armed.swap(false, SeqCst) {
            std::fs::remove_file(&f0).unwrap();
            std::fs::create_dir(&f0).unwrap();
        }
    };
    let engine = engine_hooked(dir.path(), folder).await;
    let id = add(&engine, &downloads, torrent_of(3), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    // `f0` alone is made, and noted: paused between two slices.
    let gate = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.between_grants.clone()
        })
        .await;
    gate.hold(true);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    assert!(eventually(10, || gate.waiting()).await, "its files are granted in one go");
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    gate.hold(false);
    // Checked, it's the file the check read, closed.
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Paused).await;
    assert_eq!(in_pack(&pack), full(&["f0"]));
    armed.store(true, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::MissingFiles | Status::FilesDontMatch)).await;
    settled(&engine).await;
    let names = |pack: &Path| in_pack(pack).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
    assert_eq!(names(&pack), ["f0"], "no file is made once one is refused");
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, 0, "it never ran");
    engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await.unwrap();
    starts(&engine, id).await;
    assert_eq!(names(&pack), ["f0", "f1", "f2"], "the rest are made");
    assert!(pack.join("f0").is_dir(), "the person's stays");
    engine.stop().await;
}

/// A file set Off while others, set Normal, are still being granted to its running torrent: librqbit gets it no
/// more at once, not only once they're all granted.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_as_others_are_granted_to_a_running_torrent_is_dropped_at_once() {
    use super::super::machine::librqbit::Librqbit;
    let dir = temp();
    let engine = Arc::new(engine(dir.path()).await);
    let id = add(&engine, &dir.path().join("downloads"), torrent_of(3), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    runs_with_the_first(&engine, id, 3).await;
    let gate = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.between_grants.clone()
        })
        .await;
    gate.hold(true);
    let gate = Opens(gate);
    let granted = tokio::spawn(engine.sent(id, TorrentCommand::SetPriority { files: vec![1, 2], priority: Priority::Normal }).await);
    assert!(eventually(10, || gate.0.waiting()).await, "they're granted in one go");
    let off = tokio::spawn(engine.sent(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await);
    let gets = |a: &super::super::actor::Actor, id| a.torrents[&id].lib.torrent().map(|handle| handle.gets());
    until_actor(&engine, "librqbit gets the file set Off no more", move |a| gets(a, id).is_some_and(|gets| !gets.contains(&0))).await;
    assert!(gate.0.waiting(), "between two slices still");
    gate.0.hold(false);
    granted.await.unwrap().unwrap();
    off.await.unwrap().unwrap();
    until_actor(&engine, "librqbit gets the rest", move |a| gets(a, id) == Some([1, 2].into())).await;
    engine.stop().await;
}
/// A pack of three files of four pieces each that a seeder has, which the engine meets once `open` is sent or
/// dropped.
struct Swarm {
    _seeder: Arc<librqbit::Session>,
    torrent: Vec<u8>,
    open: std::sync::mpsc::Sender<()>,
    /// Each file's bytes, by name.
    files: BTreeMap<String, Vec<u8>>,
}

impl Swarm {
    async fn start(dir: &Path) -> Self {
        use librqbit::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, SessionOptions};
        let quiet = |at: PathBuf| async move {
            let options = SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
                ..Default::default()
            };
            librqbit::Session::new_with_opts(at, options).await.unwrap()
        };
        let pack = dir.join("seed/pack");
        std::fs::create_dir_all(&pack).unwrap();
        let mut files = BTreeMap::new();
        for n in 0..3 {
            let bytes: Vec<u8> = (0..4 * PIECE).map(|i| ((i * 7 + i / 251 + n * 31) % 255 + 1) as u8).collect();
            std::fs::write(pack.join(format!("f{n}")), &bytes).unwrap();
            files.insert(format!("f{n}"), bytes);
        }
        let seeder = quiet(dir.join("seeder")).await;
        let (held, open) = tracker_held(seeder.listen_addr().unwrap().port());
        let trackers = vec![held];
        let options = CreateTorrentOptions { trackers, piece_length: Some(PIECE as u32), ..Default::default() };
        let spawner = librqbit::spawn_utils::BlockingSpawner::new(2);
        let torrent = librqbit::create_torrent(&pack, options, &spawner).await.unwrap().as_bytes().unwrap().to_vec();
        let options = AddTorrentOptions { overwrite: true, output_folder: Some(pack.to_str().unwrap().into()), ..Default::default() };
        let seeding = seeder.add_torrent(AddTorrent::from_bytes(torrent.clone()), Some(options)).await.unwrap().into_handle().unwrap();
        assert!(eventually(20, || seeding.stats().finished && seeding.live().is_some()).await, "the seeder has everything");
        Self { _seeder: seeder, torrent, open, files }
    }

    fn source(&self) -> AddSource {
        AddSource::TorrentFile(self.torrent.clone())
    }

    /// What's in `folder` of its files, by name.
    fn read(&self, folder: &Path) -> BTreeMap<String, Vec<u8>> {
        self.files.keys().filter_map(|name| Some((name.clone(), std::fs::read(folder.join(name)).ok()?))).collect()
    }
}

/// [`tracker`], its first answer held until the sender is sent to or dropped.
fn tracker_held(port: u16) -> (String, std::sync::mpsc::Sender<()>) {
    let tracker = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let announce = format!("http://{}/announce", tracker.local_addr().unwrap());
    let (open, opened) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let mut body = b"d8:intervali60e5:peers6:\x7f\x00\x00\x01".to_vec();
        body.extend(port.to_be_bytes());
        body.push(b'e');
        let mut held = true;
        for stream in tracker.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = stream.read(&mut [0; 2048]);
            if std::mem::take(&mut held) {
                let _ = opened.recv();
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
        }
    });
    (announce, open)
}

/// One file a slice from now on.
async fn one_file_a_slice(engine: &Engine) {
    engine.inspect(|a| a.hooks.slice = Some(Duration::ZERO)).await;
}

/// An engine whose storage runs `hook` at each [`At`], on a drive that tells a file it closed from another by its
/// size and modified time alone (network drives; Linux's FAT and exFAT).
async fn engine_on_a_weak_drive(dir: &Path, hook: impl Fn(At) + Send + Sync + 'static) -> Engine {
    let pool = super::super::in_use::InUse::capped(64, Some(false));
    let factory = Factory::new(Arc::new(super::super::files::init_in)).with_files_in_use(pool);
    engine_factory(dir, factory.with_hook(Arc::new(hook))).await
}

/// The files of a grant of several slices stay open from their slice on: one a person puts at the path of the first,
/// of its size and modified time, before a peer's first piece for it, is never written into, though the drive
/// couldn't tell the two apart once closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_put_over_one_an_earlier_slice_granted_isnt_written_into() {
    let dir = temp();
    let swarm = Swarm::start(dir.path()).await;
    let engine = engine_on_a_weak_drive(dir.path(), |_| ()).await;
    one_file_a_slice(&engine).await;
    let id = add(&engine, &dir.path().join("downloads"), swarm.source(), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    starts(&engine, id).await;
    let theirs = vec![9; 4 * PIECE];
    let (put, open) = (theirs.clone(), swarm.open.clone());
    // All in one turn of the actor's, so no size check comes between.
    let (had, now) = engine
        .inspect(move |a| {
            let torrent = &a.torrents[&id];
            let path = torrent.record.paths()[0].clone();
            let was = std::fs::metadata(&path).unwrap().modified().unwrap();
            let other = path.with_extension("theirs");
            std::fs::write(&other, &put).unwrap();
            std::fs::File::options().write(true).open(&other).unwrap().set_modified(was).unwrap();
            std::fs::rename(&other, &path).unwrap();
            open.send(()).unwrap();
            let had = || torrent.lib.torrent().map_or(0, |handle| handle.stats().file_progress[0]);
            let began = std::time::Instant::now();
            // Its worker's other tasks, the peer's too, go on elsewhere meanwhile.
            tokio::task::block_in_place(|| {
                while had() == 0 && began.elapsed() < Duration::from_secs(15) {
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
            (had(), std::fs::read(&path).unwrap())
        })
        .await;
    assert!(had > 0, "a piece of it was written");
    assert!(now == theirs, "the person's file as it was");
    engine.stop().await;
}

/// A file downloading goes on as others, set Normal, are granted to its running torrent, on a drive that can't tell
/// it again once closed: its own first bytes change what it would be told by.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_downloads_on_as_others_are_granted_to_its_running_torrent() {
    let dir = temp();
    let swarm = Swarm::start(dir.path()).await;
    // Once armed, the grant waits at its second file.
    let (granting, gate) = (Arc::new(std::sync::atomic::AtomicUsize::new(0)), Opens(Arc::default()));
    let (count, holds) = (granting.clone(), gate.0.clone());
    let second = move |now| {
        if now == At::Granting && count.load(SeqCst) > 0 && count.fetch_add(1, SeqCst) == 2 {
            holds.wait();
        }
    };
    let engine = Arc::new(engine_on_a_weak_drive(dir.path(), second).await);
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, swarm.source(), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    runs_with_the_first(&engine, id, 3).await;
    one_file_a_slice(&engine).await;
    gate.0.hold(true);
    granting.store(1, SeqCst);
    let set = tokio::spawn(engine.sent(id, TorrentCommand::SetPriority { files: vec![1, 2], priority: Priority::Normal }).await);
    assert!(eventually(10, || gate.0.waiting()).await, "the grant's second file waits");
    swarm.open.send(()).unwrap();
    until_actor(&engine, "the first is downloaded meanwhile", move |a| {
        a.torrents[&id].lib.torrent().is_some_and(|handle| handle.stats().file_progress[0] == 4 * PIECE as u64)
    })
    .await;
    gate.0.hold(false);
    set.await.unwrap().unwrap();
    assert!(eventually(15, || swarm.read(&downloads.join("pack")) == swarm.files).await, "downloaded whole");
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, 2, "never stopped");
    engine.stop().await;
}

/// The disk full at a file of a later slice: an Error that says so, what was made still the torrent's.
// macOS only: the disk is an image `hdiutil` makes.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_disk_full_between_slices_is_an_error() {
    let dir = temp();
    let Some(small) = SmallDisk::of(dir.path(), "8m", "HFS+") else { return };
    let engine = engine(dir.path()).await;
    let id = add(&engine, &small.mount, torrent_of_len(4, 4 << 20), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    engine.inspect(|a| a.hooks.slice = Some(Duration::ZERO)).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Error { failure: proto::TorrentFailure::DiskFull }).await;
    let made = in_pack(&small.mount.join("pack"));
    assert!(made.contains(&("f0".into(), 4 << 20)), "{made:?}");
    let noted = engine.inspect(move |a| a.torrents[&id].record.notes.len()).await;
    assert_eq!(noted, made.len(), "each is noted: {made:?}");
    engine.stop().await;
}

/// A torrent `pack` of `count` files `f0`, … of `len` bytes each, in 1 MiB pieces, that no one seeds.
fn torrent_of_len(count: usize, len: u64) -> AddSource {
    let files: String = names(count).iter().map(|n| format!("d6:lengthi{len}e4:pathl{}:{n}ee", n.len())).collect();
    let pieces = 20 * count * (len >> 20) as usize;
    let mut file = format!("d4:infod5:filesl{files}e4:name4:pack12:piece lengthi1048576e6:pieces{pieces}:").into_bytes();
    file.extend(vec![7; pieces]);
    file.extend(b"ee");
    AddSource::TorrentFile(file)
}
/// How long one grant holds up everything, on a drive that takes `PER_FILE_MS` (5) to write each of `FILES` (3000)
/// files. Run by hand: `cargo nextest run -p service --run-ignored only -E 'test(/a_slow_drives_grant/)' --no-capture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn a_slow_drives_grant_measured() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (files, per_file) = (env("FILES", 3000), Duration::from_millis(env("PER_FILE_MS", 5)));
    for running in [false, true] {
        let dir = temp();
        let is_slow = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let slows = is_slow.clone();
        let slow: super::super::storage::Hook = Arc::new(move |now| {
            if now == At::Growing && slows.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(per_file);
            }
        });
        let factory = Factory::new(Arc::new(super::super::files::init_in)).with_hook(slow);
        let engine = Arc::new(engine_factory(dir.path(), factory).await);
        let elsewhere = add(&engine, &dir.path().join("other"), complete_torrent_in(dir.path(), "other", 7).await, true).await.unwrap().id;
        wait_for(&engine, elsewhere, Status::Done { reached: None }).await;
        let id = add(&engine, &dir.path().join("downloads"), torrent_of(files as usize), true).await.unwrap().id;
        wait_for(&engine, id, Status::Paused).await;
        let rest: Vec<usize> = (1..files as usize).collect();
        if running {
            runs_with_the_first(&engine, id, files as usize).await;
        }
        is_slow.store(true, std::sync::atomic::Ordering::SeqCst);
        let begun = std::time::Instant::now();
        let command = match running {
            true => TorrentCommand::SetPriority { files: rest, priority: Priority::Normal },
            false => TorrentCommand::Resume,
        };
        let sent = tokio::spawn(engine.sent(id, command).await);
        let (mut waits, mut commands) = (Vec::new(), Vec::new());
        loop {
            let asked = std::time::Instant::now();
            let done =
                engine.inspect(move |a| if running { a.torrents[&id].chosen_running == 1 } else { a.torrents[&id].started == 1 }).await;
            waits.push(asked.elapsed());
            if done {
                break;
            }
            let asked = std::time::Instant::now();
            engine.command(elsewhere, TorrentCommand::SetPriority { files: vec![0], priority: Priority::High }).await.unwrap();
            commands.push(asked.elapsed());
        }
        let started = begun.elapsed();
        sent.await.unwrap().unwrap();
        waits.sort();
        commands.sort();
        println!(
            "MEASURED running={running} files={files} per_file={per_file:?}: granted in {started:?}; the actor held {:?} at most; \
             a command elsewhere waited {:?} at most, {:?} in the middle, of {}",
            waits.last().unwrap(),
            commands.last(),
            commands.get(commands.len() / 2),
            commands.len()
        );
        engine.stop().await;
    }
}

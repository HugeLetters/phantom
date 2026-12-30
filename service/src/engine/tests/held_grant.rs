//! #1407: a torrent's files are granted (made, or opened to write) a slice at a time on their drive's own
//! thread, as it starts or as its priorities change while it runs, so a slow or hung drive holds up no
//! torrent on another.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;

use proptest::prelude::*;

use super::super::drives;
use super::super::files::{At, Factory, Gate};
use super::super::machine::librqbit::Librqbit;
use super::super::notes;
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

/// A slice that ends once its torrent was removed, and added again to another folder, says nothing of the files there.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_torrents_late_slice_isnt_taken_for_the_one_added_again_elsewhere() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Made, LATER).await;
    held.gate.0.hold(true);
    let id = add(&held.engine, &held.downloads, torrent_of(3), false).await.unwrap().id;
    held.waits().await;
    held.answered(id, TorrentCommand::Remove).await.unwrap();
    let again = add(&held.engine, &dir.path().join("again"), torrent_of(3), true).await.unwrap().id;
    wait_for(&held.engine, again, Status::Paused).await;
    assert!(held.gate.0.waiting(), "the slice is still held");
    held.gate.0.hold(false);
    assert!(eventually(15, || drives::ask(&held.downloads, || ()).is_ok()).await, "it's over");
    settled(&held.engine).await;
    assert_eq!(find(&held.engine, again).await.status, Status::Paused);
    held.engine.command(again, TorrentCommand::Resume).await.unwrap();
    starts(&held.engine, again).await;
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

/// What a slice made comes back from the watcher, and polls and size checks go on: none of it looks at the torrent's
/// files before the next slice, which looks itself. Of 20,000 files, that took ten times what granting them did; of
/// 700 on a slow drive, it took longer than a drive is waited for, so the next slice found it silent and the grant
/// began again, for good.
#[tokio::test(flavor = "multi_thread")]
async fn between_slices_the_torrents_files_are_looked_at_by_no_poll_change_or_size_check() {
    let dir = temp();
    let engine = engine(dir.path()).await;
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
    // Any tick under way as the slice ended is over.
    size_checks(&engine, 1).await;
    let drive = drives::silence(&downloads, drives::PATIENCE);
    drive.answers(true);
    let made = downloads.join("pack/f0");
    engine.send_later(move |_: tokio::sync::oneshot::Sender<()>| Message::FilesChanged(vec![made])).await.unwrap_err();
    polls(&engine, 2).await;
    size_checks(&engine, 2).await;
    assert_eq!(drive.looks(), 0);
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
        if crash && at.is_some() {
            // What a slice still at it made is noted by the next poll.
            polls(&old, 2).await;
        }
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
    // Longer than the drive watch takes to ask (every 2 s), and the silence after that.
    slow.store(5000, SeqCst);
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

/// Looks at 24 files a note names that take 50 ms each: more in all than the actor waits for their drive, a second
/// here. They're made a slice at a time, one look or file here, each going on where the last stopped, so no
/// question is waited out and the torrent starts.
#[tokio::test(flavor = "multi_thread")]
async fn slow_looks_at_many_noted_files_are_made_a_slice_at_a_time() {
    let dir = temp();
    let slow = Arc::new(AtomicBool::new(false));
    let is_slow = slow.clone();
    let looks = move |now| {
        if now == At::Looking && is_slow.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let engine = engine_hooked(dir.path(), looks).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(24), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    // Far more than a slice takes, however late a sleep wakes: up to three looks.
    let patience = drives::silence(&downloads, drives::Patience { wait: Duration::from_secs(1), unavailable_after: LATER });
    patience.answers(true);
    one_file_a_slice(&engine).await;
    // Made, each is noted.
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    starts(&engine, id).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    wait_for(&engine, id, Status::Paused).await;
    slow.store(true, SeqCst);
    let waited_out = patience.waited_out();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&engine, "it starts again", move |a| a.torrents[&id].started == 2).await;
    assert_eq!(patience.waited_out(), waited_out, "a slice took longer than the drive is waited for");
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
    let path = first_path(&engine, id).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    // Paused before its slice began, nothing would be made.
    assert!(eventually(10, || len(&path) == Some(PIECE as u64)).await, "being granted");
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let at = downloads.clone();
    assert!(eventually(20, || drives::ask(&at, || ()).is_ok()).await, "the slice is over");
    settled(&engine).await;
    assert_eq!(len(&path), Some(PIECE as u64), "granted");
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

/// A pack of files that a seeder has, which the engine meets once `open` is sent or
/// dropped.
struct Swarm {
    _seeder: Arc<librqbit::Session>,
    torrent: Vec<u8>,
    open: std::sync::mpsc::Sender<()>,
    /// Each file's bytes, by name.
    files: BTreeMap<String, Vec<u8>>,
}

impl Swarm {
    /// Three files of four pieces each.
    async fn start(dir: &Path) -> Self {
        Self::of(dir, &[4 * PIECE; 3], PIECE as u32).await
    }

    /// `f0`, `f1`, …, in that order in the torrent on any disk, each as long as `lens` says, in pieces of `piece` bytes.
    async fn of(dir: &Path, lens: &[usize], piece: u32) -> Self {
        use librqbit::{AddTorrent, AddTorrentOptions, ListenerOptions, SessionOptions};
        use sha1w::ISha1;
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
        let (mut files, mut listed, mut whole) = (BTreeMap::new(), String::new(), Vec::new());
        for (n, len) in lens.iter().enumerate() {
            let bytes: Vec<u8> = (0..*len).map(|i| ((i * 7 + i / 251 + n * 31) % 255 + 1) as u8).collect();
            std::fs::write(pack.join(format!("f{n}")), &bytes).unwrap();
            listed += &format!("d6:lengthi{len}e4:pathl2:f{n}ee");
            whole.extend_from_slice(&bytes);
            files.insert(format!("f{n}"), bytes);
        }
        let hash = |piece: &[u8]| {
            let mut sha = sha1w::Sha1::new();
            sha.update(piece);
            sha.finish()
        };
        let pieces: Vec<u8> = whole.chunks(piece as usize).flat_map(hash).collect();
        let seeder = quiet(dir.join("seeder")).await;
        let (held, open) = tracker_held(seeder.listen_addr().unwrap().port());
        let info = format!("d5:filesl{listed}e4:name4:pack12:piece lengthi{piece}e6:pieces{}:", pieces.len());
        let torrent = [format!("d8:announce{}:{held}4:info{info}", held.len()).as_bytes(), &pieces, b"ee"].concat();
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
/// Where a grant of `f1` is as it's stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Midway {
    /// Held on its drive: about to make it, with it just made and empty, and a byte long.
    NotMade,
    Empty,
    OneByte,
    /// Between two slices: three steps long, and as long as it's to be, others still to be granted.
    PartLong,
    Whole,
}

/// What stops it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum StopsAt {
    Off,
    Pause,
    Check,
    Remove,
    Trash,
    Quit,
    Crash,
    /// Set Off, then a quit or a crash before anything else.
    OffQuit,
    OffCrash,
    Away,
    Silent,
    /// `f1` can't be opened to write by the next slice.
    Refused,
}

/// What's done once the rest is downloaded, `f1` still Off.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    Normal,
    CheckThenNormal,
    /// Set Normal as it's paused, checked, then resumed.
    PausedNormalCheckResume,
}

/// Ends a slice of a grant with the next one held, once a condition set on it holds.
type EndsSlice = Arc<std::sync::Mutex<Option<Box<dyn Fn() -> bool + Send>>>>;

/// A torrent of `f0`, `f1` and `f2`, all in one piece, on a drive that writes zeros as a file is lengthened, granted a
/// file, or a step of one, a slice. So what's downloaded of `f1` while it's Off is kept aside.
struct Stepped {
    dir: tempfile::TempDir,
    swarm: Swarm,
    engine: Engine,
    id: u64,
    f1: PathBuf,
    /// `f1`'s, so `f2` is still to be granted once it is.
    index: usize,
    /// Where a slice still at it is held.
    held: Opens,
    ends: EndsSlice,
    patience: Option<drives::Silence>,
}

/// An engine that holds its `nth` grant to come to `at`, if any, and ends a slice where `ends` says; `weak`: on a drive
/// that tells files apart by size and time alone.
async fn stepping(dir: &Path, at: Option<(At, usize)>, held: Arc<Gate>, ends: EndsSlice, weak: bool) -> Engine {
    let between: Arc<std::sync::OnceLock<Arc<Gate>>> = Arc::default();
    let (next, seen) = (between.clone(), std::sync::atomic::AtomicUsize::new(0));
    let hook = move |now| {
        if at.is_some_and(|(at, nth)| now == at && seen.fetch_add(1, SeqCst) == nth) {
            held.wait();
        }
        if now == At::Grown {
            let mut ends = ends.lock().unwrap();
            if ends.as_ref().is_some_and(|here| here()) {
                *ends = None;
                next.get().unwrap().hold(true);
            }
        }
    };
    let engine = if weak { engine_on_a_weak_drive(dir, hook).await } else { engine_hooked(dir, hook).await };
    one_file_a_slice(&engine).await;
    between.set(engine.inspect(|a| a.hooks.between_grants.clone()).await).unwrap_or_else(|_| panic!("set once"));
    engine
}

impl Stepped {
    /// Its first grant stopped `midway` through `f1`.
    async fn at(midway: Midway, stops: StopsAt) -> Self {
        Self::on(false, midway, stops).await
    }

    async fn on(weak: bool, midway: Midway, stops: StopsAt) -> Self {
        super::super::storage::ZEROS_TAKE.store(1, SeqCst);
        let dir = temp();
        let swarm = Swarm::of(dir.path(), &[60_000, 600_000, 60_000], 1 << 20).await;
        let downloads = dir.path().join("downloads");
        let index = 1;
        let at = match midway {
            Midway::NotMade => Some(At::Making),
            Midway::Empty => Some(At::Made),
            Midway::OneByte => Some(At::Lasting),
            Midway::PartLong | Midway::Whole => None,
        };
        let (held, ends) = (Opens(Arc::default()), EndsSlice::default());
        let engine = stepping(dir.path(), at.map(|at| (at, index)), held.0.clone(), ends.clone(), weak).await;
        let id = add(&engine, &downloads, swarm.source(), true).await.unwrap().id;
        wait_for(&engine, id, Status::Paused).await;
        let mut torrent = Self { f1: downloads.join("pack/f1"), dir, swarm, engine, id, index, held, ends, patience: None };
        torrent.patience(stops);
        match at {
            Some(_) => {
                torrent.held.0.hold(true);
                torrent.engine.command(id, TorrentCommand::Resume).await.unwrap();
                assert!(eventually(10, || torrent.held.0.waiting()).await, "{midway:?}: `f1`'s grant is held");
            }
            None => {
                let (f1, least) = (torrent.f1.clone(), if midway == Midway::Whole { 600_000 } else { 3 << 16 });
                torrent.ends_once(move || len(&f1) >= Some(least));
                torrent.engine.command(id, TorrentCommand::Resume).await.unwrap();
                torrent.between().await;
                let whole = len(&torrent.f1) == Some(600_000);
                assert_eq!(whole, midway == Midway::Whole, "{midway:?}: {:?} long", len(&torrent.f1));
            }
        }
        torrent
    }

    fn patience(&mut self, stops: StopsAt) {
        let unavailable_after = if stops == StopsAt::Silent { Duration::from_millis(800) } else { LATER };
        let patience = drives::Patience { wait: Duration::from_millis(300), unavailable_after };
        // One at a time of a folder.
        self.patience = None;
        let silence = drives::silence(&self.dir.path().join("downloads"), patience);
        silence.answers(true);
        self.patience = Some(silence);
    }

    fn ends_once(&self, here: impl Fn() -> bool + Send + 'static) {
        *self.ends.lock().unwrap() = Some(Box::new(here));
    }

    /// Waits until its grant is between two slices, the next held.
    async fn between(&self) {
        let gate = self.engine.inspect(|a| a.hooks.between_grants.clone()).await;
        assert!(eventually(15, || gate.waiting()).await, "its grant goes on: `f1` is {:?} long", len(&self.f1));
    }

    async fn does(&self, command: TorrentCommand) {
        let says = format!("{command:?}");
        tokio::time::timeout(ANSWERED_WITHIN, self.engine.command(self.id, command)).await.expect(&says).expect(&says);
    }

    async fn set(&self, priority: Priority) {
        self.does(TorrentCommand::SetPriority { files: vec![self.index], priority }).await;
    }

    /// The held grant goes on.
    async fn lets_go(&self) {
        self.held.0.hold(false);
        let _ = self.engine.try_inspect(|a| a.hooks.between_grants.hold(false)).await;
    }

    /// Its drive answers: a slice held there is over.
    async fn answers(&self) {
        let downloads = self.dir.path().join("downloads");
        assert!(eventually(15, || drives::ask(&downloads, || ()).is_ok()).await, "its drive answers");
    }

    /// Whether it's in the list and librqbit runs it.
    async fn runs(&self) {
        let id = self.id;
        until_actor(&self.engine, "it runs", move |a| {
            a.torrents.get(&id).and_then(|t| t.lib.torrent()).is_some_and(|handle| handle.live().is_some())
        })
        .await;
    }

    async fn kept(&self) -> u64 {
        let (id, index) = (self.id, self.index);
        self.engine.inspect(move |a| a.factory.storage().torrent(&a.torrents[&id].record.info_hash).slots.parts().bytes(index)).await
    }

    /// The engine gone, and another started in its place.
    async fn starts_again(&mut self, crash: bool) {
        let gate = self.engine.inspect(|a| a.hooks.between_grants.clone()).await;
        match crash {
            true => {
                // What a slice still at it made is noted by the next poll.
                polls(&self.engine, 2).await;
                self.engine.kill().await
            }
            false => self.engine.stop().await,
        }
        self.held.0.hold(false);
        gate.hold(false);
        self.patience(StopsAt::Quit);
        self.ends = EndsSlice::default();
        self.engine = stepping(self.dir.path(), None, Arc::default(), self.ends.clone(), false).await;
    }

    /// Its grant under way stopped by `stops`, and `f1` set Off, the torrent running without it.
    async fn stopped(&mut self, stops: StopsAt) {
        let downloads = self.dir.path().join("downloads");
        match stops {
            StopsAt::Off => {}
            StopsAt::Pause => self.does(TorrentCommand::Pause).await,
            StopsAt::Check => self.does(TorrentCommand::Check).await,
            StopsAt::Remove => self.does(TorrentCommand::Remove).await,
            StopsAt::Trash => {
                let sent = tokio::spawn(self.engine.sent(self.id, TorrentCommand::TrashFiles { files: vec![self.index] }).await);
                self.lets_go().await;
                sent.await.unwrap().unwrap();
            }
            StopsAt::Quit => self.starts_again(false).await,
            StopsAt::Crash => self.starts_again(true).await,
            StopsAt::OffQuit | StopsAt::OffCrash => {
                self.set(Priority::Off).await;
                self.starts_again(stops == StopsAt::OffCrash).await;
            }
            StopsAt::Away => {
                take_away(&downloads);
                self.lets_go().await;
                until(&self.engine, self.id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
                bring_back(&downloads);
            }
            StopsAt::Silent => {
                if !self.held.0.waiting() {
                    self.patience.as_ref().unwrap().answers(false);
                    self.lets_go().await;
                }
                until(&self.engine, self.id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
                self.patience.as_ref().unwrap().answers(true);
            }
            StopsAt::Refused => {
                use std::os::unix::fs::PermissionsExt;
                let writable = |mode| std::fs::set_permissions(&self.f1, std::fs::Permissions::from_mode(mode)).unwrap();
                writable(0o444);
                self.lets_go().await;
                until(&self.engine, self.id, |s| matches!(s, Status::Error { .. })).await;
                writable(0o644);
            }
        }
        // While it's stopped still: what a slice at it does once it's Off is what's looked for.
        if !matches!(stops, StopsAt::Remove | StopsAt::Trash) {
            self.set(Priority::Off).await;
        }
        self.lets_go().await;
        self.answers().await;
        if stops == StopsAt::Remove {
            self.engine.undo_later().await.unwrap();
            self.set(Priority::Off).await;
        }
        if matches!(stops, StopsAt::Pause | StopsAt::Refused) {
            self.does(TorrentCommand::Resume).await;
        }
        self.runs().await;
    }

    /// The rest downloads, `f1` Off.
    async fn rest_downloads(&self) {
        let _ = self.swarm.open.send(());
        wait_for(&self.engine, self.id, Status::Seeding).await;
        settled(&self.engine).await;
    }

    /// `f1` is got, and everything is on disk: never told that its files don't match, nor that any is missing.
    async fn ends_whole(&self, then: Then, says: &str) {
        match then {
            Then::Normal => self.set(Priority::Normal).await,
            Then::CheckThenNormal => {
                self.does(TorrentCommand::Check).await;
                self.set(Priority::Normal).await;
            }
            Then::PausedNormalCheckResume => {
                self.does(TorrentCommand::Pause).await;
                self.set(Priority::Normal).await;
                self.does(TorrentCommand::Check).await;
                self.does(TorrentCommand::Resume).await;
            }
        }
        self.whole(says).await;
    }

    async fn whole(&self, says: &str) {
        let pack = self.f1.parent().unwrap();
        let began = std::time::Instant::now();
        loop {
            let status = find(&self.engine, self.id).await.status;
            assert!(
                !matches!(status, Status::FilesDontMatch | Status::MissingFiles | Status::Error { .. }),
                "{says}: {status:?}, `f1` {:?} long",
                len(&self.f1)
            );
            // Shown Seeding, all of it had, from before its grant has written what was kept into it (#1407).
            let id = self.id;
            let runs = self.engine.inspect(move |a| a.torrents.get(&id).is_some_and(|t| t.runs())).await;
            if runs && status == Status::Seeding && self.swarm.read(pack) == self.swarm.files {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "{says}: {status:?}, `f1` {:?} long", len(&self.f1));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(self.kept().await, 0, "{says}: none kept aside");
        self.engine.stop().await;
    }
}

fn len(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.len())
}

/// Each way a grant can be stopped `midway`, then `f1` Off as the rest downloads, then Normal: it's Phantom's own file,
/// however short it was left, so it's downloaded.
async fn stopped_midway_then_downloaded(midway: Midway) {
    use StopsAt::*;
    let held = matches!(midway, Midway::NotMade | Midway::Empty | Midway::OneByte);
    let all = [Off, Pause, Check, Remove, Trash, Quit, Crash, OffQuit, OffCrash, Away, Silent, Refused];
    let stops = all.into_iter().filter(|stops| match stops {
        // Refused while the drive doesn't answer.
        Check | Trash | Away => !held,
        // Granted already, it isn't opened again.
        Refused => midway == Midway::PartLong,
        // Made just now, its record comes only once its drive answers: after a crash or a quit it's empty and no one's.
        Quit | Crash | OffQuit | OffCrash => midway != Midway::Empty,
        Off | Pause | Remove | Silent => true,
    });
    side_by_side(4, stops.enumerate(), move |(n, stops)| async move {
        let then = [Then::Normal, Then::CheckThenNormal, Then::PausedNormalCheckResume][n % 3];
        let says = format!("{midway:?}, {stops:?}, {then:?}");
        let mut torrent = Stepped::at(midway, stops).await;
        torrent.stopped(stops).await;
        torrent.rest_downloads().await;
        torrent.ends_whole(then, &says).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_before_its_grant_made_it_is_downloaded_once_normal_again() {
    stopped_midway_then_downloaded(Midway::NotMade).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_given_up_grant_left_empty_is_downloaded_once_normal_again() {
    stopped_midway_then_downloaded(Midway::Empty).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_given_up_grant_left_a_byte_long_is_downloaded_once_normal_again() {
    stopped_midway_then_downloaded(Midway::OneByte).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_left_part_lengthened_is_downloaded_once_normal_again() {
    stopped_midway_then_downloaded(Midway::PartLong).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_granted_before_its_grant_stopped_is_downloaded_once_normal_again() {
    stopped_midway_then_downloaded(Midway::Whole).await;
}

/// The same once bytes of it are kept aside: its second grant stopped as it's still being lengthened, or with some of
/// those bytes in it, then `f1` got again.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_whose_kept_bytes_were_partly_written_in_is_downloaded_once_normal_again() {
    use StopsAt::*;
    let cases = [false, true].into_iter().flat_map(|partly| {
        [Off, Pause, Check, Quit, Crash, OffQuit, OffCrash, Away, Silent, Refused].into_iter().map(move |stops| (partly, stops))
    });
    side_by_side(5, cases, |(partly, stops)| async move {
        let says = format!("kept bytes partly written: {partly}, {stops:?}");
        let mut torrent = Stepped::at(Midway::PartLong, Off).await;
        torrent.stopped(Off).await;
        torrent.rest_downloads().await;
        assert_eq!(torrent.kept().await, 600_000, "{says}: all of it is kept aside");
        torrent.patience(stops);
        let id = torrent.id;
        let slots = torrent.engine.inspect(move |a| a.factory.storage().torrent(&a.torrents[&id].record.info_hash).slots.clone()).await;
        let (f1, index) = (torrent.f1.clone(), torrent.index);
        torrent.ends_once(move || match partly {
            true => slots.parts().bytes(index) <= 300_000,
            false => len(&f1) >= Some(6 << 16),
        });
        let set = TorrentCommand::SetPriority { files: vec![index], priority: Priority::Normal };
        let normal = tokio::spawn(torrent.engine.sent(id, set).await);
        torrent.between().await;
        let kept = torrent.kept().await;
        assert_eq!((kept < 600_000, len(&torrent.f1) == Some(600_000)), (partly, partly), "{says}: {kept} kept");
        torrent.stopped(stops).await;
        let _ = normal.await;
        torrent.ends_whole(Then::Normal, &says).await;
    })
    .await;
}

/// A person's change to a file Phantom left short, or to one it had whole: that isn't how Phantom left it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum TheirsShort {
    /// Cut to so many bytes, in place, while it's Off, or as its torrent runs with it.
    Cut(u64),
    CutWhole(u64),
    /// Another file put over it, of its length and modified time.
    PutOver,
    /// Another put over it, longer than it but shorter than what's downloaded of it.
    PutOverLonger,
}

/// The check of a file's length stays as strict for a person's: one they cut since Phantom left it short, or whole,
/// isn't written into, on a drive that tells files apart by size and time alone too.
#[tokio::test(flavor = "multi_thread")]
async fn a_short_file_a_person_cut_isnt_taken_for_phantoms() {
    use TheirsShort::*;
    stays_theirs(&[Cut(1), Cut(1 + (1 << 16)), CutWhole(1), CutWhole(300_000)]).await;
}

/// Nor is one they put over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_person_put_over_a_short_one_isnt_taken_for_phantoms() {
    stays_theirs(&[TheirsShort::PutOver, TheirsShort::PutOverLonger]).await;
}

/// Each of `changes`, made as bytes of the file are kept aside, ends at Files don't match, the file as it was left.
async fn stays_theirs(changes: &[TheirsShort]) {
    use TheirsShort::*;
    let cases = changes.iter().flat_map(|theirs| [(*theirs, false), (*theirs, true)]);
    side_by_side(4, cases, |(theirs, weak)| async move {
        let says = format!("{theirs:?}, weak drive: {weak}");
        let midway = if matches!(theirs, CutWhole(_)) { Midway::Whole } else { Midway::PartLong };
        let mut torrent = Stepped::on(weak, midway, StopsAt::Off).await;
        torrent.stopped(StopsAt::Off).await;
        // One granted already is written into though it's Off, till it's opened anew.
        torrent.does(TorrentCommand::Check).await;
        torrent.runs().await;
        torrent.rest_downloads().await;
        assert_eq!(torrent.kept().await, 600_000, "{says}: all of it is kept aside");
        let (path, id) = (torrent.f1.clone(), torrent.id);
        torrent
            .engine
            .inspect(move |_| {
                let (was, long) = (std::fs::metadata(&path).unwrap().modified().unwrap(), len(&path).unwrap());
                match theirs {
                    Cut(to) | CutWhole(to) => {
                        assert!(to < long, "cut to {to} from {long}");
                        std::fs::File::options().write(true).open(&path).unwrap().set_len(to).unwrap()
                    }
                    PutOver | PutOverLonger => {
                        let other = path.with_extension("theirs");
                        let more = if theirs == PutOverLonger { 1000 } else { 0 };
                        std::fs::write(&other, vec![9; (long + more) as usize]).unwrap();
                        std::fs::File::options().write(true).open(&other).unwrap().set_modified(was).unwrap();
                        std::fs::rename(&other, &path).unwrap();
                    }
                }
            })
            .await;
        let theirs = std::fs::read(&torrent.f1).unwrap();
        // Read, as a file set Off that changed (rule 6), then what it shares downloaded again, and kept aside again.
        let index = torrent.index;
        until_actor(&torrent.engine, "it's read, and the rest downloaded again", move |a| {
            let t = &a.torrents[&id];
            let read = t.record.stubs.contains(&index) || t.record.notes.get(&index).is_some_and(|n| n.why == notes::Why::Matched);
            read && t.lib.torrent().is_some_and(|handle| handle.stats().finished && handle.stats().file_progress[index] == 600_000)
        })
        .await;
        let _ = torrent
            .engine
            .command(torrent.id, TorrentCommand::SetPriority { files: vec![torrent.index], priority: Priority::Normal })
            .await;
        // Taken for Phantom's, it's written into, and its torrent seeds.
        tokio::time::timeout(ANSWERED_WITHIN, until(&torrent.engine, id, |s| matches!(s, Status::FilesDontMatch | Status::Seeding)))
            .await
            .unwrap_or_else(|_| panic!("{says}: neither refused nor taken"));
        settled(&torrent.engine).await;
        assert_eq!(find(&torrent.engine, id).await.status, Status::FilesDontMatch, "{says}");
        assert!(std::fs::read(&torrent.f1).unwrap() == theirs, "{says}: as the person left it");
        torrent.engine.stop().await;
    })
    .await;
}

/// #1767: a torrent added back by a Rename as a grant left its file short, on a drive of coarse times, so soon that the
/// file's note keeps no time: what's kept aside needn't be in the file, so it's Phantom's own still, and downloaded. One a
/// person cut within that time, as its pieces are checked again, is theirs, and isn't written into.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_grant_left_short_just_now_is_its_own_as_its_torrent_is_added_back() {
    side_by_side(3, [None, Some(1), Some(1 << 16)], |cut| async move {
        let says = format!("cut to {cut:?}");
        let mut torrent = Stepped::at(Midway::PartLong, StopsAt::Off).await;
        torrent.stopped(StopsAt::Off).await;
        torrent.rest_downloads().await;
        assert_eq!(torrent.kept().await, 600_000, "{says}: all of it is kept aside");
        // Its next grant, stopped as it lengthens the file on, leaves a note whose time isn't settled.
        torrent.engine.inspect(|a| a.coarse = Some(Duration::from_secs(3600))).await;
        let (f1, id, index) = (torrent.f1.clone(), torrent.id, torrent.index);
        torrent.ends_once(move || len(&f1) >= Some(6 << 16));
        let normal = TorrentCommand::SetPriority { files: vec![index], priority: Priority::Normal };
        let normal = tokio::spawn(torrent.engine.sent(id, normal).await);
        torrent.between().await;
        let short = len(&torrent.f1).unwrap();
        assert!(short < 600_000, "{says}: {short} bytes long");
        let note = torrent.engine.inspect(move |a| a.torrents[&id].record.notes[&index]).await;
        assert_eq!(note.kept, Some(lifecycle::disk::Kept { len: short, modified: None }), "{says}");
        let rechecks = Opens(torrent.engine.inspect(|a| a.hooks.rechecks.clone()).await);
        rechecks.0.hold(cut.is_some());
        let renamed = tokio::spawn(torrent.engine.sent(id, super::renaming::rename("renamed")).await);
        torrent.lets_go().await;
        torrent.f1 = torrent.dir.path().join("downloads/renamed/f1");
        if let Some(to) = cut {
            assert!(eventually(15, || rechecks.0.waiting()).await, "{says}: not checked again");
            std::fs::File::options().write(true).open(&torrent.f1).unwrap().set_len(to).unwrap();
            rechecks.0.hold(false);
        }
        renamed.await.unwrap().unwrap();
        let _ = normal.await;
        let Some(to) = cut else { return torrent.whole(&says).await };
        until(&torrent.engine, id, |s| matches!(s, Status::FilesDontMatch | Status::Seeding)).await;
        settled(&torrent.engine).await;
        assert_eq!(find(&torrent.engine, id).await.status, Status::FilesDontMatch, "{says}");
        assert_eq!(len(&torrent.f1), Some(to), "{says}: as the person left it");
        torrent.engine.stop().await;
    })
    .await;
}

/// A file left part-lengthened by a pause, or a quit, is noted as it was left: the next start takes its torrent up
/// without checking it.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_grant_stopped_midway_checks_nothing() {
    side_by_side(2, [false, true], |paused| async move {
        super::super::storage::ZEROS_TAKE.store(1, SeqCst);
        let dir = temp();
        let ends = EndsSlice::default();
        let old = stepping(dir.path(), None, Arc::default(), ends.clone(), false).await;
        let id = add(&old, &dir.path().join("downloads"), torrent_of_len(1, 1 << 20), true).await.unwrap().id;
        wait_for(&old, id, Status::Paused).await;
        let path = first_path(&old, id).await;
        let file = path.clone();
        *ends.lock().unwrap() = Some(Box::new(move || len(&file) >= Some(3 << 16)));
        let between = Opens(old.inspect(|a| a.hooks.between_grants.clone()).await);
        old.command(id, TorrentCommand::Resume).await.unwrap();
        assert!(eventually(10, || between.0.waiting()).await, "between two slices");
        if paused {
            old.command(id, TorrentCommand::Pause).await.unwrap();
        }
        old.stop().await;
        between.0.hold(false);
        let left = len(&path).unwrap();
        assert!(left > 1 && left < 1 << 20, "{left} bytes long");
        // Checked, it would wait here at its first read, Checking.
        let reads = Opens(Arc::default());
        reads.0.hold(true);
        let next = engine_gated(dir.path(), &reads.0).await;
        match paused {
            true => {
                wait_for(&next, id, Status::Paused).await;
                settled(&next).await;
                assert_eq!(find(&next, id).await.status, Status::Paused, "not checked");
            }
            false => starts(&next, id).await,
        }
        reads.0.hold(false);
        next.stop().await;
    })
    .await;
}

/// A person's edit in place of a file a grant left short, of its length, is found by the Resume that lengthens the file on:
/// its pieces are checked again before a grant's note could keep the edit (#1501), so no later start has to.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_short_file_is_found_by_the_resume_that_lengthens_it() {
    side_by_side(2, [false, true], |edited| async move {
        super::super::storage::ZEROS_TAKE.store(1, SeqCst);
        let dir = temp();
        let ends = EndsSlice::default();
        let old = stepping(dir.path(), None, Arc::default(), ends.clone(), false).await;
        let id = add(&old, &dir.path().join("downloads"), torrent_of_len(1, 1 << 20), true).await.unwrap().id;
        wait_for(&old, id, Status::Paused).await;
        let path = first_path(&old, id).await;
        let between = Opens(old.inspect(|a| a.hooks.between_grants.clone()).await);
        // Granted till it's so long, then paused, its note's time settled: one that isn't makes any start check.
        let paused_at = async |least: u64| {
            let file = path.clone();
            *ends.lock().unwrap() = Some(Box::new(move || len(&file) >= Some(least)));
            old.command(id, TorrentCommand::Resume).await.unwrap();
            assert!(eventually(10, || between.0.waiting()).await, "between two slices");
            old.command(id, TorrentCommand::Pause).await.unwrap();
            between.0.hold(false);
            settled(&old).await;
            until_actor(&old, "its note's time is settled", move |a| notes::unsettled(&a.torrents[&id].record.notes).next().is_none())
                .await;
            len(&path).unwrap()
        };
        let short = paused_at(3 << 16).await;
        if edited {
            use std::os::unix::fs::FileExt;
            std::fs::File::options().write(true).open(&path).unwrap().write_all_at(&[9; 64], 0).unwrap();
        }
        let longer = paused_at(6 << 16).await;
        assert_eq!(old.inspect(move |a| a.torrents[&id].rechecked).await, u32::from(edited), "edited: {edited}");
        assert!(short < longer && longer < 1 << 20, "{short}, then {longer} bytes long");
        old.stop().await;
        // Checked, it waits here at its first read.
        let reads = Opens(Arc::default());
        reads.0.hold(true);
        let next = engine_gated(dir.path(), &reads.0).await;
        settled(&next).await;
        assert_eq!(find(&next, id).await.status, Status::Paused, "edited: {edited}");
        reads.0.hold(false);
        next.stop().await;
    })
    .await;
}
/// A person's file put where a part-lengthened one is, between two steps of it, of its size, longer than the torrent's
/// or shorter than it was, its modified time as it was: it stays as they left it.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_put_over_a_part_lengthened_one_is_left_alone() {
    side_by_side(3, 0..3, |n: usize| async move {
        super::super::storage::ZEROS_TAKE.store(1, SeqCst);
        let dir = temp();
        let engine = engine_on_a_weak_drive(dir.path(), |_| ()).await;
        let id = add(&engine, &dir.path().join("downloads"), torrent_of_len(1, 1 << 20), true).await.unwrap().id;
        wait_for(&engine, id, Status::Paused).await;
        let path = first_path(&engine, id).await;
        one_file_a_slice(&engine).await;
        let between = Opens(engine.inspect(|a| a.hooks.between_grants.clone()).await);
        between.0.hold(true);
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        assert!(eventually(10, || between.0.waiting()).await);
        let part = len(&path).unwrap();
        assert!(part < 1 << 20, "{part} long");
        let theirs = vec![9; [part as usize, 2 << 20, 1000][n]];
        let other = path.with_extension("theirs");
        std::fs::write(&other, &theirs).unwrap();
        let was = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::File::options().write(true).open(&other).unwrap().set_modified(was).unwrap();
        std::fs::rename(&other, &path).unwrap();
        between.0.hold(false);
        wait_for(&engine, id, Status::FilesDontMatch).await;
        settled(&engine).await;
        assert!(std::fs::read(&path).unwrap() == theirs, "of {} bytes", theirs.len());
        engine.stop().await;
    })
    .await;
}

/// How a torrent comes to have all of the files librqbit was handed, one just set Normal still being granted.
#[derive(Debug, Clone, Copy, PartialEq)]
enum LeftWhole {
    /// The other file still to be got is set Off meanwhile.
    OtherSetOff,
    /// It was so already: the torrent is Seeding as the file is set Normal.
    Seeding,
}

/// A seeding limit stops no torrent while a file just set Normal is still granted to it: librqbit has all of the files
/// it was handed by then, but not of those the torrent gets. It says Downloading meanwhile, and goes on to get it.
#[tokio::test(flavor = "multi_thread")]
async fn a_seeding_limit_stops_no_torrent_still_granted_a_file_it_is_to_get() {
    side_by_side(2, [LeftWhole::OtherSetOff, LeftWhole::Seeding], |left| async move {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let source = complete_torrent(dir.path()).await;
        std::fs::remove_file(file(dir.path(), "b.bin")).unwrap();
        std::fs::remove_file(file(dir.path(), "c.bin")).unwrap();
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Downloading).await;
        starts(&engine, id).await;
        let (b, c) = (index_of(&engine, id, "b.bin").await, index_of(&engine, id, "c.bin").await);
        let set = |file, priority| engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority });
        set(c, Priority::Off).await.unwrap();
        if left == LeftWhole::Seeding {
            set(b, Priority::Off).await.unwrap();
            wait_for(&engine, id, Status::Seeding).await;
        }
        one_file_a_slice(&engine).await;
        let gate = Opens(engine.inspect(|a| a.hooks.between_grants.clone()).await);
        gate.0.hold(true);
        set(c, Priority::Normal).await.unwrap();
        assert!(eventually(10, || gate.0.waiting()).await, "{left:?}: it's granted a slice at a time");
        // Reached by the second poll that finds it Seeding.
        engine.set_seeding(seconds_seeded(Duration::ZERO)).await;
        if left == LeftWhole::OtherSetOff {
            set(b, Priority::Off).await.unwrap();
        }
        for _ in 0..4 {
            assert_eq!(find(&engine, id).await.status, Status::Downloading, "{left:?}: as it's granted");
            polls(&engine, 1).await;
        }
        assert!(gate.0.waiting(), "{left:?}: still between two slices");
        gate.0.hold(false);
        until_actor(&engine, "librqbit gets it", move |a| a.torrents[&id].lib.torrent().is_some_and(|h| h.gets().contains(&c))).await;
        polls(&engine, 3).await;
        assert_eq!(find(&engine, id).await.status, Status::Downloading, "{left:?}: once it's granted");
        engine.stop().await;
    })
    .await;
}

/// The time limit, after `long`, said as the minute it stands for.
fn seconds_seeded(long: Duration) -> lifecycle::seeding::Limits {
    lifecycle::seeding::Limits { ratio: None, time: Some((long, proto::SeedTime::new(1).unwrap())) }
}

/// What's done to a torrent granted its files one a slice, that has all of `a.bin` and `b.bin` and none of `c.bin`.
#[derive(Debug, Clone, Copy)]
enum LimitStep {
    Set {
        file: usize,
        normal: bool,
    },
    /// A seeding limit reached at once, or none.
    Limit(bool),
    /// Whether its grant is held between two slices.
    Hold(bool),
    Resume,
}

fn limit_step() -> impl Strategy<Value = LimitStep> {
    prop_oneof![
        4 => (0..3usize, any::<bool>()).prop_map(|(file, normal)| LimitStep::Set { file, normal }),
        2 => any::<bool>().prop_map(LimitStep::Limit),
        2 => any::<bool>().prop_map(LimitStep::Hold),
        1 => Just(LimitStep::Resume),
    ]
}

fn limit_cases() -> u32 {
    std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(16)
}

cases::proptest! {
    #![proptest_config(ProptestConfig { cases: limit_cases(), ..ProptestConfig::default() })]

    /// Whatever is set Off or Normal while its files are granted a slice at a time, a torrent is Seeding, or stops at a
    /// limit, only with all of the files it gets.
    #[test]
    fn a_torrent_granted_in_slices_stops_at_a_limit_only_with_all_it_gets(steps in proptest::collection::vec(limit_step(), 1..12)) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(limited(&steps));
    }
}

/// Set Off while the grant that starts its torrent is still to go on, a file is no more librqbit's to get: with all of
/// the others, the torrent reaches its limit without waiting for the grant (#1472).
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_whose_held_grant_loses_the_file_it_was_for_reaches_its_limit() {
    use LimitStep::*;
    let c = |normal| Set { file: 2, normal };
    limited(&[Hold(true), Limit(true), c(false), c(true), Resume, c(false)]).await;
}

async fn limited(steps: &[LimitStep]) {
    let dir = temp();
    let engine = engine_polling(
        dir.path(),
        SIZE_CHECK_EVERY,
        Duration::from_millis(20),
        super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default()),
    )
    .await;
    let source = complete_torrent(dir.path()).await;
    std::fs::remove_file(file(dir.path(), "c.bin")).unwrap();
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    starts(&engine, id).await;
    let mut index = Vec::new();
    for name in ["a.bin", "b.bin", "c.bin"] {
        index.push(index_of(&engine, id, name).await);
    }
    one_file_a_slice(&engine).await;
    let gate = Opens(engine.inspect(|a| a.hooks.between_grants.clone()).await);
    let reached = Some(proto::Reached::Time(proto::SeedTime::new(1).unwrap()));
    let (mut runs, mut limit, mut gets_c) = (true, false, true);
    for (n, step) in steps.iter().enumerate() {
        match *step {
            LimitStep::Set { file, normal } => {
                let priority = if normal { Priority::Normal } else { Priority::Off };
                engine.command(id, TorrentCommand::SetPriority { files: vec![index[file]], priority }).await.unwrap();
                if file == 2 {
                    gets_c = normal;
                }
            }
            LimitStep::Limit(on) => {
                limit = on;
                engine.set_seeding(if on { seconds_seeded(Duration::ZERO) } else { Default::default() }).await;
            }
            LimitStep::Hold(on) => gate.0.hold(on),
            LimitStep::Resume => {
                engine.command(id, TorrentCommand::Resume).await.unwrap();
                runs = true;
            }
        }
        runs &= !(limit && !gets_c);
        let expected = match (runs, gets_c) {
            (true, true) => Status::Downloading,
            (true, false) => Status::Seeding,
            (false, true) => Status::Paused,
            (false, false) => Status::Done { reached },
        };
        let says = format!("after step {n} of {steps:?}");
        if gets_c {
            assert_eq!(find(&engine, id).await.status, expected, "{says}: at once");
        }
        tokio::time::timeout(ANSWERED_WITHIN, until(&engine, id, |s| *s == expected)).await.expect(&says);
        polls(&engine, 3).await;
        assert_eq!(find(&engine, id).await.status, expected, "{says}: it stays so");
    }
    gate.0.hold(false);
    engine.stop().await;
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

/// An engine whose size checks come once an hour: only news and commands have a torrent looked at.
async fn rarely_checking(dir: &Path, factory: Factory) -> Engine {
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: Duration::from_secs(3600),
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.join("trash"), Default::default(), Default::default()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto =
        Arc::new(|session, id, add, destination, factory| Box::pin(super::super::actor::add_into(session, id, add, destination, factory)));
    Engine::start_with(config, add_into, factory, super::super::Probes::real()).await.unwrap()
}

fn cut_to_3(path: &Path) {
    std::fs::OpenOptions::new().write(true).open(path).unwrap().set_len(3).unwrap();
}

/// The news of `path`, as the watcher tells it, handled; the watcher's own waited for too, if it comes.
async fn told_of(engine: &Engine, path: &Path) {
    let is = path.canonicalize().unwrap();
    for _ in 0..60 {
        let is = is.clone();
        if engine.inspect(move |a| a.hooks.changed.iter().any(|c| c.canonicalize().is_ok_and(|c| c == is))).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let told = path.to_owned();
    let _ = engine.send_later(move |_: tokio::sync::oneshot::Sender<()>| Message::FilesChanged(vec![told])).await;
    engine.inspect(|_| ()).await;
}

/// A quick grant (one slice): a file it has opened is cut as it's at the next one, and the watcher says so.
#[tokio::test(flavor = "multi_thread")]
async fn news_of_a_cut_during_a_one_slice_grant_is_not_lost() {
    let dir = temp();
    let gate = Arc::new(Gate::default());
    let _opens = Opens(gate.clone());
    let (armed, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let (is_armed, held) = (armed.clone(), gate.clone());
    let hook: super::super::storage::Hook = Arc::new(move |now| {
        if now == At::Granting && is_armed.load(SeqCst) && seen.fetch_add(1, SeqCst) == 1 {
            held.wait();
        }
    });
    let engine = rarely_checking(dir.path(), Factory::new(Arc::new(super::super::files::init_in)).with_hook(hook)).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    until_actor(&engine, "paused", move |a| a.torrents[&id].stopped() && !a.torrents[&id].being_noted() && !a.torrents[&id].looks()).await;
    let drive =
        drives::silence(&downloads, drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(120) });
    drive.answers(true);
    let (path, was) = engine.inspect(move |a| (a.torrents[&id].record.paths()[0].clone(), a.torrents[&id].started)).await;
    // Held here for longer than a slice lasts: still one slice.
    engine.inspect(|a| a.hooks.slice = Some(Duration::from_secs(60))).await;
    armed.store(true, SeqCst);
    gate.hold(true);
    let resumed = tokio::spawn(engine.command_later(id, TorrentCommand::Resume));
    assert!(eventually(10, || gate.waiting()).await, "at its second file");
    cut_to_3(&path);
    told_of(&engine, &path).await;
    gate.hold(false);
    resumed.await.unwrap().unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, was, "it never ran");
    engine.stop().await;
}

/// The look at the end of a long grant has passed a file as it's cut, and the watcher says so.
#[tokio::test(flavor = "multi_thread")]
async fn news_of_a_cut_during_the_look_at_a_grants_end_is_not_lost() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let (armed, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let last = Arc::new(AtomicBool::new(false));
    let drive: Arc<std::sync::Mutex<Option<drives::Silence>>> = Arc::default();
    let (is_armed, at_last, slows) = (armed.clone(), last.clone(), drive.clone());
    let hook: super::super::storage::Hook = Arc::new(move |now| {
        if now == At::Granting && is_armed.load(SeqCst) && seen.fetch_add(1, SeqCst) == 2 {
            slows.lock().unwrap().as_ref().unwrap().slow(Duration::from_millis(400));
            at_last.store(true, SeqCst);
        }
    });
    let engine = rarely_checking(dir.path(), Factory::new(Arc::new(super::super::files::init_in)).with_hook(hook)).await;
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    until_actor(&engine, "paused", move |a| a.torrents[&id].stopped() && !a.torrents[&id].being_noted() && !a.torrents[&id].looks()).await;
    let silence =
        drives::silence(&downloads, drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(120) });
    silence.answers(true);
    *drive.lock().unwrap() = Some(silence);
    let looks = || drive.lock().unwrap().as_ref().unwrap().looks();
    let (path, was) = engine
        .inspect(move |a| {
            a.hooks.slice = Some(Duration::ZERO);
            (a.torrents[&id].record.paths()[0].clone(), a.torrents[&id].started)
        })
        .await;
    armed.store(true, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    assert!(eventually(10, || last.load(SeqCst)).await, "its last file");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let base = looks();
    assert!(eventually(10, || looks() >= base + 2).await, "the look is past its first file");
    drive.lock().unwrap().as_ref().unwrap().answers(false);
    assert!(eventually(10, || drive.lock().unwrap().as_ref().unwrap().held() > 0).await, "held at the second");
    assert_eq!(looks(), base + 2);
    assert!(engine.inspect(move |a| a.torrents[&id].looks() && a.torrents[&id].started == was).await, "the look at the end");
    cut_to_3(&path);
    told_of(&engine, &path).await;
    drive.lock().unwrap().as_ref().unwrap().slow(Duration::ZERO);
    drive.lock().unwrap().as_ref().unwrap().answers(true);
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.stop().await;
}

/// `f1` is set Normal as its torrent runs, and its slice waits behind others' on the drive; `f2` is set Normal
/// meanwhile. Each is to be granted before librqbit is given it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_normal_during_anothers_grant_is_granted_too() {
    let dir = temp();
    let swarm = Swarm::start(dir.path()).await;
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, swarm.source(), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    runs_with_the_first(&engine, id, 3).await;
    settled(&engine).await;
    // Slices of other torrents that start there: 4 s of them.
    for _ in 0..40 {
        drives::tell_behind(&downloads, || std::thread::sleep(Duration::from_millis(100)));
    }
    let set = |file| TorrentCommand::SetPriority { files: vec![file], priority: Priority::Normal };
    engine.command(id, set(1)).await.unwrap();
    let early = engine.inspect(move |a| a.torrents[&id].chosen_running).await;
    engine.command(id, set(2)).await.unwrap();
    let handed = engine.inspect(move |a| a.torrents[&id].chosen_running).await;
    assert_eq!((early, handed), (0, 0), "neither is handed yet");
    until_actor(&engine, "librqbit gets all three", move |a| a.torrents[&id].lib.torrent().is_some_and(|h| h.gets().len() == 3)).await;
    settled(&engine).await;
    let open = engine
        .inspect(move |a| {
            let mut open = Vec::new();
            a.factory.storage().torrent(&a.torrents[&id].record.info_hash).slots.each(|_, _, file| {
                open.push(matches!(&*file.read().unwrap(), super::super::slots::Opened::Open(_)));
            });
            open
        })
        .await;
    let _ = swarm.open.send(());
    until(&engine, id, |s| *s == Status::Seeding).await;
    settled(&engine).await;
    let on_disk = swarm.read(&downloads.join("pack"));
    let whole: Vec<bool> = swarm.files.iter().map(|(name, bytes)| on_disk.get(name) == Some(bytes)).collect();
    assert_eq!((open, whole), (vec![true; 3], vec![true; 3]), "granted, and on disk as it says Seeding");
    engine.stop().await;
}

/// A Delete begins as its torrent's slice, that waited behind others, makes a file. `before_grant_over` stands for the
/// moment between the drive's answer and the give-up.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_beside_a_slice_that_waited_its_turn_leaves_nothing() {
    let dir = temp();
    let made = Arc::new(Gate::default());
    let _opens = Opens(made.clone());
    let engine = engine_gated_at(dir.path(), At::Made, &made).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(3), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    made.hold(true);
    for _ in 0..20 {
        drives::tell_behind(&downloads, || std::thread::sleep(Duration::from_millis(100)));
    }
    let at = made.clone();
    let at_a_file = Arc::new(AtomicBool::new(false));
    let reached = at_a_file.clone();
    engine
        .inspect(move |a| {
            a.hooks.before_grant_over = Some(Arc::new(move || {
                let until = std::time::Instant::now() + Duration::from_secs(10);
                while !at.waiting() && std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(1));
                }
                reached.store(at.waiting(), SeqCst);
                let at = at.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    at.hold(false);
                });
            }))
        })
        .await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    let deleted = tokio::time::timeout(Duration::from_secs(15), engine.command(id, TorrentCommand::Delete)).await;
    made.hold(false);
    assert!(matches!(deleted, Ok(Ok(()))), "{deleted:?}");
    assert!(at_a_file.load(SeqCst), "the grant was given up with its slice at a file");
    assert!(eventually(10, || drives::ask(&downloads, || ()).is_ok()).await);
    assert_eq!(in_pack(&downloads.join("pack")), [], "left behind a Delete");
    engine.stop().await;
}

/// A Delete comes between two slices of a start. Its first poll (`start_leaving`) began the grant again, and that slice
/// made a file no note named as the Delete decided which are the torrent's. `after_leaving_poll` only has the actor wait
/// there for what the drive was told.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_begins_no_grant_again_and_leaves_nothing() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(4), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    let (at, polled) = (downloads.clone(), Arc::new(AtomicBool::new(false)));
    let polls = polled.clone();
    let between = engine
        .inspect(move |a| {
            a.hooks.slice = Some(Duration::ZERO);
            // From then on a slice is as long as ever.
            a.hooks.before_grant_over = Some(Arc::new(|| ()));
            a.hooks.after_leaving_poll = Some(Arc::new(move || {
                let (over, done) = std::sync::mpsc::channel();
                drives::tell_behind(&at, move || {
                    let _ = over.send(());
                });
                polls.store(done.recv_timeout(Duration::from_secs(10)).is_ok(), SeqCst);
            }));
            a.hooks.between_grants.clone()
        })
        .await;
    between.hold(true);
    let between = Opens(between);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    assert!(eventually(10, || between.0.waiting()).await, "between two slices");
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    between.0.hold(false);
    assert!(polled.load(SeqCst), "the drive's thread is waited for");
    let (over, done) = tokio::sync::oneshot::channel();
    drives::tell_behind(&downloads, move || {
        let _ = over.send(());
    });
    done.await.unwrap();
    assert_eq!(in_pack(&downloads.join("pack")), [], "left behind a Delete");
    engine.stop().await;
}

/// A running torrent's `a.bin` is cut as `b.bin`'s slice waits its turn, the watcher says so, and `b.bin` is set
/// Off again: its grant is given up, and what the news was of is still to be looked at.
#[tokio::test(flavor = "multi_thread")]
async fn news_during_a_grant_given_up_is_not_lost() {
    let dir = temp();
    let engine = rarely_checking(dir.path(), Factory::new(Arc::new(super::super::files::init_in))).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let set = |priority| TorrentCommand::SetPriority { files: vec![1], priority };
    engine.command(id, set(Priority::Off)).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    until_actor(&engine, "looked at", move |a| !a.torrents[&id].looks()).await;
    for _ in 0..50 {
        drives::tell_behind(&downloads, || std::thread::sleep(Duration::from_millis(100)));
    }
    engine.command(id, set(Priority::Normal)).await.unwrap();
    assert!(engine.inspect(move |a| !a.torrents[&id].runs()).await, "its slice waits");
    let path = engine.inspect(move |a| a.torrents[&id].record.paths()[0].clone()).await;
    cut_to_3(&path);
    told_of(&engine, &path).await;
    let waits = engine.inspect(move |a| !a.torrents[&id].runs()).await;
    engine.command(id, set(Priority::Off)).await.unwrap();
    until_actor(&engine, "its grant is over", move |a| a.torrents[&id].runs() || a.torrents[&id].stopped()).await;
    assert!(waits, "the news came during the grant");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.stop().await;
}

/// An undo of a priority change comes as that change's slice is at a file its drive doesn't answer for.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_on_a_silent_drive_leaves_no_grant_stuck() {
    let dir = temp();
    let gate = Arc::new(Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated_at(dir.path(), At::Granting, &gate).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let set = |priority| TorrentCommand::SetPriority { files: vec![1], priority };
    engine.command(id, set(Priority::Off)).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    let patience = drives::silence(&downloads, drives::Patience { wait: Duration::from_millis(300), unavailable_after: LATER });
    patience.answers(true);
    gate.hold(true);
    engine.command(id, set(Priority::Normal)).await.unwrap();
    assert!(eventually(10, || gate.waiting()).await, "at a file");
    let undone = tokio::time::timeout(Duration::from_secs(8), engine.undo_later()).await;
    assert!(undone.is_ok(), "the undo is answered: {undone:?}");
    let waits = engine.inspect(move |a| !a.torrents[&id].runs()).await;
    gate.hold(false);
    until_actor(&engine, "its grant is over", move |a| a.torrents[&id].runs()).await;
    let gets = |n: usize| {
        move |a: &super::super::actor::Actor| a.torrents[&id].runs() && a.torrents[&id].lib.torrent().is_some_and(|h| h.gets().len() == n)
    };
    until_actor(&engine, "two files", gets(2)).await;
    engine.command(id, set(Priority::Normal)).await.unwrap();
    until_actor(&engine, "three files", gets(3)).await;
    assert!(waits, "the undo came during the grant");
    engine.stop().await;
}

/// A Rename refused, a Check cancelled and an undo done, each between two slices of a start: it starts all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_goes_on_after_each_step_that_held_it() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, torrent_of(4), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    one_file_a_slice(&engine).await;
    let between = engine.inspect(|a| a.hooks.between_grants.clone()).await;
    for (says, command) in [
        ("rename", Some(TorrentCommand::Rename { name: proto::FileName::new("pack".to_owned()).unwrap(), clash: None })),
        ("check", Some(TorrentCommand::Check)),
        ("undo", None),
    ] {
        let was = engine.inspect(move |a| a.torrents[&id].started).await;
        if command.is_none() {
            engine.command(id, TorrentCommand::SetPriority { files: vec![3], priority: Priority::High }).await.unwrap();
        }
        between.hold(true);
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        assert!(eventually(10, || between.waiting()).await, "{says}: between two slices");
        // Done or refused, it's answered.
        let answered = match command {
            Some(command) => tokio::time::timeout(Duration::from_secs(8), engine.command(id, command)).await.is_ok(),
            None => tokio::time::timeout(Duration::from_secs(8), engine.undo_later()).await.is_ok(),
        };
        assert!(answered, "{says}");
        between.hold(false);
        until_actor(&engine, "it starts", move |a| a.torrents[&id].started > was && a.torrents[&id].runs()).await;
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        until_actor(&engine, "paused", move |a| a.torrents[&id].stopped() && !a.torrents[&id].being_noted()).await;
    }
    engine.stop().await;
}

/// How a running torrent's grant of `b.bin` ends as its slice waits its turn.
#[derive(Debug, Clone, Copy, PartialEq)]
enum EndsGrant {
    Granted,
    Off,
    Pause,
    Move,
    Quit,
    Gone,
}

/// Its `a.bin` is cut and the watcher says so before that grant, during it, or once it's given up: whichever, the cut
/// file is found, and stays as the person left it.
#[tokio::test(flavor = "multi_thread")]
async fn news_of_a_cut_around_a_grant_is_found_however_it_ends() {
    use EndsGrant::*;
    let cases = [Granted, Off, Pause, Move, Quit, Gone].into_iter().flat_map(|ends| [0, 1, 2].map(|when| (ends, when)));
    let wrong: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let all = wrong.clone();
    side_by_side(4, cases, move |(ends, when)| {
        let wrong = all.clone();
        async move {
            let says = format!("{ends:?}, news {}", ["before", "during", "after"][when]);
            let dir = temp();
            let engine = rarely_checking(dir.path(), Factory::new(Arc::new(super::super::files::init_in))).await;
            let downloads = dir.path().join("downloads");
            let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
            wait_for(&engine, id, Status::Seeding).await;
            let set = |priority| TorrentCommand::SetPriority { files: vec![1], priority };
            engine.command(id, set(Priority::Off)).await.unwrap();
            wait_for(&engine, id, Status::Seeding).await;
            until_actor(&engine, "looked at", move |a| !a.torrents[&id].looks()).await;
            let path = engine.inspect(move |a| a.torrents[&id].record.paths()[0].clone()).await;
            let news = |at: usize| {
                let (engine, path) = (&engine, path.clone());
                async move {
                    if at == when {
                        cut_to_3(&path);
                        let _ = engine.send_later(move |_: tokio::sync::oneshot::Sender<()>| Message::FilesChanged(vec![path])).await;
                        engine.inspect(|_| ()).await;
                    }
                }
            };
            for _ in 0..30 {
                drives::tell_behind(&downloads, || std::thread::sleep(Duration::from_millis(50)));
            }
            news(0).await;
            let _ = engine.command(id, set(Priority::Normal)).await;
            news(1).await;
            let away = dir.path().join("away");
            match ends {
                Granted => {}
                Off => engine.command(id, set(Priority::Off)).await.unwrap(),
                Pause => engine.command(id, TorrentCommand::Pause).await.unwrap(),
                Move => drop(
                    engine
                        .command(
                            id,
                            TorrentCommand::Move { to: AbsolutePath::new(dir.path().join("to")).unwrap(), clash: None, name: None },
                        )
                        .await,
                ),
                Quit => {}
                Gone => std::fs::rename(&downloads, &away).unwrap(),
            }
            let path = match ends {
                Quit | Gone => path,
                _ => engine.inspect(move |a| a.torrents[&id].record.paths()[0].clone()).await,
            };
            if ends == Gone {
                until_actor(&engine, "its grant is over", move |a| {
                    a.torrents[&id].runs() || !matches!(a.torrents[&id].lifecycle.phase, lifecycle::Phase::Ready)
                })
                .await;
                std::fs::rename(&away, &downloads).unwrap();
            }
            if when == 2 && ends != Quit {
                cut_to_3(&path);
                let told = path.clone();
                let _ = engine.send_later(move |_: tokio::sync::oneshot::Sender<()>| Message::FilesChanged(vec![told])).await;
            }
            let engine = match ends {
                Quit => {
                    engine.stop().await;
                    drop(engine);
                    if when == 2 {
                        cut_to_3(&path);
                    }
                    rarely_checking(dir.path(), Factory::new(Arc::new(super::super::files::init_in))).await
                }
                Gone => {
                    let at = downloads.clone();
                    let _ = engine.send_later(move |_: tokio::sync::oneshot::Sender<()>| Message::FilesChanged(vec![at])).await;
                    engine
                }
                _ => engine,
            };
            let found = eventually_status(&engine, id, &Status::FilesDontMatch).await;
            if (&found, len(&path)) != (&Ok(()), Some(3)) {
                wrong.lock().unwrap().push(format!("{says}: {found:?}, {:?}", len(&path)));
            }
            engine.stop().await;
        }
    })
    .await;
    assert_eq!(*wrong.lock().unwrap(), Vec::<String>::new());
}

async fn eventually_status(engine: &Engine, id: u64, status: &Status) -> Result<(), Status> {
    for _ in 0..300 {
        if find(engine, id).await.status == *status {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(find(engine, id).await.status)
}

/// A slice of a start panics: the torrent says so and starts at the next Resume, and what else is asked of the drive is
/// answered.
#[tokio::test(flavor = "multi_thread")]
async fn a_slice_that_panics_leaves_no_torrent_stuck() {
    let dir = temp();
    let armed = Arc::new(AtomicBool::new(false));
    let panics = armed.clone();
    let engine = engine_hooked(dir.path(), move |at| {
        assert!(at != At::Granting || !panics.swap(false, SeqCst), "a test's panic in a slice");
    })
    .await;
    let id = add(&engine, &dir.path().join("downloads"), torrent_of(2), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    armed.store(true, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&engine, "its grant is over", move |a| {
        a.torrents[&id].runs() || matches!(a.torrents[&id].lifecycle.phase, lifecycle::Phase::Error { .. })
    })
    .await;
    answers_again(&dir.path().join("downloads")).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    starts(&engine, id).await;
    engine.stop().await;
}

/// The drive of `downloads` is past a test's panic: its backtrace can take longer to print than a drive is waited for.
async fn answers_again(downloads: &Path) {
    let at = downloads.to_owned();
    assert!(eventually(20, || drives::ask(&at, || ()).is_ok()).await, "the drive answers");
}

/// The same as its files are opened to be added back.
#[tokio::test(flavor = "multi_thread")]
async fn an_opening_that_panics_leaves_no_torrent_stuck() {
    let dir = temp();
    let armed = Arc::new(AtomicBool::new(false));
    let panics = armed.clone();
    let factory = Factory::new(Arc::new(move |destination: &Path, init: &mut dyn FnMut() -> anyhow::Result<()>| {
        assert!(!panics.swap(false, SeqCst), "a test's panic in a slice");
        super::super::files::init_in(destination, init)
    }));
    let engine = engine_factory(dir.path(), factory).await;
    let id = add(&engine, &dir.path().join("downloads"), torrent_of(2), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    armed.store(true, SeqCst);
    let checked = tokio::time::timeout(Duration::from_secs(8), engine.command(id, TorrentCommand::Check)).await;
    assert!(checked.is_ok(), "the Check is answered");
    answers_again(&dir.path().join("downloads")).await;
    let again = tokio::time::timeout(Duration::from_secs(8), engine.command(id, TorrentCommand::Check)).await;
    assert!(matches!(again, Ok(Ok(()))), "checked again: {again:?}");
    wait_for(&engine, id, Status::Paused).await;
    engine.stop().await;
}

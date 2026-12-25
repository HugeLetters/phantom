//! #1407: a torrent's files are granted (made, or opened to write) a slice at a time on their drive's own
//! thread, as it starts or as its priorities change while it runs, so a slow or hung drive holds up no
//! torrent on another.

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

    /// A torrent elsewhere is checked, and one on the same drive paused: neither waits for the grant.
    async fn others_go_on(&self) {
        self.answered(self.elsewhere, TorrentCommand::Check).await.unwrap();
        wait_for(&self.engine, self.elsewhere, Status::Seeding).await;
        self.answered(self.beside, TorrentCommand::Pause).await.unwrap();
        wait_for(&self.engine, self.beside, Status::Done { reached: None }).await;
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

/// Nor one of files set Normal as their torrent runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_set_prioritys_held_grant_holds_up_no_other_torrent() {
    let dir = temp();
    let held = engine_holding(dir.path(), At::Making, LATER).await;
    let id = add(&held.engine, &held.downloads, torrent_of(3), true).await.unwrap().id;
    let set = |priority| TorrentCommand::SetPriority { files: vec![1, 2], priority };
    held.engine.command(id, set(Priority::Off)).await.unwrap();
    held.engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&held.engine, "it runs", move |a| a.torrents[&id].lib.torrent().is_some_and(|h| h.live().is_some())).await;
    held.gate.0.hold(true);
    let chosen = tokio::spawn(held.engine.sent(id, set(Priority::Normal)).await);
    held.waits().await;
    held.others_go_on().await;
    held.gate.0.hold(false);
    chosen.await.unwrap().unwrap();
    until_actor(&held.engine, "librqbit gets them", move |a| a.torrents[&id].chosen_running == 1).await;
    held.engine.stop().await;
}

/// How long one grant holds up everything, on a drive that takes `PER_FILE_MS` (5) to make each of `FILES` (3000)
/// files. Run by hand: `cargo nextest run -p service --run-ignored only -E 'test(/a_slow_drives_grant/)' --no-capture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn a_slow_drives_grant_measured() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (files, per_file) = (env("FILES", 3000), Duration::from_millis(env("PER_FILE_MS", 5)));
    for running in [false, true] {
        let dir = temp();
        let slow: super::super::storage::Hook = Arc::new(move |now| {
            if now == At::Making && !per_file.is_zero() {
                std::thread::sleep(per_file)
            }
        });
        let factory = Factory::new(Arc::new(super::super::files::init_in)).with_hook(slow);
        let engine = Arc::new(engine_factory(dir.path(), factory).await);
        let elsewhere = add(&engine, &dir.path().join("other"), complete_torrent(dir.path()).await, true).await.unwrap().id;
        wait_for(&engine, elsewhere, Status::Done { reached: None }).await;
        let id = add(&engine, &dir.path().join("downloads"), torrent_of(files as usize), true).await.unwrap().id;
        wait_for(&engine, id, Status::Paused).await;
        let rest: Vec<usize> = (1..files as usize).collect();
        if running {
            engine.command(id, TorrentCommand::SetPriority { files: rest.clone(), priority: Priority::Off }).await.unwrap();
            engine.command(id, TorrentCommand::Resume).await.unwrap();
            until_actor(&engine, "it runs", move |a| a.torrents[&id].lib.torrent().is_some_and(|h| h.live().is_some())).await;
        }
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

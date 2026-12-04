//! #370, ADR 0014: a service that crashes (`Engine::kill`: no stop, so nothing a stop saves) keeps no
//! record of which files were missing. Its next start finds those still gone (Missing files), and what's
//! at their paths then is the gate's to judge, by its notes and what librqbit had of each (kept as it's
//! learnt): another file there isn't the torrent's own (Files don't match) and isn't downloaded over,
//! and the own one put back is. One put there once it runs is judged the same: the gate alone decides,
//! whether a crash or a stop came between or not.

use super::*;

/// What the engine was at as it ended.
#[derive(Debug, Clone, Copy, PartialEq)]
enum At {
    /// Seeding, every file there; the file goes while the service isn't running.
    Ready,
    /// As `Ready`, and what librqbit saved of its pieces is lost, as a power cut can.
    PiecesLost,
    /// As `Ready`, downloaded since its phase last changed: its record says it had nothing.
    Downloaded,
    /// Missing files.
    Missing,
    /// Its destination went, the file missing already.
    Away,
    /// As `Away`, and a start (and crash) with the destination away since.
    AwayTwice,
    /// The destination went with every file there; the file goes before it's back.
    AwayWhole,
    /// Checking a file put back.
    Checking,
    /// Its check cancelled, a file put back since it went: Unchecked until Check, which judges it.
    Unchecked,
    /// librqbit can't be given the torrent again for the check of a file put back.
    Error,
}

/// What's at the missing files' paths after the interruption, or during the check it cut short.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Put {
    Own,
    Other,
    /// The person's file holding the own file's first piece, and bytes of theirs after it (an older
    /// copy, say): the check finds a piece of it, so only the bar (what was had of it) tells it isn't
    /// the one that went.
    Part,
}

/// When it's put there: before the next start, or once it runs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Before,
    After,
}

fn other() -> Vec<u8> {
    vec![0u8; 2 * PIECE]
}

/// What `put` puts at the path of a file whose own bytes are `own`.
fn put_bytes(put: Put, own: &[u8]) -> Vec<u8> {
    match put {
        Put::Own => own.to_vec(),
        Put::Other => other(),
        Put::Part => [&own[..PIECE], &[0xAB; PIECE][..]].concat(),
    }
}

/// A torrent of three files, `gone` of them missing, interrupted at `at`, then started with its
/// destination there and `put` at each missing path. Own files end Seeding; others are left as they
/// are, and its files don't match, whether they're there as it starts or put there once it runs.
async fn interrupted(at: At, gone: &[&str], put: Put, when: When, off: bool, crash: bool) {
    let case = format!("{at:?}, {gone:?}, {put:?} {when:?}, c.bin Off {off}, crash {crash}");
    let dir = temp();
    let dir = dir.path();
    let (here, away) = (dir.join("downloads"), dir.join("away"));
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated(dir, &gate).await;
    let id = add(&engine, &here, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    if off {
        let c = index_of(&engine, id, "c.bin").await;
        engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Off }).await.unwrap();
    }
    let own: Vec<Vec<u8>> = gone.iter().map(|name| std::fs::read(file(dir, name)).unwrap()).collect();
    let remove = |base: &Path| gone.iter().for_each(|name| std::fs::remove_file(base.join("pack").join(name)).unwrap());
    let put_there = || {
        for (name, own) in gone.iter().zip(&own) {
            std::fs::write(file(dir, name), put_bytes(put, own)).unwrap();
        }
    };
    let is_away = |s: &Status| matches!(s, Status::DestinationUnavailable { .. });
    if !matches!(at, At::Ready | At::PiecesLost | At::Downloaded | At::AwayWhole) {
        remove(&here);
        wait_for(&engine, id, Status::MissingFiles).await;
    }
    match at {
        At::Ready | At::PiecesLost | At::Missing => {}
        At::Downloaded => {
            engine
                .inspect(move |a| {
                    let record = &mut a.torrents.get_mut(&id).unwrap().record;
                    record.had = vec![0; 3];
                    a.save();
                })
                .await;
        }
        At::Away | At::AwayTwice | At::AwayWhole => {
            std::fs::rename(&here, &away).unwrap();
            until(&engine, id, is_away).await;
        }
        At::Checking | At::Unchecked => {
            gate.hold(true);
            put_there();
            wait_for(&engine, id, Status::Checking).await;
            if at == At::Unchecked {
                engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
                wait_for(&engine, id, Status::Unchecked).await;
            }
        }
        At::Error => {
            let hash = find(&engine, id).await.info_hash;
            // A folder where librqbit saves the pieces: the add fails.
            let pieces = super::super::bitv::path(&dir.join("data/session"), &hash);
            let _ = std::fs::remove_file(&pieces);
            std::fs::create_dir_all(pieces.join("x")).unwrap();
            put_there();
            until(&engine, id, |s| matches!(s, Status::Error { .. })).await;
            std::fs::remove_dir_all(&pieces).unwrap();
        }
    }
    let end = async |engine: Engine| match crash {
        // The session's stop waits for a check's read.
        true => {
            let killed = engine.kill();
            let open = async {
                stop_begun(&engine).await;
                gate.hold(false);
            };
            tokio::join!(killed, open);
        }
        false => {
            gate.hold(false);
            engine.stop().await;
        }
    };
    end(engine).await;
    if at == At::AwayTwice {
        let engine = super::engine(dir).await;
        until(&engine, id, is_away).await;
        end(engine).await;
    }
    match at {
        At::Ready | At::Downloaded => remove(&here),
        At::PiecesLost => {
            remove(&here);
            for saved in std::fs::read_dir(dir.join("data/session")).unwrap().flatten() {
                if saved.path().extension().is_some_and(|e| e == "bitv") {
                    std::fs::remove_file(saved.path()).unwrap();
                }
            }
        }
        At::AwayWhole => remove(&away),
        _ => {}
    }
    if away.exists() {
        std::fs::rename(&away, &here).unwrap();
    }
    let placed = matches!(at, At::Checking | At::Unchecked | At::Error);
    if when == When::Before && !placed {
        put_there();
    }
    let engine = super::engine(dir).await;
    if when == When::After && !placed {
        wait_for(&engine, id, Status::MissingFiles).await;
        put_there();
    }
    // Nothing is known of what it has, across a restart too, until it's checked.
    if at == At::Unchecked {
        wait_for(&engine, id, Status::Unchecked).await;
        engine.command(id, TorrentCommand::Check).await.unwrap();
    }
    match put {
        Put::Own => {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while find(&engine, id).await.status != Status::Seeding {
                assert!(std::time::Instant::now() < deadline, "{case}: own files refused, {:?}", find(&engine, id).await.status);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        Put::Other | Put::Part => {
            // A size check sees the files, and a check ends: what it read of them is the gate's to judge.
            judged(&engine, id).await;
            assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "{case}");
            for (name, own) in gone.iter().zip(&own) {
                assert_eq!(std::fs::read(file(dir, name)).unwrap(), put_bytes(put, own), "{case}: {name} as it was put there");
            }
        }
    }
    engine.stop().await;
}

const EVERY: [At; 10] = [
    At::Ready,
    At::PiecesLost,
    At::Downloaded,
    At::Missing,
    At::Away,
    At::AwayTwice,
    At::AwayWhole,
    At::Checking,
    At::Unchecked,
    At::Error,
];
const B: &[&str] = &["b.bin"];
const TWO: &[&str] = &["a.bin", "b.bin"];

/// How many cases run at once. All of them (30) started as many engines together, and on a loaded
/// machine their checks took 6-18 s, past the 10 s waits and the 3 s a check had to end in. They
/// get there, they were only slow.
const WIDTH: usize = 6;

/// Runs the cases side by side, `WIDTH` at a time: each takes seconds, most of them waiting.
async fn each(cases: impl IntoIterator<Item = (At, &'static [&'static str], Put, When, bool, bool)>) {
    let mut running = tokio::task::JoinSet::new();
    let width = Arc::new(tokio::sync::Semaphore::new(WIDTH));
    for (at, gone, put, when, off, crash) in cases {
        let width = width.clone();
        running.spawn(async move {
            let _turn = width.acquire().await.unwrap();
            interrupted(at, gone, put, when, off, crash).await
        });
    }
    while let Some(done) = running.join_next().await {
        done.unwrap();
    }
}

/// The issue's steps.
#[tokio::test(flavor = "multi_thread")]
async fn another_file_put_where_one_was_missing_across_a_crash_while_its_destination_was_gone_isnt_downloaded_over() {
    interrupted(At::Away, B, Put::Other, When::After, false, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_file_put_where_one_was_missing_isnt_downloaded_over_whatever_a_crash_cut_short() {
    each(
        EVERY
            .into_iter()
            .flat_map(|at| [(B, false), (B, true), (TWO, false)].map(|(gone, off)| (at, gone, Put::Other, When::After, off, true))),
    )
    .await;
}

/// Those known missing before it: put there while the service wasn't running too.
#[tokio::test(flavor = "multi_thread")]
async fn another_file_put_there_before_the_start_isnt_downloaded_over() {
    each([At::Missing, At::Away, At::AwayTwice].map(|at| (at, B, Put::Other, When::Before, false, true))).await;
}

/// With no record of which files were missing (ADR 0014), what was had of each, kept as it's learnt,
/// is the bar the start's check holds a file at its path to: one holding a piece of the file that
/// went, and less than was had of it, isn't the torrent's, and nothing is written into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_holding_part_of_the_missing_one_isnt_taken_for_it_after_a_crash_or_a_stop() {
    each(
        [At::Ready, At::Missing, At::Away, At::AwayTwice, At::AwayWhole]
            .into_iter()
            .flat_map(|at| [true, false].map(|crash| (at, B, Put::Part, When::Before, false, crash))),
    )
    .await;
}

/// The in-run twin, with no crash nor stop between: the person's file put where one went missing as
/// the torrent runs is read by a check, which the gate judges as at a start. The bar (what was had of
/// the file) tells one holding a piece of it isn't the one that went: Files don't match, and nothing
/// is written into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_holding_part_of_the_missing_one_isnt_taken_for_it_while_it_runs() {
    side_by_side(2, [Put::Part, Put::Other], |put| async move {
        let dir = temp();
        let dir = dir.path();
        let engine = engine(dir).await;
        let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let path = file(dir, "b.bin");
        let own = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        wait_for(&engine, id, Status::MissingFiles).await;
        std::fs::write(&path, put_bytes(put, &own)).unwrap();
        judged(&engine, id).await;
        assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "{put:?}");
        assert_eq!(std::fs::read(&path).unwrap(), put_bytes(put, &own), "{put:?}: as it was put there");
        engine.stop().await;
    })
    .await;
}

/// A clean stop that saved no more than a crash did.
#[tokio::test(flavor = "multi_thread")]
async fn another_file_put_where_one_was_missing_isnt_downloaded_over_after_a_stop() {
    let after = [At::Away, At::AwayTwice, At::AwayWhole, At::Checking, At::Error].map(|at| (at, B, Put::Other, When::After, false, false));
    each(after.into_iter().chain([(At::Away, B, Put::Other, When::Before, false, false)])).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persons_own_file_put_back_is_the_torrents_again_whatever_a_crash_cut_short() {
    each(EVERY.into_iter().flat_map(|at| {
        [(B, When::Before), (B, When::After), (TWO, When::After)].map(|(gone, when)| (at, gone, Put::Own, when, false, true))
    }))
    .await;
    interrupted(At::Away, B, Put::Own, When::Before, false, false).await;
}

/// A save that fails as a file goes missing is made up for at the next phase change: taking the
/// torrent out of librqbit then deletes its pieces, and what the record says was had of each is the bar
/// the check at the next start holds a file at its path to (#374).
#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_failed_as_a_file_went_missing_is_made_up_for_before_its_pieces_go() {
    let dir = temp();
    let dir = dir.path();
    let (here, away) = (dir.join("downloads"), dir.join("away"));
    let engine = engine(dir).await;
    let id = add(&engine, &here, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    let path = file(dir, "b.bin");
    engine
        .inspect(move |a| {
            a.store.fail_next_save_after(0);
            std::fs::remove_file(&path).unwrap();
        })
        .await;
    wait_for(&engine, id, Status::MissingFiles).await;
    std::fs::rename(&here, &away).unwrap();
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    settled(&engine).await;
    engine.kill().await;
    drop(engine);
    std::fs::rename(&away, &here).unwrap();
    std::fs::write(file(dir, "b.bin"), other()).unwrap();
    let engine = super::engine(dir).await;
    judged(&engine, id).await;
    assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch);
    assert_eq!(std::fs::read(file(dir, "b.bin")).unwrap(), other(), "as it was put there");
    engine.stop().await;
}

/// How a Move into `dir`'s `elsewhere`, which has a file at `a.bin`'s path, uses it.
async fn move_using(engine: &Engine, dir: &Path, id: u64, choice: proto::Clash) -> Result<(), Failure> {
    let to = AbsolutePath::new(dir.join("elsewhere")).unwrap();
    let TorrentRefusal::Clash { files: found } =
        refusal(engine.command(id, TorrentCommand::Move { to: to.clone(), clash: None, name: None }).await).1
    else {
        panic!("a clash")
    };
    let answered = proto::Answered { choice, found };
    engine.command(id, TorrentCommand::Move { to, clash: Some(answered), name: None }).await
}

/// What each file of torrent `id` shows it has, by name.
async fn shown_had(engine: &Engine, id: u64) -> std::collections::BTreeMap<String, Option<u64>> {
    let files = engine.details(id).await.unwrap().files;
    files.into_iter().map(|f| (f.path.to_string_lossy().into_owned(), f.progress_bytes)).collect()
}

/// How the engine goes on from a Move that adopts `a.bin`, `b.bin` still missing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MovedThen {
    /// To another drive: every inode changes.
    Copied,
    Restart,
    Crash,
    /// A crash once the old files are gone, before the record says the Move is over.
    CrashInIt,
    /// Moved again, nothing there.
    MovedAgain,
    /// The torrent's own file, which a person took away, put back.
    OwnBack,
    /// `b.bin` set Off: nothing is missing.
    SetOff,
}

/// #406: `b.bin` went, and a person's file is put at its path, which the check its arrival set off
/// finds not its own (its files don't match), as a Move uses another file at `a.bin`'s new one. The
/// Move leaves the person's file where it was (#607), and it's as it was there, whatever comes; at the
/// new place `b.bin` is missing: Missing files, with nothing of `a.bin` had till it's checked (once
/// it is, a.bin isn't its own either: its files don't match, #374).
async fn moved_missing(then: MovedThen) {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _held = Opens(gate.clone());
    let mut engine = engine_gated_at(dir, super::super::files::At::Read, &gate).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (b, own) = (file(dir, "b.bin"), dir.join("own"));
    std::fs::rename(&b, &own).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    std::fs::write(&b, other()).unwrap();
    // Looked at, checked, and found not the one that went: its files don't match (ADR 0014 step 4).
    judged(&engine, id).await;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let elsewhere = dir.join("elsewhere/pack");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("a.bin"), other()).unwrap();
    if then == MovedThen::Copied {
        super::moving::holding(&engine, true, None).await;
    }
    if then == MovedThen::CrashInIt {
        let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let hold = crashed.clone();
        engine.inspect(move |a| a.move_hold.crash_once_moved = Some(hold)).await;
        let ask = async { drop(move_using(&engine, dir, id, proto::Clash::UseExisting).await) };
        super::moving::crashes_during(ask, &crashed).await;
        engine = super::engine(dir).await;
    } else {
        move_using(&engine, dir, id, proto::Clash::UseExisting).await.unwrap();
    }
    super::moving::moved(&engine, id).await;
    assert_eq!(std::fs::read(&b).unwrap(), other(), "{then:?}: the person's file left where it was");
    judged(&engine, id).await;
    // Copied, it's checked there, but with b.bin missing there that check judges nothing: Missing files
    // as the others, till Resume's check finds the file it took as a.bin not its own (#374).
    let mut stopped = Status::MissingFiles;
    wait_for(&engine, id, stopped.clone()).await;
    let there = elsewhere.join("b.bin");
    assert!(!there.exists(), "{then:?}: the person's file didn't move");
    if then != MovedThen::Copied {
        assert_eq!(shown_had(&engine, id).await["a.bin"], None, "stopped: no number");
    }
    match then {
        MovedThen::Copied | MovedThen::CrashInIt => {}
        MovedThen::Restart | MovedThen::Crash => {
            if then == MovedThen::Crash {
                engine.kill().await
            } else {
                engine.stop().await
            }
            drop(engine);
            engine = super::engine(dir).await;
            // Nothing of b.bin's being missing is kept (ADR 0014): the start checks the file it took as
            // a.bin, which isn't its own.
            stopped = Status::FilesDontMatch;
        }
        MovedThen::MovedAgain => {
            let again = dir.join("again");
            std::fs::create_dir_all(&again).unwrap();
            // File by file (rule 7): b.bin is missing, nothing to carry; the a.bin it used, which its
            // check found the person's, is left where it is.
            engine.command(id, super::moving::move_to(&again)).await.unwrap();
            assert!(!again.join("pack/a.bin").exists() && !again.join("pack/b.bin").exists(), "nothing of the person's carried");
            assert_eq!(std::fs::read(elsewhere.join("a.bin")).unwrap(), other(), "the a.bin it used stays");
            return engine.stop().await;
        }
        MovedThen::OwnBack => {
            std::fs::rename(&own, &there).unwrap();
            until(&engine, id, |s| !matches!(s, Status::MissingFiles | Status::Checking)).await;
            let had = shown_had(&engine, id).await;
            assert_eq!((had["a.bin"], had["b.bin"], had["c.bin"]), (None, None, None), "stopped: no number");
            assert_eq!(std::fs::read(&b).unwrap(), other());
            return engine.stop().await;
        }
        MovedThen::SetOff => {
            let index = index_of(&engine, id, "b.bin").await;
            engine.command(id, TorrentCommand::SetPriority { files: vec![index], priority: Priority::Off }).await.unwrap();
            until(&engine, id, |s| !matches!(s, Status::MissingFiles | Status::Checking)).await;
            judged(&engine, id).await;
            until(&engine, id, |s| !matches!(s, Status::MissingFiles | Status::Checking)).await;
            assert_eq!(shown_had(&engine, id).await["a.bin"], None, "checked, nothing of it matched: stopped, no number");
            assert_eq!(std::fs::read(&b).unwrap(), other());
            return engine.stop().await;
        }
    }
    judged(&engine, id).await;
    wait_for(&engine, id, stopped).await;
    assert_eq!(shown_had(&engine, id).await["a.bin"], None, "{then:?}");
    assert_eq!(std::fs::read(&b).unwrap(), other(), "{then:?}");
    // Resume downloads only what's gone: the file it took as a.bin is the person's, nothing of which
    // matched (#374). Its files don't match, and neither of the person's is written.
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(&b).unwrap(), other(), "{then:?}: as it was put there");
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_uses_a_file_there_is_still_missing_another() {
    let thens = [
        MovedThen::Copied,
        MovedThen::Restart,
        MovedThen::Crash,
        MovedThen::CrashInIt,
        MovedThen::MovedAgain,
        MovedThen::OwnBack,
        MovedThen::SetOff,
    ];
    side_by_side(WIDTH, thens, moved_missing).await;
}

/// #404, rule 7: a Move while `b.bin` is missing goes file by file. The person's file at `a.bin`'s
/// new path is the clash dialog's: unanswered, nothing moves. With nothing there, `a.bin` is carried
/// and `b.bin` stays missing at the new place.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_while_a_file_is_missing_carries_the_rest() {
    let dir = temp();
    let dir = dir.path();
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    std::fs::rename(file(dir, "b.bin"), dir.join("own")).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    let elsewhere = dir.join("elsewhere/pack");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("a.bin"), other()).unwrap();
    let to = AbsolutePath::new(dir.join("elsewhere")).unwrap();
    let refused = refusal(engine.command(id, TorrentCommand::Move { to: to.clone(), clash: None, name: None }).await).1;
    assert!(matches!(refused, TorrentRefusal::Clash { .. }), "{refused:?}");
    assert_eq!(find(&engine, id).await.status, Status::MissingFiles);
    assert_eq!(std::fs::read(elsewhere.join("a.bin")).unwrap(), other(), "the file at the new path as it was");
    assert!(file(dir, "a.bin").exists(), "a.bin where it was");
    std::fs::remove_file(elsewhere.join("a.bin")).unwrap();
    engine.command(id, TorrentCommand::Move { to, clash: None, name: None }).await.unwrap();
    assert!(elsewhere.join("a.bin").exists() && !file(dir, "a.bin").exists(), "a.bin carried");
    assert!(!elsewhere.join("b.bin").exists(), "b.bin missing there");
    wait_for(&engine, id, Status::MissingFiles).await;
    engine.stop().await;
}

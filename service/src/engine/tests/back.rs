//! Rule 10 for a destination that comes back (ADR 0015): its torrents are judged as a start judges
//! them. One with no file that differs from its note resumes from the pieces librqbit saved, which were
//! kept aside as the destination went; one with a file that differs is checked in full.
//!
//! Full checks wait at a gate held throughout (`Guard::holding_full_checks`), while librqbit's sampling
//! of the pieces it saved never does: a torrent checked once its destination is back is Checking until
//! the test opens the gate, and one that resumes never is.

use super::*;

/// The folders in the data dir's `undo/`: the stashes kept, a torrent's pieces among them.
fn stashes(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("data/undo")).map_or(0, |entries| entries.flatten().count())
}

/// An engine with its full checks held, and a seeding torrent and a downloading one beside it, each in
/// its own destination: (engine, downloading, seeding).
async fn held(dir: &Path, gate: &Arc<super::super::files::Gate>) -> (Engine, u64, u64) {
    let engine = start::engine_at(dir, gate, start::Ticks::Usual).await;
    let (downloading, seeding) = start::two(&engine, dir).await;
    gate.hold(true);
    (engine, downloading, seeding)
}

async fn away(engine: &Engine, id: u64, destination: &Path) {
    take_away(destination);
    until(engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
}

/// Nothing changed while it was away: each torrent resumes at its status, with no check, from the pieces
/// kept aside (one seeding, one downloading); the stash is gone once it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_destination_back_with_every_file_as_noted_resumes_without_a_check() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, downloading, seeding) = held(dir, &gate).await;
    for (id, folder) in [(downloading, "one"), (seeding, "two")] {
        away(&engine, id, &dir.join(folder)).await;
    }
    assert_eq!(stashes(dir), 2, "each torrent's pieces are kept aside while it's away");
    for folder in ["one", "two"] {
        bring_back(&dir.join(folder));
    }
    for (id, status) in [(downloading, Status::Downloading), (seeding, Status::Seeding)] {
        wait_for(&engine, id, status.clone()).await;
        settled(&engine).await;
        assert_eq!(find(&engine, id).await.status, status, "torrent {id}: resumed, no check");
    }
    let had: Vec<Option<u64>> = files_on(&engine, downloading).await.iter().map(|f| f.1).collect();
    assert_eq!(had, [Some(FULL), Some(FULL), Some(0)], "the pieces it saved");
    settled(&engine).await;
    assert_eq!(stashes(dir), 0, "the pieces kept aside go once it's back");
    engine.stop().await;
}

/// A file written in place while it was away has only its pieces checked again as that torrent is back
/// (rule 10), not every piece (held here: a check in full would show Checking); the other resumes.
#[tokio::test(flavor = "multi_thread")]
async fn a_destination_back_with_a_file_written_while_away_checks_only_that_files_pieces() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, downloading, seeding) = held(dir, &gate).await;
    for (id, folder) in [(downloading, "one"), (seeding, "two")] {
        away(&engine, id, &dir.join(folder)).await;
    }
    bring_back(&dir.join("one"));
    bring_back(&dir.join("two"));
    start::written(&dir.join("one/pack/a.bin"));
    // The size check that finds it back (written as it comes back, before its pieces are read again).
    until_actor(&engine, "a.bin's pieces checked again", move |a| a.torrents.get(&downloading).is_some_and(|t| t.rechecked == 1)).await;
    wait_for(&engine, seeding, Status::Seeding).await;
    settled(&engine).await;
    assert_eq!(find(&engine, downloading).await.status, Status::Downloading, "resumed with what still hashes, no check in full");
    assert_eq!(find(&engine, seeding).await.status, Status::Seeding, "untouched: resumed, no check");
    gate.hold(false);
    sampled(&engine, downloading).await;
    assert_eq!(find(&engine, downloading).await.status, Status::Downloading);
    engine.stop().await;
}

/// Removed while its destination is away, a torrent leaves no pieces kept aside, only what its Undo keeps.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_removed_while_away_leaves_no_pieces_kept_aside() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, downloading, seeding) = held(dir, &gate).await;
    away(&engine, seeding, &dir.join("two")).await;
    assert_eq!(stashes(dir), 1);
    engine.command(seeding, TorrentCommand::Remove).await.unwrap();
    settled(&engine).await;
    assert_eq!(stashes(dir), 1, "the Remove's own, for Undo: not the pieces kept while it was away");
    assert_eq!(find(&engine, downloading).await.status, Status::Downloading);
    engine.stop().await;
}

/// The pieces kept aside are not kept across a start: the next one finds none, and the torrent is
/// checked once it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_clears_the_pieces_kept_aside() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, _, seeding) = held(dir, &gate).await;
    away(&engine, seeding, &dir.join("two")).await;
    assert_eq!(stashes(dir), 1);
    engine.kill().await;
    let engine = start::engine_at(dir, &gate, start::Ticks::Usual).await;
    until(&engine, seeding, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    assert_eq!(stashes(dir), 0);
    engine.stop().await;
}

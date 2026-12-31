//! Rule 2 (#974): at Files don't match, Resume compares each listed or missing file with the stamp from
//! its last read. One changed since and now the torrent's full size: Resume checks, and the Check
//! decides. Otherwise it asks Replace, and nothing happens by itself.

use super::checks::{as_it_is, bytes, pack};
use super::deny::{refusal_of, trashed};
use super::*;

const PIECE: usize = 16384;

/// `data` put at `to` as another file, as a copy by temp name and rename does.
fn put(dir: &Path, to: &Path, data: &[u8]) {
    let new = dir.join("new.bin");
    std::fs::write(&new, data).unwrap();
    std::fs::rename(&new, to).unwrap();
}

async fn asks(engine: &Engine, id: u64, case: &str) {
    let refused = engine.command(id, TorrentCommand::Resume).await.expect_err(case);
    assert!(matches!(refusal_of(refused), TorrentRefusal::AsksFirst { .. }), "{case}");
    assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "{case}");
}

/// Changed since read and full size: Resume checks. The torrent's own bytes put back seed; the
/// person's end at Files don't match again, untouched, and the next Resume asks, as that Check read
/// them. Unchanged, or short, or long, it asks at once.
#[tokio::test(flavor = "multi_thread")]
async fn resume_checks_a_full_size_file_changed_since_read() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let at = file(dir.path(), "a.bin");
    std::fs::write(&at, bytes(3 * PIECE, 0x5a)).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    asks(&engine, id, "unchanged").await;
    for (len, case) in [(PIECE, "changed but short"), (4 * PIECE, "changed but long")] {
        put(dir.path(), &at, &bytes(len, 0x11));
        asks(&engine, id, case).await;
    }

    put(dir.path(), &at, &bytes(3 * PIECE, 0x33));
    let was = as_it_is(&at);
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "nothing by itself");
    engine.command(id, TorrentCommand::Resume).await.expect("changed: checked");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    asks(&engine, id, "that Check read it").await;
    assert_eq!(as_it_is(&at), was, "nothing written into it");

    put(dir.path(), &at, &a);
    engine.command(id, TorrentCommand::Resume).await.expect("the torrent's bytes back: checked");
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(std::fs::read(&at).unwrap(), a);
    assert!(trashed(dir.path()).is_empty(), "nothing replaced");
    engine.stop().await;
}

/// A missing file counts too: back at full size as another file than the one last read, Resume checks,
/// though the listed one is unchanged. Still gone, it asks.
#[tokio::test(flavor = "multi_thread")]
async fn resume_checks_a_missing_file_put_back() {
    let dir = temp();
    let (_seeder, source, _, b) = pack(dir.path()).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    put(dir.path(), &file(dir.path(), "a.bin"), &bytes(3 * PIECE, 0x5a));
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    std::fs::remove_file(file(dir.path(), "b.bin")).unwrap();
    asks(&engine, id, "one still gone").await;
    put(dir.path(), &file(dir.path(), "b.bin"), &b);
    engine.command(id, TorrentCommand::Resume).await.expect("back: checked");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    asks(&engine, id, "that Check read both").await;
    engine.stop().await;
}

/// An Off file doesn't count: it's neither listed nor missing.
#[tokio::test(flavor = "multi_thread")]
async fn resume_ignores_a_changed_file_set_off() {
    let dir = temp();
    let (_seeder, source, _, _) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    for name in ["a.bin", "b.bin"] {
        std::fs::write(file(dir.path(), name), bytes(3 * PIECE, 0x5a)).unwrap();
    }
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let b = find_index(&engine, id, "b.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![b], priority: Priority::Off }).await.unwrap();
    put(dir.path(), &file(dir.path(), "b.bin"), &bytes(3 * PIECE, 0x33));
    asks(&engine, id, "only the Off file changed").await;
    engine.stop().await;
}

async fn find_index(engine: &Engine, id: u64, name: &str) -> usize {
    engine.details(id).await.unwrap().files.iter().find(|f| f.path.ends_with(name)).unwrap().index
}

/// A file not read since the service started has nothing to compare with: Resume asks.
#[tokio::test(flavor = "multi_thread")]
async fn resume_asks_about_a_file_never_read() {
    let dir = temp();
    let (_seeder, source, a, _) = pack(dir.path()).await;
    let first = engine(dir.path()).await;
    let id = add(&first, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&first, id, Status::Seeding).await;
    first.stop().await;
    let at = file(dir.path(), "a.bin");
    put(dir.path(), &at, &bytes(4 * PIECE, 0x5a));
    let engine = engine(dir.path()).await;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    put(dir.path(), &at, &a);
    asks(&engine, id, "never read").await;
    engine.stop().await;
}

/// Resume at once after an edit of a file set Off, beside a file of the person's in the torrent's place
/// (#1414): letting go of the edited one adds the torrent back to a check, and Resume, taken while that runs,
/// starts nothing. The check ends at Files don't match and the next Resume asks. With a seeder to download
/// from, neither of the person's files is written into, moved or sent to the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_during_the_check_after_an_off_files_edit_writes_into_nothing() {
    use crate::platform::fs::FileExt;
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let factory = super::super::files::Factory::default().holding_full_checks(gate.clone(), dir.path().join("data/session"));
    let engine = engine_factory(dir.path(), factory).await;
    let (_seeder, source, _, _) = pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let (a, b) = (file(dir.path(), "a.bin"), file(dir.path(), "b.bin"));
    let off = find_index(&engine, id, "b.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    put(dir.path(), &a, &bytes(3 * PIECE, 0x5a));
    gate.hold(true);
    std::fs::OpenOptions::new().write(true).open(&b).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
    let were = (as_it_is(&a), as_it_is(&b));
    let started = engine.inspect(move |actor| actor.torrents[&id].started).await;

    engine.command(id, TorrentCommand::Resume).await.expect("taken: it's being checked");
    assert_eq!(find(&engine, id).await.status, Status::Checking);
    settled(&engine).await;
    assert_eq!((as_it_is(&a), as_it_is(&b)), were, "while it's checked");
    gate.hold(false);
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    asks(&engine, id, "the check read it").await;
    assert_eq!((as_it_is(&a), as_it_is(&b)), were, "once it's checked");
    assert_eq!(engine.inspect(move |actor| actor.torrents[&id].started).await, started, "never started");
    assert!(trashed(dir.path()).is_empty(), "nothing in the Trash");
    engine.stop().await;
}

//! Rule 2 (#1914): of a file with no note, a shared piece that doesn't hash counts against it, though the file beside
//! it changed since noted. A file that didn't match has none, so a Check after its neighbour is changed too lists both.

use super::checks::bytes;
use super::deny::trashed;
use super::*;

const PIECE: usize = 16384;
/// a.mkv is a piece and a half: its last half shares piece 1 with b.mkv, which has two pieces of its own after it.
const A: usize = PIECE + PIECE / 2;
const B: usize = 2 * PIECE + PIECE / 2;

/// The two, downloaded and seeding.
struct Pair {
    _seeder: std::sync::Arc<librqbit::Session>,
    engine: Engine,
    id: u64,
    a: usize,
    b: usize,
    bytes: (Vec<u8>, Vec<u8>),
}

async fn pair(dir: &Path) -> Pair {
    let (a, b) = (bytes(A, 3), bytes(B, 5));
    let (seeder, torrent) = super::cut_neighbour::peer(dir, PIECE, &a, &b).await;
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), torrent, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    let (ia, ib) = (index_of(&engine, id, "a.mkv").await, index_of(&engine, id, "b.mkv").await);
    Pair { _seeder: seeder, engine, id, a: ia, b: ib, bytes: (a, b) }
}

/// The person's a.mkv: the torrent's in its own piece, theirs in the piece it shares with b.mkv.
fn changed_a(torrents: &[u8]) -> Vec<u8> {
    let mut theirs = torrents.to_vec();
    theirs[PIECE..].fill(b'x');
    theirs
}

/// The person's b.mkv: changed in a piece of its own.
fn changed_b(torrents: &[u8]) -> Vec<u8> {
    let mut theirs = torrents.to_vec();
    theirs[PIECE..PIECE + 500].fill(b'y');
    theirs
}

/// Saves `bytes` as a new file over the one at `path`.
fn save_anew(path: &Path, bytes: &[u8]) {
    let new = path.with_extension("new");
    std::fs::write(&new, bytes).unwrap();
    std::fs::rename(new, path).unwrap();
}

async fn check(engine: &Engine, id: u64) {
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(engine, id, |s| !matches!(s, Status::Checking)).await;
    settled(engine).await;
}

/// Saves the person's a.mkv over the torrent's. Phantom checks it by itself: a second check, pressed now, would find
/// no file changed since noted, and list b.mkv too.
async fn save_changed_a(dir: &Path, pair: &Pair) {
    save_anew(&file(dir, "a.mkv"), &changed_a(&pair.bytes.0));
    wait_for(&pair.engine, pair.id, Status::FilesDontMatch).await;
    settled(&pair.engine).await;
}

/// The files listed as not matching.
async fn listed(engine: &Engine, id: u64) -> BTreeSet<usize> {
    let files = engine.details(id).await.unwrap().files;
    (0..files.len()).filter(|&i| files[i].mismatched).collect()
}

/// a.mkv changed and found, then b.mkv.
async fn both_changed(dir: &Path, b_anew: bool) -> Pair {
    let pair = pair(dir).await;
    save_changed_a(dir, &pair).await;
    assert_eq!(listed(&pair.engine, pair.id).await, BTreeSet::from([pair.a]));
    let (path, theirs) = (file(dir, "b.mkv"), changed_b(&pair.bytes.1));
    if b_anew {
        save_anew(&path, &theirs);
    } else {
        std::fs::write(path, theirs).unwrap();
    }
    pair
}

/// Replace names both: both go to the Trash as the person left them.
async fn replace_takes_both(dir: &Path, engine: &Engine, id: u64, (a, b): &(Vec<u8>, Vec<u8>)) {
    engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
    wait_for(engine, id, Status::Seeding).await;
    let mut gone = trashed(dir);
    gone.sort();
    let mut theirs = vec![changed_a(a), changed_b(b)];
    theirs.sort();
    assert!(gone == theirs, "both of the person's files, whole: {} in the Trash", gone.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_lists_a_changed_file_still_once_its_neighbour_is_changed_too() {
    let dir = temp();
    let Pair { _seeder: _kept, engine, id, a, b, bytes } = both_changed(dir.path(), false).await;
    check(&engine, id).await;
    assert_eq!(listed(&engine, id).await, BTreeSet::from([a, b]));
    replace_takes_both(dir.path(), &engine, id, &bytes).await;
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_lists_a_changed_file_still_once_its_neighbour_is_saved_anew() {
    let dir = temp();
    let Pair { _seeder: _kept, engine: first, id, a, b, bytes } = both_changed(dir.path(), true).await;
    first.stop().await;
    let engine = engine(dir.path()).await;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(listed(&engine, id).await, BTreeSet::from([a, b]));
    replace_takes_both(dir.path(), &engine, id, &bytes).await;
    engine.stop().await;
}

/// The cost, accepted (the user, 1 January 2027): the torrent's a.mkv put back by hand has no note yet, so beside a
/// b.mkv changed in the piece they share it's listed too, until a Check finds that piece right.
#[tokio::test(flavor = "multi_thread")]
async fn a_right_file_put_back_beside_a_changed_one_is_listed_until_that_one_is_right() {
    let dir = temp();
    let pair = pair(dir.path()).await;
    save_changed_a(dir.path(), &pair).await;
    let Pair { _seeder: _kept, engine, id, a, b, bytes: (torrents_a, torrents_b) } = pair;
    let mut theirs = torrents_b.clone();
    theirs[..500].fill(b'y');
    std::fs::write(file(dir.path(), "b.mkv"), theirs).unwrap();
    save_anew(&file(dir.path(), "a.mkv"), &torrents_a);
    check(&engine, id).await;
    assert_eq!(listed(&engine, id).await, BTreeSet::from([a, b]));
    std::fs::write(file(dir.path(), "b.mkv"), torrents_b).unwrap();
    check(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(listed(&engine, id).await, BTreeSet::new());
    assert!(trashed(dir.path()).is_empty());
    engine.stop().await;
}

/// ⌘Z of a Remove or a Delete, the person's a.mkv saved over the torrent's: the piece it shares with b.mkv fails for a.mkv
/// alone, whenever it was saved and whether or not Phantom saw it (rule 2, #912), so Replace leaves b.mkv, which nobody
/// touched, where it is. a.mkv set Off stops nothing (rule 6).
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_charges_a_shared_piece_to_the_file_saved_anew_not_to_its_neighbour() {
    let went = [TorrentCommand::Remove, TorrentCommand::Delete];
    let cases =
        went.into_iter().flat_map(|went| [(true, true), (true, false), (false, false)].map(|(off, before)| (went.clone(), off, before)));
    side_by_side(6, cases, |(went, off, before)| async move {
        let says = format!("{went:?}, a.mkv set Off: {off}, saved before it: {before}");
        let dir = temp();
        let Pair { _seeder: _kept, engine, id, a, bytes, .. } = pair(dir.path()).await;
        let (path_a, path_b) = (file(dir.path(), "a.mkv"), file(dir.path(), "b.mkv"));
        if off {
            engine.command(id, TorrentCommand::SetPriority { files: vec![a], priority: Priority::Off }).await.unwrap();
            settled(&engine).await;
        }
        let theirs = changed_a(&bytes.0);
        let reads = engine.inspect(|a| a.hooks.off_reads.clone()).await;
        if before {
            reads.hold(true);
            save_anew(&path_a, &theirs);
        }
        let gone = engine.sent(id, went).await;
        reads.hold(false);
        gone.await.unwrap();
        if !before {
            std::fs::create_dir_all(path_a.parent().unwrap()).unwrap();
            save_anew(&path_a, &theirs);
        }
        engine.undo().await.unwrap();
        let stops = if off { Status::Seeding } else { Status::FilesDontMatch };
        wait_for(&engine, id, stops).await;
        settled(&engine).await;
        let changed = if off { BTreeSet::new() } else { BTreeSet::from([a]) };
        assert_eq!(listed(&engine, id).await, changed, "{says}");
        assert!(std::fs::read(&path_a).unwrap() == theirs, "{says}: the person's a.mkv");
        if !off {
            engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
            wait_for(&engine, id, Status::Seeding).await;
            assert!(!trashed(dir.path()).contains(&bytes.1), "{says}: b.mkv, which nobody touched, is in the Trash");
        }
        assert!(std::fs::read(path_b).unwrap() == bytes.1, "{says}: b.mkv");
        engine.stop().await;
    })
    .await;
}

//! Rule 6's stub: a file set Off that isn't the torrent's (changed since noted, gone, or never there)
//! has its torrent's file in Phantom's folder (`.phantom`), where its part of a piece it shares with a
//! file the torrent gets is downloaded. The person's file is never touched, and the torrent doesn't
//! stop for it. Against a real engine and a local seeder.

use super::checks::bytes;
use super::deny::trashed;
use super::*;

const PIECE: usize = 16384;
/// README.txt's part of the piece it shares with chapter1.txt (41 KiB in, the piece ends at 48 KiB):
/// its last 2 KiB are a piece of its own.
const SLIVER: usize = 7 * 1024;

/// A pack of README.txt (9 KiB) and chapter1.txt (41 KiB), in 16 KiB pieces: README.txt shares piece 0
/// with chapter1.txt. Both are at their paths and seeding, README.txt set Off.
struct Pack {
    _seeder: std::sync::Arc<librqbit::Session>,
    engine: Engine,
    id: u64,
    readme: usize,
    chapter: usize,
    bytes: (Vec<u8>, Vec<u8>),
    hash: String,
}

/// The person's edit of README.txt: every byte of it.
fn edit() -> Vec<u8> {
    b"my notes ".repeat(1024)[..9 * 1024].to_vec()
}

async fn pack(dir: &Path) -> Pack {
    pack_on(engine(dir).await, dir).await
}

/// [`pack`], on `engine`.
async fn pack_on(engine: Engine, dir: &Path) -> Pack {
    let seeded = dir.join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let (readme, chapter) = (bytes(9 * 1024, 7), bytes(41 * 1024, 9));
    std::fs::write(seeded.join("README.txt"), &readme).unwrap();
    std::fs::write(seeded.join("chapter1.txt"), &chapter).unwrap();
    let (seeder, torrent, _, _) = super::seed(dir, &seeded, PIECE as u32).await;
    // Downloaded from the seeder, so it has a peer to get a piece from again.
    let downloads = dir.join("downloads");
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (ir, ic) = (index_of(&engine, id, "README.txt").await, index_of(&engine, id, "chapter1.txt").await);
    engine.command(id, TorrentCommand::SetPriority { files: vec![ir], priority: Priority::Off }).await.unwrap();
    settled(&engine).await;
    let hash = find(&engine, id).await.info_hash;
    Pack { _seeder: seeder, engine, id, readme: ir, chapter: ic, bytes: (readme, chapter), hash }
}

/// The torrent's stubbed files, by index.
async fn stubs(engine: &Engine, id: u64) -> BTreeSet<usize> {
    engine.inspect(move |a| a.torrents[&id].record.stubs.clone()).await
}

/// Waits up to 10 seconds for `stub` to hold `sliver` from its start: downloaded from the seeder.
async fn until_sliver(stub: &Path, sliver: &[u8]) {
    for _ in 0..1000 {
        if std::fs::read(stub).is_ok_and(|b| b.len() >= sliver.len() && b[..sliver.len()] == *sliver) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{stub:?} never held the sliver: {:?}", std::fs::read(stub).map(|b| b.len()));
}

/// Waits up to 10 seconds for torrent `id` to have stubbed its file `index`, and settled.
async fn reads_clock(engine: &Engine) -> std::sync::Arc<std::sync::Mutex<Option<std::time::SystemTime>>> {
    engine.inspect(|a| a.hooks.off_read_clock.clone()).await
}

async fn until_stubbed(engine: &Engine, id: u64, index: usize) {
    for _ in 0..1000 {
        if stubs(engine, id).await.contains(&index) {
            settled(engine).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("file {index} never stubbed");
}

/// Scenario 1 (#912): README.txt set Off and edited beside chapter1.txt. Its torrent's file becomes a
/// stub, and the piece they share is downloaded again, README.txt's part into the stub. The torrent
/// seeds; nothing is listed as not matching, README.txt shows Off with no error, and the person's edit
/// stays as it is, after a Check too. Nothing goes to the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_file_edited_beside_a_wanted_one_gets_a_stub_and_the_torrent_seeds() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, chapter, bytes: (torrents, _), .. } = pack(dir.path()).await;
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    until_stubbed(&engine, id, readme).await;
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| !matches!(s, Status::Checking)).await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding, "Chapter 1 isn't charged with README.txt's edit");
    let files = engine.details(id).await.unwrap().files;
    assert!(!files.iter().any(|f| f.mismatched || f.missing), "{files:?}");
    assert_eq!(files[readme].priority, Priority::Off);
    assert!(!files[readme].on_disk, "its stub is Phantom's: not offered to the Trash");
    assert_eq!(files[chapter].progress_bytes, Some(41 * 1024));
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "the person's file stays");
    assert!(trashed(dir.path()).is_empty());
    engine.stop().await;
}

/// #912 with README.txt Normal: a piece shared by a file that changed since noted counts against that
/// file alone. The Check lists README.txt, not chapter1.txt, and Replace trashes README.txt only.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_piece_counts_against_the_file_that_changed_since_noted() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, chapter, bytes: (_, chapters), .. } = pack(dir.path()).await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![readme], priority: Priority::Normal }).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let files = engine.details(id).await.unwrap().files;
    assert!(files[readme].mismatched && !files[chapter].mismatched, "{files:?}");
    engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(trashed(dir.path()), [edit()], "the person's README.txt, and nothing else");
    assert_eq!(std::fs::read(file(dir.path(), "chapter1.txt")).unwrap(), chapters, "never touched");
    assert!(stubs(&engine, id).await.is_empty());
    engine.stop().await;
}

/// Scenario 2: README.txt set Off and moved to the Trash. The shared piece is let go of and got again,
/// README.txt's part into its stub: nothing is made at README.txt's path. ⌘Z puts it back there and
/// drops the stub, and Phantom's folder with it.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_file_in_the_trash_gets_a_stub_and_its_undo_drops_it() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, bytes: (torrents, _), .. } = pack(dir.path()).await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![readme] }).await.unwrap();
    until_stubbed(&engine, id, readme).await;
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert!(!file(dir.path(), "README.txt").exists(), "nothing made at its path");
    engine.undo().await.unwrap();
    settled(&engine).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), torrents, "back at its path");
    assert!(stubs(&engine, id).await.is_empty(), "its stub dropped");
    assert!(!dir.path().join("downloads/.phantom").exists(), "Phantom's folder, empty, gone");
    engine.stop().await;
}

/// An Off file never on disk: added stopped with README.txt not there, set Off, then resumed. Its part
/// of the shared piece goes into its stub, never to its path.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_file_never_on_disk_gets_its_sliver_in_a_stub() {
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let readme = bytes(9 * 1024, 7);
    std::fs::write(seeded.join("README.txt"), &readme).unwrap();
    std::fs::write(seeded.join("chapter1.txt"), bytes(41 * 1024, 9)).unwrap();
    let (_seeder, torrent, _, _) = super::seed(dir.path(), &seeded, PIECE as u32).await;
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let ir = index_of(&engine, id, "README.txt").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![ir], priority: Priority::Off }).await.unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    until_stubbed(&engine, id, ir).await;
    until_sliver(&stub_of(&engine, id, ir).await, &readme[..SLIVER]).await;
    assert!(!file(dir.path(), "README.txt").exists(), "an Off file never appears at its path");
    engine.stop().await;
}

/// An Off file of three pieces edited in one wholly its own: it's read piece by piece, and only that
/// piece goes. The others still hash, so they're kept, copied into its stub (the one edited a hole
/// there), and it still shows them; the piece it shares with its neighbour is one of them, so the
/// neighbour is never short.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_file_edited_in_one_piece_keeps_the_others() {
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    // 40 KiB each: whichever comes first, a.bin has two pieces of its own and shares one with b.bin.
    let (a, b) = (bytes(40 * 1024, 3), bytes(40 * 1024, 5));
    std::fs::write(seeded.join("a.bin"), &a).unwrap();
    std::fs::write(seeded.join("b.bin"), &b).unwrap();
    let (_seeder, torrent, _, _) = super::seed(dir.path(), &seeded, PIECE as u32).await;
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let ia = index_of(&engine, id, "a.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![ia], priority: Priority::Off }).await.unwrap();
    settled(&engine).await;
    // librqbit orders the files its own way: a.bin's piece wholly its own, at its start or its end.
    let own = if ia == 0 { 0..PIECE } else { a.len() - PIECE..a.len() };
    let mut edited = a.clone();
    edited[own.start + 100..own.start + 200].fill(0xee);
    std::fs::write(file(dir.path(), "a.bin"), &edited).unwrap();
    until_stubbed(&engine, id, ia).await;
    let mut counted = Vec::new();
    for _ in 0..1000 {
        counted = engine.inspect(move |a| a.torrents[&id].lib.torrent().map(|h| h.stats().file_progress).unwrap_or_default()).await;
        if counted.get(ia) == Some(&(24 * 1024)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(counted[ia], 24 * 1024, "the piece edited gone, the other two kept: {counted:?}");
    let stub = std::fs::read(stub_of(&engine, id, ia).await).unwrap();
    let kept = |range: std::ops::Range<usize>| stub.get(range.clone()) == a.get(range);
    assert!(if ia == 0 { kept(PIECE..a.len()) } else { kept(0..a.len() - PIECE) }, "the pieces kept, copied");
    assert!(stub.get(own.clone()).is_none_or(|hole| hole.iter().all(|b| *b == 0)), "the piece edited, a hole");
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), edited, "the person's file stays");
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    engine.stop().await;
}

/// The stub is the torrent's file: a Move carries it to the new place (the person's README.txt stays
/// where it is), unplugging and plugging back resumes with it, setting README.txt Normal again drops it
/// (nothing at its path there, so README.txt is downloaded), and a Remove deletes it with Phantom's
/// folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_stub_moves_comes_back_and_goes_with_its_torrent() {
    let dir = temp_taken_out();
    let Pack { _seeder: _kept, engine, id, readme, chapter, bytes: (torrents, _), hash, .. } = pack(dir.path()).await;
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    until_stubbed(&engine, id, readme).await;
    let named = stub_of(&engine, id, readme).await;
    assert_eq!(named, dir.path().join("downloads/.phantom").join(&hash).join("stubs").join(readme.to_string()));
    until_sliver(&named, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    // Move.
    let elsewhere = elsewhere(dir.path());
    engine.command(id, super::moving::move_to(&elsewhere)).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    let moved = stub_of(&engine, id, readme).await;
    assert_eq!(moved, elsewhere.join(".phantom").join(&hash).join("stubs").join(readme.to_string()), "carried");
    assert_eq!(std::fs::read(&moved).unwrap()[..SLIVER], torrents[..SLIVER], "carried");
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "the person's stays at the old place");
    assert!(!elsewhere.join("pack/README.txt").exists());
    // Unplugged and back.
    take_away(&elsewhere);
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    bring_back(&elsewhere);
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(stubs(&engine, id).await, BTreeSet::from([readme]), "still stubbed");
    assert!(moved.exists());
    // Normal again: the stub goes, and README.txt is got at its path.
    engine.command(id, TorrentCommand::SetPriority { files: vec![readme], priority: Priority::Normal }).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(stubs(&engine, id).await.is_empty() && !moved.exists(), "its stub dropped");
    assert_eq!(std::fs::read(elsewhere.join("pack/README.txt")).unwrap(), torrents, "downloaded at its path");
    assert_eq!(engine.details(id).await.unwrap().files[chapter].progress_bytes, Some(41 * 1024));
    // Off and gone again, then Remove.
    engine.command(id, TorrentCommand::TrashFiles { files: vec![readme] }).await.unwrap();
    until_stubbed(&engine, id, readme).await;
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    assert!(eventually(10, || !elsewhere.join(".phantom").exists()).await, "Phantom's folder goes with it");
    assert!(elsewhere.join("pack/chapter1.txt").exists(), "a Remove keeps the torrent's files");
    // ⌘Z: back stubbed, and what its stub held is got again into it.
    engine.undo().await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    assert_eq!(std::fs::read_dir(elsewhere.join(".phantom").join(&hash)).unwrap().count(), 1, "its stub alone");
    assert!(!elsewhere.join("pack/README.txt").exists(), "nothing at its path");
    engine.stop().await;
}

/// Nothing Phantom makes is ever inside the torrent's own folder (#1002): its stub is in the
/// destination's Phantom's folder, under the torrent's info hash, as it's made and after a Move, so the
/// folder holds only the names the torrent gives.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_phantom_makes_is_inside_the_torrents_own_folder() {
    fn only_the_torrents(folder: &Path, when: &str) {
        let mut names: Vec<String> =
            std::fs::read_dir(folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert!(
            names.iter().all(|n| n == "README.txt" || n == "chapter1.txt"),
            "{when}: {folder:?} holds only the torrent's files: {names:?}"
        );
    }
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, bytes: (torrents, _), hash, .. } = pack(dir.path()).await;
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    until_stubbed(&engine, id, readme).await;
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    only_the_torrents(&dir.path().join("downloads/pack"), "stubbed");
    let elsewhere = elsewhere(dir.path());
    engine.command(id, super::moving::move_to(&elsewhere)).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    let moved = stub_of(&engine, id, readme).await;
    assert!(moved.starts_with(elsewhere.join(".phantom").join(&hash)), "{moved:?}");
    until_sliver(&moved, &torrents[..SLIVER]).await;
    only_the_torrents(&elsewhere.join("pack"), "moved");
    assert!(!dir.path().join("downloads/.phantom").exists(), "the old destination's Phantom's folder went with the move");
    engine.stop().await;
}

/// Setting an edited Off file Normal again drops its stub and checks the torrent: the person's edit
/// is Files don't match, Replace offered, and chapter1.txt isn't listed.
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_off_file_set_normal_again_doesnt_match() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, chapter, bytes: (torrents, _), .. } = pack(dir.path()).await;
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    until_stubbed(&engine, id, readme).await;
    let stubbed = stub_of(&engine, id, readme).await;
    until_sliver(&stubbed, &torrents[..SLIVER]).await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![readme], priority: Priority::Normal }).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let files = engine.details(id).await.unwrap().files;
    assert!(files[readme].mismatched && !files[chapter].mismatched, "{files:?}");
    assert!(!stubbed.exists() && stubs(&engine, id).await.is_empty(), "its stub dropped");
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "the person's file stays");
    engine.stop().await;
}

/// #1407, rules 6 and 10: a stubbed file set Normal again, the Check of it cancelled, and Phantom stopped or
/// crashed meanwhile. What its stub held went with the stub, so none of it is saved as had. With nothing at its
/// path its pieces are checked again as that comes, and it's downloaded after. A file there has no note, so the
/// torrent is checked in full: the person's own is Files don't match, and the torrent's seeds.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_as_a_file_set_normal_from_its_stub_is_checked_again_trusts_none_of_its_stub() {
    let cases = [None, Some(edit()), Some(bytes(9 * 1024, 7))].into_iter().flat_map(|at| [(at.clone(), true), (at, false)]);
    side_by_side(3, cases, |(at, crash)| async move {
        let dir = temp();
        let gate = std::sync::Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let Pack { _seeder: _kept, engine: first, id, readme, bytes: (torrents, _), hash, .. } =
            pack_on(engine_gated(dir.path(), &gate).await, dir.path()).await;
        let path = file(dir.path(), "README.txt");
        std::fs::write(&path, edit()).unwrap();
        until_stubbed(&first, id, readme).await;
        until_sliver(&stub_of(&first, id, readme).await, &torrents[..SLIVER]).await;
        wait_for(&first, id, Status::Seeding).await;
        match &at {
            None => std::fs::remove_file(&path).unwrap(),
            Some(bytes) => std::fs::write(&path, bytes).unwrap(),
        }
        settled(&first).await;
        let rechecks = Opens(first.inspect(|a| a.hooks.rechecks.clone()).await);
        rechecks.0.hold(true);
        gate.hold(true);
        first.command(id, TorrentCommand::SetPriority { files: vec![readme], priority: Priority::Normal }).await.unwrap();
        wait_for(&first, id, Status::Checking).await;
        first.command(id, TorrentCommand::CancelCheck).await.unwrap();
        match at {
            None => assert!(eventually(10, || rechecks.0.waiting()).await, "README.txt was never checked again"),
            Some(_) => {
                wait_for(&first, id, Status::Checking).await;
                assert!(!rechecks.0.waiting(), "checked in full");
            }
        }
        gate.hold(false);
        let (session, its_own) = first
            .inspect(move |a| (a.session_folder(), a.torrents[&id].record.info.as_ref().unwrap().pieces_of(&BTreeSet::from([readme]))))
            .await;
        match crash {
            true => first.kill().await,
            false => first.stop().await,
        }
        drop(first);
        // A check in full may have ended first, and saved what it read at README.txt's path.
        if at.is_none() {
            let saved = std::fs::read(super::super::bitv::path(&session, &hash)).unwrap();
            let without = super::super::bitv::cleared(saved.clone(), its_own);
            assert_eq!(saved, without, "crash: {crash}: what README.txt had was its stub's");
        }
        rechecks.0.hold(false);
        let engine = engine(dir.path()).await;
        let theirs = at == Some(edit());
        let status = if theirs { Status::FilesDontMatch } else { Status::Seeding };
        wait_for(&engine, id, status).await;
        settled(&engine).await;
        assert!(std::fs::read(&path).unwrap() == if theirs { edit() } else { torrents }, "crash: {crash}: what's at README.txt's path");
        engine.stop().await;
    })
    .await;
}

/// #773 `6923947b`, rule 6: a Delete that comes while a file set Off is being read waits for the read.
/// README.txt, set Off, is replaced by hand with a copy of the torrent's own: read, it's the torrent's,
/// noted anew, so the Delete takes it, and the folder whole, to the Trash. Decided before the read, it
/// took only chapter1.txt, and README.txt stayed as the person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_while_an_off_file_is_read_waits_for_the_read() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, bytes: (readme, chapter), .. } = pack(dir.path()).await;
    let reads = engine.inspect(|a| a.hooks.off_reads.clone()).await;
    reads.hold(true);
    // Another file than the one noted, with the torrent's bytes.
    let path = file(dir.path(), "README.txt");
    let copy = path.with_extension("copy");
    std::fs::write(&copy, &readme).unwrap();
    std::fs::rename(&copy, &path).unwrap();
    let delete = engine.sent(id, TorrentCommand::Delete).await;
    // Handled: the Delete started, or waits.
    engine.inspect(|_| ()).await;
    // Its look at the files started the read, if a size check didn't first.
    for _ in 0..2000 {
        if reads.waiting() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(reads.waiting(), "README.txt was never read");
    reads.hold(false);
    delete.await.unwrap();
    assert!(!dir.path().join("downloads/pack").exists(), "README.txt and the folder went too");
    let mut went = trashed(dir.path());
    went.sort();
    let mut whole = vec![readme, chapter];
    whole.sort();
    assert_eq!(went, whole);
    engine.stop().await;
}

/// Waits up to 10 seconds for `reads` reads of files set Off to have come back to the actor.
async fn until_read(engine: &Engine, reads: usize) {
    for _ in 0..1000 {
        if engine.inspect(|a| a.hooks.off_read_came).await >= reads {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{reads} reads never came back");
}

/// Rule 6, #961 (#773 `f3d1b1c5`): a read doesn't vouch for a file set Off written within
/// `files::WRITE_LAG` before it started. README.txt's edit is under way as it's read: its time is new,
/// its bytes aren't in yet, so the read finds them the torrent's. The bytes land at once after it,
/// the time as it was (a write in the same tick). Vouched for, the file would be noted as the torrent's
/// with that time, and nothing would ever see the edit; not, it's read again, and stubbed.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_file_written_just_before_its_read_started_is_read_again() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, .. } = pack(dir.path()).await;
    let reads = engine.inspect(|a| a.hooks.off_reads.clone()).await;
    reads.hold(true);
    let path = file(dir.path(), "README.txt");
    let set_modified = |at: std::time::SystemTime| std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(at).unwrap();
    set_modified(std::time::SystemTime::now());
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    // The read started a moment after the write, whatever a loaded machine makes of the real gap.
    *reads_clock(&engine).await.lock().unwrap() = Some(modified + Duration::from_millis(10));
    for _ in 0..2000 {
        if reads.waiting() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(reads.waiting(), "README.txt was never read");
    reads.hold(false);
    until_read(&engine, 1).await;
    // The next read is on the real clock: the file is long past its lag by then.
    *reads_clock(&engine).await.lock().unwrap() = None;
    std::fs::write(&path, edit()).unwrap();
    set_modified(modified);
    until_stubbed(&engine, id, readme).await;
    assert_eq!(std::fs::read(&path).unwrap(), edit(), "the person's file stays");
    engine.stop().await;
}

/// #1121: a read of a file set Off that's still going when its torrent is removed and ⌘Z brings it back is
/// the only one of the file: a second would make the stub anew under the torrent that uses it.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_an_off_file_that_outlives_a_remove_and_its_undo_is_the_only_one() {
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let readme = bytes(41 * 1024, 7);
    std::fs::write(seeded.join("README.txt"), &readme).unwrap();
    std::fs::write(seeded.join("chapter1.txt"), bytes(41 * 1024, 9)).unwrap();
    let (_seeder, torrent, _, _) = super::seed(dir.path(), &seeded, PIECE as u32).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let index = index_of(&engine, id, "README.txt").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![index], priority: Priority::Off }).await.unwrap();
    settled(&engine).await;
    let first = engine.inspect(|a| a.hooks.off_reads.clone()).await;
    let _opens = Opens(first.clone());
    first.hold(true);
    // Its part of the piece it shares, edited: its first two pieces stay the torrent's.
    let mut edited = readme.clone();
    edited[40 * 1024..].fill(b'x');
    std::fs::write(file(dir.path(), "README.txt"), &edited).unwrap();
    assert!(eventually(20, || first.waiting()).await, "never read");
    // A second read of the file would wait here.
    let second = std::sync::Arc::new(super::super::files::Gate::default());
    second.hold(true);
    let _opens_too = Opens(second.clone());
    let gate = second.clone();
    engine.inspect(move |a| a.hooks.off_reads = gate).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    engine.undo().await.unwrap();
    // The size checks that follow the undo are what would start it.
    size_checks(&engine, 3).await;
    assert!(!second.waiting(), "a second read of the file began while the first went on");
    first.hold(false);
    until_stubbed(&engine, id, index).await;
    engine.stop().await;
}

/// #10: High and Low order what's downloaded and nothing else. Whatever the others are set to, through a
/// Check and a restart, the person's file at an Off file's path isn't written, its part of the piece it
/// shares goes into its stub, and the files librqbit gets stay the same; only setting that file itself High
/// checks it, as Normal does, and it stops, Files don't match (rules 2 and 6).
#[tokio::test(flavor = "multi_thread")]
async fn the_persons_file_at_an_off_files_path_is_untouched_whatever_the_order() {
    let dir = temp();
    let Pack { _seeder: _kept, engine, id, readme, chapter, bytes: (torrents, _), .. } = pack(dir.path()).await;
    let set = |file, priority| TorrentCommand::SetPriority { files: vec![file], priority };
    engine.command(id, set(chapter, Priority::High)).await.unwrap();
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    engine.command(id, set(chapter, Priority::Low)).await.unwrap();
    until_stubbed(&engine, id, readme).await;
    engine.command(id, set(chapter, Priority::High)).await.unwrap();
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    let added = librqbit_torrent(&engine, id).await;
    for priority in [Priority::Low, Priority::Normal, Priority::High] {
        engine.command(id, set(chapter, priority)).await.unwrap();
        settled(&engine).await;
        assert_eq!(librqbit_only_files(&engine, id).await, Some([chapter].into()), "{priority:?}");
        assert_eq!(find(&engine, id).await.status, Status::Seeding, "{priority:?}");
        assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "{priority:?}");
    }
    assert_eq!(librqbit_torrent(&engine, id).await, added, "not checked");
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| !matches!(s, Status::Checking)).await;
    engine.stop().await;
    let engine = super::engine(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "after a Check and a restart");
    engine.command(id, set(readme, Priority::High)).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "High, it doesn't match");
    assert!(trashed(dir.path()).is_empty());
    engine.stop().await;
}

/// A tracker that answers nobody till `open`, then names the peer on local `port`: its announce URL.
async fn tracker_once(open: Arc<tokio::sync::Notify>, port: u16) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let announce = format!("http://{}/announce", tracker.local_addr().unwrap());
    tokio::spawn(async move {
        let peers = [[127, 0, 0, 1].as_slice(), &port.to_be_bytes()].concat();
        let body = [b"d8:intervali60e5:peers6:".as_slice(), &peers, b"e"].concat();
        open.notified().await;
        while let Ok((mut stream, _)) = tracker.accept().await {
            let _ = stream.read(&mut [0; 2048]).await;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(&[head.as_bytes(), &body].concat()).await;
        }
    });
    announce
}

/// Rule 6: a piece README.txt shares with chapter1.txt that comes once a Move to Trash took README.txt,
/// before its pieces are let go of, makes nothing at its path: its part goes aside, then is got again
/// into its stub.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_that_comes_as_a_move_to_trash_runs_makes_nothing_at_the_files_path() {
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    let pack = dir.path().join("downloads/pack");
    for d in [&seeded, &pack] {
        std::fs::create_dir_all(d).unwrap();
    }
    let (readme, chapter) = (bytes(PIECE + 9 * 1024, 7), bytes(41 * 1024, 9));
    std::fs::write(seeded.join("README.txt"), &readme).unwrap();
    std::fs::write(seeded.join("chapter1.txt"), &chapter).unwrap();
    let (_seeder, torrent, _, port) = super::seed(dir.path(), &seeded, PIECE as u32).await;
    // On disk but for its part of the piece it shares with chapter1.txt, not downloaded yet: a folder's
    // files get no order of the test's.
    let at = |name: &[u8]| torrent.windows(name.len()).position(|w| w == name).unwrap();
    let shared = if at(b"README.txt") < at(b"chapter1.txt") { PIECE..readme.len() } else { 0..SLIVER };
    let mut half = readme.clone();
    half[shared.clone()].fill(0);
    std::fs::write(pack.join("README.txt"), &half).unwrap();
    let open = Arc::new(tokio::sync::Notify::new());
    let announce = tracker_once(open.clone(), port).await;
    let info = torrent.windows(6).position(|w| w == b"4:info").unwrap();
    let torrent = [format!("d8:announce{}:{announce}", announce.len()).as_bytes(), &torrent[info..]].concat();

    let trash = super::super::trash::Gate::default();
    let _opens = OpensTrash(trash.clone());
    let engine = super::letgo::engine_factory(dir.path(), super::super::files::Factory::default(), trash.clone()).await;
    let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), false).await.unwrap().id;
    // Its files are granted: a Move to Trash before that holds up its start.
    until_actor(&engine, "it runs", move |a| a.torrents[&id].started == 1).await;
    let index = index_of(&engine, id, "README.txt").await;
    super::super::trash::hold(&trash, true);
    let trashing = engine.sent(id, TorrentCommand::TrashFiles { files: vec![index] }).await;
    held_at_the_gate(&trash).await;
    assert!(!pack.join("README.txt").exists(), "in the Trash");
    open.notify_one();
    for _ in 0..1000 {
        if std::fs::read(pack.join("chapter1.txt")).is_ok_and(|b| b == chapter) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(std::fs::read(pack.join("chapter1.txt")).unwrap() == chapter, "got, README.txt's part of the shared piece too");
    assert!(!pack.join("README.txt").exists(), "nothing made at its path");
    super::super::trash::hold(&trash, false);
    trashing.await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    assert!(!pack.join("README.txt").exists(), "nor later");
    let stub = std::fs::read(stub_of(&engine, id, index).await).unwrap();
    assert!(stub[shared.clone()] == readme[shared], "got again, into its stub");
    assert_eq!(trashed(dir.path()), [half]);
    engine.undo().await.unwrap();
    settled(&engine).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(pack.join("README.txt")).unwrap() == readme, "back, and the rest of it got");
    engine.stop().await;
}

/// A stub an earlier build made, at its info's path in Phantom's folder, is left as it is (no migration):
/// README.txt's stub is missing where it's looked for now, so the start checks the torrent in full (rule
/// 10: a file noted and not there), and README.txt's part of the piece it shares is got again into its
/// stub where it's looked for. The person's file stays, and the torrent seeds, through a Check too.
#[tokio::test(flavor = "multi_thread")]
async fn a_stub_an_earlier_build_made_is_left_and_got_again() {
    let dir = temp();
    let Pack { _seeder: kept, engine, id, readme, chapter, bytes: (torrents, _), hash } = pack(dir.path()).await;
    std::fs::write(file(dir.path(), "README.txt"), edit()).unwrap();
    until_stubbed(&engine, id, readme).await;
    let named = stub_of(&engine, id, readme).await;
    until_sliver(&named, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
    // Where that build made it.
    let old = dir.path().join("downloads/.phantom").join(&hash).join("README.txt");
    std::fs::rename(&named, &old).unwrap();
    let held = std::fs::read(&old).unwrap();

    let engine = super::engine(dir.path()).await;
    assert_eq!(stubs(&engine, id).await, BTreeSet::from([readme]), "the record reads as it was");
    until_sliver(&named, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| !matches!(s, Status::Checking)).await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    let files = engine.details(id).await.unwrap().files;
    assert!(!files.iter().any(|f| f.mismatched || f.missing), "{files:?}");
    assert_eq!(files[chapter].progress_bytes, Some(41 * 1024));
    assert_eq!(std::fs::read(file(dir.path(), "README.txt")).unwrap(), edit(), "the person's file stays");
    assert_eq!(std::fs::read(&old).unwrap(), held, "the old stub left as it was");
    assert!(trashed(dir.path()).is_empty());
    drop(kept);
    engine.stop().await;
}

/// Two files set Off whose names a drive treats as one (`Notes.txt` and `notes.txt` on a drive that
/// ignores case, a real one: a disk image) each get a stub of their own, so each one's part of the
/// pieces it shares is its own, and the torrent seeds, through a Check too. Nothing is made at their
/// paths. Seeded from a drive that tells them apart.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn two_off_files_whose_names_the_drive_treats_as_one_get_a_stub_each() {
    let dir = temp();
    // Skipped where the runner can't mount an image (#1181).
    let (Some(sensitive), Some(insensitive)) =
        (super::SmallDisk::of(dir.path(), "64m", "Case-sensitive APFS"), super::SmallDisk::of(dir.path(), "64m", "APFS"))
    else {
        return;
    };
    let seeded = sensitive.mount.join("pack");
    std::fs::create_dir_all(&seeded).unwrap();
    // 1 KiB each beside two of 41 KiB: in whatever order the folder lists them, each Off file is
    // wholly in a piece it shares with one the torrent gets.
    let (upper, lower) = (bytes(1024, 3), bytes(1024, 5));
    std::fs::write(seeded.join("Notes.txt"), &upper).unwrap();
    std::fs::write(seeded.join("notes.txt"), &lower).unwrap();
    std::fs::write(seeded.join("a.txt"), bytes(41 * 1024, 7)).unwrap();
    std::fs::write(seeded.join("z.txt"), bytes(41 * 1024, 9)).unwrap();
    assert_eq!(std::fs::read_dir(&seeded).unwrap().count(), 4, "the seed's drive tells the two apart");
    let (_seeder, torrent, _, _) = super::seed(dir.path(), &seeded, PIECE as u32).await;
    let downloads = insensitive.mount.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    // By the names the torrent gives them: the drive holds one of them under another (#1176).
    let infos = engine.inspect(move |a| a.torrents[&id].record.info.as_ref().unwrap().files.clone()).await;
    let at = |name: &str| infos.iter().position(|f| f.path() == Path::new(name)).unwrap_or_else(|| panic!("no {name} in {infos:?}"));
    let (iu, il) = (at("Notes.txt"), at("notes.txt"));
    engine.command(id, TorrentCommand::SetPriority { files: vec![iu, il], priority: Priority::Off }).await.unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    until_stubbed(&engine, id, iu).await;
    until_stubbed(&engine, id, il).await;
    let (su, sl) = (stub_of(&engine, id, iu).await, stub_of(&engine, id, il).await);
    until_sliver(&su, &upper).await;
    until_sliver(&sl, &lower).await;
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| !matches!(s, Status::Checking)).await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding, "every piece it gets hashes");
    let files = engine.details(id).await.unwrap().files;
    assert!(!files.iter().any(|f| f.mismatched || f.missing), "{files:?}");
    assert_eq!((std::fs::read(&su).unwrap(), std::fs::read(&sl).unwrap()), (upper, lower), "each its own");
    let own = engine.inspect(move |a| a.torrents[&id].record.own_paths()).await;
    assert!(!own[iu].exists() && !own[il].exists(), "nothing at their paths: {own:?}");
    engine.stop().await;
}

/// Phantom quits just after a stub got its part of a shared piece, before the next size check. Nobody
/// touched a file, so the next start has nothing to check.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_just_after_a_stub_is_made_leaves_no_check() {
    let dir = temp();
    let trash = || super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default());
    let every = Duration::from_secs(4);
    let engine = engine_with_trash(dir.path(), every, trash()).await;
    let Pack { _seeder: _kept, engine, id, readme, bytes: (torrents, _), .. } = pack_on(engine, dir.path()).await;
    // No look notes the stub before the quit.
    engine.inspect(|a| a.hooks.keeping_held = true).await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![readme] }).await.unwrap();
    let checks = engine.inspect(|a| a.size_checks).await;
    until_actor(&engine, "stubbed", move |a| a.torrents[&id].record.stubs.contains(&readme)).await;
    until_sliver(&stub_of(&engine, id, readme).await, &torrents[..SLIVER]).await;
    until(&engine, id, |s| *s == Status::Seeding).await;
    let before = engine.inspect(move |a| (a.size_checks, a.torrents[&id].record.notes.get(&readme).copied())).await;
    engine.stop().await;
    drop(engine);
    let data = dir.path().join("data");
    let records = super::super::store::Store::load(&data, &data.join("session")).unwrap().records;
    let note = records.iter().find(|r| r.id == id).unwrap().notes.get(&readme).copied();
    let status = started_as(dir.path(), id).await;
    assert_eq!(status, Status::Seeding, "size checks {checks}, then {before:?}; its stub's note at the quit: {note:?}");
}

/// A stub gets its bytes only after a look noted it, empty but for its first byte: they're noted too, so the next start
/// has nothing to check (rule 10). Its note stayed as that look left it, for good (#1643).
#[tokio::test(flavor = "multi_thread")]
async fn a_stub_written_into_after_it_was_noted_leaves_no_check() {
    use super::super::files::{At, Factory, Gate};
    let dir = temp();
    let gate = Arc::new(Gate::default());
    let _opens = Opens(gate.clone());
    // The write into the stub waits, once it's made.
    let stub: Arc<std::sync::OnceLock<PathBuf>> = Arc::default();
    let (made, held) = (stub.clone(), gate.clone());
    let factory = Factory::default().with_hook(Arc::new(move |at| {
        if at == At::Writing && made.get().is_some_and(|stub| stub.exists()) {
            held.wait();
        }
    }));
    let engine = engine_factory(dir.path(), factory).await;
    let Pack { _seeder: _kept, engine, id, readme, bytes: (torrents, _), hash, .. } = pack_on(engine, dir.path()).await;
    let at = dir.path().join("downloads/.phantom").join(&hash).join("stubs").join(readme.to_string());
    stub.set(at.clone()).unwrap();
    gate.hold(true);
    engine.command(id, TorrentCommand::TrashFiles { files: vec![readme] }).await.unwrap();
    assert!(eventually(10, || gate.waiting()).await, "its write waits");
    assert_eq!(at, stub_of(&engine, id, readme).await);
    let noted = move |a: &super::super::actor::Actor| {
        a.torrents[&id].record.notes.get(&readme).and_then(|n| n.kept).is_some_and(|k| k.modified.is_some())
    };
    until_actor(&engine, "noted before its bytes", noted).await;
    gate.hold(false);
    until_sliver(&at, &torrents[..SLIVER]).await;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    engine.stop().await;
    drop(engine);
    assert_eq!(started_as(dir.path(), id).await, Status::Seeding);
}

/// What torrent `id` shows at the next start, a full check of it held.
async fn started_as(dir: &Path, id: u64) -> Status {
    let gate = Arc::new(super::super::files::Gate::default());
    let _full = Opens(gate.clone());
    gate.hold(true);
    let factory = super::super::files::Factory::default().holding_full_checks(gate.clone(), dir.join("data/session"));
    let engine = engine_factory(dir, factory).await;
    until(&engine, id, |s| matches!(s, Status::Seeding | Status::Checking)).await;
    polls(&engine, 3).await;
    let status = find(&engine, id).await.status;
    gate.hold(false);
    engine.stop().await;
    status
}

/// #1944, rule 6: README.txt, set Off, is cut short, and its torrent is added back before rule 6's read of it is
/// in. It's read as it's added, not judged cut: the torrent runs on, and the file is as it was left.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_file_cut_short_doesnt_stop_its_torrent_as_its_added_back() {
    let dir = temp_taken_out();
    let Pack { _seeder: _kept, engine, id, bytes: (torrents, _), .. } = pack(dir.path()).await;
    let reads = Opens(engine.inspect(|a| a.hooks.off_reads.clone()).await);
    reads.0.hold(true);
    let path = file(dir.path(), "README.txt");
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(1).unwrap();
    assert!(eventually(20, || reads.0.waiting()).await, "never read");
    // Its destination goes and comes back: it's added back.
    let downloads = dir.path().join("downloads");
    take_away(&downloads);
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    bring_back(&downloads);
    until_actor(&engine, "it runs again", move |a| a.torrents[&id].lib.torrent().is_some_and(|handle| handle.live().is_some())).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(std::fs::read(&path).unwrap(), torrents[..1], "as it was left");
    // The read comes in: what's left is still the torrent's, so it stays where it is.
    reads.0.hold(false);
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    assert_eq!(std::fs::read(&path).unwrap(), torrents[..1]);
    engine.stop().await;
}

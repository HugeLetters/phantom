//! A file whose bytes changed in place while the torrent was out: the same file at its path, the same
//! size, its second piece rewritten, which librqbit's sampling of the pieces it saved (its first had
//! piece of each file, and a few at random) may not read. Its modified time isn't the one its note
//! keeps: the start checks it in full (rule 10). The file is still the one noted, but it holds other
//! bytes now (ADR 0015, rule 2): Files don't match, and nothing is written into it.

use super::*;

const PIECE: usize = 16384;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_changed_in_place_while_out_is_checked_in_full_at_the_start_and_stops_at_files_dont_match() {
    use crate::platform::fs::FileExt;
    let dir = temp();
    let dir = dir.path();
    let pack = dir.join("seed/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let bytes = |len: usize, by: u32| (0..len as u32).map(|n| (n.wrapping_mul(by) >> 13) as u8 | 1).collect::<Vec<u8>>();
    let (a, b) = (bytes(2 * PIECE, 2_654_435_761), bytes(2 * PIECE, 2_246_822_519));
    std::fs::write(pack.join("a.bin"), &a).unwrap();
    std::fs::write(pack.join("b.bin"), &b).unwrap();
    let (_seeder, torrent, hash, _) = seed(dir, &pack, PIECE as u32).await;
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let path = downloads.join("pack/b.bin");

    let engine = engine(dir).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let file = index_of(&engine, id, "b.bin").await;
    engine.stop().await;
    let saved = super::super::bitv::path(&super::super::session_folder(&dir.join("data")), &hash);
    // Held open, so that a new one isn't given its inode, as ext4 does.
    let saved_was = super::super::bitv::Saved::at(&saved).unwrap();
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();

    let engine = super::engine(dir).await;
    sampled(&engine, id).await;
    settled(&engine).await;
    assert!(!saved_was.is_at(&saved), "the pieces it saved trusted: no check in full");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let noted = engine.inspect(move |a| a.torrents[&id].record.notes.contains_key(&file)).await;
    assert!(!noted, "no longer noted as the torrent's");
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..2 * PIECE], [0xee; PIECE], "its bytes as the person's edit left them");
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), a);
    engine.stop().await;
}

/// How a person edits a file in a text editor.
#[derive(Debug, Clone, Copy)]
enum Edit {
    /// Writes the whole file anew beside it and renames it over the old one: a new file (#903).
    Replaced,
    /// Writes into the file there.
    InPlace,
}

/// The edit `edit` of the file at `path`: `bytes` instead of its own.
fn edit(path: &Path, edit: Edit, bytes: &[u8]) {
    match edit {
        Edit::Replaced => {
            let new = path.with_extension("saving");
            std::fs::write(&new, bytes).unwrap();
            std::fs::rename(&new, path).unwrap();
        }
        Edit::InPlace => {
            use std::io::Write;
            std::fs::OpenOptions::new().write(true).truncate(true).open(path).unwrap().write_all(bytes).unwrap();
        }
    }
}

/// #903: a seeding torrent's file edited by a person while Phantom is off (a line changed, or one
/// added at its end), by a text editor that saves a new file in its place or one that writes into it.
/// Something is at its path that isn't as its note keeps it: the start checks it (rule 10), which
/// ends at Files don't match (rule 2), its bytes as the person left them. It isn't Missing files: a
/// file is there (rule 3).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_while_out_is_checked_at_the_start_and_doesnt_match_never_missing() {
    let cases = [Edit::Replaced, Edit::InPlace].into_iter().flat_map(|how| [false, true].map(|longer| (how, longer)));
    side_by_side(4, cases, |(how, longer)| async move {
        let case = format!("{how:?}, a line added {longer}");
        let temp = temp();
        let dir = temp.path();
        let engine = engine(dir).await;
        let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
        let path = file(dir, "b.bin");
        let mut theirs = std::fs::read(&path).unwrap();
        theirs[10] ^= 0xff;
        if longer {
            theirs.extend_from_slice(b"a line the person added\n");
        }
        edit(&path, how, &theirs);

        let engine = super::engine(dir).await;
        until(&engine, id, |s| matches!(s, Status::FilesDontMatch | Status::MissingFiles)).await;
        settled(&engine).await;
        assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "{case}");
        let b = index_of(&engine, id, "b.bin").await;
        let details = engine.details(id).await.unwrap();
        assert!(!details.files[b].missing && details.files[b].mismatched, "{case}: there, not its own");
        assert!(std::fs::read(&path).unwrap() == theirs, "{case}: as the person left it");
        engine.stop().await;
    })
    .await;
}

/// How a person changed a file's length or bytes while Phantom was off.
#[derive(Debug, Clone, Copy)]
enum Change {
    /// A line added at its end: longer than the torrent's file.
    Longer,
    /// Cut short within its second piece.
    Shorter,
    /// A byte put in within its second piece: what follows shifts by one.
    Middle,
}

/// #903: a seeding torrent's file changed while Phantom is off, its size no longer the torrent's or
/// shorter than what was had: Files don't match. Replace sends the person's file, whole and as they
/// left it, to the Trash, and keeps each piece of it that still matches: with no peer to download
/// from, the torrent has exactly those. A line added keeps all (it seeds, nothing downloaded); cut
/// short or edited in its second piece, the first is kept and only the second is to download.
#[tokio::test(flavor = "multi_thread")]
async fn replace_keeps_the_pieces_of_a_changed_file_that_still_match() {
    let cases = [Edit::Replaced, Edit::InPlace]
        .into_iter()
        .flat_map(|how| [Change::Longer, Change::Shorter, Change::Middle].map(|change| (how, change)));
    side_by_side(4, cases, |(how, change)| async move {
        let case = format!("{how:?}, {change:?}");
        let temp = temp();
        let dir = temp.path();
        let engine = engine(dir).await;
        let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
        let path = file(dir, "b.bin");
        let own = std::fs::read(&path).unwrap();
        let (theirs, kept) = match change {
            Change::Longer => ([own.as_slice(), b"a line the person added\n"].concat(), 2 * PIECE),
            Change::Shorter => (own[..PIECE + 10].to_vec(), PIECE),
            Change::Middle => ([&own[..PIECE + 5], b"!", &own[PIECE + 5..]].concat(), PIECE),
        };
        edit(&path, how, &theirs);

        let engine = super::engine(dir).await;
        until(&engine, id, |s| matches!(s, Status::FilesDontMatch | Status::MissingFiles)).await;
        settled(&engine).await;
        assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "{case}");
        engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap();
        assert_eq!(super::deny::trashed(dir), std::slice::from_ref(&theirs), "{case}: the person's, whole, in the Trash");
        let done = if kept == 2 * PIECE { Status::Seeding } else { Status::Downloading };
        wait_for(&engine, id, done).await;
        let b = index_of(&engine, id, "b.bin").await;
        let details = engine.details(id).await.unwrap();
        assert_eq!(details.files[b].progress_bytes, Some(kept as u64), "{case}: the pieces that still match, no more");
        assert!(std::fs::read(&path).unwrap()[..kept] == own[..kept], "{case}: copied from the person's");
        engine.stop().await;
    })
    .await;
}

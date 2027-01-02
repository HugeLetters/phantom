//! #1671: a person's file cut short beside a neighbour that doesn't match, with which it shares a piece. A check that fails
//! that piece for the neighbour's sake stops counting it, but the file still had it: cut within it, it's *Files don't
//! match* too (rule 2), and Replace names it and sends it to the Trash whole. A real peer has all of it, so what Phantom
//! takes for its own is filled again.

use crate::platform::fs::FileExt;

use super::checks::bytes;
use super::*;

/// 64 KiB: four of the blocks a check looks for zeros in.
const PIECE: usize = 65536;
/// Each file: four pieces and a half, so the two share the middle one.
const LEN: usize = PIECE * 9 / 2;
/// The person's own bytes.
const MINE: u8 = 0xee;

/// `a` as a.mkv, then `b` as b.mkv, in a pack: in that order, which librqbit's own torrents don't keep.
fn pack(announce: &str, piece_length: usize, a: &[u8], b: &[u8]) -> Vec<u8> {
    use sha1w::ISha1;
    let all = [a, b].concat();
    let hash = |piece: &[u8]| {
        let mut sha = sha1w::Sha1::new();
        sha.update(piece);
        sha.finish()
    };
    let pieces: Vec<u8> = all.chunks(piece_length).flat_map(hash).collect();
    let files = format!("d6:lengthi{}e4:pathl5:a.mkveed6:lengthi{}e4:pathl5:b.mkvee", a.len(), b.len());
    let info = format!("d5:filesl{files}e4:name4:pack12:piece lengthi{piece_length}e6:pieces{}:", pieces.len());
    [format!("d8:announce{}:{announce}4:info", announce.len()).as_bytes(), info.as_bytes(), &pieces, b"ee"].concat()
}

/// Both files in `folder`.
fn whole(folder: &Path, a: &[u8], b: &[u8]) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("a.mkv"), a).unwrap();
    std::fs::write(folder.join("b.mkv"), b).unwrap();
}

/// A peer with all of the pack of `a` and `b`.
pub(super) async fn peer(dir: &Path, piece_length: usize, a: &[u8], b: &[u8]) -> (Arc<librqbit::Session>, AddSource) {
    use librqbit::{AddTorrent, AddTorrentOptions, ListenerOptions, SessionOptions};
    let folder = dir.join("seed/pack");
    whole(&folder, a, b);
    let options = SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
        ..Default::default()
    };
    let session = librqbit::Session::new_with_opts(dir.join("seed-session"), options).await.unwrap();
    let torrent = pack(&tracker(session.listen_addr().unwrap().port()), piece_length, a, b);
    let options = AddTorrentOptions { overwrite: true, output_folder: Some(folder.to_str().unwrap().into()), ..Default::default() };
    session.add_torrent(AddTorrent::from_bytes(torrent.clone()), Some(options)).await.unwrap();
    (session, AddSource::TorrentFile(torrent))
}

/// What comes between a.mkv's cut and Replace.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    Settles,
    Nothing,
    Restart,
}

/// The files that don't match, by name.
async fn named(engine: &Engine, id: u64) -> Vec<String> {
    let files = engine.details(id).await.unwrap().files;
    files.iter().filter(|f| f.mismatched).map(|f| f.path.to_str().unwrap().to_owned()).collect()
}

/// b.mkv replaced by a file of the person's, a piece of it the torrent's still if `matches`; then a.mkv cut within the piece
/// they share, bytes of the person's at its new end; `then`, Replace. `meanwhile`: it's cut before the check that b.mkv
/// brings is noted, all of it read.
async fn cut_beside_a_replaced_one(matches: bool, meanwhile: bool, then: Then) {
    let says = format!("a piece of b.mkv matches: {matches}, cut during its check: {meanwhile}, then {then:?}");
    let dir = temp();
    let dir = dir.path();
    let (_peer, torrent) = peer(dir, PIECE, &bytes(LEN, 3), &bytes(LEN, 5)).await;
    let downloads = dir.join("downloads");
    let (a, b) = (downloads.join("pack/a.mkv"), downloads.join("pack/b.mkv"));
    whole(&downloads.join("pack"), &bytes(LEN, 3), &bytes(LEN, 5));
    let mut engine = engine(dir).await;
    let id = add(&engine, &downloads, torrent, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;

    let mut other = vec![MINE; LEN];
    if matches {
        let piece = PIECE * 3 / 2..PIECE * 5 / 2;
        other[piece.clone()].copy_from_slice(&bytes(LEN, 5)[piece]);
    }
    std::fs::write(dir.join("other"), other).unwrap();
    engine.inspect(move |a| a.hooks.noting_held = meanwhile).await;
    std::fs::rename(dir.join("other"), &b).unwrap();
    if meanwhile {
        until_actor(&engine, "the check is over", move |a| a.check_over_unnoted(id)).await;
    } else {
        wait_for(&engine, id, Status::FilesDontMatch).await;
        settled(&engine).await;
    }

    let file = std::fs::File::options().write(true).open(&a).unwrap();
    file.write_all_at(&[MINE; 10_000], LEN as u64 - 22_000).unwrap();
    file.set_len(LEN as u64 - 12_000).unwrap();
    let theirs = std::fs::read(&a).unwrap();
    if meanwhile {
        engine.inspect(|a| a.hooks.noting_held = false).await;
        wait_for(&engine, id, Status::FilesDontMatch).await;
    }
    match then {
        Then::Settles => settled(&engine).await,
        Then::Nothing => {}
        Then::Restart => {
            engine.stop().await;
            engine = super::engine(dir).await;
            wait_for(&engine, id, Status::FilesDontMatch).await;
            settled(&engine).await;
        }
    }
    if then != Then::Nothing {
        assert!(named(&engine, id).await.contains(&"a.mkv".to_owned()), "{says}: Replace doesn't name it");
    }
    assert!(std::fs::read(&a).unwrap() == theirs, "{says}: changed before Replace");
    engine.command(id, TorrentCommand::Replace { keep: BTreeSet::new(), asked: None }).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::Seeding | Status::FilesDontMatch)).await;
    let trashed = super::moving::bytes_in(&dir.join("trash"));
    assert!(trashed.into_values().any(|t| t == theirs), "{says}: the person's a.mkv isn't in the Trash whole");
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_beside_a_replaced_one_goes_to_the_trash_whole() {
    let cases = [false, true].into_iter().flat_map(|matches| [Then::Settles, Then::Nothing, Then::Restart].map(|then| (matches, then)));
    side_by_side(6, cases, |(matches, then)| cut_beside_a_replaced_one(matches, false, then)).await;
}

/// #1958: cut as that check ends, it lost its note and what was had of it: the next start took what's left for a
/// half-downloaded file, and filled it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_as_a_check_ends_is_still_known_as_cut_after_a_start() {
    let cases = [false, true].into_iter().flat_map(|matches| [Then::Settles, Then::Restart].map(|then| (matches, then)));
    side_by_side(4, cases, |(matches, then)| cut_beside_a_replaced_one(matches, true, then)).await;
}

/// #1958: a.mkv, found whole as its torrent is let run, b.mkv still to come, is cut before Phantom is done opening it: its
/// length was asked once more then, and it was filled.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_as_its_torrent_is_let_run_isnt_lengthened() {
    let dir = temp();
    let dir = dir.path();
    let (peer, torrent) = peer(dir, PIECE, &bytes(LEN, 3), &bytes(LEN, 5)).await;
    // Nothing is downloaded into it: what makes it longer is Phantom alone.
    peer.stop().await;
    let downloads = dir.join("downloads");
    let a = downloads.join("pack/a.mkv");
    whole(&downloads.join("pack"), &bytes(LEN, 3), &[]);
    std::fs::remove_file(downloads.join("pack/b.mkv")).unwrap();
    let gate = Arc::new(super::super::files::Gate::default());
    let engine = engine_gated_at(dir, super::super::files::At::Growing, &gate).await;
    let _opens = Opens(gate.clone());
    let _patience = super::kept_aside::patient(dir);
    gate.hold(true);
    let id = add(&engine, &downloads, torrent, false).await.unwrap().id;
    let held = gate.clone();
    assert!(eventually(20, move || held.waiting()).await, "a.mkv is never let be written");

    let file = std::fs::File::options().write(true).open(&a).unwrap();
    file.write_all_at(&[MINE; 10_000], LEN as u64 - 22_000).unwrap();
    file.set_len(LEN as u64 - 12_000).unwrap();
    let theirs = std::fs::read(&a).unwrap();
    gate.hold(false);
    // The drive's thread is at a.mkv till then.
    assert!(eventually(20, || super::super::drives::ask(&downloads, || ()).is_ok()).await, "a.mkv is opened");
    assert_eq!(std::fs::metadata(&a).unwrap().len(), theirs.len() as u64, "made longer");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(named(&engine, id).await, ["a.mkv"]);
    assert!(std::fs::read(&a).unwrap() == theirs, "changed");
    engine.stop().await;
}

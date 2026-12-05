//! What clients see of a torrent with BEP 47 padding, and of one that's BitTorrent v2 only.

use super::*;

/// A .torrent of 16 KiB files `a.bin` and `b.bin` (a piece each) with a pad file between them.
fn padded() -> AddSource {
    let file = |path: &str| format!("d6:lengthi16384e4:pathl{}:{path}ee", path.len());
    let pad = "d4:attr1:p6:lengthi16384e4:pathl4:.pad5:16384ee";
    let mut bytes =
        format!("d4:infod5:filesl{}{pad}{}e4:name4:pack12:piece lengthi16384e6:pieces60:", file("a.bin"), file("b.bin")).into_bytes();
    bytes.extend([7; 60]);
    bytes.extend(b"ee");
    AddSource::TorrentFile(bytes)
}

/// A hand-made BEP 52 torrent: a `file tree` and `meta version` 2, no `pieces`.
pub(super) fn v2_only() -> Vec<u8> {
    b"d4:infod9:file treed5:a.bind0:d6:lengthi16384e11:pieces root32:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaeee12:meta versioni2e4:name5:a.bin12:piece lengthi16384eee".to_vec()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_v2_only_torrent_is_refused_in_words_a_person_can_use() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let refused = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(v2_only()), true).await;
    assert!(matches!(&refused, Err(Failure::Error(proto::ServiceError::TorrentV2Only))), "{refused:?}");
    assert!(engine.listing().await.is_empty());
    engine.stop().await;
}

/// Clients number the files 0, 1 around a pad file, and what they ask of file 1 is done to the
/// second real file, `b.bin`: librqbit's index is 2.
#[tokio::test(flavor = "multi_thread")]
async fn files_around_a_pad_are_numbered_without_it() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add_made(&engine, &downloads, padded(), true).await.unwrap().id;
    let listed = || async { engine.details(id).await.unwrap().files.iter().map(|f| (f.index, f.priority)).collect::<Vec<_>>() };
    let names: Vec<_> = engine.details(id).await.unwrap().files.iter().map(|f| f.path.clone()).collect();
    assert_eq!(names, [PathBuf::from("a.bin"), PathBuf::from("b.bin")]);
    assert_eq!(listed().await, [(0, Priority::Normal), (1, Priority::Normal)]);

    engine.command(id, TorrentCommand::SetPriority { files: vec![1], priority: Priority::Off }).await.unwrap();
    assert_eq!(listed().await, [(0, Priority::Normal), (1, Priority::Off)], "the second real file");

    engine.command(id, TorrentCommand::TrashFiles { files: vec![1] }).await.unwrap();
    assert!(downloads.join("pack/a.bin").exists(), "the first stays");
    assert!(!downloads.join("pack/b.bin").exists(), "the second is in the Trash");

    for files in [vec![2], vec![0, 2]] {
        let refused = engine.command(id, TorrentCommand::SetPriority { files, priority: Priority::Off }).await;
        assert!(
            matches!(&refused, Err(Failure::Refused(proto::Refusal::Torrent { why: proto::TorrentRefusal::NoFile { index: 2 }, .. }))),
            "{refused:?}"
        );
    }
    assert_eq!(listed().await, [(0, Priority::Normal), (1, Priority::Off)], "a refused command changes nothing");
    engine.stop().await;
}

//! #1331: `Folders`, the folders on disk inside a torrent's own folder that Move to Folder… lists
//! beside the torrent's own: real ones only, read as the disk is when asked.

use super::*;

/// A folder made by hand inside the torrent's folder is listed, with what's in it, and a symlink to
/// a folder elsewhere isn't. Refused as a Place is for a torrent not in the list.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_made_by_hand_is_listed_and_a_symlink_isnt() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let pack = dir.path().join("downloads/pack");
    std::fs::create_dir(pack.join("haha")).unwrap();
    std::fs::write(pack.join("haha/mine.nfo"), b"mine").unwrap();
    std::fs::create_dir(dir.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("elsewhere"), pack.join("link")).unwrap();

    let found = engine.folders(id).await.unwrap();
    let haha = found.iter().find(|f| f.path.as_str() == "haha").expect("haha is listed");
    assert_eq!(haha.items, 1);
    assert!(found.iter().all(|f| f.path.as_str() != "link"), "{found:?}");
    let (_, why) = refusal(engine.folders(77).await);
    assert_eq!(why, TorrentRefusal::NotInList);
    engine.stop().await;
}

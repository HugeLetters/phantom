//! #614: the file watcher watches each destination one level deep and each torrent's own folder
//! recursively, nothing else under a destination. What it watches follows the torrents: an add, a
//! Remove, a Move and a Rename change it, and a torrent's own folder made again is watched as it
//! appears. Size checks are an hour apart unless a test says otherwise, so what's seen is the
//! watcher's.

use std::collections::BTreeMap;

use super::super::files::Depth;
use super::moving::{move_to, moved};
use super::renaming::one_file;
use super::*;

const HOUR: Duration = Duration::from_secs(3600);

/// A complete torrent of several files in `downloads/pack`, Seeding, its folders watched.
async fn watched_pack(dir: &Path) -> (Engine, u64) {
    let engine = engine_size_checking_every(dir, HOUR).await;
    let downloads = dir.join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    // The first size check, at start, ran before the torrent was added.
    engine.inspect(|actor| actor.watch_folders()).await;
    reported_in(&engine, &downloads).await;
    reported_in(&engine, &downloads.join("pack")).await;
    (engine, id)
}

/// Waits until the engine's file watcher reports a file removed in `folder`: one is made there,
/// and removed past the watcher's `files::DEBOUNCE` (250 ms), which drops a file made and removed
/// while it gathers events, until a report of it comes. What the watcher reported before it has
/// reached the engine by then.
async fn reported_in(engine: &Engine, folder: &Path) {
    let probe = folder.join(".watched");
    let reports = || {
        let probe = probe.clone();
        engine.inspect(move |a| a.changed.iter().filter(|p| **p == probe).count())
    };
    for _ in 0..20 {
        let seen = reports().await;
        std::fs::write(&probe, b"").unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        std::fs::remove_file(&probe).unwrap();
        for _ in 0..100 {
            if reports().await > seen {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    panic!("the watcher never reported a file removed in {}\n{}", folder.display(), super::super::files::DIAG.lock().unwrap().join("\n"));
}

/// Files and folders made, renamed and removed under a destination, outside any torrent's own
/// folder, reach nothing: what's directly in the destination is all the watcher sees there.
#[tokio::test(flavor = "multi_thread")]
async fn an_unrelated_files_churn_under_a_destination_reaches_nothing() {
    let dir = temp();
    let other = dir.path().join("downloads/other");
    // Made before the watch: one made and removed while the watcher gathers events is dropped.
    for folder in [other.clone(), other.join("deep")] {
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::write(folder.join("x"), b"x").unwrap();
        std::fs::write(folder.join("z"), b"z").unwrap();
    }
    let (engine, id) = watched_pack(dir.path()).await;

    for folder in [other.clone(), other.join("deep")] {
        std::fs::rename(folder.join("x"), folder.join("y")).unwrap();
        std::fs::remove_file(folder.join("z")).unwrap();
        std::fs::remove_dir(folder.join("sub")).unwrap();
    }
    // Reported after the churn, so anything it made has been reported by then.
    reported_in(&engine, &dir.path().join("downloads")).await;

    let changed = engine.inspect(|a| a.changed.clone()).await;
    let reached: Vec<&PathBuf> = changed.iter().filter(|p| p.starts_with(&other) && **p != other).collect();
    assert!(reached.is_empty(), "nothing under an unrelated folder reaches the engine: {reached:?}");
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    engine.stop().await;
}

/// A torrent's file removed, its folder renamed or a folder inside it renamed: the watcher sees
/// each without waiting for the regular size check.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_gone_from_a_torrents_own_folder_or_the_folder_renamed_is_seen() {
    #[derive(Debug, Clone, Copy)]
    enum Gone {
        FileRemoved,
        FolderRenamed,
    }
    side_by_side(2, [Gone::FileRemoved, Gone::FolderRenamed], |gone| async move {
        let dir = temp();
        let (engine, id) = watched_pack(dir.path()).await;
        let pack = dir.path().join("downloads/pack");
        match gone {
            Gone::FileRemoved => std::fs::remove_file(pack.join("b.bin")).unwrap(),
            Gone::FolderRenamed => std::fs::rename(&pack, dir.path().join("downloads/pack.away")).unwrap(),
        }
        wait_for(&engine, id, Status::MissingFiles).await;
        engine.stop().await;
    })
    .await;
}

/// A torrent's own folder made again after it was watched (removed, then another made at its
/// path) is watched as it appears, with no size check in between: inotify watched the folder that
/// went, not its path.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrents_own_folder_made_again_is_watched_as_it_appears() {
    let dir = temp();
    let (engine, id) = watched_pack(dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    std::fs::rename(&pack, dir.path().join("downloads/pack.away")).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    let checks = engine.inspect(|a| a.size_checks).await;

    std::fs::create_dir(&pack).unwrap();
    reported_in(&engine, &pack).await;
    assert_eq!(engine.inspect(|a| a.size_checks).await, checks, "no size check came meanwhile");
    engine.stop().await;
}

/// What the watcher watches follows the torrents: each destination one level deep and each own
/// folder recursively, a torrent of one file only its destination; a Rename and a Move change
/// them, a Remove drops them. The regular size check hands the set over, and the folder a Move
/// made is watched.
#[tokio::test(flavor = "multi_thread")]
async fn the_folders_watched_follow_the_torrents() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let watched = || engine.inspect(|a| a.folders_to_watch());
    let set = |folders: &[(&Path, Depth)]| folders.iter().map(|(f, d)| (f.to_path_buf(), *d)).collect::<BTreeMap<_, _>>();
    let single = add(&engine, &downloads, one_file(dir.path()).await, false).await.unwrap().id;
    let pack = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, pack, Status::Seeding).await;
    assert_eq!(watched().await, set(&[(&downloads, Depth::OneLevel), (&downloads.join("pack"), Depth::Recursive)]));

    engine.command(pack, TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap() }).await.unwrap();
    moved(&engine, pack).await;
    assert_eq!(watched().await, set(&[(&downloads, Depth::OneLevel), (&downloads.join("renamed"), Depth::Recursive)]));

    let films = dir.path().join("films");
    std::fs::create_dir_all(&films).unwrap();
    engine.command(pack, move_to(&films)).await.unwrap();
    moved(&engine, pack).await;
    assert_eq!(
        watched().await,
        set(&[(&downloads, Depth::OneLevel), (&films, Depth::OneLevel), (&films.join("renamed"), Depth::Recursive)])
    );
    watching(&engine, &films.join("renamed")).await;

    engine.command(single, TorrentCommand::Remove).await.unwrap();
    assert_eq!(watched().await, set(&[(&films, Depth::OneLevel), (&films.join("renamed"), Depth::Recursive)]));
    engine.command(pack, TorrentCommand::Remove).await.unwrap();
    assert_eq!(watched().await, BTreeMap::new());
    engine.stop().await;
}

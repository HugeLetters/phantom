//! #1426: whether a torrent is a file or a folder is what its info says (BEP 3's `length`, or its list `files`),
//! never how many files it has. A folder of one file is a folder: the torrent's own is
//! `<destination>/<name>`, its file inside, and every command treats it as a torrent of several files.

use proto::{FilePath, UndoAction};

use super::moving::{bytes_in, move_to, moved};
use super::renaming::rename;
use super::*;

/// The bytes of a torrent's file `n`.
fn bytes(n: usize) -> Vec<u8> {
    (0..2 * PIECE).map(|at| (at * 7 + n * 31 + 1) as u8).collect()
}

/// A .torrent named `name`, if it has one, of a folder with [`bytes`] at `paths`, each then a pad file if `padded`.
fn folder(name: Option<&str>, paths: &[&str], padded: bool) -> Vec<u8> {
    use sha1w::ISha1;
    let (mut files, mut pieces) = (String::new(), Vec::new());
    let mut hash = |bytes: &[u8]| {
        for piece in bytes.chunks(PIECE) {
            let mut sha = sha1w::Sha1::new();
            sha.update(piece);
            pieces.extend(sha.finish());
        }
    };
    for (n, path) in paths.iter().enumerate() {
        let parts: String = path.split('/').map(|p| format!("{}:{p}", p.len())).collect();
        files += &format!("d6:lengthi{}e4:pathl{parts}ee", 2 * PIECE);
        hash(&bytes(n));
        if padded {
            files += &format!("d4:attr1:p6:lengthi{PIECE}e4:pathl4:.pad5:{PIECE}ee");
            hash(&[0; PIECE]);
        }
    }
    let name = name.map(|name| format!("4:name{}:{name}", name.len())).unwrap_or_default();
    let mut file = format!("d4:infod5:filesl{files}e{name}12:piece lengthi{PIECE}e6:pieces{}:", pieces.len()).into_bytes();
    file.extend(pieces);
    file.extend(b"ee");
    file
}

/// Torrent `name` of `paths` in `downloads`, its files there: seeding.
async fn seeding(engine: &Engine, downloads: &Path, name: &str, paths: &[&str], padded: bool) -> u64 {
    for (n, path) in paths.iter().enumerate() {
        let at = downloads.join(name).join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes(n)).unwrap();
    }
    let source = AddSource::TorrentFile(folder(Some(name), paths, padded));
    let id = add(engine, downloads, source, false).await.unwrap().id;
    wait_for(engine, id, Status::Seeding).await;
    id
}

/// The bug found with #1426: a Rename whose old name on disk has a `/` in it was saved with an undo the next start
/// refuses, which reset the whole undo history. A folder of one file no longer has such a name (its own folder's is
/// its name, not its file's path), while a folder may be named so by its info ("AC/DC", a folder in a folder): a
/// restart keeps every entry, and ⌘Z puts the folder back.
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_a_rename_outlasts_a_restart_whatever_the_old_name() {
    for (name, paths) in [("Movie", &["Season 1/ep.mkv"][..]), ("AC/DC", &["a.mkv", "b.mkv"]), ("AC/DC", &["a.mkv"])] {
        let dir = temp();
        let downloads = dir.path().join("downloads");
        let engine = engine(dir.path()).await;
        let id = seeding(&engine, &downloads, name, paths, false).await;
        let before = bytes_in(&downloads);
        engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::High }).await.unwrap();
        engine.command(id, rename("Film")).await.unwrap();
        moved(&engine, id).await;
        engine.stop().await;

        let engine = super::engine(dir.path()).await;
        let stack = super::stack(&engine).await;
        assert!(!dir.path().join("data/undo.invalid.json").exists(), "{name} {paths:?}: the undo list doesn't load");
        assert_eq!(stack, [UndoAction::SetPriority { count: 1 }, UndoAction::Rename], "{name} {paths:?}");
        wait_for(&engine, id, Status::Seeding).await;
        assert!(bytes_in(&downloads).keys().all(|p| p.starts_with("Film")), "{name} {paths:?}: renamed");
        engine.undo().await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(bytes_in(&downloads), before, "{name} {paths:?}: back");
        engine.stop().await;
    }
}

/// The names of what's in `folder`, by path.
fn paths_in(folder: &Path) -> Vec<String> {
    bytes_in(folder).into_keys().map(|p| p.to_string_lossy().into_owned()).collect()
}

/// A folder of one file, at its top or deeper, or with padding after it, through every command: files already
/// there are found, its name has no extension, its file is placed in the folder, the folder is renamed and
/// moved, Move to Trash leaves the folder and Delete takes it whole; and each is undone.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_of_one_file_is_a_folder_to_every_command() {
    for (path, padded) in [("ep.mkv", false), ("Season 1/ep.mkv", false), ("ep.mkv", true)] {
        let what = format!("{path}, padded: {padded}");
        let dir = temp();
        let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let engine = engine(dir.path()).await;
        let id = seeding(&engine, &downloads, "Movie.2024", &[path], padded).await;
        let details = engine.details(id).await.unwrap();
        assert!(!details.is_file, "{what}");
        assert_eq!(details.location, downloads.join("Movie.2024"), "{what}");
        assert_eq!(details.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [PathBuf::from(path)], "{what}");
        let free = engine.free_name(id, AbsolutePath::new(&downloads).unwrap()).await.unwrap();
        assert_eq!(free.as_str(), "Movie.2024 (2)", "{what}: a folder's name has no extension");
        let first = bytes_in(&downloads);

        // Each is checked after, which refuses the next command: waited for.
        // A Move ends what came before on the undo stack: first, then.
        engine.command(id, move_to(&elsewhere)).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!((paths_in(&downloads), paths_in(&elsewhere)), (vec![], vec![format!("Movie.2024/{path}")]), "{what}: moved");
        engine.command(id, move_to(&downloads)).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        let to = [(0, FilePath::new("Extras/film.mkv").unwrap())].into();
        engine.command(id, TorrentCommand::PlaceFiles { to, clash: None }).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(paths_in(&downloads), ["Movie.2024/Extras/film.mkv"], "{what}: its file placed");
        engine.command(id, rename("Film")).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(paths_in(&downloads), ["Film/Extras/film.mkv"], "{what}: the folder renamed");
        engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
        assert!(paths_in(&downloads).is_empty() && downloads.join("Film").is_dir(), "{what}: its file alone went to the Trash");

        for undone in [UndoAction::TrashFiles { count: 1 }, UndoAction::Rename, UndoAction::PlaceFiles { count: 1 }] {
            assert_eq!(engine.undo().await.unwrap().undo.action, undone, "{what}");
            moved(&engine, id).await;
            wait_for(&engine, id, Status::Seeding).await;
        }
        assert_eq!(bytes_in(&downloads), first, "{what}: as it was added");

        engine.command(id, TorrentCommand::Delete).await.unwrap();
        assert!(!downloads.join("Movie.2024").exists(), "{what}: the folder went whole");
        engine.undo().await.unwrap();
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(bytes_in(&downloads), first, "{what}: back");
        engine.stop().await;
    }
}

/// Deleted by hand, its file is missing at its path in the folder, and Resume downloads it there: nothing is ever
/// made beside the folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_gone_from_a_folder_of_one_is_missing_there() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = seeding(&engine, &downloads, "Movie", &["Season 1/ep.mkv"], false).await;
    std::fs::remove_file(downloads.join("Movie/Season 1/ep.mkv")).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Downloading).await;
    granted(&engine, id).await;
    assert_eq!(paths_in(&downloads), ["Movie/Season 1/ep.mkv"]);
    engine.stop().await;
}

/// The folder's name where the info has none: the file's, without its extension, as for several files. And a
/// name leading out of the destination is refused, nothing made: librqbit checks only those of several files.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_of_one_files_name_is_checked_and_made_up_as_several_files_is() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(folder(None, &["ep.mkv"], true)), true).await.unwrap().id;
    until(&engine, id, |s| !matches!(s, Status::FetchingInfo | Status::Checking)).await;
    assert_eq!(engine.details(id).await.unwrap().location, downloads.join("ep"));
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    for name in ["..", "../out", "/out"] {
        let id = add(&engine, &downloads, AddSource::TorrentFile(folder(Some(name), &["ep.mkv"], false)), false).await.unwrap().id;
        until(&engine, id, |s| matches!(s, Status::Error { .. })).await;
        engine.command(id, TorrentCommand::Remove).await.unwrap();
    }
    assert!(!dir.path().join("out").exists() && !dir.path().join("ep.mkv").exists());
    assert!(paths_in(&downloads).is_empty(), "nothing made: {:?}", paths_in(&downloads));
    engine.stop().await;
}

/// A magnet's info says what it is only once it's in: its folder of one file is one, called as its info says, else
/// as the magnet does. On librqbit's sessions directly, with a local seeder, as the engine's tests run offline.
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_of_a_folder_of_one_file_finds_it_in_its_folder() {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ListenerOptions, SessionOptions};
    let quiet = |listen: bool| SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: listen.then(|| ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
        ..Default::default()
    };
    for (name, folder_name) in [(Some("Movie"), "Movie"), (None, "Magnet")] {
        let dir = temp();
        let torrent = folder(name, &["Season 1/ep.mkv"], false);
        let hash = librqbit::torrent_from_bytes(&torrent).unwrap().info_hash.as_string();
        let seed = dir.path().join("seed");
        std::fs::create_dir_all(seed.join("Season 1")).unwrap();
        std::fs::write(seed.join("Season 1/ep.mkv"), bytes(0)).unwrap();
        let seeder = librqbit::Session::new_with_opts(seed.clone(), quiet(true)).await.unwrap();
        let opts = AddTorrentOptions { overwrite: true, output_folder: Some(seed.to_str().unwrap().to_owned()), ..Default::default() };
        let Ok(AddTorrentResponse::Added(..)) = seeder.add_torrent(AddTorrent::from_bytes(torrent), Some(opts)).await else {
            panic!("seeded")
        };
        let leecher = librqbit::Session::new_with_opts(dir.path().join("leecher-session"), quiet(false)).await.unwrap();
        let downloads = dir.path().join("downloads");
        let file = downloads.join(folder_name).join("Season 1/ep.mkv");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, bytes(0)).unwrap();

        let magnet = AddTorrent::from_url(format!("magnet:?xt=urn:btih:{hash}&dn=Magnet"));
        let at = AbsolutePath::new(&downloads).unwrap();
        let peers = vec![seeder.listen_addr().unwrap()];
        let factory = super::super::files::Factory::default();
        let adding = super::super::actor::add_from(leecher.clone(), 0, magnet, at, factory, peers);
        let (added, ..) = tokio::time::timeout(Duration::from_secs(20), adding).await.expect("its info arrived").unwrap();
        let handle = added.into_handle().unwrap();
        tokio::time::timeout(Duration::from_secs(20), handle.wait_until_initialized()).await.expect("checked").unwrap();
        assert_eq!(handle.stats().progress_bytes, 2 * PIECE as u64, "{name:?}: found in {folder_name}");
        leecher.stop().await;
        seeder.stop().await;
    }
}

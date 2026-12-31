//! #1426: whether a torrent is a file or a folder is what its info says (BEP 3's `length`, or its list `files`),
//! never how many files it has. A folder of one file is a folder: the torrent's own is
//! `<destination>/<name>`, its file inside, and every command treats it as a torrent of several files.

use proto::{FilePath, UndoAction};

use super::super::odd;
use super::moving::{bytes_in, move_to, moved};
use super::renaming::rename;
use super::*;

/// A .torrent named `name`, if it has one, of a folder with [`odd::bytes`] at `paths`, then a pad file if `padded`.
fn folder(name: Option<&str>, paths: &[&str], padded: bool) -> Vec<u8> {
    let padding = padded.then_some((".pad/16384", PIECE, true));
    odd::torrent(name, &paths.iter().map(|path| (*path, 2 * PIECE, false)).chain(padding).collect::<Vec<_>>())
}

/// Torrent `name` of `paths` in `downloads`, its files there: seeding.
async fn seeding(engine: &Engine, downloads: &Path, name: &str, paths: &[&str], padded: bool) -> u64 {
    for (n, path) in paths.iter().enumerate() {
        let at = downloads.join(name).join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, odd::bytes(n)).unwrap();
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
    bytes_in(folder).into_keys().map(|p| slashed(&p)).collect()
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

/// The folder's name where the info has none: the file's, without its extension, as for several files.
#[tokio::test(flavor = "multi_thread")]
async fn a_nameless_folder_of_one_file_is_called_as_its_file() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(folder(None, &["ep.mkv"], true)), true).await.unwrap().id;
    until(&engine, id, |s| !matches!(s, Status::FetchingInfo | Status::Checking)).await;
    assert_eq!(engine.details(id).await.unwrap().location, downloads.join("ep"));
    engine.stop().await;
}

/// What's under `dir`, folders and links too.
fn tree(dir: &Path) -> BTreeSet<PathBuf> {
    let (mut found, mut dirs) = (BTreeSet::new(), vec![dir.to_owned()]);
    while let Some(at) = dirs.pop() {
        for entry in std::fs::read_dir(&at).unwrap().flatten() {
            if entry.file_type().unwrap().is_dir() {
                dirs.push(entry.path());
            }
            found.insert(entry.path());
        }
    }
    found
}

/// A destination in `dir` with what a Delete of it whole would take: an empty folder of the person's, and Finder's litter.
fn persons(dir: &Path) -> PathBuf {
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("Mine/Empty")).unwrap();
    std::fs::write(downloads.join(".DS_Store"), b"finder").unwrap();
    downloads
}

/// Review of #1438: a folder with no name of its own was put straight in the destination, so a Delete took the
/// person's download folder. It's refused as it's added, and so is one whose name leads out, with why.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_no_place_of_its_own_is_refused() {
    let dir = temp();
    let downloads = persons(dir.path());
    let before = tree(&downloads);
    let engine = engine(dir.path()).await;
    for (name, files) in odd::REFUSED {
        let added = add(&engine, &downloads, AddSource::TorrentFile(odd::torrent(name, files)), false).await;
        let Err(Failure::Error(proto::ServiceError::InvalidTorrentFile { detail })) = added else {
            panic!("{name:?} {files:?}: {added:?}")
        };
        let out = name.is_some_and(|name| name.contains("..") || name.starts_with('/'));
        let why = if out { "leads out of its destination" } else { "it has no name" };
        assert!(detail.contains(why), "{name:?} {files:?}: {detail}");
    }
    assert!(engine.listing().await.is_empty());
    assert_eq!(tree(&downloads), before);
    engine.stop().await;
}

/// A folder named oddly, or by its longest file, has its own: a Rename of it is undone, a Delete takes it alone and
/// whole. One named `a/.` couldn't go to the Trash: the system renames no path that ends in `.`.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_named_oddly_is_renamed_and_deleted_alone() {
    side_by_side(4, odd::KEPT, |(name, files, folder)| async move {
        // Windows drops the dots a name ends in: no file can be called so, and the torrent is refused as it's added.
        if cfg!(windows) && files.iter().any(|(path, ..)| *path == "...") {
            return;
        }
        let what = format!("{name:?} {files:?}");
        let dir = temp();
        let downloads = persons(dir.path());
        let before = tree(&downloads);
        for (n, (path, len, padding)) in files.iter().enumerate() {
            if !padding {
                let at = downloads.join(folder).join(path);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(at, &odd::bytes(n)[..*len]).unwrap();
            }
        }
        let added = tree(&downloads);
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, AddSource::TorrentFile(odd::torrent(name, files)), false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(engine.details(id).await.unwrap().location, downloads.join(folder), "{what}");
        if files.iter().any(|(_, _, padding)| !padding) {
            engine.command(id, rename("Film")).await.unwrap();
            moved(&engine, id).await;
            wait_for(&engine, id, Status::Seeding).await;
            assert!(downloads.join("Film").is_dir() && !downloads.join(folder).exists(), "{what}: renamed");
            engine.undo().await.unwrap();
            moved(&engine, id).await;
            wait_for(&engine, id, Status::Seeding).await;
            assert_eq!(tree(&downloads), added, "{what}: as it was");
        }
        engine.command(id, TorrentCommand::Delete).await.unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert!(!downloads.join(folder).exists(), "{what}: its folder went");
        assert!(before.is_subset(&tree(&downloads)), "{what}: nothing of the person's did");
        engine.stop().await;
    })
    .await;
}

/// The record of a torrent an older build listed, `name`d and of `files`, its file straight in `downloads`, as that build
/// put it: an engine's, changed while it's stopped.
async fn listed_before(dir: &Path, downloads: &Path, name: Option<&str>, files: &[odd::File]) -> u64 {
    let engine = engine(dir).await;
    let id = seeding(&engine, downloads, "Movie", &["ep.mkv"], false).await;
    engine.stop().await;
    std::fs::rename(downloads.join("Movie/ep.mkv"), downloads.join("ep.mkv")).unwrap();
    std::fs::remove_dir(downloads.join("Movie")).unwrap();
    let data = dir.join("data");
    let super::super::store::Loaded { store, mut records, .. } =
        super::super::store::Store::load(&data, &super::super::session_folder(&data)).unwrap();
    let torrent = odd::torrent(name, files);
    let record = &mut records[0];
    record.info_hash = librqbit::torrent_from_bytes(&torrent).unwrap().info_hash.as_string();
    (record.name, record.info) = (name.map(str::to_owned), Some(super::super::store::Info::parse(&torrent).unwrap()));
    store.save(&records).unwrap();
    id
}

/// Review of #1438: an older build listed folders of one file whatever their name, and folders with none. One with no
/// place in its destination is an error that says so, and nothing it's told touches a file: not beside its
/// destination, nor the person's in it. It leaves the list, and no undo of it is saved that a start refuses.
#[tokio::test(flavor = "multi_thread")]
async fn one_listed_before_with_no_place_of_its_own_touches_nothing() {
    type Act = (&'static str, fn(&Path) -> TorrentCommand);
    let elsewhere = |dir: &Path| move_to(&dir.join("elsewhere"));
    let acts: [Act; 7] = [
        ("resume", |_| TorrentCommand::Resume),
        ("check", |_| TorrentCommand::Check),
        ("rename", |_| rename("Film")),
        ("move", elsewhere),
        ("trash its file", |_| TorrentCommand::TrashFiles { files: vec![0] }),
        ("delete", |_| TorrentCommand::Delete),
        ("remove", |_| TorrentCommand::Remove),
    ];
    let one: &[odd::File] = &[("ep.mkv", 2 * PIECE, false)];
    let padding: &[odd::File] = &[(".pad/16384", PIECE, true)];
    let names = [(Some(".."), one), (Some("../out"), one), (Some("."), one), (None, padding), (Some(".phantom"), one)];
    let cases = names.into_iter().flat_map(|named| acts.map(|act| (named, act)));
    side_by_side(6, cases, |((name, files), (act, command))| async move {
        let what = format!("{name:?} {act}");
        let dir = temp();
        std::fs::create_dir_all(dir.path().join("elsewhere")).unwrap();
        // One beside the destination, where `..` leads.
        let around = dir.path().join("around");
        std::fs::create_dir_all(around.join("Theirs/Empty")).unwrap();
        let downloads = persons(&around);
        let id = listed_before(dir.path(), &downloads, name, files).await;
        let before = tree(&around);
        let engine = super::engine(dir.path()).await;
        settled(&engine).await;
        let Status::Error { failure: proto::TorrentFailure::AddAgainFailed { detail } } = find(&engine, id).await.status else {
            panic!("{what}: {:?}", find(&engine, id).await)
        };
        let why = match name {
            Some(".phantom") => "takes the name of a folder of Phantom's own",
            Some(name) if name.contains("..") => "leads out of its destination",
            _ => "it has no name",
        };
        assert!(detail.contains(why), "{what}: {detail}");
        let done = engine.command(id, command(dir.path())).await;
        assert_eq!(done.is_ok(), matches!(act, "delete" | "remove"), "{what}: {done:?}");
        settled(&engine).await;
        assert_eq!(engine.listing().await.is_empty(), done.is_ok(), "{what}");
        assert_eq!(tree(&around), before, "{what}");
        engine.stop().await;

        let engine = super::engine(dir.path()).await;
        assert!(!dir.path().join("data/undo.invalid.json").exists(), "{what}: the undo list doesn't load");
        while !super::stack(&engine).await.is_empty() {
            let _ = engine.undo().await;
            settled(&engine).await;
        }
        assert_eq!(tree(&around), before, "{what}: undone");
        assert!(tree(&dir.path().join("elsewhere")).is_empty(), "{what}");
        engine.stop().await;
    })
    .await;
}

/// Review of #1438: an older build put the one file of a folder called the same (`ep.mkv/ep.mkv`) where the folder
/// goes. It's missing in its folder, and Resume and Check say what's in the way. Renamed, the torrent has a folder of
/// its own to download to; the file stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_where_the_folder_goes_is_named_and_a_rename_gets_past_it() {
    let dir = temp();
    let downloads = persons(dir.path());
    let id = listed_before(dir.path(), &downloads, Some("ep.mkv"), &[("ep.mkv", 2 * PIECE, false)]).await;
    let engine = engine(dir.path()).await;
    wait_for(&engine, id, Status::MissingFiles).await;
    let before = tree(&downloads);
    for command in [TorrentCommand::Resume, TorrentCommand::Check] {
        let what = format!("{command:?}");
        let answer = engine.command(id, command).await;
        settled(&engine).await;
        let said = format!("{answer:?} {:?}", find(&engine, id).await.status);
        assert!(said.contains("ep.mkv, where its folder goes") && !said.contains("os error"), "{what}: {said}");
        assert_eq!(tree(&downloads), before, "{what}");
    }
    engine.command(id, rename("Episode")).await.unwrap();
    moved(&engine, id).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Downloading).await;
    granted(&engine, id).await;
    assert_eq!(std::fs::read(downloads.join("ep.mkv")).unwrap(), odd::bytes(0), "the file stays");
    assert!(downloads.join("Episode/ep.mkv").is_file());
    engine.stop().await;
}

/// The same of one an older build removed or deleted, whose undo would put it back: refused before anything is.
#[tokio::test(flavor = "multi_thread")]
async fn one_taken_off_before_with_no_place_of_its_own_doesnt_come_back() {
    /// Every torrent's record in `undo`, given the name `name` on disk.
    fn named(undo: &mut serde_json::Value, name: &str) -> usize {
        match undo {
            serde_json::Value::Object(map) if map.contains_key("destination") && map.contains_key("wants") => {
                map.insert("on_disk".into(), name.into());
                1
            }
            serde_json::Value::Object(map) => map.values_mut().map(|v| named(v, name)).sum(),
            serde_json::Value::Array(list) => list.iter_mut().map(|v| named(v, name)).sum(),
            _ => 0,
        }
    }
    for (name, command) in [("..", TorrentCommand::Delete), (".", TorrentCommand::Remove), ("../out", TorrentCommand::Remove)] {
        let dir = temp();
        let around = dir.path().join("around");
        let downloads = persons(&around);
        let engine = engine(dir.path()).await;
        let id = seeding(&engine, &downloads, "Movie", &["ep.mkv"], false).await;
        engine.command(id, command).await.unwrap();
        engine.stop().await;
        let before = tree(&around);
        let path = dir.path().join("data/undo.json");
        let mut undo = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(named(&mut undo, name), 1, "{undo}");
        std::fs::write(&path, undo.to_string()).unwrap();

        let engine = super::engine(dir.path()).await;
        assert_eq!(super::stack(&engine).await.len(), 1, "{name}");
        let undone = engine.undo().await;
        assert!(undone.is_err(), "{name}: {undone:?}");
        settled(&engine).await;
        assert!(engine.listing().await.is_empty(), "{name}");
        assert_eq!(tree(&around), before, "{name}");
        engine.stop().await;
    }
}

/// What an add of the magnet of `torrent` into `downloads` comes to, its name there `name`: its info from a local
/// seeder with `files` (by path, in its folder). On librqbit's sessions directly, as the engine's tests run offline.
/// Of one added and checked, how much of it is there.
async fn by_magnet(torrent: Vec<u8>, files: &[(&str, Vec<u8>)], name: Option<&str>, downloads: &Path) -> Result<u64, String> {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ListenerOptions, SessionOptions};
    let quiet = |listen: bool| SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: listen.then(|| ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
        ..Default::default()
    };
    let dir = temp();
    let hash = librqbit::torrent_from_bytes(&torrent).unwrap().info_hash.as_string();
    let seed = dir.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    for (path, bytes) in files {
        std::fs::create_dir_all(seed.join(path).parent().unwrap()).unwrap();
        std::fs::write(seed.join(path), bytes).unwrap();
    }
    let seeder = librqbit::Session::new_with_opts(seed.clone(), quiet(true)).await.unwrap();
    let opts = AddTorrentOptions { overwrite: true, output_folder: Some(seed.to_str().unwrap().to_owned()), ..Default::default() };
    let Ok(AddTorrentResponse::Added(..)) = seeder.add_torrent(AddTorrent::from_bytes(torrent), Some(opts)).await else { panic!("seeded") };
    let leecher = librqbit::Session::new_with_opts(dir.path().join("leecher-session"), quiet(false)).await.unwrap();
    let dn = name.map(|name| format!("&dn={name}")).unwrap_or_default();
    let magnet = AddTorrent::from_url(format!("magnet:?xt=urn:btih:{hash}{dn}"));
    let peers = vec![seeder.listen_addr().unwrap()];
    let factory = super::super::files::Factory::default();
    let adding = super::super::actor::add_from(leecher.clone(), 0, magnet, AbsolutePath::new(downloads).unwrap(), factory, peers);
    let added = match tokio::time::timeout(Duration::from_secs(20), adding).await.expect("its info arrived") {
        Ok((added, ..)) => {
            let handle = added.into_handle().unwrap();
            tokio::time::timeout(Duration::from_secs(20), handle.wait_until_initialized()).await.expect("checked").unwrap();
            Ok(handle.stats().progress_bytes)
        }
        Err(why) => Err(format!("{why:#}")),
    };
    leecher.stop().await;
    seeder.stop().await;
    added
}

/// A magnet's info says what it is only once it's in: its folder of one file is one, called as its info says, else
/// as the magnet does.
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_of_a_folder_of_one_file_finds_it_in_its_folder() {
    for (name, folder_name) in [(Some("Movie"), "Movie"), (None, "Magnet")] {
        let dir = temp();
        let file = dir.path().join("downloads").join(folder_name).join("Season 1/ep.mkv");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, odd::bytes(0)).unwrap();
        let torrent = folder(name, &["Season 1/ep.mkv"], false);
        let had = by_magnet(torrent, &[("Season 1/ep.mkv", odd::bytes(0))], Some("Magnet"), &dir.path().join("downloads")).await;
        assert_eq!(had, Ok(2 * PIECE as u64), "{name:?}: found in {folder_name}");
    }
}

/// A magnet of a folder with no place of its own is refused once its info says so, whichever of the two names it,
/// before anything is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_of_a_folder_with_no_place_of_its_own_is_refused() {
    let one: &[odd::File] = &[("ep.mkv", PIECE, false)];
    let two: &[odd::File] = &[("ep.mkv", PIECE, false), ("b.mkv", PIECE, false)];
    let padding: &[odd::File] = &[(".pad/16384", PIECE, true)];
    let (none, out) = ("it has no name", "leads out of its destination");
    let cases = [
        (None, padding, None, none),
        (Some(""), padding, None, none),
        (None, one, Some("."), none),
        (Some("."), one, Some("Magnet"), none),
        (None, one, Some(".."), out),
        (Some(".."), one, Some("Magnet"), out),
        // Of several files, which librqbit would refuse in its own words.
        (Some("."), two, Some("Magnet"), none),
        (None, two, Some(".."), out),
    ];
    side_by_side(3, cases, |(name, files, magnet, why)| async move {
        let dir = temp();
        let downloads = persons(&dir.path().join("around"));
        let before = tree(dir.path());
        let there = [("ep.mkv", odd::bytes(0)[..PIECE].to_vec())];
        let refused = by_magnet(odd::torrent(name, files), &there, magnet, &downloads).await;
        assert!(refused.as_ref().is_err_and(|e| e.contains(why)), "{name:?} {files:?} {magnet:?}: {refused:?}");
        assert_eq!(tree(dir.path()), before, "{name:?} {files:?} {magnet:?}");
    })
    .await;
}

/// What a Delete, a Move and a Rename do to the person's empty folders in and on the way to a torrent's own (#1448):
/// each stays, with every folder it's in. None is on the way to a file of the torrent's, or it's reached through a link.
#[tokio::test(flavor = "multi_thread")]
async fn the_persons_empty_folders_stay() {
    let one: &[odd::File] = &[("ep.mkv", PIECE, false)];
    let deep: &[odd::File] = &[("in/ep.mkv", PIECE, false), ("b.mkv", PIECE, false)];
    let padding: &[odd::File] = &[(".pad/16384", PIECE, true)];
    // The torrent's name, its files, and the person's empty folder, by path in the test's folder.
    let cases = [
        ("link/Empty", padding, "outside/Empty"),
        ("link/Empty", one, "outside/Empty"),
        ("link/Empty", deep, "outside/Empty"),
        ("Mine", padding, "downloads/Mine/Empty"),
        ("Mine/Empty", padding, "downloads/Mine/Empty"),
        ("Mine", one, "downloads/Mine/Empty"),
        ("Mine", deep, "downloads/Mine/Empty"),
        ("Album", deep, "downloads/Album/in/Empty"),
        ("Album", deep, "downloads/Album/Empty/Deeper"),
    ];
    let ways = ["delete", "delete, a file of theirs there", "delete of a paused one", "move", "rename"];
    let cases = cases.into_iter().flat_map(|case| ways.map(|way| (case, way)));
    side_by_side(6, cases, |((name, files, empty), way)| async move {
        let what = format!("{name} {files:?}, {empty}: {way}");
        let dir = temp();
        let (downloads, elsewhere, empty) = (dir.path().join("downloads"), dir.path().join("elsewhere"), dir.path().join(empty));
        for folder in [&downloads, &elsewhere, &empty, &dir.path().join("outside")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        crate::platform::symlink(dir.path().join("outside"), downloads.join("link")).unwrap();
        let paused = way == "delete of a paused one";
        if !paused {
            for (n, (path, len, _)) in files.iter().enumerate().filter(|(_, (.., padding))| !padding) {
                let at = downloads.join(name).join(path);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(at, &odd::bytes(n)[..*len]).unwrap();
            }
        }
        let theirs = downloads.join(name).join("theirs.txt");
        if way == "delete, a file of theirs there" {
            std::fs::write(&theirs, b"theirs").unwrap();
        }
        let engine = engine(dir.path()).await;
        let source = AddSource::TorrentFile(odd::torrent(Some(name), files));
        let id = add(&engine, &downloads, source, paused).await.unwrap().id;
        until(&engine, id, |s| !matches!(s, Status::FetchingInfo | Status::Checking)).await;
        settled(&engine).await;
        let command = match way {
            "move" => move_to(&elsewhere),
            "rename" => rename("Film"),
            _ => TorrentCommand::Delete,
        };
        let done = engine.command(id, command).await;
        assert!(done.is_ok(), "{what}: {done:?}");
        settled(&engine).await;
        if !way.starts_with("delete") {
            moved(&engine, id).await;
        }
        assert!(empty.is_dir(), "{what}: gone");
        assert_eq!(theirs.exists(), way == "delete, a file of theirs there", "{what}");
        engine.stop().await;
    })
    .await;
}

/// #1453: a torrent whose every file is Off and deleted by hand leaves no folder of its own behind as it's moved,
/// renamed or deleted (rule 8): the folders on the way to its files go, whether or not one of them is carried.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrents_folder_goes_with_it_when_every_file_is_gone() {
    let cases =
        [&["ep.mkv"][..], &["in/ep.mkv", "b.mkv"]].into_iter().flat_map(|paths| ["move", "rename", "delete"].map(|way| (paths, way)));
    side_by_side(6, cases, |(paths, way)| async move {
        let what = format!("{paths:?}: {way}");
        let dir = temp();
        let (downloads, elsewhere) = (dir.path().join("downloads"), dir.path().join("elsewhere"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let engine = engine(dir.path()).await;
        let id = seeding(&engine, &downloads, "Album", paths, false).await;
        let files: Vec<usize> = (0..paths.len()).collect();
        engine.command(id, TorrentCommand::SetPriority { files: files.clone(), priority: Priority::Off }).await.unwrap();
        for path in paths {
            std::fs::remove_file(downloads.join("Album").join(path)).unwrap();
        }
        for file in files {
            super::letgo::until_let_go(&engine, id, file).await;
        }
        std::fs::write(downloads.join("Album/.DS_Store"), b"finder").unwrap();
        let command = match way {
            "move" => move_to(&elsewhere),
            "rename" => rename("Film"),
            _ => TorrentCommand::Delete,
        };
        engine.command(id, command).await.unwrap_or_else(|e| panic!("{what}: {e:?}"));
        if way != "delete" {
            moved(&engine, id).await;
        }
        settled(&engine).await;
        assert!(!downloads.join("Album").exists(), "{what}: left {:?}", tree(&downloads));
        engine.stop().await;
    })
    .await;
}

/// A Place of a file that's Off and gone leaves no empty folder where it was either, and never takes the person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_a_gone_file_is_placed_out_of_goes() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = seeding(&engine, &downloads, "Album", &["in/ep.mkv", "b.mkv"], false).await;
    std::fs::create_dir_all(downloads.join("Album/Empty")).unwrap();
    engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await.unwrap();
    std::fs::remove_file(downloads.join("Album/in/ep.mkv")).unwrap();
    super::letgo::until_let_go(&engine, id, 0).await;
    let to = [(0, FilePath::new("Extras/ep.mkv").unwrap())].into();
    engine.command(id, TorrentCommand::PlaceFiles { to, clash: None }).await.unwrap();
    moved(&engine, id).await;
    assert!(!downloads.join("Album/in").exists(), "its old folder is left");
    assert!(downloads.join("Album/Empty").is_dir() && downloads.join("Album/b.mkv").exists());
    engine.stop().await;
}

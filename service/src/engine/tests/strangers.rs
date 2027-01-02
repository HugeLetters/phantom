//! What a stranger's names come to on Windows, whose paths read more in them than names (#1924): files are downloaded from a
//! peer, as no file there can have most of these names.
use std::io::IoSlice;

use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};

use super::*;

/// A seeder's files, in memory: whatever they're called.
#[derive(Clone)]
struct Mem(Arc<Vec<Vec<u8>>>);

impl StorageFactory for Mem {
    type Storage = Mem;
    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<Mem> {
        Ok(self.clone())
    }
    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

impl TorrentStorage for Mem {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<()> {
        Ok(())
    }
    fn pread_exact(&self, file: usize, offset: u64, buf: &mut [u8]) -> anyhow::Result<()> {
        let from = offset as usize;
        buf.copy_from_slice(&self.0[file][from..from + buf.len()]);
        Ok(())
    }
    fn pwrite_all(&self, _: usize, _: u64, _: &[u8]) -> anyhow::Result<()> {
        Ok(())
    }
    fn pwrite_all_vectored(&self, _: usize, _: u64, bufs: [IoSlice<'_>; 2]) -> anyhow::Result<usize> {
        Ok(bufs.iter().map(|b| b.len()).sum())
    }
    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn ensure_file_length(&self, _: usize, _: u64) -> anyhow::Result<()> {
        Ok(())
    }
    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(self.clone()))
    }
}

fn holds(n: usize) -> Vec<u8> {
    format!("file {n} of a stranger").into_bytes()
}

fn text(s: &[u8]) -> Vec<u8> {
    [s.len().to_string().as_bytes(), b":", s].concat()
}

/// A .torrent called `name`, a folder of `files` (each its parts) or, with none, a file; and its seeder.
async fn stranger(dir: &Path, name: &str, files: &[Vec<Vec<u8>>]) -> (Arc<librqbit::Session>, Vec<u8>) {
    use sha1w::ISha1;
    let contents: Vec<Vec<u8>> = (0..files.len().max(1)).map(holds).collect();
    let mut info = b"d".to_vec();
    if files.is_empty() {
        info.extend(format!("6:lengthi{}e", contents[0].len()).bytes());
    } else {
        info.extend(b"5:filesl");
        for (parts, content) in files.iter().zip(&contents) {
            info.extend(format!("d6:lengthi{}e4:pathl", content.len()).bytes());
            parts.iter().for_each(|p| info.extend(text(p)));
            info.extend(b"ee");
        }
        info.extend(b"e");
    }
    let mut pieces = Vec::new();
    for piece in contents.concat().chunks(PIECE) {
        let mut sha = sha1w::Sha1::new();
        sha.update(piece);
        pieces.extend(sha.finish());
    }
    info.extend(b"4:name");
    info.extend(text(name.as_bytes()));
    info.extend(format!("12:piece lengthi{PIECE}e6:pieces").bytes());
    info.extend(text(&pieces));
    info.extend(b"e");

    let session = librqbit::Session::new_with_opts(
        dir.join("stranger"),
        librqbit::SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(librqbit::ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let announce = tracker(session.listen_addr().unwrap().port());
    let torrent = [b"d8:announce".to_vec(), text(announce.as_bytes()), b"4:info".to_vec(), info, b"e".to_vec()].concat();
    let opts = librqbit::AddTorrentOptions {
        overwrite: true,
        output_folder: Some(dir.join("stranger").to_str().unwrap().into()),
        storage_factory: Some(Mem(contents.into()).boxed()),
        ..Default::default()
    };
    let added = session.add_torrent(librqbit::AddTorrent::from_bytes(torrent.clone()), Some(opts)).await;
    // One librqbit itself refuses has no seeder.
    if let Ok(added) = added {
        added.into_handle().unwrap().wait_until_initialized().await.unwrap();
    }
    (session, torrent)
}

fn of(parts: &[&str]) -> Vec<Vec<u8>> {
    parts.iter().map(|p| p.as_bytes().to_vec()).collect()
}

/// Every file under `dir`.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type().unwrap().is_dir() {
            true => all.extend(walk(&entry.path())),
            false => all.push(entry.path()),
        }
    }
    all
}

/// Waits till torrent `id` seeds or can't.
async fn ends(engine: &Engine, id: u64) -> Status {
    until(engine, id, |s| matches!(s, Status::Seeding | Status::Error { .. })).await;
    find(engine, id).await.status
}

/// Whatever its files are called, each is downloaded into the torrent's own folder, and goes where the torrent does.
#[tokio::test(flavor = "multi_thread")]
async fn odd_files_are_written_in_their_torrents_folder() {
    let dir = temp();
    let long = "w".repeat(300);
    let down = dir.path().join("downloads");
    let mut files: Vec<Vec<Vec<u8>>> = [
        &["C:", "Windows", "x.txt"][..],
        &["C:"],
        &["film.mkv:evil.exe"],
        &["film.mkv::$DATA"],
        &["film.mkv"],
        &["a:b"],
        &["a_b"],
        &[".", "dot"],
        &["CON"],
        &["con .txt"],
        &["COM\u{b9}"],
        &["com1.log"],
        &["NUL:"],
        &["nul"],
        &["dots..."],
        &["spaces  "],
        &["", "empty"],
        &["e", "", "f"],
        &[&long],
        &[&long, &long],
        &["X"],
        &["x"],
        &["AUX", "in"],
        &["aux.c.h"],
        &["CONIN$"],
        &["COM0"],
        &["q", "C:", "D:", "y"],
        &["q", "c:z"],
        &["..."],
        &["ctl\u{1}"],
        &["GLOBALROOT"],
        &["PIPE", "x"],
        &["::"],
        &[":"],
        &[" "],
    ]
    .iter()
    .map(|p| of(p))
    .collect();
    files.push(
        down.join("beside.txt")
            .components()
            .filter(|c| !matches!(c, std::path::Component::RootDir))
            .map(|c| c.as_os_str().to_str().unwrap().as_bytes().to_vec())
            .collect(),
    );
    let (_seeder, torrent) = stranger(dir.path(), "pack", &files).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &down, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    let status = ends(&engine, id).await;
    let details = engine.details(id).await.unwrap();
    assert_eq!(status, Status::Seeding);
    let check = |at: &Path, n: usize| {
        let there = walk(at);
        assert_eq!(there.len(), n, "{there:#?}");
    };
    check(&down.join("pack"), files.len());
    check(&down, files.len());
    for f in &details.files {
        assert_eq!(std::fs::read(down.join("pack").join(&f.path)).unwrap(), holds(f.index), "{:?}", f.path);
    }
    // A Rename to a device's name, a Move, a Delete and its Undo.
    engine.command(id, TorrentCommand::Rename { name: proto::FileName::new("CON").unwrap(), clash: None }).await.unwrap();
    until(&engine, id, |s| *s == Status::Seeding).await;
    check(&down.join("CON_"), files.len());
    check(&down, files.len());
    let to = dir.path().join("to");
    std::fs::create_dir_all(&to).unwrap();
    engine.command(id, TorrentCommand::Move { to: AbsolutePath::new(&to).unwrap(), clash: None, name: None }).await.unwrap();
    for _ in 0..2000 {
        if walk(&to).len() == files.len() && walk(&down).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    check(&to.join("CON_"), files.len());
    check(&down, 0);
    until(&engine, id, |s| *s == Status::Seeding).await;
    std::fs::write(to.join("theirs.txt"), "the person's").unwrap();
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    for _ in 0..2000 {
        if walk(&to).len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(walk(&to), [to.join("theirs.txt")]);
    engine.stop().await;
}

/// Whatever a torrent is called, a folder or a file, it's in a place of its own inside the destination, or refused with
/// nothing written: only what has no name, or leads out.
#[tokio::test(flavor = "multi_thread")]
async fn an_oddly_named_torrent_is_inside_its_destination_or_refused() {
    let kept = ["C:", "C:x", "CON", "NUL:", "a:b", "film.mkv:evil.exe", "film.mkv::$DATA", "x. . ", "COM\u{b9}", " "];
    let folders = ["a/C:/Windows", "a\\C:\\Windows", "q/r:s", "C:/x", "M: a/N: b"];
    let out = ["..", ".", r"\\server\share\x", r"\\?\C:\x", r"\\.\NUL", "a/../.."];
    let of_each = |names: &[&'static str], file, seeds| names.iter().map(|name| (*name, file, seeds)).collect::<Vec<_>>();
    let mut cases = [of_each(&kept, false, true), of_each(&kept, true, true), of_each(&folders, false, true)].concat();
    // No file's name has a `/` or a `\`.
    cases.extend([of_each(&folders, true, false), of_each(&out, false, false), of_each(&out, true, false)].concat());
    side_by_side(4, cases, |(name, file, seeds)| async move {
        let what = format!("{name:?}, a file: {file}");
        let dir = temp();
        let down = dir.path().join("downloads");
        let files = if file { vec![] } else { vec![of(&["in.txt"]), of(&["CON"])] };
        let (_seeder, torrent) = stranger(dir.path(), name, &files).await;
        let engine = engine(dir.path()).await;
        let added = add(&engine, &down, AddSource::TorrentFile(torrent), false).await;
        let status = match &added {
            Ok(added) => Some(ends(&engine, added.id).await),
            Err(_) => None,
        };
        let there = walk(&down);
        if seeds {
            assert_eq!(status, Some(Status::Seeding), "{what}: {added:?}");
            let at = engine.details(added.unwrap().id).await.unwrap().location;
            assert!(at.starts_with(&down) && at != down, "{what}: {at:?}");
            assert!(there.len() == files.len().max(1) && there.iter().all(|path| path.starts_with(&at)), "{what}: {there:?}");
        } else {
            assert!(status != Some(Status::Seeding) && there.is_empty(), "{what}: {status:?}, {there:?}");
        }
        engine.stop().await;
    })
    .await;
}

/// With every name near it taken, a file has none: the torrent is an error that says so. Its path in the torrent is the
/// destination's own, where it would be beside the torrent's folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_no_name_is_left_for_is_an_error_of_its_torrent() {
    let dir = temp();
    let down = dir.path().join("downloads");
    std::fs::create_dir_all(&down).unwrap();
    let mut path: Vec<String> = down.iter().map(|p| p.to_str().unwrap().to_owned()).filter(|p| p != "\\").collect();
    path.push("loose.txt".into());
    let drive = path[0].replace(':', "_");
    let mut files = vec![of(&path.iter().map(String::as_str).collect::<Vec<_>>())];
    files.extend([of(&[&drive]), of(&["loose.txt"])]);
    for n in 2..=999 {
        files.extend([of(&[&format!("{drive} ({n})")]), of(&[&format!("loose ({n}).txt")])]);
    }
    let (_seeder, torrent) = stranger(dir.path(), "pack", &files).await;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &down, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    let why = format!("{:?}", ends(&engine, id).await);
    assert_eq!(walk(&down), Vec::<PathBuf>::new(), "nothing is written, least of all beside the torrent's folder");
    assert!(why.contains("no name left near its file") && why.contains("loose.txt"), "{why}");
    engine.stop().await;
}

/// As a record has them, before its drive is asked.
#[test]
fn no_path_leads_out_of_the_torrents_folder_before_its_drive_is_asked() {
    let of = |name: &str, path: &str| super::super::odd::torrent(Some(name), &[(path, PIECE, false)]);
    let mut out = Vec::new();
    for (name, path) in
        [("pack", "D:/Torrents/other/x.exe"), ("pack", "sub/C:/x"), ("pack", "a:b"), ("a/C:/x", "f"), ("C:", "f"), ("a:b/c:d", "f")]
    {
        let info = super::super::store::Info::parse(&of(name, path)).unwrap();
        let destination = AbsolutePath::new("D:\\Torrents").unwrap();
        let mut record = super::super::store::Record::new("00".repeat(20), 0, None, destination, Vec::new(), lifecycle::Wants::Stop);
        record.info = Some(info);
        let (own, paths) = (record.own_folder(), record.own_paths());
        let own_in = own.as_ref().is_some_and(|own| own.starts_with("D:\\Torrents") && own != Path::new("D:\\Torrents"));
        if !own_in || !paths.iter().all(|p| p.starts_with(own.as_ref().unwrap())) {
            out.push((name, path, own, paths));
        }
    }
    assert!(out.is_empty(), "{out:#?}");
}

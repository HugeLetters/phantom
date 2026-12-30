//! #1656: a file Phantom can't look at (its folder locked, a read error) isn't gone. The files here are in `pack/sub`,
//! whose permissions are taken away.

use std::os::unix::fs::PermissionsExt;

use super::checks::bytes;
use super::deny::{refusal_of, trashed};
use super::moving::move_to;
use super::*;

const PIECE: usize = 16384;

/// A folder nobody may look into, till it's dropped.
struct Locked(PathBuf);

impl Locked {
    fn new(folder: &Path) -> Self {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o000)).unwrap();
        Self(folder.to_owned())
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// A torrent of `a.bin` and `sub/b.bin`, sharing no piece, downloaded and Seeding.
struct Pack {
    _seeder: Arc<librqbit::Session>,
    engine: Engine,
    id: u64,
    bytes: [Vec<u8>; 2],
    paths: [PathBuf; 2],
}

impl Pack {
    async fn seeding(dir: &Path) -> Self {
        let seeded = dir.join("seed/pack");
        std::fs::create_dir_all(seeded.join("sub")).unwrap();
        let bytes = [bytes(3 * PIECE, 3), bytes(3 * PIECE, 5)];
        std::fs::write(seeded.join("a.bin"), &bytes[0]).unwrap();
        std::fs::write(seeded.join("sub/b.bin"), &bytes[1]).unwrap();
        let (seeder, torrent, _, _) = seed(dir, &seeded, PIECE as u32).await;
        let engine = engine(dir).await;
        let id = add(&engine, &dir.join("downloads"), AddSource::TorrentFile(torrent), false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        settled(&engine).await;
        Self { _seeder: seeder, engine, id, bytes, paths: [file(dir, "a.bin"), file(dir, "sub/b.bin")] }
    }

    /// Whether both files are at their paths, whole.
    fn whole(&self) -> bool {
        self.paths.iter().zip(&self.bytes).all(|(path, bytes)| std::fs::read(path).is_ok_and(|now| now == *bytes))
    }

    /// What the torrent shows while it can't look into `folder`.
    fn cant_open(folder: &Path) -> Status {
        Status::DestinationUnavailable { reason: Unavailable::NoPermission { path: AbsolutePath::new(folder).unwrap() } }
    }
}

/// A file it gets: the torrent stops, says which folder it can't open, and refuses whatever would take the file for gone.
/// It goes on by itself, checking nothing, once the folder can be opened, after a restart too.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_cant_be_looked_at_stops_its_torrent_and_isnt_gone() {
    side_by_side(2, [false, true], |restarts| async move {
        let temp = temp();
        let dir = temp.path();
        let mut pack = Pack::seeding(dir).await;
        let id = pack.id;
        let sub = dir.join("downloads/pack/sub");
        let to = dir.join("moved");
        std::fs::create_dir(&to).unwrap();
        if restarts {
            pack.engine.stop().await;
        }
        let locked = Locked::new(&sub);
        if restarts {
            pack.engine = engine(dir).await;
        }
        let engine = &pack.engine;
        wait_for(engine, id, Pack::cant_open(&sub)).await;
        for command in [TorrentCommand::Resume, TorrentCommand::Check, move_to(&to), TorrentCommand::Delete] {
            let refused = refusal_of(engine.command(id, command.clone()).await.expect_err("it can't be seen"));
            assert!(matches!(refused, TorrentRefusal::DestinationUnavailable { .. }), "{command:?}: {refused:?}");
        }
        settled(engine).await;
        assert_eq!(find(engine, id).await.status, Pack::cant_open(&sub));
        let checks = engine.inspect(move |a| a.torrents[&id].rechecked).await;
        drop(locked);
        wait_for(engine, id, Status::Seeding).await;
        settled(engine).await;
        assert_eq!(engine.inspect(move |a| a.torrents[&id].rechecked).await, checks, "nobody touched it");
        assert!(pack.whole() && trashed(dir).is_empty() && !to.join("pack").exists(), "each file is where it was");
        engine.stop().await;
    })
    .await;
}

/// A file set Off: the torrent runs on, and the file stays its own (rule 6), so a Delete takes it once it can be seen.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_that_cant_be_looked_at_isnt_let_go_of() {
    let temp = temp();
    let dir = temp.path();
    let pack = Pack::seeding(dir).await;
    let (engine, id) = (&pack.engine, pack.id);
    let b = index_of(engine, id, "sub/b.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![b], priority: Priority::Off }).await.unwrap();
    settled(engine).await;
    let had = files_on(engine, id).await;
    let locked = Locked::new(&dir.join("downloads/pack/sub"));
    settled(engine).await;
    assert_eq!(find(engine, id).await.status, Status::Seeding);
    assert_eq!(files_on(engine, id).await, had, "it has what it had");
    drop(locked);
    settled(engine).await;
    let stubs = engine.inspect(move |a| a.torrents[&id].record.stubs.clone()).await;
    assert!(stubs.is_empty() && files_on(engine, id).await == had && pack.whole());
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(eventually(20, || !dir.join("downloads/pack").exists()).await, "a file of its own is left behind");
    assert_eq!(trashed(dir).len(), 2);
    engine.stop().await;
}

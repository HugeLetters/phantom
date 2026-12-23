//! A folder inside a torrent's folder that is a volume of its own (#1352): no file is renamed across its
//! edge, and the refusal names that folder. A real volume, an image `hdiutil` makes.

use proto::{CantUndo, FilePath, NotMoved, NotPlaced, Refusal};

use super::moving::{bytes_in, move_to, moved};
use super::renaming::rename;
use super::*;

/// Detaches the volume mounted at its path when dropped.
struct Mounted(PathBuf);

impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = std::panic::catch_unwind(|| hdiutil(&["detach", "-quiet", "-force", self.0.to_str().unwrap()]));
    }
}

/// Mounts a new, empty volume at `at`, out of Finder's sight. None where the runner can't.
fn mount(dir: &Path, at: &Path) -> Option<Mounted> {
    let image = dir.join("inside.dmg");
    attach(&["create", "-quiet", "-size", "64m", "-fs", "APFS", "-volname", "PxTest1352", image.to_str().unwrap()])?;
    attach(&["attach", "-quiet", "-nobrowse", "-mountpoint", at.to_str().unwrap(), image.to_str().unwrap()])?;
    Some(Mounted(at.to_owned()))
}

fn place(index: usize, path: &str) -> TorrentCommand {
    TorrentCommand::PlaceFiles { to: [(index, FilePath::new(path).unwrap())].into(), clash: None }
}

/// A seeding `pack` whose b.bin is at `S1/b.bin`, with S1 then made a volume holding it. None where the
/// runner can't mount one.
async fn pack_with_a_volume(dir: &Path) -> Option<(Engine, u64, Mounted)> {
    let downloads = dir.join("downloads");
    let engine = engine(dir).await;
    let id = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let b = index_of(&engine, id, "b.bin").await;
    engine.command(id, place(b, "S1/b.bin")).await.unwrap();
    moved(&engine, id).await;
    engine.stop().await;
    let s1 = downloads.join("pack/S1");
    std::fs::rename(s1.join("b.bin"), dir.join("b.bin")).unwrap();
    let volume = mount(dir, &s1)?;
    std::fs::copy(dir.join("b.bin"), s1.join("b.bin")).unwrap();
    let engine = super::engine(dir).await;
    wait_for(&engine, id, Status::Seeding).await;
    Some((engine, id, volume))
}

fn volume_at(dir: &Path) -> NotMoved {
    NotMoved::OtherVolume { path: AbsolutePath::new(dir.join("downloads/pack/S1")).unwrap() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_and_a_move_back_refused_at_a_volume_inside_the_torrents_folder_name_that_folder() {
    let dir = temp();
    let Some((engine, id, _volume)) = pack_with_a_volume(dir.path()).await else { return };
    let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "S1/b.bin").await);
    let downloads = dir.path().join("downloads");
    let before = bytes_in(&downloads);

    // Out of the volume, and into it.
    for command in [place(b, "b.bin"), place(a, "S1/a.bin")] {
        let (_, why) = refusal(engine.command(id, command).await);
        let TorrentRefusal::NotPlaced { why: NotPlaced::Failed { why }, .. } = why else { panic!("{why:?}") };
        assert_eq!(why, volume_at(dir.path()));
        moved(&engine, id).await;
        assert_eq!(bytes_in(&downloads), before);
    }

    // A Move copies off the volume, which stays; the Move back onto it is refused.
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;
    let (_, why) = refusal(engine.command(id, move_to(&downloads)).await);
    let TorrentRefusal::NotMoved { why, .. } = why else { panic!("{why:?}") };
    assert_eq!(why, volume_at(dir.path()));
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undo_of_a_rename_refused_at_a_volume_inside_the_torrents_folder_names_that_folder() {
    let dir = temp();
    let Some((engine, id, _volume)) = pack_with_a_volume(dir.path()).await else { return };
    engine.command(id, rename("New")).await.unwrap();
    moved(&engine, id).await;
    let refused = engine.undo().await;
    let Err(Failure::Refused(Refusal::Undo { why: CantUndo::Refused { refusal }, .. })) = refused else { panic!("{refused:?}") };
    let Refusal::Torrent { why: TorrentRefusal::NotRenamed { why, .. }, .. } = *refusal else { panic!("{refusal:?}") };
    assert_eq!(why, volume_at(dir.path()));
    engine.stop().await;
}

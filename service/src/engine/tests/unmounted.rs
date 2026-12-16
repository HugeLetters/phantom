//! A mount point nothing is mounted at, its folder an empty one of the disk above (Linux: `/mnt/nas`). The mounts
//! are pretended (`platform::pretend`).

use proto::{Action, Priority, Unavailable};

use super::super::drives;
use super::moving::move_to;
use super::*;
use crate::platform::{Pretend, pretend};

/// A drive that stays a folder when it's out.
struct Nas {
    at: PathBuf,
    mounts: Pretend,
}

impl Nas {
    /// Plugged in at `at`.
    fn new(at: PathBuf) -> Self {
        std::fs::create_dir_all(&at).unwrap();
        let nas = Self { mounts: pretend(at.parent().unwrap()), at };
        nas.mounts.set(&[&nas.at], &[&nas.at]);
        nas
    }

    fn unplug(&self) {
        self.mounts.set(&[], &[&self.at]);
        take_away(&self.at);
        std::fs::create_dir(&self.at).unwrap();
    }

    /// Plugs it in again. Nothing was made in its place.
    fn plug(&self) {
        std::fs::remove_dir(&self.at).expect("the empty folder stayed empty");
        bring_back(&self.at);
        self.mounts.set(&[&self.at], &[&self.at]);
    }

    fn out(&self) -> Unavailable {
        Unavailable::DriveNotConnected { name: self.at.file_name().unwrap().to_string_lossy().into_owned() }
    }
}

/// With the drive out its torrents are Destination unavailable, not Missing files: none downloads into the empty
/// folder, nothing can be asked of them, and they come back as they were. After a restart too.
#[tokio::test(flavor = "multi_thread")]
async fn the_empty_folder_of_a_drive_thats_out_isnt_taken_for_the_drive() {
    let dir = temp();
    let nas = Nas::new(dir.path().join("downloads"));
    let mut engine = engine(dir.path()).await;
    let whole = add(&engine, &nas.at, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, whole, Status::Seeding).await;
    let off = index_of(&engine, whole, "c.bin").await;
    engine.command(whole, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    // Never ran: it has no file to miss.
    let new = add(&engine, &nas.at, torrent_file("new.bin"), true).await.unwrap().id;
    wait_for(&engine, new, Status::Paused).await;
    let before = files_on(&engine, whole).await;

    for restart in [false, true] {
        if restart {
            engine.stop().await;
        }
        nas.unplug();
        if restart {
            engine = super::engine(dir.path()).await;
        }
        let out = Status::DestinationUnavailable { reason: nas.out() };
        for id in [whole, new] {
            wait_for(&engine, id, out.clone()).await;
            for (action, command) in [
                (Action::Resume, TorrentCommand::Resume),
                (Action::Delete, TorrentCommand::Delete),
                (Action::Move, move_to(&elsewhere(dir.path()))),
            ] {
                let refused = refusal(engine.command(id, command).await);
                assert_eq!(refused, (id, TorrentRefusal::DestinationUnavailable { action, reason: nas.out() }));
            }
        }
        assert_eq!(Destination::parse(AbsolutePath::new(&nas.at).unwrap()), Err(nas.out()), "nothing is added there");
        settled(&engine).await;
        assert_eq!(std::fs::read_dir(&nas.at).unwrap().count(), 0, "nothing was made in the empty folder");

        nas.plug();
        wait_for(&engine, whole, Status::Seeding).await;
        wait_for(&engine, new, Status::Paused).await;
        assert_eq!(files_on(&engine, whole).await, before, "as it was, the file set Off too");
    }
    engine.stop().await;
}

/// The drive, not each destination on it, is what stops answering (#835) and what librqbit's limits are for (#1135).
#[test]
fn destinations_on_a_drive_share_it_wherever_its_mounted() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    let (nas, other) = (dir.join("nas"), dir.join("other"));
    let mounts = pretend(&dir);
    for mounted in [&[nas.as_path()][..], &[]] {
        mounts.set(mounted, &[&nas]);
        assert_eq!(drives::name(&nas.join("films")), drives::name(&nas.join("music")));
        assert_ne!(drives::name(&nas.join("films")), drives::name(&other));
    }
    let patience = drives::Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_secs(60) };
    let _stall = drives::silence(&nas, patience);
    let on = nas.clone();
    assert!(drives::ask(&nas.join("films"), move || drives::wait_if_silenced(&on)).is_err(), "silent");
    assert!(drives::ask(&nas.join("music"), || ()).is_err(), "and so for every folder on it");
    assert!(drives::ask(&other, || ()).is_ok());
}

//! #1929, rule 10: a torrent stopped for one of its files starts again with that file dealt with. Whatever the person does
//! to start it, its other files are compared with their notes first, as for a Resume (`Actor::out_if_edited`): one edited
//! while it was stopped is the person's (rules 1 and 2), and stops it instead of being downloaded over.

use proto::FilePath;

use super::checks::pack;
use super::deny::trashed;
use super::*;

const PIECE: usize = 16384;

/// What makes the torrent, stopped for a.bin, start, or might.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    Off,
    /// The same, rule 6's read of a.bin never over.
    OffUnread,
    /// Of a.bin gone: Missing files.
    OffMissing,
    /// Set Off by ⌘Z of its Normal.
    UndoneNormal,
    /// Set Off as it goes to the Trash.
    Trashed,
    /// A file gone set Normal again, its torrent paused.
    Normal,
    Replace,
    /// a.bin, renamed by hand, placed where it went.
    Place,
    Rename,
    DriveBack,
    Limit,
    /// Quit and started, the edit between.
    Restart,
}

const EVERY: [By; 12] = [
    By::Off,
    By::OffUnread,
    By::OffMissing,
    By::UndoneNormal,
    By::Trashed,
    By::Normal,
    By::Replace,
    By::Place,
    By::Rename,
    By::DriveBack,
    By::Limit,
    By::Restart,
];

/// A torrent of a.bin, whole, and b.bin, its first piece had and the rest still to come, which a peer sends once
/// it's let.
struct Started {
    engine: Engine,
    seeder: Arc<librqbit::Session>,
    id: u64,
    a: usize,
    /// What b.bin is in the torrent.
    whole: Vec<u8>,
}

async fn started(dir: &Path) -> Started {
    let (seeder, source, a, b) = pack(dir).await;
    // Nothing comes yet.
    seeder.ratelimits.set_upload_bps(std::num::NonZeroU32::new(128));
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(file(dir, "a.bin"), &a).unwrap();
    let half = [&b[..PIECE], &[0; 2 * PIECE]].concat();
    std::fs::write(file(dir, "b.bin"), half).unwrap();
    let engine = engine(dir).await;
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Downloading).await;
    settled(&engine).await;
    Started { a: index_of(&engine, id, "a.bin").await, engine, seeder, id, whole: b }
}

impl Started {
    async fn set(&self, priority: Priority) {
        self.engine.command(self.id, TorrentCommand::SetPriority { files: vec![self.a], priority }).await.unwrap();
    }

    /// Stops the torrent for a.bin, as `by` wants it.
    async fn stops(&self, dir: &Path, by: By) {
        let a = file(dir, "a.bin");
        let cut = || std::fs::OpenOptions::new().write(true).open(&a).unwrap().set_len(5).unwrap();
        match by {
            By::DriveBack => {
                take_away(&dir.join("downloads"));
                return until(&self.engine, self.id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
            }
            By::Restart => return self.engine.stop().await,
            By::OffMissing => std::fs::remove_file(&a).unwrap(),
            By::Place => std::fs::rename(&a, file(dir, "moved.bin")).unwrap(),
            By::UndoneNormal => {
                self.set(Priority::Off).await;
                self.set(Priority::Normal).await;
                cut();
            }
            By::Normal => {
                self.set(Priority::Off).await;
                std::fs::remove_file(&a).unwrap();
                return self.engine.command(self.id, TorrentCommand::Pause).await.unwrap();
            }
            _ => cut(),
        }
        until(&self.engine, self.id, |s| matches!(s, Status::FilesDontMatch | Status::MissingFiles)).await;
        // What librqbit wrote is noted: what's changed from here on is the person's.
        let id = self.id;
        until_actor(&self.engine, "its files are noted", move |a| !a.torrents[&id].being_noted()).await;
    }

    async fn starts(&mut self, dir: &Path, by: By) {
        let (engine, id) = (&self.engine, self.id);
        match by {
            By::Off | By::OffUnread | By::OffMissing => self.set(Priority::Off).await,
            By::UndoneNormal => drop(engine.undo().await.unwrap()),
            By::Trashed => engine.command(id, TorrentCommand::TrashFiles { files: vec![self.a] }).await.unwrap(),
            By::Normal => self.set(Priority::Normal).await,
            By::Replace => engine.command(id, TorrentCommand::Replace { keep: Default::default(), asked: None }).await.unwrap(),
            By::Place => {
                let to = [(self.a, FilePath::new("moved.bin").unwrap())].into();
                engine.command(id, TorrentCommand::PlaceFiles { to, clash: None }).await.unwrap();
            }
            By::Rename => {
                let name = proto::FileName::new("renamed").unwrap();
                engine.command(id, TorrentCommand::Rename { name, clash: None }).await.unwrap();
            }
            By::DriveBack => bring_back(&dir.join("downloads")),
            By::Limit => {
                let time = Some((Duration::from_secs(3600), proto::SeedTime::new(60).unwrap()));
                let limits = lifecycle::seeding::Limits { ratio: None, time };
                engine.actor.send(super::super::actor::Message::Seeding(limits)).await.unwrap();
            }
            By::Restart => self.engine = super::engine(dir).await,
        }
    }
}

/// b.bin edited where nothing was downloaded yet, its length as it was, right before the torrent is started.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_while_its_torrent_was_stopped_for_another_is_never_downloaded_over() {
    side_by_side(4, EVERY, |by| async move {
        let dir = temp_taken_out();
        let mut torrent = started(dir.path()).await;
        torrent.stops(dir.path(), by).await;
        // Where it's now: a destination taken away has its files elsewhere.
        let b = if by == By::DriveBack { dir.path().join("downloads.away/pack/b.bin") } else { file(dir.path(), "b.bin") };
        use crate::platform::fs::FileExt;
        std::fs::OpenOptions::new().write(true).open(&b).unwrap().write_all_at(&[0xee; PIECE], 2 * PIECE as u64).unwrap();
        let edited = std::fs::read(&b).unwrap();
        torrent.seeder.ratelimits.set_upload_bps(None);
        let reads = Opens(Arc::default());
        if by == By::OffUnread {
            reads.0.hold(true);
            let held = reads.0.clone();
            torrent.engine.inspect(|a| a.hooks.off_reads = held).await;
        }
        torrent.starts(dir.path(), by).await;
        let b = if by == By::Rename { dir.path().join("downloads/renamed/b.bin") } else { file(dir.path(), "b.bin") };
        let (engine, id) = (&torrent.engine, torrent.id);
        // Seeding: downloaded over.
        until(engine, id, |s| matches!(s, Status::FilesDontMatch | Status::Seeding)).await;
        settled(engine).await;
        let b = if b.exists() { b } else { file(dir.path(), "b.bin") };
        assert!(std::fs::read(&b).unwrap() == edited, "{by:?}: the person's edit was downloaded over");
        assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "{by:?}");
        assert!(!trashed(dir.path()).contains(&edited), "{by:?}");
        engine.stop().await;
    })
    .await;
}

/// Nobody edited b.bin: no file is read again, and the torrent goes on at once, its peer sending the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_started_by_setting_its_bad_file_off_reads_nothing_nobody_edited() {
    side_by_side(2, [By::Off, By::OffMissing], |by| async move {
        let dir = temp();
        let mut torrent = started(dir.path()).await;
        torrent.stops(dir.path(), by).await;
        torrent.seeder.ratelimits.set_upload_bps(None);
        torrent.starts(dir.path(), by).await;
        let (engine, id) = (&torrent.engine, torrent.id);
        wait_for(engine, id, Status::Seeding).await;
        assert!(std::fs::read(file(dir.path(), "b.bin")).unwrap() == torrent.whole, "{by:?}");
        assert_eq!(engine.inspect(move |a| a.torrents[&id].rechecked).await, 0, "{by:?}: read again");
        engine.stop().await;
    })
    .await;
}

/// Rules 1, 2 and 10: b.bin is edited and a.bin set Off while their drive doesn't answer, so the Off can't wait for a
/// look. Once the drive is back, slow at first as one that wakes, the start goes by the look from before the edit, and
/// b.bin is downloaded over.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_as_its_drive_was_silent_is_never_downloaded_over_once_its_back() {
    use super::super::drives::{Patience, silence};
    side_by_side(2, [By::Off, By::UndoneNormal], |by| async move {
        let dir = temp();
        let mut torrent = started(dir.path()).await;
        torrent.stops(dir.path(), by).await;
        settled(&torrent.engine).await;
        let unavailable_after = Duration::from_secs(60);
        let drive = silence(&dir.path().join("downloads"), Patience { wait: Duration::from_millis(200), unavailable_after });
        use crate::platform::fs::FileExt;
        let b = file(dir.path(), "b.bin");
        std::fs::OpenOptions::new().write(true).open(&b).unwrap().write_all_at(&[0xee; PIECE], 2 * PIECE as u64).unwrap();
        let edited = std::fs::read(&b).unwrap();
        torrent.seeder.ratelimits.set_upload_bps(None);
        torrent.starts(dir.path(), by).await;
        drive.slow(Duration::from_millis(150));
        drive.waited_for(Patience { wait: Duration::from_secs(20), unavailable_after });
        drive.answers(true);
        let (engine, id) = (&torrent.engine, torrent.id);
        // A look made since has landed.
        size_checks(engine, 2).await;
        until(engine, id, |s| matches!(s, Status::FilesDontMatch | Status::Seeding)).await;
        settled(engine).await;
        assert!(std::fs::read(&b).unwrap() == edited, "{by:?}: the person's edit was downloaded over");
        assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "{by:?}");
        engine.stop().await;
    })
    .await;
}

//! Rule 10: what a person changes once a torrent was stopped is never taken for the torrent's, however slowly its drive
//! answers (`actor/noting.rs`).

use std::os::unix::fs::FileExt;

use super::super::drives::{self, Patience, Silence};
use super::start::{Ticks, engine_at};
use super::*;

/// A torrent that downloads, c.bin half had, in `one/`.
struct Half {
    engine: Engine,
    id: u64,
    folder: PathBuf,
    gate: Arc<super::super::files::Gate>,
    _opens: Opens,
}

async fn half(dir: &Path) -> Half {
    let gate = Arc::new(super::super::files::Gate::default());
    let folder = dir.join("one");
    let source = complete_torrent_in(dir, "one", 7).await;
    write(&folder, &[0; PIECE], PIECE);
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    let id = add_to(&engine, source, false, &folder).await.unwrap().id;
    wait_for(&engine, id, Status::Downloading).await;
    settled(&engine).await;
    Half { engine, id, folder, _opens: Opens(gate.clone()), gate }
}

fn write(folder: &Path, bytes: &[u8], at: usize) {
    std::fs::OpenOptions::new().write(true).open(folder.join("pack/c.bin")).unwrap().write_all_at(bytes, at as u64).unwrap();
}

impl Half {
    /// Its drive answers no more, but for the folder itself if `folder_answers`.
    fn hangs(&self, patience: Patience, folder_answers: bool) -> Silence {
        let drive = drives::silence(&self.folder, patience);
        if folder_answers {
            drive.folder_answers();
        }
        drive
    }

    /// The person writes over the half that was had: once Phantom looked at it again, and was started again, the
    /// torrent is checked.
    async fn an_edit_is_checked(self, dir: &Path, drive: Option<Silence>) {
        let Self { engine, id, folder, gate, _opens } = self;
        write(&folder, &[0xee; PIECE], 0);
        let hung = drive.is_some();
        drop(drive);
        settled(&engine).await;
        // One whose time wasn't settled as the Pause was answered would be by now, edited.
        if !hung {
            until_actor(&engine, "each note is settled", move |a| {
                super::super::notes::unsettled(&a.torrents[&id].record.notes).next().is_none()
            })
            .await;
        }
        let differs = engine
            .inspect(move |a| {
                let record = &a.torrents[&id].record;
                super::super::notes::start_checks(&record.notes, &record.normal(), &record.paths())
            })
            .await;
        assert!(differs, "the edit was noted as the torrent's");
        engine.stop().await;
        gate.hold(true);
        let engine = engine_at(dir, &gate, Ticks::Usual).await;
        wait_for(&engine, id, Status::Checking).await;
        gate.hold(false);
        engine.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_a_pause_is_answered_is_checked_at_the_next_start() {
    // A drive that answers, one that's silent, and one whose folder alone answers.
    side_by_side(3, [None, Some(false), Some(true)], |hangs| async move {
        let dir = temp();
        let half = half(dir.path()).await;
        let drive = hangs.map(|folder_answers| half.hangs(drives::PATIENCE, folder_answers));
        half.engine.command(half.id, TorrentCommand::Pause).await.unwrap();
        half.an_edit_is_checked(dir.path(), drive).await;
    })
    .await;
}

/// On a file system of coarse times (exFAT) an edit right after the last write could keep the file's time: the Pause is
/// answered past that.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_a_pause_is_answered_is_told_by_its_time_on_a_drive_of_coarse_times() {
    let dir = temp();
    let half = half(dir.path()).await;
    half.engine.inspect(|a| a.coarse = Some(Duration::from_secs(1))).await;
    // As just written.
    write(&half.folder, &[0; PIECE], PIECE);
    half.engine.command(half.id, TorrentCommand::Pause).await.unwrap();
    half.an_edit_is_checked(dir.path(), None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quit_right_behind_a_pause_notes_what_was_written() {
    let dir = temp();
    let half = half(dir.path()).await;
    let pause = tokio::spawn(half.engine.command_later(half.id, TorrentCommand::Pause));
    wait_for(&half.engine, half.id, Status::Paused).await;
    half.engine.stop().await;
    pause.await.unwrap().unwrap();
    let engine = engine_at(dir.path(), &half.gate, Ticks::Usual).await;
    assert_eq!(find(&engine, half.id).await.status, Status::Paused, "nothing changed: no check");
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_shows_at_once_and_only_its_own_torrent_waits_for_its_drive() {
    let dir = temp();
    let half = half(dir.path()).await;
    let began = std::time::Instant::now();
    let elsewhere = add(&half.engine, &dir.path().join("other"), torrent_file("other"), true).await.unwrap().id;
    settled(&half.engine).await;
    // Longer than the test takes.
    let drive = half.hangs(Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(120) }, true);
    let mut pause = tokio::spawn(half.engine.command_later(half.id, TorrentCommand::Pause));
    wait_for(&half.engine, half.id, Status::Paused).await;
    let mut resume = tokio::spawn(half.engine.command_later(half.id, TorrentCommand::Resume));
    half.engine.command(elsewhere, TorrentCommand::Resume).await.unwrap();
    assert!(unanswered(&mut pause).await, "its files aren't noted yet: {:?}, {:?}", began.elapsed(), drive.who_waited());
    assert!(unanswered(&mut resume).await, "nor may anything write into them");
    drop(drive);
    pause.await.unwrap().unwrap();
    resume.await.unwrap().unwrap();
    half.engine.stop().await;
}

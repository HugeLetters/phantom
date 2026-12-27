//! Rule 10: what a person changes once a torrent was stopped is never taken for the torrent's, however slowly its drive
//! answers (`actor/noting.rs`).

use std::os::unix::fs::FileExt;

use super::super::drives::{self, Patience, Silence};
use super::start::{Ticks, engine_at, written};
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

/// Longer than a test takes.
const LONG: Patience = Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(120) };

/// The status torrent `id` shows as what librqbit wrote before a stop is being noted.
async fn status_while_noted(engine: &Engine, id: u64) -> Status {
    until_actor(engine, "it's being noted", move |a| a.torrents[&id].being_noted()).await;
    find(engine, id).await.status
}

async fn until_status(engine: &Engine, id: u64, want: impl Fn(&Status) -> bool) {
    let mut published = engine.subscribe();
    let shows = async {
        while !want(&find(engine, id).await.status) {
            published.changed().await.unwrap()
        }
    };
    if tokio::time::timeout(Duration::from_secs(20), shows).await.is_err() {
        panic!("it never shows: {:?}", find(engine, id).await);
    }
}

/// Whether a file of torrent `id` isn't as its note keeps it: the next start checks it.
async fn differs(engine: &Engine, id: u64) -> bool {
    engine
        .inspect(move |a| {
            let record = &a.torrents[&id].record;
            super::super::notes::start_checks(&record.notes, &record.normal(), &record.paths())
        })
        .await
}

fn write(folder: &Path, bytes: &[u8], at: usize) {
    write_into(folder, "c.bin", bytes, at);
}

fn write_into(folder: &Path, name: &str, bytes: &[u8], at: usize) {
    std::fs::OpenOptions::new().write(true).open(folder.join("pack").join(name)).unwrap().write_all_at(bytes, at as u64).unwrap();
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

    /// [`status_while_noted`] of its torrent.
    async fn status_while_noted(&self) -> Status {
        status_while_noted(&self.engine, self.id).await
    }

    /// The person writes over the half that was had: once Phantom looked at it again, and was started again, the
    /// torrent is checked.
    async fn an_edit_is_checked(self, dir: &Path, drive: Option<Silence>) {
        write(&self.folder, &[0xee; PIECE], 0);
        let hung = drive.is_some();
        drop(drive);
        self.the_next_start_checks(dir, hung).await;
    }

    /// The edit just made is told so, its drive `hung` as it was made or not.
    async fn the_next_start_checks(self, dir: &Path, hung: bool) {
        let Self { engine, id, gate, _opens, .. } = self;
        settled(&engine).await;
        // One whose time wasn't settled as the Pause was answered would be by now, edited.
        if !hung {
            until_actor(&engine, "each note is settled", move |a| {
                super::super::notes::unsettled(&a.torrents[&id].record.notes).next().is_none()
            })
            .await;
        }
        assert!(differs(&engine, id).await, "the edit was noted as the torrent's");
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
    let drive = half.hangs(LONG, true);
    let pause = tokio::spawn(half.engine.command_later(half.id, TorrentCommand::Pause));
    assert_eq!(half.status_while_noted().await, Status::Downloading);
    let stop = half.engine.stop();
    drop(drive);
    stop.await;
    pause.await.unwrap().unwrap();
    let engine = engine_at(dir.path(), &half.gate, Ticks::Usual).await;
    assert_eq!(find(&engine, half.id).await.status, Status::Paused, "nothing changed: no check");
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_shows_once_its_files_are_noted_and_only_its_own_torrent_waits_for_its_drive() {
    let dir = temp();
    let half = half(dir.path()).await;
    let elsewhere = add(&half.engine, &dir.path().join("other"), torrent_file("other"), true).await.unwrap().id;
    settled(&half.engine).await;
    let drive = half.hangs(LONG, true);
    let mut pause = tokio::spawn(half.engine.command_later(half.id, TorrentCommand::Pause));
    assert_eq!(half.status_while_noted().await, Status::Downloading);
    let id = half.id;
    assert!(half.engine.inspect(move |a| a.torrents[&id].stopped()).await, "the transfer stops at once");
    let mut resume = tokio::spawn(half.engine.command_later(half.id, TorrentCommand::Resume));
    half.engine.command(elsewhere, TorrentCommand::Resume).await.unwrap();
    assert!(unanswered(&mut pause).await, "its files aren't noted yet: {:?}", drive.who_waited());
    assert!(unanswered(&mut resume).await, "nor may anything write into them");
    drop(drive);
    pause.await.unwrap().unwrap();
    resume.await.unwrap().unwrap();
    half.engine.stop().await;
}

/// A stop at a seeding limit shows as a Pause does. Its times are never settled, so there's something to note.
#[tokio::test(flavor = "multi_thread")]
async fn a_seeding_limit_shows_once_the_files_are_noted() {
    let dir = temp();
    let folder = dir.path().join("one");
    let source = complete_torrent_in(dir.path(), "one", 7).await;
    let engine = engine(dir.path()).await;
    engine.inspect(|a| a.coarse = Some(Duration::from_secs(3600))).await;
    let id = add_to(&engine, source, false, &folder).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    engine.inspect(|a| a.coarse = Some(Duration::from_millis(1))).await;
    let drive = drives::silence(&folder, LONG);
    drive.folder_answers();
    let time = Some((Duration::from_millis(1), proto::SeedTime::new(1).unwrap()));
    engine.actor.send(super::super::actor::Message::Seeding(lifecycle::seeding::Limits { ratio: None, time })).await.unwrap();
    let shown = status_while_noted(&engine, id).await;
    drop(drive);
    assert_eq!(shown, Status::Seeding);
    until_status(&engine, id, |status| matches!(status, Status::Done { reached: Some(_) })).await;
    engine.stop().await;
}

/// A Pause behind a step that waits for its look isn't carried out yet: librqbit writes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_behind_a_step_that_waits_for_the_drive_doesnt_show_while_the_torrent_runs() {
    let dir = temp();
    let half = half(dir.path()).await;
    let (id, engine) = (half.id, &half.engine);
    let drive = half.hangs(LONG, true);
    let files = vec![index_of(engine, id, "c.bin").await];
    let set = tokio::spawn(engine.command_later(id, TorrentCommand::SetPriority { files, priority: Priority::High }));
    until_actor(engine, "it waits for its look", move |a| a.awaits_look(id)).await;
    let pause = tokio::spawn(engine.command_later(id, TorrentCommand::Pause));
    until_actor(engine, "the Pause came", move |a| a.steps_on(id) == 2).await;
    let shown = find(engine, id).await.status;
    drop(drive);
    assert_eq!(shown, Status::Downloading);
    set.await.unwrap().unwrap();
    pause.await.unwrap().unwrap();
    wait_for(engine, id, Status::Paused).await;
    engine.stop().await;
}

/// The person edits as soon as the torrent shows as stopped, its drive slow to answer or of coarse times: the edit is
/// told from what was written.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_a_pause_shows_is_checked_at_the_next_start() {
    side_by_side(2, [false, true], |coarse| async move {
        let dir = temp();
        let half = half(dir.path()).await;
        let (engine, id) = (&half.engine, half.id);
        let drive = if coarse {
            engine.inspect(|a| a.coarse = Some(Duration::from_secs(1))).await;
            // As just written.
            write(&half.folder, &[0; PIECE], PIECE);
            None
        } else {
            Some(half.hangs(LONG, false))
        };
        let pause = tokio::spawn(engine.command_later(id, TorrentCommand::Pause));
        // Edited while the drive doesn't answer, if it shows as stopped then.
        let early = !coarse && half.status_while_noted().await == Status::Paused;
        let drive = drive.filter(|_| early);
        wait_for(engine, id, Status::Paused).await;
        write(&half.folder, &[0xee; PIECE], 0);
        drop(drive);
        pause.await.unwrap().unwrap();
        half.the_next_start_checks(dir.path(), false).await;
    })
    .await;
}

/// The same with 400 pieces, of which librqbit's own sample at a start seldom has the edited one.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_a_pause_shows_never_counts_as_downloaded_after_a_restart() {
    const PIECES: usize = 400;
    side_by_side(5, 0..5, |_| async move {
        let dir = temp();
        let dir = dir.path();
        let folder = dir.join("one");
        let pack = folder.join("pack");
        std::fs::create_dir_all(&pack).unwrap();
        let bytes: Vec<u8> = (0..PIECES * PIECE).map(|n| (n * 7 + n / PIECE * 13 + 1) as u8 | 1).collect();
        std::fs::write(pack.join("c.bin"), &bytes).unwrap();
        std::fs::write(pack.join("d.bin"), vec![5; PIECE]).unwrap();
        let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(PIECE as u32) };
        let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
        let torrent = librqbit::create_torrent(&pack, options, &spawner).await.unwrap().as_bytes().unwrap().to_vec();
        // Its last piece isn't had.
        write(&folder, &[0; PIECE], (PIECES - 1) * PIECE);
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let engine = engine_at(dir, &gate, Ticks::Usual).await;
        let id = add_to(&engine, AddSource::TorrentFile(torrent), false, &folder).await.unwrap().id;
        wait_for(&engine, id, Status::Downloading).await;
        settled(&engine).await;
        let had = files_on(&engine, id).await;
        let drive = drives::silence(&folder, LONG);
        let pause = tokio::spawn(engine.command_later(id, TorrentCommand::Pause));
        let early = status_while_noted(&engine, id).await == Status::Paused;
        let drive = early.then_some(drive);
        wait_for(&engine, id, Status::Paused).await;
        write(&folder, &[0xee; PIECE], 100 * PIECE);
        drop(drive);
        pause.await.unwrap().unwrap();
        settled(&engine).await;
        engine.stop().await;
        gate.hold(true);
        let engine = engine_at(dir, &gate, Ticks::Usual).await;
        settled(&engine).await;
        let trusted = find(&engine, id).await.status == Status::Paused && files_on(&engine, id).await == had;
        gate.hold(false);
        engine.stop().await;
        assert!(!trusted, "the edited piece counts as downloaded, with no Check");
    })
    .await;
}

/// A file whose time wasn't settled as a Pause couldn't note it, edited after: no later look settles its note.
#[tokio::test(flavor = "multi_thread")]
async fn no_look_settles_the_note_of_a_file_a_pause_couldnt_note() {
    let dir = temp();
    let half = half(dir.path()).await;
    let id = half.id;
    half.engine.inspect(|a| a.coarse = Some(Duration::from_secs(3600))).await;
    write(&half.folder, &[0; PIECE], PIECE);
    settled(&half.engine).await;
    let unsettled = half.engine.inspect(move |a| super::super::notes::unsettled(&a.torrents[&id].record.notes).count()).await;
    assert!(unsettled > 0, "a time not settled");
    let drive = half.hangs(drives::PATIENCE, false);
    half.engine.command(id, TorrentCommand::Pause).await.unwrap();
    half.engine.inspect(|a| a.coarse = None).await;
    half.an_edit_is_checked(dir.path(), Some(drive)).await;
}

/// A file whose time still isn't settled past its tick (ahead of the clock here) keeps the note it had: an edit made
/// then isn't noted by a later look.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_whose_time_isnt_settled_isnt_noted_by_a_pause() {
    let dir = temp();
    let half = half(dir.path()).await;
    let ahead = std::time::SystemTime::now() + Duration::from_secs(3600);
    std::fs::OpenOptions::new().write(true).open(half.folder.join("pack/c.bin")).unwrap().set_modified(ahead).unwrap();
    half.engine.command(half.id, TorrentCommand::Pause).await.unwrap();
    half.an_edit_is_checked(dir.path(), None).await;
}

/// A file gone stops the torrent, found by a look begun before librqbit last wrote. That look says nothing of what was
/// written, before the stop notes it or after.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_missing_files_shows_isnt_noted_by_the_look_that_found_them() {
    const FILES: u8 = 20;
    let dir = temp();
    let folder = dir.path().join("one");
    std::fs::create_dir_all(folder.join("pack")).unwrap();
    for n in 0..FILES {
        std::fs::write(folder.join(format!("pack/{n}")), vec![n + 1; 2 * PIECE]).unwrap();
    }
    let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(PIECE as u32) };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let torrent = librqbit::create_torrent(&folder.join("pack"), options, &spawner).await.unwrap().as_bytes().unwrap().to_vec();
    // In the order they're looked at.
    let files = super::super::store::Info::parse(&torrent).unwrap().files;
    let name = |index: usize| files[index].path.file_name().unwrap().to_str().unwrap();
    let (first, last) = (name(0), name(files.len() - 1));
    write_into(&folder, last, &[0; PIECE], PIECE);
    let engine = engine(dir.path()).await;
    let id = add_to(&engine, AddSource::TorrentFile(torrent), false, &folder).await.unwrap().id;
    wait_for(&engine, id, Status::Downloading).await;
    settled(&engine).await;
    let drive = drives::silence(&folder, LONG);
    drive.folder_answers();
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    // As librqbit writes, later than the look began.
    written(&folder.join("pack").join(last));
    std::fs::remove_file(folder.join("pack").join(first)).unwrap();
    // The look after the stop comes to the last long after the stop is noted, and the edit made.
    drive.slow(Duration::from_millis(100));
    drive.answers(true);
    until_status(&engine, id, |status| *status == Status::MissingFiles).await;
    write_into(&folder, last, &[0xee; PIECE], 0);
    drop(drive);
    settled(&engine).await;
    assert!(differs(&engine, id).await, "the edit was noted as the torrent's");
    engine.stop().await;
}

/// librqbit stops the torrent by itself, unable to write, with a look under way that began while it ran.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_an_error_shows_isnt_noted_by_a_look_begun_before_it() {
    use std::os::unix::fs::PermissionsExt;
    // Four blocks, the piece they share two of each: one block sent, whichever comes first, writes the first file alone.
    const LARGE: usize = 4 * PIECE;
    const LEN: usize = 5 * LARGE + LARGE / 2;
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    for (name, by) in [("c.bin", 3), ("d.bin", 5)] {
        std::fs::write(seeded.join(name), (0..LEN).map(|n| (n % 241) as u8 ^ by).collect::<Vec<u8>>()).unwrap();
    }
    let (seeder, torrent, _, _) = seed(dir.path(), &seeded, LARGE as u32).await;
    let engine = engine(dir.path()).await;
    let folder = dir.path().join("downloads");
    let id = add(&engine, &folder, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    // The first is got again, the other Off: the last piece of the first is kept aside for the other, where nothing can be
    // made.
    let first = engine.details(id).await.unwrap().files[0].path.file_name().unwrap().to_str().unwrap().to_owned();
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    std::fs::remove_file(folder.join("pack").join(&first)).unwrap();
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| !matches!(s, Status::Checking | Status::Seeding | Status::Done { .. })).await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![1], priority: Priority::Off }).await.unwrap();
    let aside = super::super::parts::dir(&dir.path().join("data"));
    std::fs::create_dir_all(&aside).unwrap();
    let mode = std::fs::metadata(&aside).unwrap().permissions();
    std::fs::set_permissions(&aside, std::fs::Permissions::from_mode(0o500)).unwrap();
    // One block, and no more till the look is under way.
    seeder.ratelimits.set_upload_bps(std::num::NonZeroU32::new(128));
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&engine, "it runs", move |a| a.torrents[&id].lib.torrent().is_some_and(|t| t.live().is_some())).await;
    settled(&engine).await;
    // The actor asks it once itself, as the Error comes.
    let drive = drives::silence(&folder, Patience { wait: Duration::from_millis(200), ..LONG });
    drive.folder_answers();
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    assert_eq!(find(&engine, id).await.status, Status::Downloading, "it runs still");
    seeder.ratelimits.set_upload_bps(None);
    until_status(&engine, id, |status| matches!(status, Status::Error { .. })).await;
    write_into(&folder, &first, &[0xee; PIECE], 0);
    drop(drive);
    settled(&engine).await;
    let differs = differs(&engine, id).await;
    std::fs::set_permissions(&aside, mode).unwrap();
    assert!(differs, "the edit was noted as the torrent's");
    engine.stop().await;
}

/// A look begun while librqbit wrote into a file says nothing of it once it's set Off: what a person changes of it from
/// then on is theirs (rule 6).
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_file_set_off_isnt_noted_by_a_look_begun_before_it() {
    let dir = temp();
    let half = half(dir.path()).await;
    let (engine, id) = (&half.engine, half.id);
    let c = index_of(engine, id, "c.bin").await;
    let drive = half.hangs(Patience { wait: Duration::from_millis(200), ..LONG }, true);
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Off }).await.unwrap();
    write(&half.folder, &[0xee; PIECE], 0);
    drop(drive);
    until_actor(engine, "the person's file is let go of", move |a| a.torrents[&id].record.stubs.contains(&c)).await;
    engine.stop().await;
}

/// A file whose time wasn't settled as its folder went is edited while it's away: the look that finds the folder back
/// doesn't note it before its pieces are checked again.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_while_the_folder_is_away_isnt_noted_by_the_look_that_finds_it_back() {
    let dir = temp();
    let half = half(dir.path()).await;
    let (engine, id) = (&half.engine, half.id);
    engine.inspect(|a| a.coarse = Some(Duration::from_secs(3600))).await;
    settled(engine).await;
    let away = dir.path().join("away");
    std::fs::rename(&half.folder, &away).unwrap();
    until_status(engine, id, |status| matches!(status, Status::DestinationUnavailable { .. })).await;
    write(&away, &[0xee; PIECE], 0);
    engine.inspect(|a| a.coarse = None).await;
    std::fs::rename(&away, &half.folder).unwrap();
    // None of c.bin's bytes are the torrent's now.
    until_status(engine, id, |status| matches!(status, Status::Downloading | Status::FilesDontMatch)).await;
    assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "the edited piece counts as downloaded");
    engine.stop().await;
}

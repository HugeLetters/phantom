//! Rule 10: what a person changes once a torrent was stopped is never taken for the torrent's, however slowly its drive
//! answers (`actor/noting.rs`).

use crate::platform::fs::FileExt;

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
    half_with(dir, None).await
}

/// [`half`], on a file system whose times tick by `coarse` from the start: none is kept in a note within that.
async fn half_with(dir: &Path, coarse: Option<Duration>) -> Half {
    let gate = Arc::new(super::super::files::Gate::default());
    let folder = dir.join("one");
    let source = complete_torrent_in(dir, "one", 7).await;
    write(&folder, &[0; PIECE], PIECE);
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    engine.inspect(move |a| a.coarse = coarse).await;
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
            super::super::notes::start_checks(&record.notes, &record.normal(), super::super::notes::at_paths(&record.paths()))
        })
        .await
}

/// Whether the note of torrent `id`'s file `index` keeps no time: written lately, or never settled.
async fn unsettled(engine: &Engine, id: u64, index: usize) -> bool {
    engine.inspect(move |a| super::super::notes::unsettled(&a.torrents[&id].record.notes).any(|i| i == index)).await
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
    // Left for the stop to note: no regular look settles them first.
    engine
        .inspect(|a| {
            a.hooks.keeping_held = true;
            a.coarse = Some(Duration::from_millis(1));
        })
        .await;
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

/// A file whose time was never settled as a Pause couldn't note it, edited after: no later look settles its note.
#[tokio::test(flavor = "multi_thread")]
async fn no_look_settles_the_note_of_a_file_a_pause_couldnt_note() {
    let dir = temp();
    let half = half_with(dir.path(), Some(Duration::from_secs(3600))).await;
    let id = half.id;
    let c = index_of(&half.engine, id, "c.bin").await;
    assert!(unsettled(&half.engine, id, c).await, "a time not settled");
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

const MANY: usize = 20;

/// A torrent of [`MANY`] files of two pieces.
struct Many(Vec<u8>);

/// All of them there, in `folder/pack`.
async fn many(folder: &Path) -> Many {
    std::fs::create_dir_all(folder.join("pack")).unwrap();
    for n in 0..MANY {
        std::fs::write(folder.join(format!("pack/{n}")), vec![n as u8 + 1; 2 * PIECE]).unwrap();
    }
    let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(PIECE as u32) };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    Many(librqbit::create_torrent(&folder.join("pack"), options, &spawner).await.unwrap().as_bytes().unwrap().to_vec())
}

impl Many {
    /// Its file `index`, in the order they're looked at.
    fn name(&self, index: usize) -> String {
        super::super::store::Info::parse(&self.0).unwrap().files[index].path().file_name().unwrap().to_str().unwrap().to_owned()
    }

    fn source(&self) -> AddSource {
        AddSource::TorrentFile(self.0.clone())
    }
}

/// A file gone stops the torrent, found by a look begun before librqbit last wrote. That look says nothing of what was
/// written, before the stop notes it or after.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_missing_files_shows_isnt_noted_by_the_look_that_found_them() {
    let dir = temp();
    let folder = dir.path().join("one");
    let torrent = many(&folder).await;
    let (first, last) = (&torrent.name(0), &torrent.name(MANY - 1));
    write_into(&folder, last, &[0; PIECE], PIECE);
    let engine = engine(dir.path()).await;
    let id = add_to(&engine, torrent.source(), false, &folder).await.unwrap().id;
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

/// A torrent that runs, one block of its first file written, and goes to Error once its seeder sends on.
struct Failing {
    engine: Engine,
    id: u64,
    folder: PathBuf,
    first: String,
    seeder: Arc<librqbit::Session>,
    aside: PathBuf,
}

/// `coarse`: how the file system's times tick from before its first file is made.
async fn failing(dir: &Path, coarse: Option<Duration>) -> Failing {
    // Four blocks, the piece they share two of each: one block sent, whichever comes first, writes the first file alone.
    const LARGE: usize = 4 * PIECE;
    const LEN: usize = 5 * LARGE + LARGE / 2;
    let seeded = dir.join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    for (name, by) in [("c.bin", 3), ("d.bin", 5)] {
        std::fs::write(seeded.join(name), (0..LEN).map(|n| (n % 241) as u8 ^ by).collect::<Vec<u8>>()).unwrap();
    }
    let (seeder, torrent, _, _) = seed(dir, &seeded, LARGE as u32).await;
    let engine = engine(dir).await;
    let folder = dir.join("downloads");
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
    let aside = super::super::parts::dir(&dir.join("data"));
    std::fs::create_dir_all(&aside).unwrap();
    crate::platform::set_mode(&aside, 0o500).unwrap();
    // One block, and no more for now.
    seeder.ratelimits.set_upload_bps(std::num::NonZeroU32::new(128));
    engine.inspect(move |a| a.coarse = coarse).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_actor(&engine, "it runs", move |a| a.torrents[&id].lib.torrent().is_some_and(|t| t.live().is_some())).await;
    settled(&engine).await;
    Failing { engine, id, folder, first, seeder, aside }
}

impl Failing {
    async fn fails(&self) {
        self.seeder.ratelimits.set_upload_bps(None);
        until_status(&self.engine, self.id, |status| matches!(status, Status::Error { .. })).await;
    }

    async fn an_edit_is_told(self) {
        let differs = differs(&self.engine, self.id).await;
        crate::platform::set_mode(&self.aside, 0o755).unwrap();
        assert!(differs, "the edit was noted as the torrent's");
        self.engine.stop().await;
    }
}

/// librqbit stops the torrent by itself, unable to write, with a look under way that began while it ran.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_an_error_shows_isnt_noted_by_a_look_begun_before_it() {
    let dir = temp();
    let failing = failing(dir.path(), None).await;
    // The actor asks it once itself, as the Error comes.
    let drive = drives::silence(&failing.folder, Patience { wait: Duration::from_millis(200), ..LONG });
    drive.folder_answers();
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    assert_eq!(find(&failing.engine, failing.id).await.status, Status::Downloading, "it runs still");
    failing.fails().await;
    write_into(&failing.folder, &failing.first, &[0xee; PIECE], 0);
    drop(drive);
    settled(&failing.engine).await;
    failing.an_edit_is_told().await;
}

/// The same, a file's time not settled as the Error comes: no look begun after it settles that.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_an_error_shows_isnt_noted_by_a_look_begun_after_it() {
    let dir = temp();
    let failing = failing(dir.path(), Some(Duration::from_secs(3600))).await;
    failing.fails().await;
    settled(&failing.engine).await;
    assert!(unsettled(&failing.engine, failing.id, 0).await, "its time was settled");
    write_into(&failing.folder, &failing.first, &[0xee; PIECE], 0);
    failing.engine.inspect(|a| a.coarse = None).await;
    settled(&failing.engine).await;
    failing.an_edit_is_told().await;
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

/// Torrent `id`, whose files can be reached again, is added back, or stopped as its files were compared.
async fn added_back(engine: &Engine, id: u64) {
    use super::super::machine::librqbit::Lib;
    until_actor(engine, "it's added back", move |a| {
        let torrent = &a.torrents[&id];
        !matches!(torrent.lifecycle.phase, lifecycle::Phase::DestinationUnavailable { .. })
            && !matches!(torrent.lib, Lib::Opening(_) | Lib::Rechecking(_))
    })
    .await;
}

/// A file whose time wasn't settled as its folder went is edited while it's away: the look that finds the folder back
/// doesn't note it before its pieces are checked again.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_while_the_folder_is_away_isnt_noted_by_the_look_that_finds_it_back() {
    let dir = temp_taken_out();
    let half = half_with(dir.path(), Some(Duration::from_secs(3600))).await;
    let (engine, id) = (&half.engine, half.id);
    let c = index_of(engine, id, "c.bin").await;
    assert!(unsettled(engine, id, c).await, "a time not settled");
    let away = dir.path().join("away");
    std::fs::rename(&half.folder, &away).unwrap();
    until_status(engine, id, |status| matches!(status, Status::DestinationUnavailable { .. })).await;
    write(&away, &[0xee; PIECE], 0);
    engine.inspect(|a| a.coarse = None).await;
    std::fs::rename(&away, &half.folder).unwrap();
    // None of c.bin's bytes are the torrent's now.
    added_back(engine, id).await;
    assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "the edited piece counts as downloaded");
    engine.stop().await;
}

/// The same of a drive that hangs till its torrents are Destination unavailable, and answers again.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_while_a_hung_drive_is_unavailable_is_told_once_it_answers() {
    let dir = temp();
    let half = half(dir.path()).await;
    let (engine, id) = (&half.engine, half.id);
    let drive = half.hangs(Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(1) }, false);
    until_status(engine, id, |status| matches!(status, Status::DestinationUnavailable { .. })).await;
    write(&half.folder, &[0xee; PIECE], 0);
    drop(drive);
    added_back(engine, id).await;
    assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "the edited piece counts as downloaded");
    engine.stop().await;
}

/// #1956: a torrent taken out of librqbit as its drive goes silent, or removed then, has the drive asked nothing on the
/// engine's own thread, which answers everybody: no Pause elsewhere, nor the list, waits for it. Its pieces are kept aside
/// all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_taken_out_or_removed_on_a_silent_drive_holds_up_nobody() {
    side_by_side(2, [true, false], |removed| async move {
        let dir = temp();
        let half = half(dir.path()).await;
        let (engine, id) = (&half.engine, half.id);
        let had = files_on(engine, id).await;
        let unavailable_after = if removed { LONG.unavailable_after } else { Duration::from_secs(1) };
        let drive = half.hangs(Patience { wait: Duration::from_millis(200), unavailable_after }, false);
        assert!(eventually(20, || drives::silent(&half.folder).is_some()).await, "the drive answers");
        if removed {
            engine.command(id, TorrentCommand::Remove).await.unwrap();
            assert!(engine.listing().await.is_empty());
        } else {
            until_actor(engine, "it's taken out", move |a| a.torrents[&id].aside.is_some()).await;
            assert!(matches!(find(engine, id).await.status, Status::DestinationUnavailable { .. }));
        }
        assert_eq!(drive.outside(), 0, "removed {removed}: the engine asked the drive itself");
        drop(drive);
        assert!(eventually(20, || drives::silent(&half.folder).is_none()).await, "the drive stays silent");
        if removed {
            engine.undo().await.unwrap();
        }
        until_status(engine, id, |status| *status == Status::Downloading).await;
        assert_eq!(files_on(engine, id).await, had, "removed {removed}: what it had stays");
        engine.stop().await;
    })
    .await;
}

/// librqbit writes into a file as a look is under way, so the look can't settle its time: its older note stays. Set Off
/// while the drive doesn't answer, it can't be noted anew, and the person edits it: read, it's found theirs (rule 6).
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_file_set_off_while_its_drive_is_silent_is_told() {
    const SLOW: Duration = Duration::from_millis(300);
    let dir = temp();
    let half = half(dir.path()).await;
    let (engine, id) = (&half.engine, half.id);
    let c = index_of(engine, id, "c.bin").await;
    let drive = half.hangs(Patience { wait: Duration::from_secs(1), ..LONG }, true);
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    let from = drive.looks();
    // As librqbit writes, later than the look began.
    written(&half.folder.join("pack/c.bin"));
    drive.slow(SLOW);
    drive.answers(true);
    // That look has landed once the next asks of its first file: it goes no further.
    assert!(eventually(20, || drive.looks() >= from + 3).await, "no look followed");
    drive.answers(false);
    drive.slow(Duration::ZERO);
    assert!(differs(engine, id).await, "the next look noted it already");
    engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Off }).await.unwrap();
    assert!(drive.waited_out() > 0, "the drive answered");
    write(&half.folder, &[0xee; 2 * PIECE], 0);
    drop(drive);
    until_actor(engine, "the person's file is let go of", move |a| a.torrents[&id].record.stubs.contains(&c)).await;
    engine.stop().await;
}

/// A whole file set Off, edited, and Normal again before it's read: the edit is told by the next start, if not before. Its
/// time settled and its drive answering, or neither (#1534).
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_between_off_and_normal_again_is_told() {
    side_by_side(2, [false, true], |silent| async move {
        let dir = temp();
        let half = half_with(dir.path(), silent.then_some(Duration::from_secs(3600))).await;
        let (engine, id) = (&half.engine, half.id);
        let files = vec![index_of(engine, id, "a.bin").await];
        let drive = silent.then(|| half.hangs(Patience { wait: Duration::from_millis(200), ..LONG }, false));
        engine.command(id, TorrentCommand::SetPriority { files: files.clone(), priority: Priority::Off }).await.unwrap();
        write_into(&half.folder, "a.bin", &[0xee; PIECE], 0);
        engine.inspect(|a| a.coarse = None).await;
        engine.command(id, TorrentCommand::SetPriority { files, priority: Priority::Normal }).await.unwrap();
        drop(drive);
        judged(engine, id).await;
        settled(engine).await;
        let whole = files_on(engine, id).await.iter().any(|(name, had, _)| name == "a.bin" && *had == Some(2 * PIECE as u64));
        assert!(differs(engine, id).await || !whole, "silent {silent}: the edit was taken for the torrent's");
        engine.stop().await;
    })
    .await;
}

/// Quit with a look under way, a file written since it began: that look says nothing, and what the person changes
/// once Phantom is gone is checked.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_after_a_quit_with_a_look_under_way_is_checked_at_the_next_start() {
    let dir = temp();
    let half = half(dir.path()).await;
    let drive = half.hangs(Patience { wait: Duration::from_millis(300), ..LONG }, true);
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    written(&half.folder.join("pack/c.bin"));
    half.engine.stop().await;
    write(&half.folder, &[0xee; PIECE], 0);
    drop(drive);
    half.gate.hold(true);
    let engine = engine_at(dir.path(), &half.gate, Ticks::Usual).await;
    wait_for(&engine, half.id, Status::Checking).await;
    half.gate.hold(false);
    engine.stop().await;
}

/// A torrent removed with a look at its files under way, one edited since, and back by ⌘Z (under its id) or added again
/// (under a new one) as that look ends.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_once_removed_isnt_noted_by_a_look_begun_before_it() {
    side_by_side(2, [true, false], |undo| async move {
        let dir = temp();
        let half = half(dir.path()).await;
        let engine = &half.engine;
        let drive = half.hangs(Patience { wait: Duration::from_millis(300), ..LONG }, true);
        assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
        written(&half.folder.join("pack/c.bin"));
        engine.command(half.id, TorrentCommand::Remove).await.unwrap();
        assert!(drive.held() > 0, "the look is over");
        // The same torrent as it was, before the edit.
        let again = complete_torrent_in(&dir.path().join("again"), "one", 7).await;
        write(&half.folder, &[0xee; PIECE], 0);
        drop(drive);
        assert!(eventually(20, || drives::silent(&half.folder).is_none()).await, "the drive stays silent");
        let id = if undo {
            engine.undo().await.unwrap();
            half.id
        } else {
            add_to(engine, again, false, &half.folder).await.unwrap().id
        };
        until_status(engine, id, |status| matches!(status, Status::Downloading | Status::FilesDontMatch)).await;
        settled(engine).await;
        assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "undo {undo}: the edited piece counts as downloaded");
        engine.stop().await;
    })
    .await;
}

/// A look finds a file gone, and one librqbit wrote into since it passed it: the stop notes that as it is, after what the
/// look saw, and nothing nobody touched is checked at the next start.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_a_look_decides_notes_what_was_written_since_it_passed() {
    let dir = temp();
    let folder = dir.path().join("one");
    let torrent = many(&folder).await;
    let (first, last) = (torrent.name(0), torrent.name(MANY - 1));
    write_into(&folder, &first, &[0; PIECE], PIECE);
    let engine = engine(dir.path()).await;
    let id = add_to(&engine, torrent.source(), false, &folder).await.unwrap().id;
    wait_for(&engine, id, Status::Downloading).await;
    settled(&engine).await;
    let drive = drives::silence(&folder, LONG);
    drive.folder_answers();
    assert!(eventually(20, || drive.held() > 0).await, "no look is under way");
    let from = drive.looks();
    // Written before the next look begins, which sees that.
    written(&folder.join("pack").join(&first));
    drive.slow(Duration::from_millis(30));
    drive.answers(true);
    assert!(eventually(20, || drive.looks() >= from + MANY + 2).await, "no look followed");
    drive.answers(false);
    assert!(eventually(20, || drive.held() > 0).await, "it's over");
    // And again once that has passed it.
    written(&folder.join("pack").join(&first));
    std::fs::remove_file(folder.join("pack").join(&last)).unwrap();
    drop(drive);
    until_status(&engine, id, |status| *status == Status::MissingFiles).await;
    settled(&engine).await;
    assert!(!differs(&engine, id).await, "it's checked, though nobody touched it");
    engine.stop().await;
}

/// A file whole within its file system's tick of its last write can't be noted with that time yet: it's still to be noted,
/// and is once the tick has passed. Not checked at the next start, nor read as edited once it's set Off.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_whole_within_its_tick_is_noted_once_that_has_passed() {
    let dir = temp();
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    std::fs::write(seeded.join("c.bin"), (0..20 * PIECE).map(|n| (n % 241) as u8).collect::<Vec<u8>>()).unwrap();
    let (seeder, torrent, _, _) = seed(dir.path(), &seeded, PIECE as u32).await;
    seeder.ratelimits.set_upload_bps(std::num::NonZeroU32::new(128));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), false).await.unwrap().id;
    until_actor(&engine, "it runs", move |a| a.torrents[&id].lib.torrent().is_some_and(|t| t.live().is_some())).await;
    settled(&engine).await;
    assert!(!unsettled(&engine, id, 0).await, "it has no older time");
    engine.inspect(|a| a.coarse = Some(Duration::from_secs(2))).await;
    seeder.ratelimits.set_upload_bps(None);
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    let noted = async {
        while differs(&engine, id).await {
            size_checks(&engine, 1).await;
        }
    };
    assert!(tokio::time::timeout(Duration::from_secs(15), noted).await.is_ok(), "never noted as it was written");
    engine.stop().await;
}

impl Half {
    /// What the person changed of c.bin while the torrent was stopped is told once it's resumed, and paused again.
    async fn an_edit_is_told_once_resumed(&self) {
        let (engine, id) = (&self.engine, self.id);
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        until_status(engine, id, |status| matches!(status, Status::Downloading | Status::FilesDontMatch)).await;
        settled(engine).await;
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        settled(engine).await;
        let told = find(engine, id).await.status == Status::FilesDontMatch;
        assert!(told || differs(engine, id).await, "the edit was noted as the torrent's");
        assert!(told, "librqbit wrote into the person's file");
        assert_eq!(std::fs::read(self.folder.join("pack/c.bin")).unwrap()[..PIECE], [0xee; PIECE], "the person's edit");
    }
}

/// #1501: a Pause its drive didn't answer for notes nothing, and one it did notes what was written. The person edits a
/// file then, and the torrent runs again.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_between_a_pause_and_a_resume_is_told() {
    side_by_side(4, [(true, None), (false, None), (true, Some(Duration::from_secs(3600)))], |(silent, coarse)| async move {
        let dir = temp();
        let half = half_with(dir.path(), coarse).await;
        let drive = silent.then(|| half.hangs(drives::PATIENCE, false));
        half.engine.command(half.id, TorrentCommand::Pause).await.unwrap();
        write(&half.folder, &[0xee; PIECE], 0);
        half.engine.inspect(|a| a.coarse = None).await;
        drop(drive);
        settled(&half.engine).await;
        assert!(differs(&half.engine, half.id).await, "a start would check it");
        half.an_edit_is_told_once_resumed().await;
        half.engine.stop().await;
    })
    .await;
}

/// The same, the file set Off and Normal again before the Resume.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_file_a_pause_couldnt_note_set_off_and_normal_is_told() {
    let dir = temp();
    let half = half_with(dir.path(), Some(Duration::from_secs(3600))).await;
    let (engine, id) = (&half.engine, half.id);
    let files = vec![index_of(engine, id, "c.bin").await];
    let drive = half.hangs(drives::PATIENCE, false);
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    write(&half.folder, &[0xee; PIECE], 0);
    engine.inspect(|a| a.coarse = None).await;
    drop(drive);
    settled(engine).await;
    engine.command(id, TorrentCommand::SetPriority { files: files.clone(), priority: Priority::Off }).await.unwrap();
    settled(engine).await;
    engine.command(id, TorrentCommand::SetPriority { files, priority: Priority::Normal }).await.unwrap();
    settled(engine).await;
    half.an_edit_is_told_once_resumed().await;
    engine.stop().await;
}

/// The same of a stop at a seeding limit, the files' times never settled before it.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_between_a_seeding_limit_and_a_resume_is_told() {
    let dir = temp();
    let folder = dir.path().join("one");
    let source = complete_torrent_in(dir.path(), "one", 7).await;
    let engine = engine(dir.path()).await;
    engine.inspect(|a| a.coarse = Some(Duration::from_secs(3600))).await;
    let id = add_to(&engine, source, false, &folder).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    let drive = drives::silence(&folder, Patience { wait: Duration::from_millis(200), ..LONG });
    let limits = |time| super::super::actor::Message::Seeding(lifecycle::seeding::Limits { ratio: None, time });
    engine.actor.send(limits(Some((Duration::from_millis(1), proto::SeedTime::new(1).unwrap())))).await.unwrap();
    until_status(&engine, id, |status| matches!(status, Status::Done { reached: Some(_) })).await;
    engine.actor.send(limits(None)).await.unwrap();
    write(&folder, &[0xee; PIECE], 0);
    engine.inspect(|a| a.coarse = None).await;
    drop(drive);
    settled(&engine).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until_status(&engine, id, |status| matches!(status, Status::Seeding | Status::FilesDontMatch)).await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "the edited piece is offered");
    engine.stop().await;
}

/// Nobody touched its files: a Resume reads those a Pause couldn't note, and no other; none after one that noted them.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_reads_only_the_files_a_pause_couldnt_note() {
    side_by_side(2, [true, false], |silent| async move {
        let dir = temp();
        let half = half(dir.path()).await;
        let (engine, id) = (&half.engine, half.id);
        let had = files_on(engine, id).await;
        let drive = silent.then(|| half.hangs(drives::PATIENCE, false));
        // As librqbit writes, not noted yet.
        written(&half.folder.join("pack/c.bin"));
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        drop(drive);
        settled(engine).await;
        let added = engine.inspect(move |a| a.torrents[&id].added).await;
        // A check in full, or a sample, waits here.
        half.gate.hold(true);
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        until_actor(engine, "c.bin is read", move |a| !matches!(a.torrents[&id].lib, super::super::machine::librqbit::Lib::Rechecking(_)))
            .await;
        half.gate.hold(false);
        wait_for(engine, id, Status::Downloading).await;
        settled(engine).await;
        let (read, again) = engine.inspect(move |a| (a.torrents[&id].rechecked, a.torrents[&id].added - added)).await;
        assert_eq!((read, again), (u32::from(silent), u32::from(silent)), "silent {silent}");
        assert_eq!(files_on(engine, id).await, had, "silent {silent}: what it had stays");
        engine.stop().await;
    })
    .await;
}

/// What becomes of a torrent with a file set Off before its drive answers again.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    Answers,
    Pauses,
    Quits,
    Crashes,
    /// Silent once more as the file is read.
    SilentAgain,
    /// Its times tick by two seconds once it answers.
    Coarse,
}

/// #1534: a file whose time was never settled, half had or whole, set Off while its drive doesn't answer, then edited: it's
/// read and let go of once the drive answers, or its torrent checked by the next start. Nothing writes into it.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_file_never_settled_set_off_while_its_drive_is_silent_is_told() {
    use Then::*;
    let cases = [Answers, Pauses, Quits, Crashes, SilentAgain, Coarse].into_iter().flat_map(|then| [("c.bin", then), ("a.bin", then)]);
    side_by_side(4, cases, |(name, then)| async move {
        let dir = temp();
        let half = half_with(dir.path(), Some(Duration::from_secs(3600))).await;
        let (engine, id) = (&half.engine, half.id);
        let file = index_of(engine, id, name).await;
        assert!(unsettled(engine, id, file).await, "{name}: a time not settled");
        let short = Patience { wait: Duration::from_millis(200), ..LONG };
        let mut drive = half.hangs(short, false);
        engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority: Priority::Off }).await.unwrap();
        // Waited out by it, or found silent at once: by something asked of it before.
        assert!(drives::silent(&half.folder).is_some(), "the drive answered");
        write_into(&half.folder, name, &[0xee; PIECE], 0);
        let edited = std::fs::read(half.folder.join("pack").join(name)).unwrap();
        let coarse = (then == Coarse).then_some(Duration::from_secs(2));
        engine.inspect(move |a| a.coarse = coarse).await;
        match then {
            Answers | Coarse => {}
            Pauses => {
                engine.command(id, TorrentCommand::Pause).await.unwrap();
            }
            Quits => engine.stop().await,
            Crashes => engine.kill().await,
            SilentAgain => {
                half.gate.hold(true);
                drop(drive);
                size_checks(engine, 1).await;
                drive = half.hangs(short, false);
                half.gate.hold(false);
            }
        }
        drop(drive);
        if matches!(then, Quits | Crashes) {
            half.gate.hold(true);
            let engine = engine_at(dir.path(), &half.gate, Ticks::Usual).await;
            wait_for(&engine, id, Status::Checking).await;
            half.gate.hold(false);
            engine.stop().await;
        } else {
            until_actor(engine, "the person's file is let go of", move |a| a.torrents[&id].record.stubs.contains(&file)).await;
            engine.stop().await;
        }
        assert!(std::fs::read(half.folder.join("pack").join(name)).unwrap() == edited, "{name}, {then:?}: written into");
    })
    .await;
}

/// The same, nobody touching it: that file alone is read, once, and stays the torrent's, which runs on.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_while_its_drive_is_silent_is_read_once_and_stays() {
    let dir = temp();
    let half = half_with(dir.path(), Some(Duration::from_secs(3600))).await;
    let (engine, id) = (&half.engine, half.id);
    let c = index_of(engine, id, "c.bin").await;
    let had = files_on(engine, id).await;
    let before = engine.inspect(move |a| (a.hooks.off_read_came, a.torrents[&id].added)).await;
    let drive = half.hangs(Patience { wait: Duration::from_millis(200), ..LONG }, false);
    engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Off }).await.unwrap();
    engine.inspect(|a| a.coarse = None).await;
    drop(drive);
    until_actor(engine, "it's read", move |a| a.hooks.off_read_came > before.0).await;
    settled(engine).await;
    settled(engine).await;
    let after = engine.inspect(move |a| (a.hooks.off_read_came, a.torrents[&id].added, a.torrents[&id].record.stubs.len())).await;
    assert_eq!(after, (before.0 + 1, before.1, 0));
    assert!(!differs(engine, id).await, "a start would check it");
    assert_eq!(files_on(engine, id).await.iter().map(|f| f.1).collect::<Vec<_>>(), had.iter().map(|f| f.1).collect::<Vec<_>>());
    engine.stop().await;
}

/// How a half-had file set Off and edited is set Normal again.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Again {
    /// By the person, or by ⌘Z of its Off.
    Set,
    Undone,
    /// The same as the person's, and Phantom quits before the file is read.
    Quits,
}

/// #1604: a half-had file set Off, edited, and set Normal again before Phantom has read it: that waits for the read (rule
/// 6), which finds the edit, so nothing is downloaded over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_half_had_file_edited_while_off_is_read_before_its_normal_again() {
    side_by_side(3, [Again::Set, Again::Undone, Again::Quits], |again| async move {
        let dir = temp();
        let half = half(dir.path()).await;
        let (engine, id) = (&half.engine, half.id);
        let c = index_of(engine, id, "c.bin").await;
        let reads = engine.inspect(|a| a.hooks.off_reads.clone()).await;
        let _opens = Opens(reads.clone());
        reads.hold(true);
        engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Off }).await.unwrap();
        write(&half.folder, &[0xee; PIECE], 0);
        let edited = std::fs::read(half.folder.join("pack/c.bin")).unwrap();
        let mut set = std::pin::pin!(async {
            match again {
                Again::Undone => engine.undo().await.map(|_| ()),
                Again::Set | Again::Quits => {
                    engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Normal }).await
                }
            }
        });
        assert!(unanswered(&mut set).await);
        assert!(eventually(20, || reads.waiting()).await, "never read");
        assert!(unanswered(&mut set).await, "{again:?}: Normal before the read");
        if again == Again::Quits {
            let stops = async {
                stop_begun(engine).await;
                reads.hold(false);
            };
            tokio::join!(engine.stop(), stops, async { drop(set.await) });
            half.gate.hold(true);
            let engine = engine_at(dir.path(), &half.gate, Ticks::Usual).await;
            wait_for(&engine, id, Status::Checking).await;
            half.gate.hold(false);
            engine.stop().await;
        } else {
            reads.hold(false);
            let set = set.await;
            judged(engine, id).await;
            settled(engine).await;
            let shows = (find(engine, id).await.status, engine.details(id).await.unwrap().files[c].priority);
            match again {
                // Nothing is set over the person's file (rule 9).
                Again::Undone => assert!(set.is_err() && shows == (Status::Seeding, Priority::Off), "{set:?}, {shows:?}"),
                Again::Set | Again::Quits => {
                    assert!(set.is_ok() && shows == (Status::FilesDontMatch, Priority::Normal), "{set:?}, {shows:?}")
                }
            }
            engine.stop().await;
        }
        assert!(std::fs::read(half.folder.join("pack/c.bin")).unwrap() == edited, "{again:?}: written into");
    })
    .await;
}

/// The same with nobody touching it: Normal waits for nothing, and it's checked for nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_half_had_file_untouched_while_off_isnt_read_as_its_set_normal_again() {
    let dir = temp();
    let half = half(dir.path()).await;
    let (engine, id) = (&half.engine, half.id);
    let c = index_of(engine, id, "c.bin").await;
    let before = engine.inspect(move |a| (a.hooks.off_read_came, a.torrents[&id].added)).await;
    for priority in [Priority::Off, Priority::Normal] {
        engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority }).await.unwrap();
    }
    settled(engine).await;
    assert_eq!(engine.inspect(move |a| (a.hooks.off_read_came, a.torrents[&id].added)).await, before);
    assert_eq!(find(engine, id).await.status, Status::Downloading);
    engine.stop().await;
}

/// #1604: a piece still under way as its file is set Off lands after that. It's kept aside, not written into the file (rule
/// 6), so what a person changes of the file from then on is told, and stays as they left it. With nobody touching it the
/// file isn't read, and has the piece once it's Normal again.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_that_lands_once_its_file_is_set_off_isnt_written_into_it() {
    side_by_side(2, [true, false], |edited| async move {
        let dir = temp();
        let (_seeder, source, a, b) = super::checks::pack(dir.path()).await;
        let downloads = dir.path().join("downloads");
        std::fs::create_dir_all(downloads.join("pack")).unwrap();
        let path = downloads.join("pack/a.bin");
        std::fs::write(&path, [&a[..PIECE], &[0; 2 * PIECE]].concat()).unwrap();
        // Still downloading once a.bin is Off: with nothing left to get, librqbit would let go of the seeder.
        std::fs::write(downloads.join("pack/b.bin"), [&b[..PIECE], &[0; 2 * PIECE]].concat()).unwrap();
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let engine = engine_gated_at(dir.path(), super::super::files::At::Write, &gate).await;
        gate.hold(true);
        let id = add(&engine, &downloads, source, false).await.unwrap().id;
        assert!(eventually(20, || gate.waiting()).await, "no piece comes");
        settled(&engine).await;
        let file = index_of(&engine, id, "a.bin").await;
        let set = |priority| engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority });
        set(Priority::Off).await.unwrap();
        if edited {
            write_into(&downloads, "a.bin", &[0xee; 3 * PIECE], 0);
        }
        let left = std::fs::read(&path).unwrap();
        gate.hold(false);
        if edited {
            until_actor(&engine, "the person's file is let go of", move |t| t.torrents[&id].record.stubs.contains(&file)).await;
        } else {
            until_actor(&engine, "the piece lands", move |t| {
                t.torrents[&id].lib.torrent().is_some_and(|h| h.stats().file_progress.get(file).is_some_and(|had| *had > PIECE as u64))
            })
            .await;
        }
        settled(&engine).await;
        assert!(std::fs::read(&path).unwrap() == left, "edited {edited}: written into while it's Off");
        let read = engine.inspect(|t| t.hooks.off_read_came).await;
        set(Priority::Normal).await.unwrap();
        if edited {
            until_status(&engine, id, |status| *status == Status::FilesDontMatch).await;
            assert!(std::fs::read(&path).unwrap() == left, "written into");
        } else {
            assert_eq!(read, 0, "read, though nobody touched it");
            wait_for(&engine, id, Status::Seeding).await;
            settled(&engine).await;
            assert!(std::fs::read(&path).unwrap() == a, "a hole in it");
        }
        engine.stop().await;
    })
    .await;
}

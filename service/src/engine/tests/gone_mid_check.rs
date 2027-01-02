//! #1966, rule 3: a drive that goes while librqbit reads a torrent's files says nothing of them. What couldn't be read
//! isn't taken for not downloaded, and nothing is written over: the torrent is checked again once its files can be read.

use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use super::super::files::{At, Factory, Gate};
use super::checks::bytes;
use super::*;

/// Of 4 blocks each, so a check reads each piece in one read.
const PIECE: usize = 65536;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Edit {
    None,
    /// In place, the length kept, as any editor leaves it: the file's time is now.
    Usual,
    /// The same, the old time put back.
    SameTime,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Reads {
    /// The few saved pieces read at a start.
    Sample,
    /// Every piece, at a start that found a file edited meanwhile.
    StartsCheck,
    /// Every piece, as the person pressed Check.
    Check,
}

/// A torrent of `a.bin` and `b.bin`, 3 pieces each, that a peer has too.
struct Pack {
    _seeder: Arc<librqbit::Session>,
    torrent: Vec<u8>,
    /// The drive goes before this many more reads; 0: it stays.
    goes_in: Arc<AtomicUsize>,
    /// And is back before the next read.
    flickers: Arc<AtomicBool>,
    /// Held as this many more reads begin; 0: not.
    holds_in: Arc<AtomicUsize>,
    gate: Arc<Gate>,
    /// How often librqbit wrote into a file.
    writes: Arc<AtomicUsize>,
}

impl Pack {
    async fn new(dir: &Path) -> Self {
        let seeded = dir.join("seed/pack");
        std::fs::create_dir_all(&seeded).unwrap();
        std::fs::write(seeded.join("a.bin"), bytes(3 * PIECE, 3)).unwrap();
        std::fs::write(seeded.join("b.bin"), bytes(3 * PIECE, 5)).unwrap();
        let (seeder, torrent, _, _) = seed(dir, &seeded, PIECE as u32).await;
        Self {
            _seeder: seeder,
            torrent,
            goes_in: Arc::default(),
            flickers: Arc::default(),
            holds_in: Arc::default(),
            gate: Arc::default(),
            writes: Arc::default(),
        }
    }

    async fn engine(&self, dir: &Path) -> Engine {
        let (goes_in, flickers, writes) = (self.goes_in.clone(), self.flickers.clone(), self.writes.clone());
        let (holds_in, gate) = (self.holds_in.clone(), self.gate.clone());
        let downloads = dir.join("downloads");
        let factory = Factory::default()
            .with_hook(Arc::new(move |at| {
                if at == At::Writing {
                    writes.fetch_add(1, SeqCst);
                }
            }))
            .holding_reads_of(Arc::new(move |_, over| {
                if flickers.load(SeqCst) && downloads.with_extension("away").exists() {
                    bring_back(&downloads);
                }
                if goes_in.load(SeqCst) > 0 && goes_in.fetch_sub(1, SeqCst) == 1 {
                    take_away(&downloads);
                }
                if holds_in.load(SeqCst) > 0 && holds_in.fetch_sub(1, SeqCst) == 1 {
                    gate.hold(true);
                }
                gate.wait_unless(over);
            }));
        engine_factory(dir, factory).await
    }

    async fn seeding(&self, engine: &Engine, dir: &Path) -> u64 {
        let id = add(engine, &dir.join("downloads"), AddSource::TorrentFile(self.torrent.clone()), false).await.unwrap().id;
        wait_for(engine, id, Status::Seeding).await;
        settled(engine).await;
        self.writes.store(0, SeqCst);
        id
    }

    /// Torrent `id` ends as its files are: Seeding, or Files don't match if one was `edited`, and nothing was written.
    async fn ends_well(&self, engine: &Engine, id: u64, dir: &Path, edited: Edit) {
        let ends = if edited == Edit::None { Status::Seeding } else { Status::FilesDontMatch };
        until(engine, id, |s| {
            assert!(*s != Status::Downloading, "taken for not downloaded");
            *s == ends
        })
        .await;
        settled(engine).await;
        let a = std::fs::read(file(dir, "a.bin")).unwrap();
        assert!(edited == Edit::None || a[PIECE + 7..][..MINE.len()] == MINE, "the person's edit was downloaded over");
        assert_eq!((find(engine, id).await.status, self.writes.load(SeqCst)), (ends, 0), "written into its files");
    }
}

const MINE: [u8; 100] = [0xee; 100];

/// `a.bin`'s middle piece edited in place.
fn edit(dir: &Path, edit: Edit) {
    use crate::platform::fs::FileExt;
    if edit == Edit::None {
        return;
    }
    let f = std::fs::OpenOptions::new().write(true).open(file(dir, "a.bin")).unwrap();
    let was = f.metadata().unwrap().modified().unwrap();
    f.write_all_at(&MINE, PIECE as u64 + 7).unwrap();
    if edit == Edit::SameTime {
        f.set_modified(was).unwrap();
    }
}

/// The drive goes before read `nth` of `reads`, and comes back: at once, or once Phantom shows it's away (`seen`).
async fn a_drive_goes(reads: Reads, nth: usize, edited: Edit, seen: bool) {
    let dir = temp_taken_out();
    let dir = dir.path();
    let downloads = dir.join("downloads");
    let pack = Pack::new(dir).await;
    let mut engine = pack.engine(dir).await;
    let id = pack.seeding(&engine, dir).await;
    if reads == Reads::Check {
        edit(dir, edited);
        pack.goes_in.store(nth, SeqCst);
        engine.command(id, TorrentCommand::Check).await.unwrap();
    } else {
        engine.stop().await;
        edit(dir, edited);
        pack.goes_in.store(nth, SeqCst);
        engine = pack.engine(dir).await;
    }
    assert!(eventually(10, || downloads.with_extension("away").exists()).await, "nothing was read");
    if seen {
        until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    }
    bring_back(&downloads);
    pack.ends_well(&engine, id, dir, edited).await;
    engine.stop().await;
}

macro_rules! goes {
    ($($name:ident: $reads:ident, $nth:literal, $edit:ident, $seen:literal;)*) => {$(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            a_drive_goes(Reads::$reads, $nth, Edit::$edit, $seen).await;
        }
    )*};
}

goes! {
    goes_as_sampled: Sample, 1, None, false;
    goes_as_sampled_seen: Sample, 1, None, true;
    goes_as_sampled_same_time_edit: Sample, 1, SameTime, false;
    goes_in_a_starts_check: StartsCheck, 2, Usual, false;
    goes_in_a_starts_check_seen: StartsCheck, 2, Usual, true;
    goes_in_a_check: Check, 2, None, false;
    goes_in_a_check_seen: Check, 2, None, true;
    goes_in_a_check_usual_edit: Check, 2, Usual, false;
    goes_in_a_check_usual_edit_seen: Check, 2, Usual, true;
}

/// The drive is out for one read of the Check, and back before the next: a share that drops for a moment.
async fn a_drive_flickers_in_a_check(edited: Edit) {
    let dir = temp_taken_out();
    let dir = dir.path();
    let pack = Pack::new(dir).await;
    let engine = pack.engine(dir).await;
    let id = pack.seeding(&engine, dir).await;
    edit(dir, edited);
    pack.flickers.store(true, SeqCst);
    pack.goes_in.store(2, SeqCst);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    pack.ends_well(&engine, id, dir, edited).await;
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn flickers_in_a_check() {
    a_drive_flickers_in_a_check(Edit::None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn flickers_in_a_check_usual_edit() {
    a_drive_flickers_in_a_check(Edit::Usual).await;
}

/// The check made again is the person's still: Cancel puts the torrent back as it was before it (rule 5).
#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_after_a_flicker_puts_it_back_as_it_was() {
    let dir = temp_taken_out();
    let dir = dir.path();
    let pack = Pack::new(dir).await;
    let engine = pack.engine(dir).await;
    let id = pack.seeding(&engine, dir).await;
    let added = || engine.inspect(move |a| a.torrents[&id].added);
    let was = added().await;
    pack.flickers.store(true, SeqCst);
    pack.goes_in.store(3, SeqCst);
    // The first check reads each of the 6 pieces.
    pack.holds_in.store(8, SeqCst);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    assert!(eventually(10, || pack.gate.waiting()).await);
    wait_for(&engine, id, Status::Checking).await;
    assert_eq!(added().await, was + 2, "held in the second check");
    assert!(engine.inspect(move |a| a.torrents[&id].asked).await, "theirs, so it gets a missing file from nothing (#757)");
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    pack.gate.hold(false);
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    engine.stop().await;
}

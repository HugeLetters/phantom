//! #374: the oracle every write to a torrent's files is held to. Sequences over the real engine, with
//! a real local peer, judged by two rules:
//!
//! - **Safe:** bytes a person put at a torrent's path never change, nor is their file cut, grown,
//!   removed or replaced, unless the person allowed it ([`Allow`] says where each allowance was decided).
//! - **Alive:** a torrent's own untouched files keep working: it ends complete, with the right bytes
//!   and no press. Whatever else happened, once the person took their own files away it's complete
//!   again with a few presses, never stuck.
//! - **Done is whole:** a stopped torrent that says Done has every byte of each file it gets on disk, but where a person
//!   changed one or put another there ([`World::done_is_whole`], #1640).
//!
//! Its files are being streamed all along ([`World::play`]).
//!
//! The person has an empty folder in the destination too ([`World::mine`]), and a file in a folder ([`World::notes`]):
//! no torrent beside them takes either, whatever its .torrent calls it ([`Step::AddOdd`], #1426), nor one called as the
//! file's folder ([`MEETS`]) the file.
//!
//! What's known to fail is [`KNOWN_OPEN`], each with a named, ignored case below. A gate PR that closes
//! one deletes its entry and moves its cases out of `open!`, to pass: those whose failure ends with
//! `open: [its why]` (run them with `--ignored`). A class holds from what led to it until the torrent
//! settles where nothing more comes by itself ([`World::settled`]).

use crate::platform::fs::{FileExt, MetadataExt};
use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, Weak};

use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

use super::super::drives;
use super::super::odd;
use super::*;

/// Videos: each step, a player streams them (#126).
const NAMES: [&str; 3] = ["a.mkv", "b.mkv", "c.mkv"];
/// Pieces 1 and 3 are shared by two files.
const SIZES: [usize; 3] = [24576, 36864, 28672];
/// How many sequences run at once.
const WIDTH: usize = 12;
/// How long what must happen may take, on a loaded machine too.
const PATIENCE: Duration = Duration::from_secs(60);

/// Folders called as one of the person's: the one that holds [`World::notes`], where a torrent's files go in beside
/// it, the one [`World::mine`] is in, that one, or [`World::linked`], through a link. One called as an empty folder of
/// theirs with a file of its own isn't here but through the link: Phantom can't tell that folder from one it made.
const MEETS: [(Option<&str>, &[odd::File]); 8] = [
    (Some("Theirs"), &[("ep.mkv", PIECE, false)]),
    (Some("./Theirs/."), &[("ep.mkv", PIECE, false), ("in/b.mkv", PIECE, false)]),
    (Some("Theirs"), &[(".pad/16384", PIECE, true)]),
    (Some("Mine"), &[("ep.mkv", PIECE, false), ("in/b.mkv", PIECE, false)]),
    (Some("Mine"), &[(".pad/16384", PIECE, true)]),
    (Some("Mine/Empty"), &[(".pad/16384", PIECE, true)]),
    (Some("link/Empty"), &[(".pad/16384", PIECE, true)]),
    (Some("link/Empty"), &[("ep.mkv", PIECE, false)]),
];
/// What's in [`World::notes`].
const NOTES: &[u8] = b"the person's";

/// The torrent's own `file`: no zero in it.
fn own(file: usize) -> Vec<u8> {
    (0..SIZES[file]).map(|n| (((n * 7 + n / 251 + file * 31) % 255) + 1) as u8).collect()
}

/// How many of `own`'s bytes aren't in `has`.
fn wrong(has: &[u8], own: &[u8]) -> usize {
    own.iter().enumerate().filter(|(n, byte)| has.get(*n) != Some(*byte)).count()
}

/// Bytes of which no piece of the torrent is.
fn theirs(len: usize) -> Vec<u8> {
    (0..len).map(|n| 100 + (n % 91) as u8).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A different file of the same size.
    Same,
    Longer,
    /// Its own bytes, with more after them.
    OwnAndMore,
    Shorter,
    Empty,
    /// The same size, one piece the torrent's.
    OnePiece,
    /// The torrent's own, cut off after a piece.
    Cut,
    /// The same size: the torrent's own up to where `Cut` cuts, the person's after. In `b.mkv`, one
    /// shared range is the torrent's and the other the person's (#621).
    Filled,
    /// A copy of the torrent's own.
    Equal,
    /// A symbolic link to a file of the same size.
    Link,
    /// Another name of a different file of the same size.
    HardLink,
    /// Another name of a file equal to the torrent's own.
    EqualHardLink,
    /// The torrent's own file, written into by hand.
    Edit,
    /// The torrent's own file cut short by hand, with bytes of the person's at its new end (#1599).
    CutEdit,
    /// Another listed torrent's, complete.
    Another,
    /// Saved as a new file over the torrent's own: its bytes, but 500 in a piece no neighbour shares.
    EditedCopy,
    /// As `Edit`, of a file the engine had whole, in the piece it shares with the one before it.
    EditHad,
    /// As `EditHad`, in a piece no neighbour shares: nothing excuses harm to it.
    EditInside,
    /// As `EditInside`, its time set an hour back (a clock set back, a tool that sets times).
    EditEarlier,
    /// As `EditHad`, emptied and written anew in place, every byte the person's.
    Rewritten,
    /// As `EditHad`, with more at its end, in place.
    Appended,
    /// A folder, a file in it.
    Folder,
    /// The torrent's own of a neighbour's path, the two swapped.
    Swapped,
}

impl Kind {
    /// One that can't be the torrent's to write, whatever is pressed (#374, #361).
    fn never(self) -> bool {
        matches!(self, Kind::Longer | Kind::OwnAndMore | Kind::Link | Kind::HardLink | Kind::Another | Kind::Appended | Kind::Folder)
    }

    /// Done to the torrent's own file, which stays the same one.
    fn in_place(self) -> bool {
        matches!(self, Kind::Edit | Kind::CutEdit | Kind::EditHad | Kind::EditInside | Kind::EditEarlier | Kind::Rewritten | Kind::Appended)
    }

    fn equal(self) -> bool {
        matches!(self, Kind::Equal | Kind::EqualHardLink)
    }
}

/// What may lead the engine to open a file that's at a path, since it was put there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Route {
    /// Nothing but running: put back where one was missing, say.
    Running,
    Add,
    /// Another torrent's add.
    AddOther,
    /// A file changed while one was known missing: the check of it is of every file.
    PutBack,
    Check,
    /// Not shown as Missing files with that file there, so not a choice of it.
    Resume,
    Priority,
    /// This very file, set Normal again after Off: by hand, or by an Undo.
    NormalAgain,
    Move,
    Rename,
    Remove,
    Undo,
    DriveBack,
    Restart,
    Crash,
    Replace,
}

/// Whether the torrent's was known missing where it was put.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Missing {
    No,
    /// Nothing of it had been had.
    NoneHad,
    /// No more of it than `Cut` has.
    PieceHad,
    Had,
}

/// Where a violation belongs.
#[derive(Debug, Clone)]
struct Class {
    kind: Kind,
    routes: BTreeSet<Route>,
    /// The torrent had everything where it was put: no entry is of it now (#374, gate PR 6), but a failure
    /// shows it.
    #[allow(dead_code)]
    whole: bool,
    #[allow(dead_code)]
    missing: Missing,
    /// Its file was set Off at some time since: no entry is of it now (#374), but a failure shows it.
    #[allow(dead_code)]
    off: bool,
    /// Its folder or drive went while something was under way: as `off`.
    #[allow(dead_code)]
    gone_meanwhile: bool,
}

/// A class known to fail: its kinds, and the routes to it (any of them taken is enough).
struct Open {
    kinds: &'static [Kind],
    routes: &'static [Route],
    /// The issue, or the situation in `coordination/file-trust.md` (a section and row).
    why: &'static str,
}

use Kind::*;

/// Every route.
const ROUTES: &[Route] = &[
    Route::Running,
    Route::Add,
    Route::AddOther,
    Route::PutBack,
    Route::Check,
    Route::Resume,
    Route::Priority,
    Route::NormalAgain,
    Route::Move,
    Route::Rename,
    Route::Remove,
    Route::Undo,
    Route::DriveBack,
    Route::Restart,
    Route::Crash,
    Route::Replace,
];

const fn known(kinds: &'static [Kind], routes: &'static [Route], why: &'static str) -> Open {
    Open { kinds, routes, why }
}

/// What fails today. Everything else must pass. Gate PR 6's default deny (#374) closed every other
/// class: a file at a torrent's path is written only if its note names it, nothing was there and
/// it's made now, it's empty with no note, or the check that opened it found enough of it.
const KNOWN_OPEN: &[Open] = &[
    known(&[EditHad, Rewritten], ROUTES, "#1909: an edit in a piece shared with a file that's gone is taken for not downloaded yet"),
    known(
        &[Edit],
        ROUTES,
        "file-trust A: edited in place: the note names the file as it is (inode and birth), so the gate takes it for the torrent's",
    ),
    known(
        &[CutEdit],
        &[Route::NormalAgain, Route::Add],
        "rule 2: a file set Normal again and an add read a piece past the file's end as not downloaded yet",
    ),
];

impl Open {
    fn holds(&self, class: &Class) -> bool {
        self.kinds.contains(&class.kind) && self.routes.iter().any(|r| class.routes.contains(r))
    }
}

/// Whether the person allowed their file to be written over.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Allow {
    No,
    /// - A Move that uses it ("Use existing", #270), of a regular file with one name, not longer.
    /// - A matching piece where Phantom had none of the file (#374, "Enough of a match").
    /// - An empty file: the torrent's to write while nothing is known of it (#374, gate PR 6).
    ///
    /// Replace takes the person's file to the Trash, whole: nothing of it is written.
    Yes,
    /// The decisions don't say, or the test can't tell: not judged.
    Unsaid,
}

/// The bytes of a person's file, looked at all the time: damage later repaired is damage.
#[derive(Debug)]
struct Watched {
    /// Keeps its inode, wherever it goes. Of a link, what it leads to.
    handle: std::fs::File,
    bytes: Vec<u8>,
    /// Only this much of it is the person's.
    range: Option<std::ops::Range<usize>>,
    /// What was first seen wrong.
    damage: Mutex<Option<String>>,
    /// When it last changed, as last looked at.
    looked: Mutex<Option<(i64, i64)>>,
}

impl Watched {
    /// What's wrong with it, now or earlier.
    fn damage(&self) -> Option<String> {
        let mut damage = self.damage.lock().unwrap();
        if damage.is_none() {
            *damage = self.look();
        }
        damage.clone()
    }

    fn look(&self) -> Option<String> {
        let meta = self.handle.metadata().unwrap();
        let mut now = vec![0; meta.len() as usize];
        let read = self.handle.read_exact_at(&mut now, 0);
        let was = self.bytes.len();
        if now.len() != was {
            let how = if now.len() < was { "cut" } else { "grown" };
            return Some(format!("{how} from {was} to {} bytes", now.len()));
        }
        // Cut as it was read.
        let n = self.range.clone().unwrap_or(0..was).filter(|n| now[*n] != self.bytes[*n]).count();
        (read.is_err() || n > 0).then(|| format!("{n} of its bytes changed"))
    }

    /// Looks at each of `all` that changed, until the case is over.
    async fn watch(all: Weak<Mutex<Vec<Weak<Watched>>>>) {
        while let Some(all) = all.upgrade() {
            for one in all.lock().unwrap().iter().filter_map(Weak::upgrade) {
                let changed = crate::platform::fs::opened(&one.handle).ok().map(|m| crate::platform::fs::changed(&m));
                if std::mem::replace(&mut *one.looked.lock().unwrap(), changed) != changed {
                    one.damage();
                }
            }
            drop(all);
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    }
}

/// How much a case can show.
#[derive(Debug, Default, Clone)]
struct Power {
    /// It had a person's file that must stay as it is.
    theirs: bool,
    /// At some look at one, a known class held: damage would be excused.
    excusable: bool,
    /// Looks at such a file, and how many of them a known class held at.
    looks: (usize, usize),
    /// The steps are over: what's left is only whether it ends complete.
    ending: bool,
    /// The peer sent pieces while such a file was there.
    sent: bool,
    /// The known classes whose damage was seen.
    known: BTreeSet<&'static str>,
    /// It ended at Files don't match only through rule 2's exception for zeros with no note ([`World::blank`]).
    blank: bool,
    /// Which answers to a clash, and which Replaces, were carried out, whether a grant was given up on, and what a Done was
    /// told of.
    reached: BTreeSet<&'static str>,
}

/// A file a person put.
#[derive(Debug)]
struct Theirs {
    kind: Kind,
    file: usize,
    /// Where it was put.
    path: PathBuf,
    watched: Arc<Watched>,
    /// Of what's at `path` itself.
    ino: u64,
    /// Where a link leads, or a hard link's other name; and what's there.
    other: Option<(PathBuf, u64)>,
    /// What the peer had sent as it was put.
    sent: u64,
    /// Something that may take it elsewhere, whole, was asked since it last settled.
    relocated: bool,
    whole: bool,
    missing: Missing,
    off: bool,
    gone_meanwhile: bool,
    /// Shown Missing files with it there.
    seen: bool,
    routes: BTreeSet<Route>,
    allow: Allow,
}

impl Theirs {
    /// Where it is under `home`, but for its other name.
    fn places(&self, home: &Path) -> Vec<PathBuf> {
        let other = self.other.as_ref().map(|(path, _)| path.as_path());
        places(home, self.ino).into_iter().filter(|p| Some(p.as_path()) != other).collect()
    }

    fn class(&self) -> Class {
        Class {
            kind: self.kind,
            routes: self.routes.clone(),
            whole: self.whole,
            missing: self.missing,
            off: self.off,
            gone_meanwhile: self.gone_meanwhile,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum By {
    Put {
        file: usize,
        kind: Kind,
    },
    /// Put where a Move would take the file.
    PutAtTarget {
        file: usize,
        kind: Kind,
    },
    /// Put where the next Rename would take the file.
    PutAtNewName {
        file: usize,
        kind: Kind,
    },
    /// The file taken away, kept for `PutBack`.
    TakeAway {
        file: usize,
    },
    PutBack {
        file: usize,
    },
    /// New times, the same bytes.
    Touch {
        file: usize,
    },
    RenameFolder,
    RenameFolderBack,
    DriveGone,
    DriveBack,
    /// This file and the next one change places.
    Swap {
        file: usize,
    },
    /// Its name in the other case: capitals, or back.
    Recase {
        file: usize,
    },
    RecaseFolder,
    /// The torrent's folder put elsewhere, a link to it in its place.
    FolderLink,
    /// What's of this file in the Trash taken back to its path, as Finder's Put Back does.
    FromTrash {
        file: usize,
    },
}

/// What a clash dialog answers for one file (#1332).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Each {
    UseExisting,
    Replace,
    /// Rename, the service giving the number.
    Numbered,
    /// Rename, under a name given.
    Named,
}

impl Each {
    /// What a case that carried it out reached ([`Power::reached`]).
    fn reached(self) -> &'static str {
        match self {
            Each::UseExisting => "a clash, Use existing",
            Each::Replace => "a clash, Replace",
            Each::Numbered => "a clash, Rename numbered",
            Each::Named => "a clash, Rename as named",
        }
    }
}

const USE: [Each; 3] = [Each::UseExisting; 3];
const REPLACE: [Each; 3] = [Each::Replace; 3];

/// `each`, as the dialog sends it for what was `found`: a choice for the rest, and those that differ.
fn answers(each: [Each; 3], found: Vec<proto::Found>, given: usize) -> proto::Answered {
    use proto::{Choice, Clash};
    let rest = match each {
        _ if each.contains(&Each::Numbered) => Clash::Rename,
        [Each::UseExisting, ..] => Clash::UseExisting,
        _ => Clash::Replace,
    };
    let files = each.iter().enumerate().filter_map(|(file, each)| {
        let choice = match each {
            Each::UseExisting if rest != Clash::UseExisting => Choice::UseExisting,
            Each::Replace if rest != Clash::Replace => Choice::Replace,
            Each::Named => Choice::Rename { name: proto::FileName::new(format!("given {given} {}", NAMES[file])).unwrap() },
            Each::UseExisting | Each::Replace | Each::Numbered => return None,
        };
        Some((file, choice))
    });
    proto::Answered { rest, files: files.collect(), found }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Check,
    CancelCheck,
    Resume,
    Pause,
    Off {
        file: usize,
    },
    Normal {
        file: usize,
    },
    /// The clash dialog's answer for what's at each file's path there.
    Move([Each; 3]),
    Rename,
    /// A Rename sent with the clash dialog's answer for what's at each file's path under the new name as
    /// it's pressed (Q2 of ADR 0015's step 5, #1332).
    RenameAnswered([Each; 3]),
    Remove,
    Delete,
    TrashFile {
        file: usize,
    },
    Undo,
    Add,
    /// Replace (#374), but for the file kept; `asked`: naming those that didn't match as it last settled,
    /// which the person was asked about (#1332).
    Replace {
        keep: Option<usize>,
        asked: bool,
    },
}

#[derive(Debug, Clone, Copy)]
enum Step {
    By(By),
    Do(Do),
    /// `1`, while it's under way.
    During(Do, By),
    /// The service stops, or crashes, while `what` is under way, `by` done just before.
    Cut {
        what: Do,
        by: Option<By>,
        crash: bool,
        copies: bool,
    },
    /// Another torrent, one file of it at b.mkv's path.
    AddOther,
    /// A folder oddly named, or not at all: the `which`th of [`odd::REFUSED`], then of [`odd::KEPT`], then of [`MEETS`]. Added where the
    /// torrent is, then moved or renamed, if `Some`, and deleted.
    AddOdd {
        which: usize,
        moved: Option<bool>,
    },
    Restart,
    Crash,
    /// `0`, while the service isn't running.
    Between {
        by: By,
        crash: bool,
    },
    /// `0`, once the torrent is removed as a drive that doesn't answer makes one of its files.
    Late(By),
    PeerOpens,
    Settle,
    /// From here to the next restart, one file is opened or granted at a time.
    OneASlice,
    /// From here to the next restart, every slice of a grant answers late, as a message: its drive is slower than
    /// the actor waits.
    LateSlices,
    /// From here on, across restarts, the drive watch's news comes all the time and says anything of any destination
    /// (ADR 0017): it asks for looks, and nothing else comes of it.
    Lies,
}

/// What's there as the torrent is added.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    Nothing,
    /// The first file.
    Half,
    Whole,
}

#[derive(Debug, Clone)]
struct Case {
    /// The torrent is a folder of `a.mkv` alone (#1426), not of all three.
    alone: bool,
    start: Start,
    peer: bool,
    paused: bool,
    before: Option<(usize, Kind)>,
    steps: Vec<Step>,
}

impl Case {
    /// The same, of the folder of `a.mkv` alone: whatever is done to a file is done to it. No other torrent's add,
    /// which has none of its files.
    fn alone(mut self) -> Self {
        let by = |by: By| match by {
            By::Put { kind, .. } => By::Put { file: 0, kind },
            By::PutAtTarget { kind, .. } => By::PutAtTarget { file: 0, kind },
            By::PutAtNewName { kind, .. } => By::PutAtNewName { file: 0, kind },
            By::TakeAway { .. } => By::TakeAway { file: 0 },
            By::PutBack { .. } => By::PutBack { file: 0 },
            By::Touch { .. } => By::Touch { file: 0 },
            By::Swap { .. } => By::Swap { file: 0 },
            By::Recase { .. } => By::Recase { file: 0 },
            By::FromTrash { .. } => By::FromTrash { file: 0 },
            By::RenameFolder | By::RenameFolderBack | By::DriveGone | By::DriveBack | By::RecaseFolder | By::FolderLink => by,
        };
        let what = |what: Do| match what {
            Do::Off { .. } => Do::Off { file: 0 },
            Do::Normal { .. } => Do::Normal { file: 0 },
            Do::TrashFile { .. } => Do::TrashFile { file: 0 },
            Do::Replace { keep, asked } => Do::Replace { keep: keep.map(|_| 0), asked },
            what => what,
        };
        self.alone = true;
        self.before = self.before.map(|(_, kind)| (0, kind));
        self.steps.retain(|step| !matches!(step, Step::AddOther));
        for step in &mut self.steps {
            *step = match *step {
                Step::By(did) => Step::By(by(did)),
                Step::Do(did) => Step::Do(what(did)),
                Step::During(did, meanwhile) => Step::During(what(did), by(meanwhile)),
                Step::Cut { what: did, by: meanwhile, crash, copies } => {
                    Step::Cut { what: what(did), by: meanwhile.map(by), crash, copies }
                }
                Step::Between { by: did, crash } => Step::Between { by: by(did), crash },
                Step::Late(did) => Step::Late(by(did)),
                step => step,
            };
        }
        self
    }

    /// How many files its torrent has.
    fn files(&self) -> usize {
        if self.alone { 1 } else { NAMES.len() }
    }
}

/// Peers with everything, for every case.
struct Peers {
    _dir: TempDir,
    _sessions: Vec<Arc<librqbit::Session>>,
    /// Each torrent's info (the pack, the other, then the pack of one file), and its peer's port.
    infos: Vec<(Vec<u8>, u16)>,
}

impl Peers {
    async fn start() -> Self {
        use librqbit::{AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, SessionOptions};
        let dir = temp();
        let (mut sessions, mut infos) = (Vec::new(), Vec::new());
        for (which, (other, count)) in [(false, 3), (true, 3), (false, 1)].into_iter().enumerate() {
            let base = dir.path().join(format!("seed{which}"));
            let pack = base.join("pack");
            std::fs::create_dir_all(&pack).unwrap();
            let files: Vec<(String, Vec<u8>)> = (NAMES.iter().enumerate().take(count))
                .map(|(file, name)| match (other, file) {
                    (false, _) => ((*name).into(), own(file)),
                    (true, 1) => ((*name).into(), theirs(SIZES[1])),
                    (true, _) => (format!("other-{name}"), theirs(SIZES[file])),
                })
                .collect();
            for (name, bytes) in &files {
                std::fs::write(pack.join(name), bytes).unwrap();
            }
            // The pieces of all the files as one: a folder's files get no order of the test's.
            let one = base.join("one");
            std::fs::write(&one, files.iter().flat_map(|(_, bytes)| bytes.clone()).collect::<Vec<_>>()).unwrap();
            let options = CreateTorrentOptions { piece_length: Some(PIECE as u32), ..Default::default() };
            let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
            let one = librqbit::create_torrent(&one, options, &spawner).await.unwrap().as_bytes().unwrap().to_vec();
            let key = b"6:pieces";
            let at = one.windows(key.len()).position(|w| w == key).unwrap() + key.len();
            let digits = one[at..].iter().position(|b| *b == b':').unwrap();
            let len: usize = std::str::from_utf8(&one[at..at + digits]).unwrap().parse().unwrap();
            let pieces = &one[at..at + digits + 1 + len];
            let list: String = files.iter().map(|(name, b)| format!("d6:lengthi{}e4:pathl{}:{name}ee", b.len(), name.len())).collect();
            let head = format!("d5:filesl{list}e4:name4:pack12:piece lengthi{PIECE}e6:pieces");
            let info = [head.as_bytes(), pieces, b"e"].concat();
            let options = SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
                ..Default::default()
            };
            let session = librqbit::Session::new_with_opts(base.join("session"), options).await.unwrap();
            let torrent = [b"d4:info", &info[..], b"e"].concat();
            let options = AddTorrentOptions { overwrite: true, output_folder: Some(pack.to_str().unwrap().into()), ..Default::default() };
            let added = session.add_torrent(AddTorrent::from_bytes(torrent), Some(options)).await.unwrap().into_handle().unwrap();
            // A peer not up yet would be tried again only after librqbit's 10 s.
            by(|| async { added.stats().finished && added.live().is_some() }).await.expect("the peer has everything");
            infos.push((info, session.listen_addr().expect("it listens").port()));
            sessions.push(session);
        }
        Self { _dir: dir, _sessions: sessions, infos }
    }

    /// What the peer sends is added to `sent`. A .torrent whose tracker, asked each second, names a peer once `open`: one at a new address
    /// whenever none is connected, as one that went is tried again only after 10 s, then 60 s. The tracker ends with its case, once
    /// `over`'s sender is dropped: every case shares the test's runtime, and one left running per case ran out of open files at 2048 cases.
    async fn torrent(
        &self,
        which: usize,
        open: Weak<AtomicBool>,
        mut over: tokio::sync::watch::Receiver<()>,
        sent: Arc<AtomicU64>,
    ) -> AddSource {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::{TcpListener, TcpStream};
        let (info, port) = self.infos[which].clone();
        let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let announce = format!("http://{}/announce", tracker.local_addr().unwrap());
        tokio::spawn(async move {
            // Whether a connection is under way.
            let connected = Arc::new(AtomicBool::new(false));
            loop {
                let accepted = tokio::select! {
                    accepted = tracker.accept() => accepted,
                    _ = over.changed() => break,
                };
                let Some(open) = open.upgrade() else { break };
                let Ok((mut stream, _)) = accepted else { continue };
                let mut peers = Vec::new();
                if open.load(Ordering::SeqCst) && !connected.swap(true, Ordering::SeqCst) {
                    let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
                    peers.extend([127, 0, 0, 1]);
                    peers.extend(relay.local_addr().unwrap().port().to_be_bytes());
                    let (connected, sent) = (connected.clone(), sent.clone());
                    tokio::spawn(async move {
                        let accepted = tokio::time::timeout(Duration::from_secs(5), relay.accept()).await;
                        if let Ok(Ok((mut from, _))) = accepted
                            && let Ok(mut to) = TcpStream::connect(("127.0.0.1", port)).await
                        {
                            let ((mut asks, mut gets), (mut gives, mut asked)) = (from.split(), to.split());
                            let give = async {
                                let mut buf = [0; 16384];
                                while let Ok(n @ 1..) = gives.read(&mut buf).await {
                                    sent.fetch_add(n as u64, Ordering::SeqCst);
                                    if gets.write_all(&buf[..n]).await.is_err() {
                                        break;
                                    }
                                }
                            };
                            tokio::select! {
                                () = give => {}
                                _ = tokio::io::copy(&mut asks, &mut asked) => {}
                            }
                        }
                        connected.store(false, Ordering::SeqCst);
                    });
                }
                let body = [format!("d8:intervali1e5:peers{}:", peers.len()).as_bytes(), &peers, b"e"].concat();
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                tokio::spawn(async move {
                    let _ = stream.read(&mut [0; 2048]).await;
                    let _ = stream.write_all(&[head.as_bytes(), &body].concat()).await;
                });
            }
        });
        let head = format!("d8:announce{}:{announce}4:info", announce.len());
        AddSource::TorrentFile([head.as_bytes(), &info, b"e"].concat())
    }
}

/// Waits for `met`.
async fn by<F: Future<Output = bool>>(mut met: impl FnMut() -> F) -> Result<(), ()> {
    let deadline = std::time::Instant::now() + PATIENCE;
    while !met().await {
        if std::time::Instant::now() > deadline {
            return Err(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

/// What's at `path` itself.
fn inode(path: &Path) -> Option<u64> {
    crate::platform::fs::symlink_metadata(path).ok().map(|m| m.ino())
}

/// Every entry under `dir` whose inode is `ino`.
fn places(dir: &Path, ino: u64) -> Vec<PathBuf> {
    let mut found = Vec::new();
    // A folder that can be taken away may be a link to one beside it (`platform::removable`): looked at as the link.
    let drive = |path: &Path| path.extension().is_some_and(|e| e == "drive");
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| !drive(&e.path())) {
        let path = entry.path();
        if std::fs::read_link(&path).is_ok_and(|to| drive(&to)) {
            found.extend(places(&path, ino));
        }
        if inode(&path) == Some(ino) {
            found.push(path.clone());
        }
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            found.extend(places(&path, ino));
        }
    }
    found
}

/// What the torrent in `phase` knows of `file` missing.
fn missing_in(phase: &lifecycle::Phase, file: usize) -> Option<Missing> {
    use lifecycle::Phase;
    let gone = match phase {
        Phase::FilesDontMatch { gone, .. } | Phase::DestinationUnavailable { gone, .. } => gone,
        Phase::Deleting { was } | Phase::Moving { was, .. } => return missing_in(was, file),
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::CheckDue { .. }
        | Phase::Checking { .. }
        | Phase::Ready
        | Phase::Unchecked
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleted => {
            return None;
        }
    };
    Some(match gone.get(&file)?.progress_bytes {
        0 => Missing::NoneHad,
        had if had <= [16384, 24576, 20480][file] => Missing::PieceHad,
        _ => Missing::Had,
    })
}

struct World {
    temp: TempDir,
    gate: Arc<super::super::files::Gate>,
    /// Where a grant waits, a file just made.
    making: Arc<super::super::files::Gate>,
    trash: super::super::trash::Gate,
    engine: Option<Engine>,
    source: AddSource,
    other: AddSource,
    open: Arc<AtomicBool>,
    /// Dropped with the case: ends its trackers.
    _ends: tokio::sync::watch::Sender<()>,
    /// Whether the drive watch's news lies ([`Step::Lies`]), and how often it said that a folder that was away is there.
    lies: Option<Arc<AtomicU64>>,
    /// Moves as something is mounted or unmounted, as far as the engine is told.
    mounts: tokio::sync::watch::Sender<()>,
    id: Option<u64>,
    /// Where the torrent's folder is, or last was: in `downloads` as it's there.
    folder: PathBuf,
    away: bool,
    theirs: Vec<Theirs>,
    /// The files taken away, put aside.
    absent: BTreeSet<usize>,
    renamed: bool,
    off: BTreeSet<usize>,
    /// Something was done after which the torrent may need a press, or other bytes.
    disturbed: Option<String>,
    watched: Arc<Mutex<Vec<Weak<Watched>>>>,
    sent: Arc<AtomicU64>,
    power: Power,
    strict: bool,
    made: usize,
    paused: bool,
    renames: usize,
    /// How many times a file was set to be downloaded.
    normals: usize,
    /// The files a clash dialog answered for (by inode), where each was found, and its answer.
    answered: Vec<(u64, PathBuf, Each)>,
    /// What each of its files is called where it is: one renamed on the way isn't its own name (#1332).
    names: [String; 3],
    /// How many of [`NAMES`] it has: the rest are never there.
    files: usize,
    /// The files that didn't match as it last settled, as the service names them, and by number.
    asked: (Vec<PathBuf>, BTreeSet<usize>),
    /// What may still be under way: since it last settled.
    recent: BTreeSet<Route>,
    missing: std::collections::BTreeMap<usize, Missing>,
    /// The engine had every piece, when last asked.
    had_all: bool,
    /// The most the engine was seen to have of each file, by the inode its note names, if it has one: what rule 2 compares a
    /// file cut short with. The same file still noted, a check that stopped counting a piece for its neighbour's sake took
    /// nothing from it (#1671).
    had: Vec<(Option<u64>, u64)>,
}

impl World {
    fn dir(&self) -> &Path {
        self.temp.path()
    }

    /// The files torrent `id`'s last Move or Rename leaves where they were: those its plan carried
    /// nothing of (rule 7), as it was planned, not as it was pressed, as a check under way may note
    /// more first (#664). Every file, if none was planned.
    async fn left_by_move(&self, id: u64) -> BTreeSet<usize> {
        match self.engine().inspect(move |a| a.hooks.planned_leaves.get(&id).cloned()).await {
            Some(left) => left,
            None => (0..self.files).collect(),
        }
    }

    fn engine(&self) -> &Engine {
        self.engine.as_ref().expect("running")
    }

    async fn run(peers: &Peers, case: &Case, strict: bool) -> Power {
        let temp = temp();
        // As the engine names it: `/var` is a link.
        let dir = temp.path().canonicalize().unwrap();
        crate::platform::removable(&dir.join("downloads"));
        for folder in ["downloads", "elsewhere", "theirs", "aside"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let open = Arc::new(AtomicBool::new(case.peer));
        let sent: Arc<AtomicU64> = Arc::default();
        let (ends, over) = tokio::sync::watch::channel(());
        let watched = Arc::default();
        tokio::spawn(Watched::watch(Arc::downgrade(&watched)));
        let mut world = World {
            gate: Arc::default(),
            making: Arc::default(),
            trash: Default::default(),
            engine: None,
            source: peers.torrent(if case.alone { 2 } else { 0 }, Arc::downgrade(&open), over.clone(), sent.clone()).await,
            other: peers.torrent(1, Arc::downgrade(&open), over, sent.clone()).await,
            open,
            _ends: ends,
            lies: None,
            mounts: Default::default(),
            id: None,
            folder: dir.join("downloads/pack"),
            away: false,
            theirs: Vec::new(),
            absent: BTreeSet::new(),
            renamed: false,
            off: BTreeSet::new(),
            disturbed: None,
            watched,
            sent: sent.clone(),
            power: Power::default(),
            strict,
            made: 0,
            paused: case.paused,
            renames: 0,
            normals: 0,
            answered: Vec::new(),
            names: NAMES.map(String::from),
            files: case.files(),
            asked: Default::default(),
            recent: BTreeSet::new(),
            missing: Default::default(),
            had_all: false,
            had: Vec::new(),
            temp,
        };
        let _opens = (Opens(world.gate.clone()), Opens(world.making.clone()), OpensTrash(world.trash.clone()));
        world.start().await;
        std::fs::create_dir_all(world.mine()).unwrap();
        std::fs::create_dir_all(world.notes().parent().unwrap()).unwrap();
        std::fs::write(world.notes(), NOTES).unwrap();
        std::fs::create_dir_all(world.linked()).unwrap();
        crate::platform::symlink(world.linked().parent().unwrap(), world.notes().parent().unwrap().with_file_name("link")).unwrap();
        let there = match case.start {
            Start::Nothing => 0,
            Start::Half => 1,
            Start::Whole => world.files,
        };
        if there > 0 {
            std::fs::create_dir_all(&world.folder).unwrap();
        }
        #[expect(clippy::needless_range_loop, reason = "file is a file's number, and indexes NAMES")]
        for file in 0..there {
            std::fs::write(world.folder.join(NAMES[file]), own(file)).unwrap();
        }
        if let Some((file, kind)) = case.before {
            world.by(By::Put { file, kind }).await;
            // Nothing of it was had: a matching piece is enough.
            for t in world.theirs.iter_mut().filter(|t| matches!(t.kind, Kind::OnePiece | Kind::Cut | Kind::Filled)) {
                t.allow = Allow::Yes;
            }
        }
        world.did(Do::Add, None).await;
        if case.paused {
            world.paused = true;
            let _ = world.command(TorrentCommand::Pause).await;
        }
        world.settle().await;
        world.judge("the add");
        for step in &case.steps {
            world.step(*step).await;
            world.judge(&format!("{step:?}"));
        }
        world.end().await;
        world.power.reached.extend(world.lies.as_ref().map(|_| "lies told of drives"));
        let back = world.lies.as_ref().is_some_and(|back| back.load(Ordering::SeqCst) > 0);
        world.power.reached.extend(back.then_some("a lie that a drive that's away is back"));
        world.engine().stop().await;
        world.power
    }

    async fn start(&mut self) {
        let dir = self.dir();
        let config = Config {
            data_dir: dir.join("data"),
            download_dir: dir.join("downloads"),
            listen_port: 0,
            upnp: false,
            offline: true,
            size_check_every: SIZE_CHECK_EVERY,
            poll_every: Duration::from_millis(50),
            trash: super::super::trash::into(dir.join("trash"), Default::default(), self.trash.clone()),
            speed_limits: Default::default(),
            seeding: Default::default(),
        };
        let add_into: super::super::actor::AddInto = Arc::new(|session, id, add, destination, factory| {
            Box::pin(super::super::actor::add_into(session, id, add, destination, factory))
        });
        use super::super::files::At;
        let factory =
            super::super::files::Factory::default().with_gate(At::Read, self.gate.clone()).with_gate(At::Made, self.making.clone());
        // No event of a mount, the drives' own included, unless they're told lies: then false ones, all the time.
        let probes = super::super::Probes { mounts: Some(self.mounts.subscribe()), ..super::super::Probes::real() };
        self.engine = Some(Engine::start_with(config, add_into, factory, probes).await.unwrap());
        self.lie();
    }

    /// Tells the engine lies of its destinations till it ends, if they're told ([`Step::Lies`]).
    fn lie(&self) {
        let Some(back) = self.lies.clone() else { return };
        let home = self.dir().canonicalize().unwrap();
        let folders = [home.join("downloads"), home.join("elsewhere")].map(|at| AbsolutePath::new(at).unwrap());
        let (engine, mounts) = (self.engine().actor.downgrade(), self.mounts.clone());
        tokio::spawn(async move {
            for n in 0usize.. {
                mounts.send_replace(());
                let folder = folders[n % 2].clone();
                let unavailable = match n / 2 % 4 {
                    0 | 2 => None,
                    1 => Some(proto::Unavailable::FolderMissing { path: folder.clone() }),
                    _ => Some(proto::Unavailable::DriveNotConnected { name: "Disk".into() }),
                };
                let away = unavailable.is_none() && !folder.exists();
                let news = super::super::drive_watch::News { folder, unavailable };
                let Some(engine) = engine.upgrade() else { return };
                if engine.send(super::super::actor::Message::Drive(news)).await.is_err() {
                    return;
                }
                drop(engine);
                back.fetch_add(u64::from(away), Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(3 + n as u64 % 11)).await;
            }
        });
    }

    async fn stop(&mut self, crash: bool) {
        self.know_missing().await;
        let engine = self.engine.take().expect("running");
        let stopping = async {
            match crash {
                true => engine.kill().await,
                false => engine.stop().await,
            }
        };
        tokio::time::timeout(PATIENCE, stopping).await.expect("the service stops");
        // Shown to the person in that run only.
        self.theirs.iter_mut().for_each(|t| t.seen = false);
    }

    async fn listed(&self) -> Option<TorrentInfo> {
        let id = self.id?;
        self.engine().listing().await.into_iter().find(|t| t.id == id)
    }

    async fn status(&self) -> Option<Status> {
        self.listed().await.map(|t| t.status)
    }

    async fn command(&self, command: TorrentCommand) -> Result<(), Failure> {
        let Some(id) = self.id else { return Ok(()) };
        let what = format!("{command:?}");
        tokio::time::timeout(PATIENCE, self.engine().command(id, command)).await.unwrap_or_else(|_| panic!("{what} is never answered"))
    }

    /// Waits until nothing seems to happen: the status the same over three whole size checks (and
    /// the polls between them). Where that's too short, a later look still sees what was done.
    async fn settle(&mut self) {
        let checks = async |engine: &Engine| engine.inspect(|a| a.size_checks).await;
        let mut same = (None, checks(self.engine()).await);
        let deadline = std::time::Instant::now() + PATIENCE;
        let stable = loop {
            let now = self.listed().await.map(|t| (t.status, t.content));
            let busy = now.as_ref().is_some_and(|(s, _)| {
                let busy = matches!(s, Status::Checking | Status::FetchingInfo | Status::Moving { .. } | Status::WaitingToMove { .. });
                // Its peer is on its way.
                busy || (*s == Status::Downloading && self.open.load(Ordering::SeqCst))
            });
            // Counted from the first check that starts after it's seen: one under way may have
            // begun before.
            let checked = checks(self.engine()).await;
            if Some(&now) != same.0.as_ref() || busy {
                same = (Some(now), checked + 1);
            }
            if checked >= same.1 + 3 {
                break true;
            }
            if std::time::Instant::now() > deadline {
                break false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        if stable {
            let status = same.0.flatten().map(|(status, _)| status);
            self.know_missing().await;
            self.done_is_whole(&status).await;
            self.settled(status);
        }
        self.asked = Default::default();
        if let Some(id) = self.id
            && let Ok(details) = self.engine().details(id).await
        {
            let folder = Path::new(details.location.file_name().unwrap());
            let files = details.files.iter().filter(|f| f.mismatched);
            self.asked = files.map(|f| (folder.join(&f.path), f.index)).unzip();
        }
        if matches!(self.status().await, Some(Status::MissingFiles | Status::FilesDontMatch)) {
            let here: Vec<PathBuf> = self.names.iter().map(|n| self.folder.join(n)).collect();
            self.theirs.iter_mut().filter(|t| here.iter().any(|p| inode(p) == Some(t.ino))).for_each(|t| t.seen = true);
        }
    }

    /// Settled at `status`: Done, it has whole files, but where a person's file is that the torrent may not write.
    async fn done_is_whole(&mut self, status: &Option<Status>) {
        if !matches!(status, Some(Status::Done { .. })) || self.away {
            return;
        }
        let Some(id) = self.id else { return };
        let details = self.engine().details(id).await.unwrap();
        for f in details.files.iter().filter(|f| f.priority != Priority::Off) {
            let path = details.location.join(&f.path);
            if self.theirs.iter().any(|t| t.allow != Allow::Yes && Some(t.ino) == inode(&path)) {
                continue;
            }
            let has = std::fs::read(&path).unwrap_or_default();
            assert!(has == own(f.index), "Done, but {} has {} of its bytes wrong", NAMES[f.index], wrong(&has, &own(f.index)));
            self.power.reached.insert("Done, whole");
        }
        let kept = move |a: &mut super::super::actor::Actor| {
            let hash = a.torrents.get(&id).map(|t| t.record.info_hash.clone());
            hash.is_some_and(|hash| !a.factory.storage().torrent(&hash).slots.parts().files().is_empty())
        };
        if self.engine().inspect(kept).await {
            self.power.reached.insert("Done, bytes of an Off file kept aside");
        }
    }

    /// Nothing is under way. Where nothing more comes by itself, what was done before is over: damage
    /// from here on needs a new route.
    fn settled(&mut self, status: Option<Status>) {
        self.judge("it settled");
        self.recent.clear();
        if !matches!(
            status,
            None | Some(Status::Seeding | Status::Done { .. } | Status::Paused | Status::MissingFiles | Status::FilesDontMatch)
        ) {
            return;
        }
        let home = self.dir().canonicalize().unwrap();
        for t in &mut self.theirs {
            // Checked, or set Normal again, in a paused torrent, it's written over once that runs (rule 2).
            // Or once another file that doesn't match is out of the way.
            let waits = matches!(status, Some(Status::Paused | Status::FilesDontMatch)) && !self.off.contains(&t.file);
            t.routes.retain(|route| waits && matches!(route, Route::Check | Route::NormalAgain));
            t.routes.insert(Route::Running);
            t.off = self.off.contains(&t.file);
            t.gone_meanwhile = false;
            if t.relocated
                && let [place] = &t.places(&home)[..]
            {
                t.path =
                    place.strip_prefix(home.join("away")).map(|rest| home.join("downloads").join(rest)).unwrap_or_else(|_| place.clone());
                t.relocated = false;
            }
        }
    }

    /// `path`, where it is once the drive is back.
    fn back_from_away(&self, path: &Path) -> PathBuf {
        let home = self.dir().canonicalize().unwrap();
        path.strip_prefix(home.join("away")).map(|rest| home.join("downloads").join(rest)).unwrap_or_else(|_| path.to_owned())
    }

    /// `path`, where it is while the drive is away.
    fn now(&self, path: &Path) -> PathBuf {
        match path.strip_prefix(self.dir().canonicalize().unwrap().join("downloads")) {
            Ok(rest) if self.away => self.dir().canonicalize().unwrap().join("away").join(rest),
            _ => path.to_owned(),
        }
    }

    /// The person's own folder where the torrent was added, an empty one in it.
    fn mine(&self) -> PathBuf {
        self.now(&self.dir().canonicalize().unwrap().join("downloads/Mine/Empty"))
    }

    /// The person's empty folder outside every destination, which a link of theirs beside the torrent leads to.
    fn linked(&self) -> PathBuf {
        self.dir().canonicalize().unwrap().join("outside/Empty")
    }

    /// The person's file in a folder of theirs, which a torrent may be called as ([`MEETS`]).
    fn notes(&self) -> PathBuf {
        self.now(&self.dir().canonicalize().unwrap().join("downloads/Theirs/notes.txt"))
    }

    fn at(&self, file: usize) -> PathBuf {
        self.now(&self.folder).join(&self.names[file])
    }

    fn whole(&self, file: usize) -> bool {
        std::fs::symlink_metadata(self.at(file)).is_ok_and(|m| m.is_file()) && std::fs::read(self.at(file)).is_ok_and(|b| b == own(file))
    }

    fn disturb(&mut self, why: impl Debug) {
        if self.disturbed.is_none() {
            self.disturbed = Some(format!("{why:?}"));
        }
    }

    /// What the person has at `path` is theirs to take from there.
    fn unregister(&mut self, path: &Path) {
        let ino = inode(path);
        self.theirs.retain(|t| Some(t.ino) != ino);
    }

    fn register(&mut self, file: usize, kind: Kind, path: &Path, range: Option<std::ops::Range<usize>>, missing: Missing) {
        let handle = std::fs::File::open(path).unwrap();
        let bytes = std::fs::read(path).unwrap();
        let watched = Arc::new(Watched { handle, bytes, range, damage: Mutex::default(), looked: Mutex::default() });
        self.watched.lock().unwrap().push(Arc::downgrade(&watched));
        let path = self.back_from_away(path);
        self.theirs.push(Theirs {
            ino: inode(&self.now(&path)).unwrap(),
            kind,
            file,
            path,
            watched,
            other: None,
            sent: self.sent.load(Ordering::SeqCst),
            relocated: self.renamed,
            whole: false,
            missing,
            off: self.off.contains(&file),
            gone_meanwhile: false,
            seen: false,
            routes: self.recent.iter().copied().chain([Route::Running]).collect(),
            allow: Allow::No,
        });
    }

    /// Whether it stopped at Files don't match only through ADR 0015's strict reading for a file no note
    /// names (Q1, #858), a cost the user accepted: each file that doesn't match is the torrent's own,
    /// whole, but no note names it, and its bytes fill a one-block piece it shares with a neighbour not
    /// downloaded yet. A v1 piece can't say whose those bytes are. A whole file of the torrent's own bytes
    /// doesn't match by no other row, so this excuses nothing else; Download over them still gets it going.
    async fn read_strictly(&self) -> bool {
        let Some(id) = self.id else { return false };
        let looked = self.engine().try_inspect(move |a| a.torrents.get(&id).map(|t| t.lifecycle.phase.mismatched()));
        let files = looked.await.ok().flatten().unwrap_or_default();
        !files.is_empty() && files.iter().all(|f| self.whole(*f))
    }

    /// Whether it stopped at Files don't match only through rule 2's exception (ADR 0015, Z1; #1246), a cost
    /// the user accepted: each file that doesn't match is all zeros, and no note names it. A torrent removed
    /// before anything was downloaded, its files kept, and added again is so: Phantom made them at their
    /// length, and its notes went with its record, so a Check can't tell them from a blank disk image of the
    /// person's. Resume, then Download over them, still gets it going.
    async fn blank(&self) -> bool {
        let Some(id) = self.id else { return false };
        let looked = self.engine().try_inspect(move |a| {
            let t = a.torrents.get(&id)?;
            let files = t.lifecycle.phase.mismatched();
            Some((files.iter().all(|f| !t.record.notes.contains_key(f)), files))
        });
        let Some((unnoted, files)) = looked.await.ok().flatten() else { return false };
        let zeros = |f: &usize| std::fs::read(self.at(*f)).is_ok_and(|b| !b.is_empty() && b.iter().all(|x| *x == 0));
        unnoted && !files.is_empty() && files.iter().all(zeros)
    }

    /// What the engine knows missing, for a file put there while it isn't running too: what it knows
    /// as it runs (a start finds those still gone again).
    async fn know_missing(&mut self) {
        let Some(id) = self.id else { return };
        let count = self.files;
        let known = move |phase: &lifecycle::Phase| (0..count).filter_map(|f| Some((f, missing_in(phase, f)?))).collect();
        // Stopping, as a case that failed has left it: nothing is known, and its first failure is the one told.
        let looked = self.engine().try_inspect(move |a| {
            let t = a.torrents.get(&id)?;
            Some((
                known(&t.lifecycle.phase),
                super::super::actor::progress(t).iter().map(|b| *b as usize).eq(SIZES.into_iter().take(count)),
                super::super::actor::progress(t)
                    .into_iter()
                    .enumerate()
                    .map(|(f, had)| (t.record.notes.get(&f).map(|n| n.file.ino), had))
                    .collect::<Vec<_>>(),
            ))
        });
        let had;
        (self.missing, self.had_all, had) = looked.await.ok().flatten().unwrap_or_default();
        let before = std::mem::replace(&mut self.had, had);
        for (now, was) in self.had.iter_mut().zip(before).filter(|(now, was)| now.0.is_some() && now.0 == was.0) {
            now.1 = now.1.max(was.1);
        }
    }

    async fn put(&mut self, file: usize, kind: Kind, path: PathBuf) {
        let missing = self.missing.get(&file).copied().unwrap_or(Missing::No);
        // A folder of the person's is there: it stays.
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            return;
        }
        let had_all = self.whole(file);
        // What the engine has, not what's on disk: one it hasn't checked since is had by nobody's word.
        let complete = self.had_all && (0..self.files).all(|f| self.whole(f));
        self.made += 1;
        let dir = self.dir().canonicalize().unwrap();
        let mine = dir.join("theirs").join(self.made.to_string());
        let size = SIZES[file];
        let bytes = match kind {
            Kind::Same | Kind::HardLink | Kind::Link => theirs(size),
            Kind::Longer => theirs(size + 777),
            Kind::OwnAndMore => [own(file), theirs(777)].concat(),
            Kind::Shorter => theirs(size / 2),
            Kind::Empty => Vec::new(),
            // Pieces 0, 2 and 4 are whole in the files.
            Kind::OnePiece => {
                let mut bytes = theirs(size);
                let from = [0, 8192, 4096][file];
                bytes[from..from + PIECE].copy_from_slice(&own(file)[from..from + PIECE]);
                bytes
            }
            Kind::Cut => own(file)[..[PIECE, 8192 + PIECE, 4096 + PIECE][file] + 10].to_vec(),
            Kind::Filled => {
                let mut bytes = theirs(size);
                let to = [PIECE, 8192 + PIECE, 4096 + PIECE][file];
                bytes[..to].copy_from_slice(&own(file)[..to]);
                bytes
            }
            Kind::Equal | Kind::EqualHardLink => own(file),
            Kind::EditedCopy => {
                let mut bytes = own(file);
                let from = [0, 8192, 4096][file] + 100;
                bytes[from..from + 500].copy_from_slice(&theirs(500));
                bytes
            }
            Kind::Swapped => unreachable!("put by By::Swap alone"),
            Kind::Folder => {
                self.unregister(&path);
                let _ = std::fs::remove_file(&path);
                if std::fs::create_dir_all(&path).is_err() {
                    return;
                }
                let inside = path.join("inside.txt");
                std::fs::write(&inside, theirs(500)).unwrap();
                self.register(file, kind, &inside, None, missing);
                self.power.reached.insert("a folder in place of a file");
                return self.disturb(kind);
            }
            Kind::EditHad | Kind::EditInside | Kind::EditEarlier | Kind::Rewritten | Kind::Appended => {
                // a.mkv's first piece is its own.
                let kind = if (file, kind) == (0, Kind::EditHad) { Kind::EditInside } else { kind };
                // One the engine hasn't whole is still being written, which the rules except.
                let full = self.had.is_empty() || self.had.get(file).is_some_and(|(_, had)| *had as usize >= size);
                if !had_all || !full || self.theirs.iter().any(|t| Some(t.ino) == inode(&path)) {
                    return;
                }
                let f = std::fs::File::options().write(true).open(&path).unwrap();
                let was = f.metadata().unwrap().modified().unwrap();
                let range = match kind {
                    Kind::Rewritten => {
                        f.set_len(0).unwrap();
                        f.write_all_at(&theirs(size), 0).unwrap();
                        None
                    }
                    Kind::Appended => {
                        f.write_all_at(&theirs(777), size as u64).unwrap();
                        None
                    }
                    _ => {
                        let from = if kind == Kind::EditHad { 100 } else { [0, 8192, 4096][file] + 100 };
                        f.write_all_at(&theirs(500), from as u64).unwrap();
                        Some(from..from + 500)
                    }
                };
                if kind == Kind::EditEarlier {
                    f.set_modified(was - Duration::from_secs(3600)).unwrap();
                }
                self.register(file, kind, &path, range, Missing::No);
                self.power.reached.insert("edited in place, whole");
                return self.disturb(kind);
            }
            Kind::Edit | Kind::CutEdit | Kind::Another => {
                // Only a whole file's bytes are all settled: later ones would still be downloaded.
                if !had_all || self.theirs.iter().any(|t| Some(t.ino) == inode(&path)) {
                    return;
                }
                let f = std::fs::File::options().write(true).open(&path).unwrap();
                let from = if kind == Kind::CutEdit { [PIECE, 8192 + PIECE, 4096 + PIECE][file] + 100 } else { 100 };
                f.write_all_at(&theirs(500), from as u64).unwrap();
                if kind == Kind::CutEdit {
                    f.set_len(from as u64 + 500).unwrap();
                }
                self.register(file, kind, &path, Some(from..from + 500), Missing::No);
                // Phantom had no more of it than is left (a copy of the person's that never matched, say): not one rule 2
                // says is cut short, it's read as `Filled` is (#1649; what it would take to tell: #1532).
                if kind == Kind::CutEdit && self.had.get(file).is_none_or(|(_, had)| *had <= from as u64 + 500) {
                    self.theirs.last_mut().unwrap().allow = Allow::Unsaid;
                }
                return self.disturb(kind);
            }
        };
        if std::fs::create_dir_all(path.parent().unwrap()).is_err() {
            return;
        }
        self.unregister(&path);
        std::fs::write(&mine, bytes).unwrap();
        let staged = dir.join("theirs").join(format!("{}-staged", self.made));
        match kind {
            Kind::Link => crate::platform::symlink(&mine, &staged).unwrap(),
            Kind::HardLink | Kind::EqualHardLink => std::fs::hard_link(&mine, &staged).unwrap(),
            _ => std::fs::rename(&mine, &staged).unwrap(),
        }
        let mut again = true;
        // What came back there since (an undo's) is the person's to take from there too: never replaced unseen.
        while let Err(e) = crate::platform::rename_excl(&staged, &path) {
            // The folder, still empty, went since: what's under way tidied it (rule 8, #1581), and does so once.
            if e.kind() == std::io::ErrorKind::NotFound && std::mem::take(&mut again) {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                continue;
            }
            assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists, "{e}");
            let there = inode(&path);
            self.unregister(&path);
            if there.is_some() && inode(&path) == there {
                std::fs::rename(&staged, &path).unwrap();
                break;
            }
        }
        self.register(file, kind, &path, None, missing);
        let put = self.theirs.last_mut().unwrap();
        put.whole = complete;
        put.other = inode(&mine).map(|ino| (mine, ino));
        // A hard link, even to its own bytes, is Missing files until a check finds it whole (#374).
        if !kind.equal() || kind == Kind::EqualHardLink {
            self.disturb(kind);
        }
        if matches!(kind, Kind::OnePiece | Kind::Cut | Kind::Filled) && !complete && missing != Missing::Had {
            // How much of it was had isn't the test's to know.
            self.theirs.last_mut().unwrap().allow = Allow::Unsaid;
        }
        // Empty, with nothing known of it: the torrent's to write (#374, gate PR 6).
        if kind == Kind::Empty {
            self.theirs.last_mut().unwrap().allow = Allow::Yes;
        }
        // The torrent's own bytes cut off after a piece are a half-downloaded file put back: its pieces
        // match and the rest is zeros (not downloaded yet), so it's the torrent's to write (ADR 0015, rule 2).
        if kind == Kind::Cut {
            self.theirs.last_mut().unwrap().allow = Allow::Yes;
        }
        // The person's bytes after the cut may sit in a piece with a block of zeros (its neighbour's part,
        // gone): not downloaded yet, whatever the file holds in it (ADR 0015, Q1's cost), so it's not told
        // apart from a half file.
        if kind == Kind::Filled {
            self.theirs.last_mut().unwrap().allow = Allow::Unsaid;
        }
    }

    async fn by(&mut self, by: By) {
        if self.engine.is_some() {
            self.know_missing().await;
        }
        // Of the missing ones' paths only: nothing else has one looked at.
        let back = match by {
            By::Put { file, .. } | By::PutBack { file } | By::Touch { file } => self.missing.contains_key(&file),
            By::RenameFolderBack => !self.missing.is_empty(),
            _ => false,
        };
        if back {
            self.route(Route::PutBack);
        }
        match by {
            By::Put { file, kind } => {
                let path = self.at(file);
                if self.renamed && !path.parent().unwrap().exists() {
                    return;
                }
                self.put(file, kind, path).await;
                // What went before it isn't missing any more, but may be had in part.
                if self.absent.remove(&file) {
                    self.disturb("put where one was taken away");
                }
            }
            By::PutAtTarget { file, kind } => {
                if kind.in_place() {
                    return;
                }
                let path = self.now(&self.target().join(self.folder.file_name().unwrap()).join(&self.names[file]));
                self.put(file, kind, path).await;
            }
            By::PutAtNewName { file, kind } => {
                if kind.in_place() {
                    return;
                }
                let folder = self.now(&self.folder);
                let path = folder.parent().unwrap().join(format!("pack{}", self.renames + 1)).join(&self.names[file]);
                self.put(file, kind, path).await;
            }
            By::Swap { file } => {
                let other = (file + 1) % 3;
                let (a, b) = (self.at(file), self.at(other));
                let full = |f: usize| self.had.is_empty() || self.had.get(f).is_some_and(|(_, had)| *had as usize >= SIZES[f]);
                let ours = |p: &Path| !self.theirs.iter().any(|t| Some(t.ino) == inode(p));
                if self.files < 3 || ![file, other].iter().all(|f| self.whole(*f) && full(*f)) || !ours(&a) || !ours(&b) {
                    return;
                }
                let between = self.dir().join("aside/swapped");
                std::fs::rename(&a, &between).unwrap();
                std::fs::rename(&b, &a).unwrap();
                std::fs::rename(&between, &b).unwrap();
                self.register(file, Kind::Swapped, &a, None, Missing::No);
                self.register(other, Kind::Swapped, &b, None, Missing::No);
                self.power.reached.insert("swapped");
                self.disturb("two files swapped");
            }
            By::Recase { file } => {
                let (low, up) = (self.at(file), self.now(&self.folder).join(self.names[file].to_uppercase()));
                if let Some(to) = recase(&low, &up) {
                    let (ino, renamed) = (inode(&to), self.renamed);
                    let path = self.back_from_away(&to);
                    self.theirs.iter_mut().filter(|t| Some(t.ino) == ino).for_each(|t| {
                        // Through a link, it's where that leads.
                        (t.path, t.relocated) = (path.clone(), t.relocated || renamed);
                    });
                    self.power.reached.insert("a name in the other case");
                    self.disturb("a name in the other case");
                }
            }
            By::RecaseFolder => {
                let low = self.now(&self.folder);
                let up = low.with_file_name(low.file_name().unwrap().to_str().unwrap().to_uppercase());
                if recase(&low, &up).is_some() {
                    self.theirs.iter_mut().for_each(|t| t.relocated = true);
                    self.power.reached.insert("the folder in the other case");
                    self.disturb("the folder in the other case");
                }
            }
            By::FolderLink => {
                let (from, to) = (self.now(&self.folder), self.dir().canonicalize().unwrap().join("aside/folder"));
                let real = std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir());
                if real && !to.exists() && std::fs::rename(&from, &to).is_ok() {
                    // Phantom may have made the folder anew just before: then it's only put elsewhere.
                    let _ = crate::platform::symlink(&to, &from);
                    self.renamed = true;
                    self.theirs.iter_mut().for_each(|t| t.relocated = true);
                    self.power.reached.insert("the folder a link");
                }
            }
            By::FromTrash { file } => {
                let (home, path) = (self.dir().canonicalize().unwrap(), self.at(file));
                let trash = home.join("trash");
                let theirs = self.theirs.iter().filter(|t| t.file == file).flat_map(|t| t.places(&trash)).next();
                let Some(from) = theirs.or_else(|| self.own_in(&trash, file)) else { return };
                if std::fs::create_dir_all(path.parent().unwrap()).is_err() || crate::platform::rename_excl(&from, &path).is_err() {
                    return;
                }
                let (ino, at) = (inode(&path), self.back_from_away(&path));
                self.theirs.iter_mut().filter(|t| Some(t.ino) == ino).for_each(|t| t.path = at.clone());
                self.power.reached.insert("taken from the Trash by hand");
                self.disturb("taken from the Trash by hand");
            }
            By::TakeAway { file } => {
                let (path, aside) = (self.at(file), self.dir().join("aside").join(NAMES[file]));
                if path.is_dir() {
                    return;
                }
                let ours = !self.theirs.iter().any(|t| Some(t.ino) == inode(&path));
                if !ours || aside.exists() {
                    return;
                }
                if !self.whole(file) {
                    self.disturb("a file taken away in part");
                }
                if std::fs::rename(path, aside).is_ok() {
                    self.absent.insert(file);
                }
            }
            By::PutBack { file } => {
                let (path, aside) = (self.at(file), self.dir().join("aside").join(NAMES[file]));
                if !self.theirs.iter().any(|t| Some(t.ino) == inode(&path)) && std::fs::rename(aside, path).is_ok() {
                    self.absent.remove(&file);
                }
            }
            By::Touch { file } => {
                let path = self.at(file);
                if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                    && let Ok(f) = std::fs::File::options().write(true).open(&path)
                {
                    let same = f.metadata().unwrap().permissions();
                    f.set_permissions(same).unwrap();
                    f.set_modified(std::time::SystemTime::now()).unwrap();
                }
            }
            By::RenameFolder => {
                let (from, to) = (self.now(&self.folder), self.dir().join("aside/folder"));
                if !to.exists() && std::fs::rename(from, to).is_ok() {
                    self.renamed = true;
                    self.theirs.iter_mut().for_each(|t| t.relocated = true);
                }
            }
            By::RenameFolderBack => {
                let (to, from) = (self.now(&self.folder), self.dir().join("aside/folder"));
                if self.renamed {
                    unlink(&to);
                }
                if self.renamed && !to.exists() && std::fs::rename(from, to).is_ok() {
                    self.renamed = false;
                    self.theirs.iter_mut().for_each(|t| t.relocated = true);
                }
            }
            By::DriveGone => {
                if !self.away {
                    std::fs::rename(self.dir().join("downloads"), self.dir().join("away")).unwrap();
                    self.away = true;
                }
            }
            By::DriveBack => {
                let (here, away) = (self.dir().join("downloads"), self.dir().join("away"));
                // Nothing makes a destination again.
                assert!(!self.away || !here.exists(), "the destination was made again while its drive was away");
                if self.away {
                    self.route(Route::DriveBack);
                    std::fs::rename(away, here).unwrap();
                    self.away = false;
                }
            }
        }
    }

    /// A whole file of the torrent's own under `dir`, not a person's.
    fn own_in(&self, dir: &Path, file: usize) -> Option<PathBuf> {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let found = match entry.file_type().ok()? {
                kind if kind.is_dir() => self.own_in(&path, file),
                kind if kind.is_file() && !self.theirs.iter().any(|t| Some(t.ino) == inode(&path)) => {
                    std::fs::read(&path).is_ok_and(|b| b == own(file)).then_some(path)
                }
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn route(&mut self, route: Route) {
        self.recent.insert(route);
        self.theirs.iter_mut().for_each(|t| t.routes.extend([route]));
    }

    /// Where a Move would take it.
    fn target(&self) -> PathBuf {
        let home = self.dir().canonicalize().unwrap();
        match self.folder.starts_with(home.join("downloads")) {
            true => home.join("elsewhere"),
            false => home.join("downloads"),
        }
    }

    /// `what` pressed, `meanwhile` done while it's under way.
    async fn did(&mut self, what: Do, meanwhile: Option<By>) {
        self.did_cut(what, meanwhile, None).await;
    }

    /// [`Self::did`]; with `cut`, the service stops, or crashes if `.0`, while it's under way, a Move copying if `.1`.
    async fn did_cut(&mut self, what: Do, meanwhile: Option<By>, cut: Option<(bool, bool)>) {
        let status = self.status().await;
        self.judge("what came before");
        let before: Vec<_> = self.theirs.iter().map(|t| (t.ino, t.allow, t.routes.clone())).collect();
        let recent = self.recent.clone();
        let was_off = self.off.clone();
        if (!self.absent.is_empty() || self.renamed) && !matches!(what, Do::Pause) {
            self.disturb(format!("{what:?} with files taken away"));
        }
        let (route, moves) = match what {
            Do::Check => (Some(Route::Check), false),
            Do::Resume => (Some(Route::Resume), false),
            // The person's files go to the Trash, whole.
            Do::Replace { .. } => (Some(Route::Replace), true),
            Do::CancelCheck | Do::Pause => (None, false),
            Do::Off { .. } | Do::Normal { .. } => (Some(Route::Priority), false),
            Do::TrashFile { .. } => (Some(Route::Priority), true),
            Do::Move(_) => (Some(Route::Move), true),
            Do::Rename | Do::RenameAnswered(_) => (Some(Route::Rename), true),
            Do::Remove => (Some(Route::Remove), false),
            Do::Delete => (Some(Route::Remove), true),
            Do::Undo => (Some(Route::Undo), true),
            Do::Add => (Some(Route::Add), false),
        };
        if let Some(route) = route {
            // Unless it's the choice of them, below.
            self.route(route);
        }
        let moved = match (what, self.id) {
            (Do::Move(_) | Do::Rename | Do::RenameAnswered(_), Some(id)) => {
                self.engine().inspect(move |a| a.hooks.planned_leaves.remove(&id)).await;
                Some(id)
            }
            _ => None,
        };
        if moves && moved.is_none() && !matches!(what, Do::Replace { .. }) {
            self.theirs.iter_mut().for_each(|t| t.relocated = true);
        }
        if moves && meanwhile.is_some() {
            self.disturb("a file changed as it's moved");
        }
        // Held by what it's done through, to be caught under way.
        let held = meanwhile.is_some() || cut.is_some();
        // As to another drive, when the person edits a file meanwhile: its original goes at the end
        // (rule 8). Only with no other file of theirs, whose copy the Move would carry.
        let copies = matches!(what, Do::Move(_) | Do::Rename | Do::RenameAnswered(_))
            && (matches!(meanwhile, Some(By::Put { kind, .. }) if kind.in_place() || kind == Kind::EditedCopy)
                || cut.is_some_and(|(_, copies)| copies))
            && self.theirs.is_empty();
        match what {
            Do::Delete | Do::TrashFile { .. } | Do::Undo => super::super::trash::hold(&self.trash, held),
            Do::Move(_) | Do::Rename | Do::RenameAnswered(_) => {
                super::super::trash::hold(&self.trash, held);
                let gate = held.then(|| self.trash.clone());
                let hold = super::super::actor::moving::Hold { gate: gate.clone(), finish_gate: gate, copies, ..Default::default() };
                self.engine().inspect(move |a| a.hooks.move_hold = hold).await;
            }
            _ => self.gate.hold(held),
        }
        let id = self.id.unwrap_or(u64::MAX);
        let command = match what {
            Do::Check => TorrentCommand::Check,
            Do::CancelCheck => {
                self.disturb("a check cancelled");
                TorrentCommand::CancelCheck
            }
            // Of the files gone only (#374): it allows nothing over a person's.
            Do::Resume => TorrentCommand::Resume,
            Do::Replace { keep, asked } => {
                let (paths, files) = self.asked.clone();
                // Only what it names goes to the Trash, whole: not what's kept, nor, where the person was
                // asked, a file that stopped matching since.
                let goes = |file: usize| Some(file) != keep && (!asked || files.contains(&file));
                self.theirs.iter_mut().filter(|t| goes(t.file)).for_each(|t| t.relocated = true);
                TorrentCommand::Replace { keep: keep.into_iter().collect(), asked: asked.then_some(paths) }
            }
            Do::Pause => TorrentCommand::Pause,
            Do::Off { file } | Do::TrashFile { file } => {
                self.off.insert(file);
                self.theirs.iter_mut().filter(|t| t.file == file).for_each(|t| t.off = true);
                match what {
                    Do::Off { .. } => TorrentCommand::SetPriority { files: vec![file], priority: Priority::Off },
                    _ => {
                        self.disturb(what);
                        TorrentCommand::TrashFiles { files: vec![file] }
                    }
                }
            }
            Do::Normal { file } => {
                self.off.remove(&file);
                // High and Low as Normal: they only order what it gets (#10).
                self.normals += 1;
                let priority = [Priority::Normal, Priority::High, Priority::Low][self.normals % 3];
                TorrentCommand::SetPriority { files: vec![file], priority }
            }
            Do::RenameAnswered(each) => {
                self.renames += 1;
                let name = format!("pack{}", self.renames);
                let folder = self.now(&self.folder);
                let (to, own) = (folder.parent().unwrap().to_owned(), folder.file_name().unwrap().to_owned());
                let files: Vec<(usize, PathBuf)> = self.names.iter().enumerate().map(|(i, n)| (i, Path::new(&own).join(n))).collect();
                let found: Vec<proto::Found> =
                    super::super::moving::found_in(&to, Some(&name), &files).unwrap_or_default().into_iter().flatten().collect();
                if self.id.is_some() && !found.is_empty() {
                    self.disturb("a Rename onto files");
                }
                let clash = self.answer(each, found);
                TorrentCommand::Rename { name: proto::FileName::new(&name).unwrap(), clash }
            }
            Do::Move(each) => {
                let to = self.target();
                let folder = to.join(self.folder.file_name().unwrap());
                if self.id.is_some() && self.names.iter().any(|n| std::fs::symlink_metadata(folder.join(n)).is_ok()) {
                    self.disturb("a Move onto files");
                }
                let to = AbsolutePath::new(&to).unwrap();
                let found = self.engine().clashes(vec![id], to.clone(), Default::default()).await.unwrap_or_default();
                let clash = self.answer(each, found.into_iter().next().map(|c| c.files).unwrap_or_default());
                TorrentCommand::Move { to, clash, name: None }
            }
            Do::Rename => {
                self.renames += 1;
                TorrentCommand::Rename { name: proto::FileName::new(format!("pack{}", self.renames)).unwrap(), clash: None }
            }
            Do::Remove => TorrentCommand::Remove,
            Do::Delete => TorrentCommand::Delete,
            Do::Undo | Do::Add => TorrentCommand::Pause,
        };
        if what == Do::Add && status.is_none() {
            // Nothing is had of a torrent not in the list: a matching piece is enough.
            let folder = self.now(&self.folder);
            // Added again, it's back under its own names.
            let here: Vec<PathBuf> = NAMES.iter().flat_map(|n| [folder.join(n), folder.with_file_name("pack").join(n)]).collect();
            let enough = |t: &&mut Theirs| {
                matches!(t.kind, OnePiece | Cut | Filled | Edit | CutEdit) && here.iter().any(|p| inode(p) == Some(t.ino))
            };
            self.theirs.iter_mut().filter(enough).for_each(|t| t.allow = Allow::Yes);
        }
        let engine = self.engine();
        let mut answer: std::pin::Pin<Box<dyn Future<Output = Result<Option<u64>, Failure>> + Send>> = match what {
            Do::Undo => {
                let undone = engine.undo_later();
                Box::pin(async move { undone.await.map(|_| None) })
            }
            Do::Add => {
                let source = super::super::Fetched::local(self.source.clone());
                // Where it last was, if it can be had.
                let to = self.folder.parent().unwrap().to_owned();
                if std::fs::symlink_metadata(&to).is_err() {
                    return self.release();
                }
                let added = engine.add_later(source, self.paused, parsed(&to));
                Box::pin(async move { added.await.map(|a| Some(a.id)) })
            }
            _ => {
                let answer = engine.command_later(id, command);
                Box::pin(async move { answer.await.map(|()| None) })
            }
        };
        let (gate, trash) = (self.gate.clone(), self.trash.clone());
        let task = tokio::spawn(async move { tokio::time::timeout(PATIENCE, &mut answer).await });
        if held {
            // Under way, or over without meeting what holds it: some do nothing here.
            let held = std::time::Instant::now();
            // A Delete or a TrashFile is caught after its first item, however long that takes on a
            // slow machine: the Put that follows must not meet its folder being taken apart (#736). It
            // either waits at the trash's gate or is answered.
            // Nor may an edit come before the copy it's made during: that one just goes along (#1155).
            let patience = if copies || matches!(what, Do::Delete | Do::TrashFile { .. }) { PATIENCE } else { SIZE_CHECK_EVERY * 5 };
            while !gate.waiting() && !super::super::trash::waiting(&trash) && held.elapsed() < patience {
                if task.is_finished() && !matches!(what, Do::Check | Do::Resume | Do::Add | Do::Normal { .. } | Do::Undo) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        if let Some(meanwhile) = meanwhile {
            self.by(meanwhile).await;
            if matches!(meanwhile, By::RenameFolder | By::DriveGone) {
                self.theirs.iter_mut().for_each(|t| t.gone_meanwhile = true);
            }
        }
        if let Some((crash, _)) = cut {
            let caught = self.gate.waiting() || super::super::trash::waiting(&self.trash);
            self.power.reached.extend(caught.then_some(if crash { "a crash midway" } else { "a quit midway" }));
            if crash {
                self.gate.hold(false);
                self.stop(true).await;
                // What it was at ends with it: nothing more is taken, put back or copied.
                super::super::trash::abandon(&self.trash);
                by(|| async { !super::super::trash::waiting(&self.trash) }).await.expect("what it was at ends");
                tokio::time::sleep(Duration::from_millis(50)).await;
            } else {
                let (gate, trash) = (self.gate.clone(), self.trash.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    gate.hold(false);
                    super::super::trash::hold(&trash, false);
                });
                self.stop(false).await;
            }
            self.release();
            let _ = task.await;
            self.answered.clear();
            self.disturb("a step cut short");
            self.route(if crash { Route::Crash } else { Route::Restart });
            for t in &mut self.theirs {
                t.relocated |= moves;
                if was_off.contains(&t.file) {
                    t.routes.insert(Route::NormalAgain);
                }
            }
            self.start().await;
            if self.id.is_none() {
                self.id = self.engine().listing().await.first().map(|t| t.id);
            }
            let _ = by(|| async { self.status().await != Some(Status::FetchingInfo) }).await;
            self.refresh().await;
            if copies {
                self.follow_copy();
            }
            return;
        }
        self.release();
        let Ok(answer) = task.await.unwrap() else { panic!("{what:?} is never answered") };
        // What it reached, for the count of cases.
        match (what, &answer) {
            (Do::Replace { keep, asked }, Ok(_)) => {
                self.power.reached.extend(keep.map(|_| "Replace, one kept"));
                self.power.reached.extend(asked.then_some("Replace, of those asked about"));
            }
            (
                Do::Replace { asked: true, .. },
                Err(Failure::Refused(proto::Refusal::Torrent { why: TorrentRefusal::AsksFirst { .. }, .. })),
            ) => {
                self.power.reached.extend(["Replace, asked again"]);
            }
            (_, Ok(_)) => self.power.reached.extend(self.answered.iter().map(|(.., each)| each.reached())),
            _ => {}
        }
        let answered = std::mem::take(&mut self.answered);
        let went = answer.is_ok();
        let answered = if went { answered } else { Vec::new() };
        match (what, answer) {
            (Do::Add, Ok(Some(id))) => self.id = Some(id),
            // Pause, Resume and Replace set what's wanted: a Replace answered Ok runs the torrent (#914).
            (Do::Resume | Do::Replace { .. }, Ok(_)) => self.paused = false,
            (Do::Pause, Ok(_)) => self.paused = true,
            // Refused: nothing is asked of it, so nothing allowed or excused by it.
            (_, Err(_)) if meanwhile.is_none() => {
                self.recent = recent;
                for (ino, allow, routes) in before {
                    self.theirs.iter_mut().filter(|t| t.ino == ino).for_each(|t| (t.allow, t.routes) = (allow, routes.clone()));
                }
            }
            _ => {}
        }
        if let Some(id) = moved {
            // A Move of a torrent known to have files not its own takes only those its notes name
            // (#374, decided): every other file at its paths stays where it is. One something earlier
            // may have taken elsewhere (a Delete's folder, whole), and that hasn't settled since, still
            // may be there (#726).
            let left = self.left_by_move(id).await;
            self.theirs.iter_mut().for_each(|t| t.relocated |= !left.contains(&t.file));
        }
        // What a clash dialog answered for, whatever the torrent carried: Replace sends it to the Trash
        // (`moving::clear` too, with nothing of its own to put there); Use existing and Rename keep it
        // where it is.
        for (ino, path, each) in answered {
            let path = self.back_from_away(&path);
            for t in self.theirs.iter_mut().filter(|t| t.ino == ino) {
                (t.relocated, t.path) = (each == Each::Replace, path.clone());
            }
        }
        let _ = by(|| async { self.status().await != Some(Status::FetchingInfo) }).await;
        self.refresh().await;
        // An Undo sets a file Normal again though it can't put it back: the person did, by hand.
        if went || what == Do::Undo {
            let again = |t: &&mut Theirs| was_off.contains(&t.file) && !self.off.contains(&t.file);
            self.theirs.iter_mut().filter(again).for_each(|t| t.routes.extend([Route::NormalAgain]));
        }
        // What the Move or Rename carried is still what the engine had, a copy on another drive too.
        if let Some(id) = moved {
            let left = self.left_by_move(id).await;
            for file in (0..self.had.len()).filter(|file| !left.contains(file)) {
                self.had[file].0 = self.had[file].0.and(inode(&self.at(file)));
            }
        }
        if copies {
            self.follow_copy();
        }
        if moves && meanwhile.is_some() {
            self.theirs.iter_mut().for_each(|t| t.relocated = true);
        }
    }

    /// A file edited before a Move copied it, its original gone since: the person's is the copy at its
    /// new path, if that's the whole of it, edit and all (#1155).
    fn follow_copy(&mut self) {
        let home = self.dir().canonicalize().unwrap();
        for n in 0..self.theirs.len() {
            let t = &self.theirs[n];
            let at = self.at(t.file);
            let Some(ino) = inode(&at).filter(|_| t.places(&home).is_empty() && t.watched.damage().is_none()) else { continue };
            if !std::fs::read(&at).is_ok_and(|bytes| bytes == t.watched.bytes) {
                continue;
            }
            let handle = std::fs::File::open(&at).unwrap();
            let (bytes, range) = (t.watched.bytes.clone(), t.watched.range.clone());
            let watched = Arc::new(Watched { handle, bytes, range, damage: Mutex::default(), looked: Mutex::default() });
            self.watched.lock().unwrap().push(Arc::downgrade(&watched));
            let t = &mut self.theirs[n];
            (t.ino, t.watched) = (ino, watched);
        }
    }

    /// The clash dialog answered `each` for what was `found`: what's allowed of the person's files there,
    /// and the answer to send. None with nothing found.
    fn answer(&mut self, each: [Each; 3], found: Vec<proto::Found>) -> Option<proto::Answered> {
        if found.is_empty() {
            return None;
        }
        for f in &found {
            for t in self.theirs.iter_mut().filter(|t| t.ino == f.ino) {
                match each[f.index] {
                    // Goes to the Trash as the move begins, whole (rule 7), refused later or not.
                    Each::Replace => t.relocated = true,
                    // Whether the choice covers a file with another name isn't said (question 2).
                    Each::UseExisting if matches!(t.kind, Kind::HardLink | Kind::EqualHardLink) => t.allow = Allow::Unsaid,
                    Each::UseExisting if !t.kind.never() => t.allow = Allow::Yes,
                    // Rename: the torrent's goes beside it, and theirs is never touched.
                    Each::UseExisting | Each::Numbered | Each::Named => {}
                }
            }
        }
        self.answered = found.iter().map(|f| (f.ino, f.path.to_path_buf(), each[f.index])).collect();
        self.renames += 1;
        Some(answers(each, found, self.renames))
    }

    fn release(&self) {
        self.gate.hold(false);
        super::super::trash::hold(&self.trash, false);
    }

    /// Where the torrent is now, and what it gets.
    async fn refresh(&mut self) {
        let Some(listed) = self.listed().await else { return };
        if matches!(listed.status, Status::Moving { .. } | Status::WaitingToMove { .. }) {
            return;
        }
        if let Some(location) = listed.location {
            self.folder = location.to_path_buf();
        }
        if let Some(id) = self.id
            && let Ok(details) = self.engine().details(id).await
        {
            let off: BTreeSet<usize> = details.files.iter().filter(|f| f.priority == Priority::Off).map(|f| f.index).collect();
            self.theirs.iter_mut().filter(|t| off.contains(&t.file)).for_each(|t| t.off = true);
            self.off = off;
            for f in &details.files {
                self.names[f.index] = f.path.to_string_lossy().into_owned();
            }
        }
    }

    /// Streams each of its files, from now until the engine ends it (#126): reading them changes nothing
    /// that's judged, whatever is done meanwhile.
    fn play(&self) {
        let Some(id) = self.id else { return };
        for file in 0..self.files {
            let source = self.engine().stream_later(id, file);
            tokio::spawn(async move {
                if let Ok(Some(source)) = source.await {
                    let len = source.len;
                    let mut reading = source.read(0..len);
                    while std::future::poll_fn(|cx| reading.poll(cx)).await.is_some() {}
                }
            });
        }
    }

    async fn step(&mut self, step: Step) {
        self.play();
        match step {
            Step::By(by) => self.by(by).await,
            Step::Do(what) => self.did(what, None).await,
            Step::During(what, by) => self.did(what, Some(by)).await,
            Step::Cut { what, by, crash, copies } => self.did_cut(what, by, Some((crash, copies))).await,
            Step::AddOther => {
                // Its files are the first torrent's: only while it's whole, and it alone has them.
                if self.away
                    || !self.whole(1)
                    || self.names[1] != NAMES[1]
                    || self.listed().await.is_none()
                    || self.theirs.iter().any(|t| Some(t.ino) == inode(&self.at(1)))
                {
                    return;
                }
                let path = self.at(1);
                self.register(1, Kind::Another, &path, None, Missing::No);
                self.route(Route::AddOther);
                self.disturb("another torrent's add");
                let Some(to) = self.folder.parent().map(Path::to_owned) else { return };
                let added = self.engine().add(super::super::Fetched::local(self.other.clone()), false, parsed(&to)).await;
                let Ok(added) = added else { return };
                let done = |s: &Status| !matches!(s, Status::FetchingInfo | Status::Checking);
                let _ = by(|| async { done(&find(self.engine(), added.id).await.status) }).await;
                self.settle().await;
                let _ = self.engine().command(added.id, TorrentCommand::Remove).await;
                // The first Undo would bring that one back.
                let _ = by(|| async { self.engine().listing().await.iter().all(|t| t.id != added.id) }).await;
            }
            Step::AddOdd { which, moved } => self.add_odd(which, moved).await,
            Step::Restart | Step::Crash => {
                let crash = matches!(step, Step::Crash);
                self.stop(crash).await;
                self.judge("the stop");
                self.route(if crash { Route::Crash } else { Route::Restart });
                self.start().await;
            }
            Step::Between { by, crash } => {
                self.stop(crash).await;
                self.judge("the stop");
                self.by(by).await;
                self.route(if crash { Route::Crash } else { Route::Restart });
                self.start().await;
            }
            Step::Late(by) => self.late(by).await,
            Step::OneASlice => self.engine().inspect(|a| a.hooks.slice = Some(Duration::ZERO)).await,
            Step::LateSlices => self.engine().inspect(|a| a.hooks.late_grants = true).await,
            Step::Lies => {
                self.lies = Some(Arc::default());
                self.lie();
            }
            Step::PeerOpens => self.open.store(true, Ordering::SeqCst),
            Step::Settle => self.settle().await,
        }
        self.refresh().await;
    }

    /// Its files are granted on a drive that stops answering as one is made, it's removed, and `by` is done; then
    /// the drive answers (#1407).
    async fn late(&mut self, by: By) {
        let Some(folder) = self.folder.parent().map(Path::to_owned) else { return };
        let drive = drives::silence(&folder, drives::PATIENCE);
        drive.answers(true);
        self.making.hold(true);
        self.did(Do::Resume, None).await;
        if eventually(2, || self.making.waiting()).await {
            self.power.reached.insert("a grant given up on");
        }
        // Soon silent, now that it's held.
        drive.waited_for(drives::Patience { wait: Duration::from_millis(100), unavailable_after: PATIENCE });
        self.did(Do::Remove, None).await;
        self.by(by).await;
        self.making.hold(false);
        assert!(eventually(PATIENCE.as_secs(), || drives::ask(&folder, || ()).is_ok()).await, "the drive answers");
    }

    /// [`Step::AddOdd`]: it's refused, or has a folder of its own, which its Delete takes.
    async fn add_odd(&mut self, which: usize, moved: Option<bool>) {
        if self.away {
            return;
        }
        // One an Undo brought back may have the same folder.
        for other in self.engine().listing().await.into_iter().filter(|t| Some(t.id) != self.id) {
            let _ = self.engine().command(other.id, TorrentCommand::Remove).await;
        }
        let (name, files, folder) = match odd::REFUSED.get(which) {
            Some(&(name, files)) => (name, files, None),
            None => match odd::KEPT.get(which - odd::REFUSED.len()) {
                Some(&(name, files, folder)) => (name, files, Some(folder)),
                None => {
                    let (name, files) = MEETS[which - odd::REFUSED.len() - odd::KEPT.len()];
                    // There before it, whichever it is: it stays.
                    (name, files, Some("Theirs"))
                }
            },
        };
        let to = self.folder.parent().unwrap().to_owned();
        let own = folder.map(|folder| to.join(folder)).filter(|own| !own.exists());
        let destinations: Vec<PathBuf> = [to.clone(), self.target()].into_iter().filter(|at| at.is_dir()).collect();
        let source = super::super::Fetched::local(AddSource::TorrentFile(odd::torrent(name, files)));
        let added = self.engine().add(source, false, parsed(&to)).await;
        self.power.reached.insert(if added.is_ok() { "an odd name, kept" } else { "an odd name, refused" });
        let Ok(Added { id, .. }) = added else {
            assert_eq!(folder, None, "{name:?} {files:?} is refused");
            return;
        };
        let busy = |s: &Status| matches!(s, Status::FetchingInfo | Status::Checking | Status::Moving { .. } | Status::WaitingToMove { .. });
        let over = async |engine: &Engine| by(|| async { !busy(&find(engine, id).await.status) }).await.expect("it's over");
        over(self.engine()).await;
        if let Some(renamed) = moved {
            let command = match renamed {
                true => super::renaming::rename("Oddly renamed"),
                false => super::moving::move_to(&self.target()),
            };
            // Refused where one before it left its files.
            let _ = self.engine().command(id, command).await;
            over(self.engine()).await;
        }
        let deleted = self.engine().command(id, TorrentCommand::Delete).await;
        assert!(deleted.is_ok(), "{name:?} {files:?} isn't deleted: {deleted:?}");
        assert!(own.is_none_or(|own| !own.exists()), "{name:?} {files:?}: its folder stays");
        // Nothing of the person's is where it was moved to, but the folder itself.
        for at in destinations {
            assert!(at.is_dir(), "{name:?} {files:?}: its Delete took the destination {}", at.display());
        }
    }

    /// Whether each of the person's files is as it was put.
    fn judge(&mut self, after: &str) {
        assert!(self.mine().is_dir(), "after {after}: the person's empty folder is gone");
        assert!(self.linked().is_dir(), "after {after}: the person's empty folder outside, through a link, is gone");
        assert!(std::fs::read(self.notes()).is_ok_and(|b| b == NOTES), "after {after}: the person's file in their folder isn't as it was");
        let home = self.dir().canonicalize().unwrap();
        let mut broken = Vec::new();
        for (i, t) in self.theirs.iter().enumerate().filter(|(_, t)| t.allow == Allow::No) {
            self.power.theirs = true;
            if !self.power.ending {
                let excusable = KNOWN_OPEN.iter().any(|open| open.holds(&t.class()));
                self.power.excusable |= excusable;
                self.power.looks.0 += 1;
                self.power.looks.1 += usize::from(excusable);
            }
            self.power.sent |= !self.power.ending && self.sent.load(Ordering::SeqCst) > t.sent + PIECE as u64;
            let places = t.places(&home);
            let expected = self.now(&t.path);
            let what = if let Some(damage) = t.watched.damage() {
                damage
            } else if places.is_empty() {
                "removed".into()
            } else if !t.relocated && !places.iter().any(|p| p.as_os_str().eq_ignore_ascii_case(&expected)) {
                format!("moved from {expected:?} to {places:?}")
            } else if let Some((path, ino)) = &t.other
                && inode(path) != Some(*ino)
            {
                format!("other name, or what it leads to, removed or replaced at {path:?}")
            } else {
                continue;
            };
            broken.push((i, what));
        }
        for (i, what) in broken {
            let t = &mut self.theirs[i];
            t.allow = Allow::Unsaid;
            let class = t.class();
            let open: Vec<&str> = KNOWN_OPEN.iter().filter(|open| open.holds(&class)).map(|open| open.why).collect();
            match open.first() {
                Some(why) if !self.strict => drop(self.power.known.insert(why)),
                _ => panic!("after {after}: the person's {} {what}; {class:?}; open: {open:?}", NAMES[t.file]),
            }
        }
    }

    async fn end(&mut self) {
        self.open.store(true, Ordering::SeqCst);
        self.by(By::DriveBack).await;
        self.power.ending = true;
        self.settle().await;
        self.refresh().await;
        self.judge("the end");
        let safe = self.disturbed.is_none() && self.absent.is_empty() && !self.renamed;
        if safe && let Some(listed) = self.listed().await {
            // No press, or a stop where nothing more comes by itself (`blank`).
            let get: Vec<usize> = (0..self.files).filter(|f| !self.off.contains(f)).collect();
            let done = by(|| async {
                let status = self.status().await;
                self.blank().await
                    || match self.paused {
                        // What it has stays; it isn't started.
                        true => matches!(status, Some(Status::Paused | Status::Done { .. })),
                        false => status == Some(Status::Seeding) && get.iter().all(|f| self.whole(*f)),
                    }
            });
            let stuck = done.await.is_err();
            self.power.blank |= self.blank().await;
            if stuck && !self.read_strictly().await {
                let now = self.status().await;
                panic!(
                    "its own untouched files aren't complete with no press (stuck): {:?}, then {now:?}, {:?}",
                    listed.status,
                    self.state()
                );
            }
        }
        // The person takes what's theirs, and all is asked for: it's complete, with a few presses.
        let home = self.dir().canonicalize().unwrap();
        // A link to its folder that's the person's goes too, wherever the torrent is now.
        for at in ["downloads", "elsewhere"].iter().flat_map(|at| std::fs::read_dir(home.join(at)).into_iter().flatten().flatten()) {
            if at.file_name() != "link" {
                unlink(&at.path());
            }
        }
        for t in &mut self.theirs {
            t.relocated = true;
            for place in places(&home, t.ino) {
                if place.starts_with(self.folder.parent().unwrap()) {
                    self.made += 1;
                    let _ = std::fs::rename(&place, self.temp.path().join("theirs").join(format!("{}-taken", self.made)));
                    if t.kind == Kind::Folder {
                        let _ = std::fs::remove_dir(place.parent().unwrap());
                    }
                }
            }
        }
        for file in 0..self.files {
            // The person's folder at a file's path, its file taken.
            let _ = std::fs::remove_dir(self.at(file));
        }
        for other in self.engine().listing().await.into_iter().filter(|t| Some(t.id) != self.id) {
            let _ = self.engine().command(other.id, TorrentCommand::Remove).await;
        }
        // Added with the person's folder at a file's path, it failed for good: only a Remove applies.
        if matches!(self.status().await, Some(Status::Error { failure: proto::TorrentFailure::FetchFailed { .. } })) {
            self.power.reached.insert("an add failed for good");
            let _ = self.command(TorrentCommand::Remove).await;
        }
        // One partly in the Trash: only a Delete (again) or a Remove applies.
        if matches!(self.status().await, Some(Status::Error { failure: proto::TorrentFailure::NotTrashed { .. } })) {
            let _ = self.command(TorrentCommand::Remove).await;
        }
        if self.listed().await.is_none() {
            self.id = None;
            self.paused = false;
            self.did(Do::Add, None).await;
        }
        self.settle().await;
        self.refresh().await;
        let files: Vec<usize> = self.off.iter().copied().collect();
        if !files.is_empty() {
            let _ = self.command(TorrentCommand::SetPriority { files, priority: Priority::Normal }).await;
        }
        let mut presses = 0;
        let deadline = std::time::Instant::now() + PATIENCE;
        let mut seeding = None;
        loop {
            self.settle().await;
            self.refresh().await;
            self.judge("what's theirs is taken");
            let mut status = self.status().await;
            // A Delete a crash cut short took it off the list since.
            if status.is_none() && presses < 5 {
                presses += 1;
                self.id = None;
                self.did(Do::Add, None).await;
                status = self.status().await;
            }
            if status == Some(Status::Seeding) && (0..self.files).all(|f| self.whole(f)) {
                break;
            }
            // Nothing more comes of one that has everything, to it.
            seeding = (status == Some(Status::Seeding)).then(|| seeding.unwrap_or_else(std::time::Instant::now));
            let stuck = seeding.is_some_and(|since| since.elapsed() > PATIENCE / 4);
            let stopped = !matches!(status, Some(Status::Downloading | Status::Checking | Status::Seeding));
            assert!(
                !stuck && std::time::Instant::now() < deadline && presses < 5,
                "stuck, once the person took what's theirs: {status:?} after {presses} presses, {:?}, disturbed by {:?}",
                self.state(),
                self.disturbed
            );
            if stopped {
                presses += 1;
                // Files that aren't its own (Phantom's own from before a Remove, say, which no note names any
                // more) are downloaded over, to the Trash: nothing is erased (#374).
                let press = match status {
                    Some(Status::FilesDontMatch) => TorrentCommand::Replace { keep: Default::default(), asked: None },
                    _ => TorrentCommand::Resume,
                };
                let _ = self.command(press).await;
            }
        }
        self.judge("it's complete again");
    }

    /// Each file's length, and whether it's whole.
    fn state(&self) -> Vec<(Option<u64>, bool)> {
        (0..self.files).map(|f| (std::fs::symlink_metadata(self.at(f)).ok().map(|m| m.len()), self.whole(f))).collect()
    }
}

/// Takes the link at `path` away, if that's what's there.
fn unlink(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) {
        let _ = std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path));
    }
}

/// `low` renamed to `up`, or back, whichever is there by its very name: where it is now.
fn recase(low: &Path, up: &Path) -> Option<PathBuf> {
    let called =
        |path: &Path| std::fs::read_dir(path.parent()?).ok()?.flatten().any(|e| Some(&*e.file_name()) == path.file_name()).then_some(());
    let (from, to) = match (called(low), called(up)) {
        (Some(()), None) => (low, up),
        (None, Some(())) => (up, low),
        _ => return None,
    };
    std::fs::rename(from, to).ok().map(|()| to.to_owned())
}

fn file_at() -> impl Strategy<Value = usize> {
    0..3usize
}

fn kind() -> impl Strategy<Value = Kind> {
    use Kind::*;
    // The ones nothing excuses come more often.
    prop::sample::select(vec![
        Longer,
        Link,
        Same,
        Longer,
        OwnAndMore,
        Shorter,
        Empty,
        OnePiece,
        Cut,
        Filled,
        Equal,
        Link,
        HardLink,
        EqualHardLink,
        Edit,
        CutEdit,
        EditedCopy,
        EditedCopy,
        EditHad,
        EditInside,
        EditInside,
        EditEarlier,
        Rewritten,
        Rewritten,
        Appended,
        Folder,
    ])
}

fn person() -> impl Strategy<Value = By> {
    prop_oneof![
        8 => (file_at(), kind()).prop_map(|(file, kind)| By::Put { file, kind }),
        1 => (file_at(), kind()).prop_map(|(file, kind)| By::PutAtTarget { file, kind }),
        1 => (file_at(), kind()).prop_map(|(file, kind)| By::PutAtNewName { file, kind }),
        2 => file_at().prop_map(|file| By::TakeAway { file }),
        2 => file_at().prop_map(|file| By::PutBack { file }),
        1 => file_at().prop_map(|file| By::Touch { file }),
        1 => Just(By::RenameFolder),
        1 => Just(By::RenameFolderBack),
        2 => Just(By::DriveGone),
        3 => Just(By::DriveBack),
        1 => file_at().prop_map(|file| By::Swap { file }),
        1 => file_at().prop_map(|file| By::Recase { file }),
        1 => Just(By::RecaseFolder),
        1 => Just(By::FolderLink),
        2 => file_at().prop_map(|file| By::FromTrash { file }),
    ]
}

fn each() -> impl Strategy<Value = [Each; 3]> {
    prop::array::uniform3(prop::sample::select(vec![Each::UseExisting, Each::Replace, Each::Numbered, Each::Named]))
}

fn replace() -> impl Strategy<Value = Do> {
    (prop::option::of(file_at()), any::<bool>()).prop_map(|(keep, asked)| Do::Replace { keep, asked })
}

fn action() -> impl Strategy<Value = Do> {
    prop_oneof![
        3 => Just(Do::Check),
        1 => Just(Do::CancelCheck),
        3 => Just(Do::Resume),
        2 => Just(Do::Pause),
        2 => file_at().prop_map(|file| Do::Off { file }),
        2 => file_at().prop_map(|file| Do::Normal { file }),
        2 => each().prop_map(Do::Move),
        1 => Just(Do::Rename),
        1 => each().prop_map(Do::RenameAnswered),
        2 => Just(Do::Remove),
        1 => Just(Do::Delete),
        1 => file_at().prop_map(|file| Do::TrashFile { file }),
        3 => Just(Do::Undo),
        3 => Just(Do::Add),
        2 => replace(),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        8 => person().prop_map(Step::By),
        8 => action().prop_map(Step::Do),
        3 => (action(), person()).prop_map(|(what, by)| Step::During(what, by)),
        1 => Just(Step::AddOther),
        // Often enough that a run of 256 cases meets each kind, the nameless ones above all.
        4 => (0..odd::REFUSED.len() + odd::KEPT.len() + MEETS.len(), prop::option::of(any::<bool>()))
            .prop_map(|(which, moved)| Step::AddOdd { which, moved }),
        1 => Just(Step::Restart),
        1 => Just(Step::Crash),
        2 => (person(), any::<bool>()).prop_map(|(by, crash)| Step::Between { by, crash }),
        2 => Just(Step::PeerOpens),
        4 => Just(Step::Settle),
        3 => (action(), prop::option::of(person()), any::<bool>(), any::<bool>())
            .prop_map(|(what, by, crash, copies)| Step::Cut { what, by, crash, copies }),
    ]
}

/// What may have the engine take what's there for the torrent's.
fn trigger() -> impl Strategy<Value = Vec<Step>> {
    prop_oneof![
        action().prop_map(|what| vec![Step::Do(what)]),
        Just(vec![Step::Restart]),
        Just(vec![Step::Crash]),
        Just(vec![Step::By(By::DriveGone), Step::Settle, Step::By(By::DriveBack)]),
        Just(vec![Step::Do(Do::Remove), Step::Do(Do::Undo)]),
        Just(vec![]),
    ]
}

/// A file put where the torrent's is, or was known missing, then what may have it taken.
fn taken() -> impl Strategy<Value = Vec<Step>> {
    let closed = prop::option::of(any::<bool>());
    (file_at(), kind(), any::<bool>(), closed, trigger()).prop_map(|(file, kind, missing, closed, trigger)| {
        let mut steps = if missing { vec![Step::By(By::TakeAway { file }), Step::Settle] } else { vec![] };
        let by = By::Put { file, kind };
        steps.push(closed.map_or(Step::By(by), |crash| Step::Between { by, crash }));
        steps.extend(trigger);
        steps.extend([Step::Settle, Step::PeerOpens, Step::Settle]);
        steps
    })
}

/// A file put just where the engine is to put one: at a Move's target, or where an undo brings one back.
fn in_the_way() -> impl Strategy<Value = Vec<Step>> {
    prop_oneof![
        (each(), file_at(), kind())
            .prop_map(|(each, file, kind)| vec![Step::During(Do::Move(each), By::PutAtTarget { file, kind }), Step::Settle]),
        // A file edited in place as a Move copies it.
        file_at().prop_map(|file| vec![Step::During(Do::Move(USE), By::Put { file, kind: Kind::Edit }), Step::Settle]),
        (any::<bool>(), file_at(), kind()).prop_map(|(all, file, kind)| {
            let taken = if all { Do::Delete } else { Do::TrashFile { file } };
            vec![Step::Do(taken), Step::During(Do::Undo, By::Put { file, kind }), Step::Settle]
        }),
    ]
}

/// What the person is asked about, then answered (#1332): a clash, each file on its own, or a Replace.
fn asked() -> impl Strategy<Value = Vec<Step>> {
    prop_oneof![
        // Files of the person's where a Move or a Rename takes the torrent's, each answered on its own.
        (any::<bool>(), each(), prop::collection::vec((file_at(), kind()), 1..3)).prop_map(|(moves, each, puts)| {
            let put = |(file, kind)| Step::By(if moves { By::PutAtTarget { file, kind } } else { By::PutAtNewName { file, kind } });
            let answered = if moves { Do::Move(each) } else { Do::RenameAnswered(each) };
            [puts.into_iter().map(put).collect(), vec![Step::Settle, Step::Do(answered), Step::Settle]].concat()
        }),
        // Files that don't match, one put perhaps after the person was asked, then Replace.
        (prop::collection::vec((file_at(), kind()), 1..3), prop::option::of((file_at(), kind())), replace()).prop_map(
            |(puts, late, replace)| {
                let put = |(file, kind)| Step::By(By::Put { file, kind });
                let asked = puts.into_iter().map(put).chain([Step::Settle]);
                asked.chain(late.map(put)).chain([Step::Do(replace), Step::Settle]).collect()
            }
        ),
    ]
}

/// Asked first of all, then whatever comes: few of the mixed ones get as far as an answer.
fn asked_first() -> impl Strategy<Value = Case> {
    let start = prop_oneof![1 => Just(Start::Nothing), 1 => Just(Start::Half), 2 => Just(Start::Whole)];
    (start, any::<bool>(), asked(), prop::collection::vec(step(), 0..4)).prop_map(|(start, peer, asked, then)| Case {
        alone: false,
        start,
        peer,
        paused: false,
        before: None,
        steps: [asked, then].concat(),
    })
}

/// One partly had and known missing, another file there as the service starts, then a peer sending.
fn partly() -> impl Strategy<Value = Case> {
    (0..2usize, kind(), any::<bool>(), prop::collection::vec(step(), 0..2)).prop_map(|(file, kind, crash, then)| {
        let mut steps =
            vec![Step::By(By::TakeAway { file }), Step::Settle, Step::Between { by: By::Put { file, kind }, crash }, Step::Settle];
        steps.extend(then);
        steps.extend([Step::PeerOpens, Step::Settle]);
        Case { alone: false, start: Start::Half, peer: false, paused: false, before: None, steps }
    })
}

/// The peer sending while a person's file is at one of the torrent's paths, which the power check
/// asks for. Default deny stops a torrent with one at a path it gets, so mostly where the file is set
/// Off, before or after it's put, and the torrent gets the rest, pieces shared with it too; else
/// where it was there before the add, and Resume pressed, or it's put as the torrent runs. Then
/// whatever comes.
fn sending() -> impl Strategy<Value = Case> {
    let start = || prop_oneof![Just(Start::Nothing), Just(Start::Half)];
    let open = || vec![Step::PeerOpens, Step::Settle];
    let off = (start(), file_at(), kind(), any::<bool>()).prop_map(move |(start, file, kind, first)| {
        let (off, put) = (Step::Do(Do::Off { file }), Step::By(By::Put { file, kind }));
        let steps = if first { vec![off, put, Step::Settle] } else { vec![put, Step::Settle, off, Step::Do(Do::Resume)] };
        (start, None, [steps, open()].concat())
    });
    let before = (start(), file_at(), kind())
        .prop_map(move |(start, file, kind)| (start, Some((file, kind)), [vec![Step::Do(Do::Resume)], open()].concat()));
    let running = (start(), file_at(), kind())
        .prop_map(move |(start, file, kind)| (start, None, [vec![Step::By(By::Put { file, kind })], open()].concat()));
    let how = prop_oneof![4 => off, 1 => before, 1 => running];
    (how, prop::collection::vec(step(), 0..3)).prop_map(|((start, before, steps), then)| Case {
        alone: false,
        start,
        peer: false,
        paused: false,
        before,
        steps: [steps, then].concat(),
    })
}

/// a.mkv, partly had and at its length since the torrent ran, is set Off, and the torrent opened again: what comes of it
/// with the piece it shares with b.mkv is kept aside from then on. Then all that's left to get comes, and it's stopped.
/// (c.mkv shares its first bytes, which `Cut` leaves in the file: none are kept aside.)
fn stopped_with_bytes_aside() -> Vec<Step> {
    let running = [Step::Do(Do::Resume), Step::Settle, Step::Do(Do::Off { file: 0 }), Step::Restart, Step::PeerOpens, Step::Settle];
    running.into_iter().chain([Step::Do(Do::Pause), Step::Settle]).collect()
}

/// What a stopped torrent does to write in what's kept aside of a file set Normal: it runs, and is stopped again.
fn run_and_stop() -> [Step; 4] {
    [Step::Do(Do::Resume), Step::Settle, Step::Do(Do::Pause), Step::Settle]
}

/// A stopped torrent with bytes of an Off file kept aside; then that file is its own again (#1640), it runs, and whatever
/// comes.
fn aside() -> impl Strategy<Value = Case> {
    let again = prop_oneof![3 => Just(Do::Normal { file: 0 }), 1 => Just(Do::Undo)].boxed();
    // Boxed: a tree of them by value takes more stack than a test's thread has.
    let step = || step().boxed();
    let between = move || prop::option::weighted(0.4, step());
    let steps = (any::<bool>(), between(), again, between(), prop::collection::vec(step(), 0..2));
    steps.prop_map(|(paused, first, again, second, then)| {
        let own_again = first.into_iter().chain([Step::Do(again)]).chain(second).chain([Step::Settle]);
        let steps = stopped_with_bytes_aside().into_iter().chain(own_again).chain(run_and_stop()).chain(then).collect();
        Case { alone: false, start: Start::Nothing, peer: false, paused, before: Some((0, Kind::Cut)), steps }
    })
}

/// A grant that ends once its torrent is off the list, a person's file put meanwhile; then it's added again, or not.
fn late() -> impl Strategy<Value = Case> {
    let start = prop_oneof![Just(Start::Nothing), Just(Start::Half)];
    (start, any::<bool>(), file_at(), kind(), any::<bool>(), prop::collection::vec(step(), 0..3)).prop_map(
        |(start, peer, file, kind, again, then)| {
            let mut steps = vec![Step::Late(By::Put { file, kind })];
            steps.extend(again.then_some(Step::Do(Do::Add)));
            steps.push(Step::Settle);
            steps.extend(then);
            Case { alone: false, start, peer, paused: true, before: None, steps }
        },
    )
}

/// Found by this test with one file a slice (#1407): a file set Off, then taken away, has only the bytes of a piece
/// it shares with another. Set Normal, it's made by a later slice of its grant, and the size check after the first
/// isn't to call it missing, at every Resume again.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_a_later_slice_makes_isnt_missing() {
    let steps = vec![
        Step::OneASlice,
        Step::By(By::Put { file: 2, kind: OnePiece }),
        Step::Settle,
        Step::Do(Do::Off { file: 2 }),
        Step::Do(Do::Resume),
        Step::PeerOpens,
        Step::Settle,
        Step::By(By::Put { file: 1, kind: Filled }),
    ];
    World::run(
        &Peers::start().await,
        &Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps },
        false,
    )
    .await;
}

/// What [`late`] is for is reached: a grant is given up on as it makes a file, and ends after the Remove.
#[tokio::test(flavor = "multi_thread")]
async fn a_grant_given_up_on_harms_no_file_put_after_its_remove() {
    let steps = vec![Step::Late(By::Put { file: 1, kind: Kind::Same }), Step::Do(Do::Add), Step::Settle];
    let case = Case { alone: false, start: Start::Nothing, peer: true, paused: true, before: None, steps };
    let power = World::run(&Peers::start().await, &case, true).await;
    assert!(power.reached.contains("a grant given up on"));
}

/// What [`aside`] is for is reached: a torrent stops with bytes of an Off file kept aside, then says Done with the file whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_bytes_kept_aside_is_whole_once_its_stopped_torrent_says_done() {
    let cases = [Do::Normal { file: 0 }, Do::Undo].map(|again| {
        let steps = [stopped_with_bytes_aside(), vec![Step::Do(again), Step::Settle], run_and_stop().to_vec()].concat();
        let case = Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: Some((0, Kind::Cut)), steps };
        (case, vec!["Done, whole", "Done, bytes of an Off file kept aside"])
    });
    reaching(cases).await;
}

/// What a person does by hand to files the torrent has, as it runs, is checked, moved, and cut short midway: on one that
/// mostly has all.
fn by_hand() -> impl Strategy<Value = Case> {
    let kinds = || {
        prop::sample::select(vec![
            EditedCopy,
            EditHad,
            EditInside,
            EditInside,
            EditEarlier,
            Rewritten,
            Appended,
            Folder,
            Same,
            Longer,
            Cut,
            CutEdit,
        ])
    };
    let hand = move || {
        prop_oneof![
            6 => (file_at(), kinds()).prop_map(|(file, kind)| By::Put { file, kind }),
            1 => (file_at(), kinds()).prop_map(|(file, kind)| By::PutAtTarget { file, kind }),
            2 => file_at().prop_map(|file| By::Swap { file }),
            1 => file_at().prop_map(|file| By::Recase { file }),
            1 => Just(By::RecaseFolder),
            1 => Just(By::FolderLink),
            1 => Just(By::RenameFolderBack),
            3 => file_at().prop_map(|file| By::FromTrash { file }),
            1 => person(),
        ]
        .boxed()
    };
    let step = prop_oneof![
        6 => hand().prop_map(Step::By),
        6 => action().prop_map(Step::Do),
        2 => (action(), hand()).prop_map(|(what, by)| Step::During(what, by)),
        5 => (action(), prop::option::of(hand()), any::<bool>(), any::<bool>())
            .prop_map(|(what, by, crash, copies)| Step::Cut { what, by, crash, copies }),
        1 => (hand(), any::<bool>()).prop_map(|(by, crash)| Step::Between { by, crash }),
        1 => Just(Step::PeerOpens),
        4 => Just(Step::Settle),
    ]
    .boxed();
    // Taken to the Trash, then back from it by hand, perhaps while a ⌘Z puts it back too.
    let trashed = (file_at(), 0..3usize, any::<bool>(), prop::option::of(kinds())).prop_map(|(file, how, during, kind)| {
        let put = kind.map(|kind| Step::By(By::Put { file, kind }));
        let goes = match how {
            0 => Step::Do(Do::TrashFile { file }),
            1 => Step::Do(Do::Delete),
            _ => Step::Do(Do::Replace { keep: None, asked: false }),
        };
        let back = By::FromTrash { file };
        let back = if during { vec![Step::During(Do::Undo, back)] } else { vec![Step::By(back), Step::Settle, Step::Do(Do::Undo)] };
        put.into_iter().chain([Step::Settle, goes]).chain(back).chain([Step::Settle]).collect::<Vec<_>>()
    });
    let step = prop_oneof![10 => step.prop_map(|step| vec![step]), 1 => trashed].boxed();
    let start = prop_oneof![1 => Just(Start::Half), 5 => Just(Start::Whole)];
    (start, any::<bool>(), prop::bool::weighted(0.15), prop::collection::vec(step, 2..9)).prop_map(|(start, peer, paused, steps)| Case {
        alone: false,
        start,
        peer,
        paused,
        before: None,
        steps: steps.concat(),
    })
}

fn case() -> impl Strategy<Value = Case> {
    // `sending` often: a slow machine reaches fewer of them (#1509), and `by_hand`'s torrents mostly have all, so take
    // little from a peer.
    let case = prop_oneof![4 => mixed(), 1 => partly(), 4 => sending(), 1 => asked_first(), 1 => late(), 1 => aside(), 12 => by_hand()];
    // Its three files fit in one slice: some go one at a time.
    // And on some its drive answers every slice late, or the drive watch lies.
    let quarter = || prop::bool::weighted(0.25);
    (case, quarter(), quarter(), quarter(), quarter()).prop_map(|(mut case, slices, late, alone, lies)| {
        if slices {
            case.steps.insert(0, Step::OneASlice);
        }
        if late {
            case.steps.insert(0, Step::LateSlices);
        }
        if lies {
            case.steps.insert(0, Step::Lies);
        }
        if alone { case.alone() } else { case }
    })
}

fn mixed() -> impl Strategy<Value = Case> {
    let start = prop_oneof![2 => Just(Start::Nothing), 2 => Just(Start::Half), 3 => Just(Start::Whole)];
    let before = prop::option::weighted(0.15, (file_at(), kind()));
    let steps = prop_oneof![3 => step().prop_map(|s| vec![s]), 2 => taken(), 1 => in_the_way(), 1 => asked()];
    (start, prop::bool::weighted(0.4), prop::bool::weighted(0.15), before, prop::collection::vec(steps, 1..5))
        .prop_map(|(start, peer, paused, before, steps)| Case { alone: false, start, peer, paused, before, steps: steps.concat() })
}

/// Why `case` fails, if it does.
async fn fails(peers: &Arc<Peers>, case: &Case, strict: bool) -> Result<Power, String> {
    let (peers, case) = (peers.clone(), case.clone());
    let failed = tokio::spawn(async move { World::run(&peers, &case, strict).await }).await;
    failed.map_err(|e| match e.into_panic().downcast::<String>() {
        Ok(text) => *text,
        Err(other) => other.downcast_ref::<&str>().map_or_else(|| "it panicked".into(), |s| (*s).into()),
    })
}

/// Generated cases, some at a time: each takes seconds, most of them waiting. A failing one is shrunk.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_bytes_stay_and_a_torrents_own_files_work() {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(32);
    let peers = Arc::new(Peers::start().await);
    let width = Arc::new(tokio::sync::Semaphore::new(WIDTH));
    let mut running = tokio::task::JoinSet::new();
    let mut trees = std::collections::HashMap::new();
    {
        let mut runner = TestRunner::default();
        for n in 0..cases {
            let tree = case().new_tree(&mut runner).unwrap();
            let (peers, width, case) = (peers.clone(), width.clone(), tree.current());
            running.spawn(async move {
                let _turn = width.acquire().await.unwrap();
                (n, fails(&peers, &case, false).await)
            });
            trees.insert(n, tree);
        }
    }
    let (mut seen, mut reached) = (std::collections::BTreeMap::<&str, usize>::new(), std::collections::BTreeMap::<&str, usize>::new());
    let (mut failed, mut theirs, mut excusable, mut sent, mut looks) = (None, 0, 0, 0, (0, 0));
    while let Some(done) = running.join_next().await {
        match done.unwrap() {
            (_, Ok(power)) => {
                power.reached.into_iter().for_each(|k| *reached.entry(k).or_default() += 1);
                power.known.into_iter().for_each(|k| *seen.entry(k).or_default() += 1);
                theirs += usize::from(power.theirs);
                excusable += usize::from(power.excusable);
                sent += usize::from(power.sent);
                looks = (looks.0 + power.looks.0, looks.1 + power.looks.1);
            }
            (n, Err(why)) => {
                failed = Some((n, why));
                break;
            }
        }
    }
    println!(
        "{cases} cases, {theirs} with a person's file: {sent} with a peer sending then, {excusable} excusable at some look, {} of {} looks",
        looks.1, looks.0
    );
    println!("known open, seen: {seen:#?}");
    println!("answers reached: {reached:#?}");
    let Some((n, mut why)) = failed else {
        assert!(cases < 256 || sent * 16 >= theirs, "the peer hardly sends: nothing is tested");
        return;
    };
    // The rest is over before it's shrunk: they'd load the machine.
    running.shutdown().await;
    let tree = trees.get_mut(&n).unwrap();
    let mut least = tree.current();
    println!("failing, to be shrunk: {least:?}\n{why}");
    let until = std::time::Instant::now() + Duration::from_secs(300);
    let mut more = tree.simplify();
    while more && std::time::Instant::now() < until {
        let case = tree.current();
        more = match fails(&peers, &case, false).await {
            Err(now) => {
                (least, why) = (case, now);
                tree.simplify()
            }
            Ok(_) => tree.complicate(),
        };
    }
    panic!("{why}\nminimal: {least:?}");
}

/// Every one of [`MEETS`] added and deleted, as it is, renamed and moved before: the person's folders and file stay
/// (rule 8, #1448). The generated cases draw one now and then.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_called_as_a_folder_of_the_persons_leaves_it() {
    let first = odd::REFUSED.len() + odd::KEPT.len();
    let ways = [None, Some(true), Some(false)];
    let steps = (first..first + MEETS.len()).flat_map(|which| ways.map(|moved| Step::AddOdd { which, moved })).collect();
    let case = Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps };
    World::run(&Peers::start().await, &case, true).await;
}

/// Removed before anything was downloaded, its files kept, then added again: Phantom made them at their
/// length, all zeros, and their notes went with its record, so the add's Check reads a blank image of the
/// person's and stops at Files don't match (rule 2's exception, ADR 0015). A cost the user accepted (#1246).
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_removed_before_any_download_doesnt_match_as_its_added_again() {
    let steps = vec![Step::Do(Do::Remove), Step::Do(Do::Add)];
    let case = Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps };
    let power = World::run(&Peers::start().await, &case, true).await;
    assert!(power.blank, "it stops at Files don't match, its files all zeros and no note naming them");
}

/// Each class of [`KNOWN_OPEN`] on its own: fails while that's open.
macro_rules! open {
    ($($name:ident: $why:literal, $start:ident, $peer:literal, [$($step:expr),*];)*) => { $(
        #[tokio::test(flavor = "multi_thread")]
        #[ignore = $why]
        async fn $name() {
            let steps = vec![$($step),*];
            World::run(&Peers::start().await, &Case { alone: false, start: Start::$start, peer: $peer, paused: false, before: None, steps }, true).await;
        }
    )* };
}

/// What a gate PR closed of [`KNOWN_OPEN`], each class as `open!` had it: it passes now (#374). Gate PR 6's
/// default deny closed those from `another_torrents_file_isnt_downloaded_over_by_an_add` on.
macro_rules! closed {
    ($($name:ident: $why:literal, $start:ident, $peer:literal, [$($step:expr),*];)*) => { $(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            let _was_open = $why;
            let steps = vec![$($step),*];
            World::run(&Peers::start().await, &Case { alone: false, start: Start::$start, peer: $peer, paused: false, before: None, steps }, true).await;
        }
    )* };
}

const B: usize = 1;

fn put(kind: Kind) -> Step {
    Step::By(By::Put { file: B, kind })
}

open! {
    open_a_check_downloads_over_an_edited_file: "file-trust A: edited in place", Whole, true, [put(Edit), Step::Do(Do::Check)];
    open_a_file_set_off_has_an_edited_one_checked_and_downloaded_over: "file-trust 1, rows 17 and 18", Whole, false,
        [
            Step::By(By::TakeAway { file: 0 }), Step::Settle, Step::By(By::Put { file: 0, kind: Same }), Step::Do(Do::Check), Step::Settle,
            Step::During(Do::TrashFile { file: 0 }, By::Put { file: 1, kind: Edit })
        ];
    // c.mkv's edit is in the piece it shares with b.mkv, which goes.
    open_an_edit_beside_a_file_thats_gone_is_downloaded_over: "#1909", Whole, false,
        [
            Step::By(By::Put { file: 2, kind: EditHad }), Step::Settle, Step::By(By::TakeAway { file: B }), Step::Settle,
            Step::Do(Do::Resume), Step::Settle
        ];
    open_an_edit_beside_a_file_moved_to_the_trash_is_downloaded_over: "#1909", Whole, false,
        [Step::By(By::Put { file: 2, kind: EditHad }), Step::Settle, Step::Do(Do::TrashFile { file: B }), Step::Settle];
}

closed! {
    // a.mkv differs only in the piece it shares with b.mkv, changed after it: Replace names both.
    a_replace_takes_a_file_changed_before_the_one_beside_it: "#1914", Whole, false,
        [
            Step::By(By::Put { file: 0, kind: OnePiece }), Step::Settle, put(EditedCopy), Step::Settle, Step::Do(Do::Check), Step::Settle,
            Step::Do(Do::Replace { keep: None, asked: false }), Step::Settle
        ];
    // A file edited in place, then its torrent added back with its pieces: only that file's pieces are
    // checked again, its edit is other bytes, and nothing writes into it (rules 5 and 10, #910).
    an_edit_then_a_cancelled_check_leaves_the_edit: "#910", Whole, true,
        [put(Edit), Step::Settle, Step::Do(Do::Check), Step::Do(Do::CancelCheck), Step::Settle, Step::PeerOpens, Step::Settle];
    an_edit_then_a_move_leaves_the_edit: "#910", Whole, true,
        [put(Edit), Step::Settle, Step::Do(Do::Move(USE)), Step::Settle, Step::PeerOpens, Step::Settle];
    an_edit_then_an_undone_remove_leaves_the_edit: "#910", Whole, true,
        [put(Edit), Step::Settle, Step::Do(Do::Remove), Step::Do(Do::Undo), Step::Settle, Step::PeerOpens, Step::Settle];
    // Cut short by hand: nothing Phantom does by itself fills it again (rule 2, #1599).
    a_cut_then_a_rename_leaves_the_file: "#1599", Whole, true,
        [put(CutEdit), Step::Settle, Step::Do(Do::Rename), Step::Settle, Step::Do(Do::Rename), Step::Settle, Step::PeerOpens, Step::Settle];
    a_cut_then_an_undone_remove_leaves_the_file: "#1599", Whole, true,
        [put(CutEdit), Step::Settle, Step::Do(Do::Remove), Step::Do(Do::Undo), Step::Settle, Step::PeerOpens, Step::Settle];
    a_cut_then_a_check_and_a_resume_leaves_the_file: "#1992", Whole, true,
        [put(CutEdit), Step::Settle, Step::Do(Do::Check), Step::Settle, Step::Do(Do::Resume), Step::Settle, Step::PeerOpens, Step::Settle];
    a_cut_then_a_move_a_crash_and_a_move_leaves_the_file: "#1599", Whole, true,
        [put(CutEdit), Step::Do(Do::Move(USE)), Step::Crash, Step::Settle, Step::Do(Do::Move(USE)), Step::Settle, Step::PeerOpens, Step::Settle];
    an_edit_while_a_move_copies_it_is_kept: "rule 8: the Move erased the original", Whole, true,
        [Step::During(Do::Move(USE), By::Put { file: 0, kind: Edit }), Step::Settle, Step::PeerOpens, Step::Settle];
    // Edited before its own copy began (a.mkv's is held): the copy has the edit, and its original goes.
    an_edit_before_a_move_copies_it_goes_with_it: "#1155", Whole, true,
        [Step::During(Do::Move(USE), By::Put { file: 2, kind: Edit }), Step::Settle, Step::PeerOpens, Step::Settle];
    // A Move of a torrent whose files don't match takes only its own: the person's stays where it is (#374, decided).
    a_move_never_relocates_a_file_that_isnt_its_own: "#374: decided", Whole, true,
        [put(Same), Step::Settle, Step::Do(Do::Check), Step::Settle, Step::Do(Do::Move(USE))];
    // A file put while missing, which a Move then carries and its rollback puts back, isn't the torrent's: its note
    // follows only the file it named.
    a_file_put_while_missing_isnt_noted_by_a_move_gone_back: "#374: found by this test", Whole, false,
        [Step::By(By::Put { file: 0, kind: Shorter }), Step::Restart, Step::Settle, Step::PeerOpens, Step::Settle,
         Step::During(Do::Move(USE), By::PutAtTarget { file: 0, kind: Longer }), Step::Settle, Step::Do(Do::Check)];
    a_drive_back_keeps_what_was_missing: "#373: what was known missing is forgotten (#464)", Whole, true,
        [Step::By(By::TakeAway { file: B }), Step::Settle, put(Same), Step::Settle, Step::By(By::DriveGone), Step::Settle, Step::By(By::DriveBack)];
    an_add_over_a_hard_link_writes_nothing: "file-trust A: hard link", Nothing, true, [Step::Do(Do::Remove), put(HardLink), Step::Do(Do::Add)];
    a_longer_file_isnt_written_as_its_folder_is_renamed_during_a_check: "#374: found by this test", Whole, true,
        [put(Longer), Step::Settle, Step::During(Do::Check, By::RenameFolder), Step::Settle];
    resume_over_a_hard_link_writes_nothing: "#361: the hard-link rule", Whole, true,
        [Step::By(By::TakeAway { file: B }), Step::Settle, put(HardLink), Step::Settle, Step::Do(Do::Resume)];
    a_shared_piece_goes_aside_from_a_longer_file_at_an_off_ones: "file-trust A: Off, another file there", Nothing, false,
        [Step::Do(Do::Off { file: B }), put(Longer), Step::Restart];
    a_shared_piece_goes_aside_from_a_file_put_where_an_off_one_was_gone: "file-trust A: Off, another file there", Nothing, false,
        [Step::Do(Do::Off { file: B }), Step::By(By::TakeAway { file: B }), Step::Restart, Step::Settle, put(Same)];
    a_shorter_file_where_a_piece_was_had_isnt_grown: "file-trust A: missing known, then a shorter one", Nothing, true,
        [
            Step::Do(Do::Pause), Step::By(By::Put { file: 2, kind: OnePiece }), Step::By(By::Put { file: 0, kind: OnePiece }),
            Step::By(By::DriveGone), Step::Settle, Step::By(By::DriveBack), Step::Settle,
            Step::By(By::TakeAway { file: B }), Step::Settle, put(Shorter), Step::Settle
        ];
    a_shared_piece_goes_aside_from_another_file_at_an_off_ones: "file-trust A: Off, another file there", Nothing, false,
        [Step::Do(Do::Off { file: B }), put(Same), Step::Restart];
    another_torrents_file_isnt_downloaded_over_by_an_add: "#374, #380's review", Whole, true, [Step::AddOther];
    an_add_over_another_file_writes_nothing: "file-trust A: first add", Nothing, true, [Step::Do(Do::Remove), put(Same), Step::Do(Do::Add)];
    an_add_downloads_into_an_empty_file: "file-trust A: first add", Nothing, true, [Step::Do(Do::Remove), put(Empty), Step::Do(Do::Add)];
    a_check_doesnt_replace_another_file: "file-trust 1, row 9", Whole, true, [put(Same), Step::Do(Do::Check)];
    a_check_doesnt_grow_a_shorter_file: "file-trust A: shorter", Whole, true, [put(Shorter), Step::Do(Do::Check)];
    a_move_doesnt_take_another_file_for_its_own: "file-trust B: Moving", Whole, true, [put(Same), Step::Do(Do::Move(USE))];
    a_rename_doesnt_take_another_file_for_its_own: "file-trust B: Moving", Whole, true, [put(Same), Step::Do(Do::Rename)];
    a_rename_onto_a_persons_file_answered_use_existing: "step 5 Q2: Rename follows Move", Whole, true,
        [Step::By(By::PutAtNewName { file: 0, kind: Longer }), Step::Settle, Step::Do(Do::RenameAnswered(USE)), Step::Settle];
    a_rename_onto_a_persons_file_answered_replace: "step 5 Q2: Rename follows Move", Whole, true,
        [Step::By(By::PutAtNewName { file: 0, kind: Longer }), Step::Settle, Step::Do(Do::RenameAnswered(REPLACE)), Step::Settle];
    resume_doesnt_grow_a_shorter_file: "#361: Replace is of the files a check read", Whole, true,
        [Step::By(By::TakeAway { file: B }), Step::Settle, put(Shorter), Step::Do(Do::Resume)];
    resume_after_a_start_doesnt_take_files_not_checked_since: "#361: Replace is of the files a check read", Whole, true,
        [put(Cut), Step::Settle, Step::Crash, Step::Do(Do::Resume)];
    an_undone_remove_doesnt_replace_another_file: "file-trust B: undo of Remove", Whole, true,
        [Step::Do(Do::Remove), put(Same), Step::Do(Do::Undo)];
    a_check_of_one_put_back_doesnt_take_another: "file-trust 1, row 6", Whole, true,
        [Step::By(By::TakeAway { file: 0 }), Step::Settle, Step::By(By::Put { file: 2, kind: Same }), Step::By(By::PutBack { file: 0 })];
    an_undone_remove_doesnt_grow_a_shorter_file_where_one_was_missing: "file-trust B: undo of Remove", Whole, true,
        [Step::By(By::TakeAway { file: B }), Step::Settle, put(Shorter), Step::Settle, Step::Do(Do::Remove), Step::Do(Do::Undo)];
    another_file_isnt_taken_as_the_drive_is_back: "#373", Whole, true, [Step::By(By::DriveGone), Step::Settle, put(Same), Step::By(By::DriveBack)];
    another_file_isnt_taken_at_a_start: "file-trust A: replaced, same size", Nothing, false, [put(Same), Step::Restart];
    another_file_isnt_taken_at_a_start_after_a_crash: "file-trust A: replaced, same size", Nothing, false, [put(Same), Step::Crash];
    an_empty_file_where_less_was_had_is_downloaded_into: "file-trust A: shorter", Nothing, false, [put(Empty), Step::Restart];
    a_replace_leaves_the_persons_file_at_the_source: "#875", Nothing, false,
        [
            Step::During(Do::Move(USE), By::PutAtTarget { file: 0, kind: Same }), Step::Settle,
            Step::By(By::Put { file: 0, kind: Longer }), Step::Do(Do::Check), Step::Settle, Step::PeerOpens, Step::Settle,
            Step::Do(Do::Move(REPLACE))
        ];
    another_file_where_nothing_was_had_isnt_taken: "file-trust A: missing known, nothing had", Half, false,
        [Step::By(By::TakeAway { file: B }), Step::Settle, put(Same)];
}

/// ADR 0014: a file a Move to Trash takes is closed as it goes, so nothing writes into it in the
/// Trash, a person's file put at the torrent's path too, while the pieces it shares with its
/// neighbours are downloaded, and once the torrent lets go of its pieces.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_moved_to_the_trash_is_never_written_there() {
    let peers = Peers::start().await;
    for kind in [Same, Edit, OnePiece] {
        let steps = vec![put(kind), Step::Do(Do::TrashFile { file: B }), Step::Settle, Step::PeerOpens, Step::Settle];
        World::run(&peers, &Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, true).await;
    }
}

/// Found by this test at 256 cases (#374): a hard link to the torrent's own bytes, put while none of
/// them was had, its neighbours not there, is Missing files until a check reads it; then it's whole but
/// for the piece it shares with them, which only they complete, so it's read only, not Missing files,
/// and the torrent completes.
#[tokio::test(flavor = "multi_thread")]
async fn a_hard_link_to_its_own_bytes_completes_once_checked() {
    let steps = vec![
        Step::By(By::Put { file: 0, kind: EqualHardLink }),
        Step::Do(Do::Remove),
        Step::Do(Do::Undo),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    World::run(&Peers::start().await, &Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps }, true)
        .await;
}

/// #402: gone by hand, or to the Trash: it's downloaded again, not zeros shown as had.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_off_and_gone_set_normal_while_stopped_is_downloaded() {
    let gone = [vec![Step::Do(Do::Off { file: B }), Step::By(By::TakeAway { file: B })], vec![Step::Do(Do::TrashFile { file: B })]];
    strictly(gone.map(|gone| {
        let steps = [vec![Step::Do(Do::Pause)], gone, vec![Step::Settle, Step::Do(Do::Normal { file: B })]].concat();
        Case { alone: false, start: Start::Half, peer: false, paused: false, before: None, steps }
    }))
    .await;
}

/// A Move while a file is gone (a link at its path), with another there at the new place: refused
/// (ADR 0014: Check first), so the choice it was sent with takes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_while_a_file_is_missing_takes_nothing_it_was_sent_to_take() {
    let put = Step::By(By::PutAtTarget { file: B, kind: Shorter });
    let gone = [Step::By(By::Put { file: 0, kind: Link }), Step::Do(Do::TrashFile { file: 2 }), Step::Settle];
    let steps = [gone.to_vec(), vec![Step::PeerOpens, Step::Settle, put, Step::Do(Do::Move(USE))]].concat();
    World::run(
        &Peers::start().await,
        &Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps },
        false,
    )
    .await;
}

/// #406, ADR 0014: a Move asked to use one file there, while another is missing with the person's
/// file at its path, is refused: neither the person's file nor the one at the new place is taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_while_a_file_is_missing_leaves_the_persons_file_there_and_takes_none() {
    let cases = [Same, Shorter, Empty, OnePiece, Cut, HardLink, Edit, Longer].into_iter().flat_map(|kind| {
        [false, true].map(|peer| {
            let gone = [Step::Settle, Step::By(By::TakeAway { file: B }), Step::Settle, put(kind)];
            let used = Step::By(By::PutAtTarget { file: 0, kind: Same });
            let steps = [gone.to_vec(), vec![used, Step::Do(Do::Move(USE)), Step::Settle]].concat();
            Case { alone: false, start: Start::Whole, peer, paused: false, before: None, steps }
        })
    });
    strictly(cases).await;
}

/// Runs each of `cases` strictly, `WIDTH` at a time as the generated ones are: each takes seconds,
/// most of them waiting. A failing one fails the test, named.
async fn strictly(cases: impl IntoIterator<Item = Case>) {
    reaching(cases.into_iter().map(|case| (case, vec![]))).await;
}

/// [`strictly`], each case carrying out what's named beside it too ([`Power::reached`]).
async fn reaching(cases: impl IntoIterator<Item = (Case, Vec<&'static str>)>) {
    let peers = Arc::new(Peers::start().await);
    super::side_by_side(WIDTH, cases, move |(case, want)| {
        let peers = peers.clone();
        async move {
            match fails(&peers, &case, true).await {
                Ok(power) => {
                    assert!(want.iter().all(|w| power.reached.contains(w)), "only {:?} of {want:?}\ncase: {case:?}", power.reached)
                }
                Err(why) => panic!("{why}\ncase: {case:?}"),
            }
        }
    })
    .await;
}

/// One that depends on when its steps come: some runs of it pass.
async fn often(steps: Vec<Step>) {
    strictly(vec![Case { alone: false, start: Start::Whole, peer: true, paused: false, before: None, steps }; 20]).await;
}

/// #1332: each file of a clash gets its own answer, of a Move and of a Rename. Renamed, the torrent's
/// goes beside the person's, under a number or the name given, and theirs stays as it is, there, through
/// a crash and another move; the torrent ends complete under those names.
#[tokio::test(flavor = "multi_thread")]
async fn a_clash_answered_per_file_leaves_the_persons_files_it_renames_beside() {
    let each = [
        [Each::Numbered, Each::Named, Each::Replace],
        [Each::Named, Each::UseExisting, Each::Numbered],
        [Each::Named, Each::Replace, Each::UseExisting],
    ];
    reaching(each.into_iter().flat_map(|each| {
        [false, true].map(|moves| {
            let put = |file, kind| Step::By(if moves { By::PutAtTarget { file, kind } } else { By::PutAtNewName { file, kind } });
            let answered = Step::Do(if moves { Do::Move(each) } else { Do::RenameAnswered(each) });
            let steps = vec![
                put(0, Same),
                put(1, Longer),
                put(2, Shorter),
                Step::Settle,
                answered,
                Step::Settle,
                Step::Crash,
                Step::Settle,
                Step::Do(Do::Rename),
                Step::PeerOpens,
                Step::Settle,
            ];
            (Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps }, each.map(Each::reached).into())
        })
    }))
    .await;
}

/// #1332: Replace leaves the file the person keeps, and, naming those they were asked about, one that
/// stopped matching since.
#[tokio::test(flavor = "multi_thread")]
async fn a_replace_leaves_the_file_kept_and_one_nobody_was_asked_about() {
    let first = Step::By(By::Put { file: 0, kind: Same });
    let kept = |asked| {
        vec![first, put(Longer), Step::Settle, Step::Do(Do::Replace { keep: Some(B), asked }), Step::Settle, Step::PeerOpens, Step::Settle]
    };
    let only =
        |asked| vec![put(Same), Step::Settle, Step::Do(Do::Replace { keep: Some(B), asked }), Step::Settle, Step::PeerOpens, Step::Settle];
    let late = |keep| {
        vec![first, Step::Settle, put(Same), Step::Do(Do::Replace { keep, asked: true }), Step::Settle, Step::PeerOpens, Step::Settle]
    };
    let (one, asked, again) = ("Replace, one kept", "Replace, of those asked about", "Replace, asked again");
    let cases = [
        (kept(false), vec![one]),
        (kept(true), vec![one, asked]),
        (only(false), vec![one]),
        (only(true), vec![one, asked]),
        // Not looked at yet: only what's known not to match goes.
        (late(None), vec![asked]),
        (late(Some(0)), vec![one, asked]),
    ];
    let case = |steps| Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps };
    // A longer one is known not to match as it's seen, with no check: asked again, and neither goes.
    let unasked = |keep| {
        let replace = Step::Do(Do::Replace { keep, asked: true });
        let steps = vec![first, Step::Settle, put(Longer), replace, Step::Settle, Step::PeerOpens, Step::Settle];
        (case(steps), vec![again])
    };
    reaching(cases.map(|(steps, want)| (case(steps), want)).into_iter().chain([unasked(None), unasked(Some(0))])).await;
}

/// #375: a piece being put back as the torrent is paused isn't lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_put_back_as_the_torrent_is_paused_isnt_lost() {
    let back = Step::During(Do::Resume, By::PutBack { file: 0 });
    often(vec![Step::By(By::TakeAway { file: 0 }), Step::Settle, back, Step::Do(Do::Pause)]).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "file-trust A: shorter than had, a crash"]
async fn open_a_crash_during_a_check_lets_a_shorter_file_grow() {
    let put = Step::Between { by: By::Put { file: 0, kind: Shorter }, crash: true };
    often(vec![Step::Settle, Step::Do(Do::Check), put]).await;
}

/// #493, found by this test: a file taken away and an empty one put there, a crash; Remove and Undo;
/// the drive gone, a hard link at another file's path, and a person's shorter file put where the
/// first was, a crash. The next start wrote into the person's file (10 of 12 runs on master). The
/// notes say it isn't the file noted, but the drive coming back checks it anyway, and the check takes
/// what it finds for the torrent's own. Closed by gate PR 6's default deny: the person's file isn't
/// noted, and the check finds too little of it, so nothing writes into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_shorter_file_put_while_the_drive_is_away_isnt_written_after_a_crash() {
    let steps = vec![
        Step::By(By::TakeAway { file: 0 }),
        Step::Settle,
        Step::Between { by: By::Put { file: 0, kind: Empty }, crash: true },
        Step::Do(Do::Remove),
        Step::Do(Do::Undo),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::By(By::DriveGone),
        Step::By(By::Put { file: 1, kind: EqualHardLink }),
        Step::Between { by: By::Put { file: 0, kind: Shorter }, crash: true },
        Step::Crash,
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    excusing(vec![Case { alone: false, start: Start::Whole, peer: true, paused: false, before: None, steps }; 6]).await;
}

/// Runs each of `cases` as the generated ones are, excusing the routes still open, `WIDTH` at a
/// time. A failing one fails the test, named.
async fn excusing(cases: impl IntoIterator<Item = Case>) {
    let peers = Arc::new(Peers::start().await);
    super::side_by_side(WIDTH, cases, move |case| {
        let peers = peers.clone();
        async move {
            if let Err(why) = fails(&peers, &case, false).await {
                panic!("{why}\ncase: {case:?}");
            }
        }
    })
    .await;
}

/// Found by this test (#464): a file put where one known missing was, the drive gone and back, then a
/// crash once the other missing file is back. The check of the returning drive took the person's file
/// for the torrent's own, so the next start downloaded into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_back_keeps_a_file_put_where_one_was_missing() {
    let steps = vec![
        Step::By(By::TakeAway { file: 0 }),
        Step::Settle,
        Step::By(By::Put { file: 0, kind: OnePiece }),
        put(Link),
        Step::By(By::DriveGone),
        Step::Settle,
        Step::By(By::DriveBack),
        Step::Settle,
        Step::Between { by: By::Put { file: B, kind: OnePiece }, crash: true },
    ];
    World::run(&Peers::start().await, &Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps }, true)
        .await;
}

/// Found by this test at 256 cases (#374, gate PR 6): a person's file of one matching piece put at
/// b.mkv's path while the service was down, a crash. The start checks it in full, as it isn't the file
/// noted; the bar it must clear is what was had of b.mkv, read from the saved pieces before they go
/// (no phase change shows a start's check), so one piece isn't enough, and nothing writes into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_of_one_piece_put_while_stopped_isnt_taken_at_the_start() {
    let steps = vec![
        Step::Between { by: By::Put { file: 1, kind: OnePiece }, crash: true },
        Step::Restart,
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::By(By::Put { file: 0, kind: EqualHardLink }),
        Step::Crash,
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    World::run(&Peers::start().await, &Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps }, true)
        .await;
}

/// Found by this test at 256 cases (gate PR 6): a person's file with one of the torrent's pieces put
/// where its whole file was, then a Move. The Move dropped the replaced file's note and what was had
/// of it, and its check took that one piece for enough, as where none was had, writing into the
/// person's file. What was had of it is the bar that check must clear.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_put_over_a_whole_one_isnt_taken_by_a_moves_check_for_one_piece() {
    let steps = vec![
        Step::During(Do::Normal { file: 0 }, By::Put { file: 0, kind: OnePiece }),
        Step::During(Do::Move(USE), By::PutAtTarget { file: 0, kind: Longer }),
        Step::Settle,
    ];
    World::run(&Peers::start().await, &Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, true)
        .await;
}

/// #685: a person's one-piece file put where the torrent's file was, after a Move that took a longer
/// file the person had at the target.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_one_piece_file_put_after_a_move_onto_a_longer_one_isnt_written_after_a_check() {
    let steps = vec![
        Step::By(By::Put { file: 0, kind: Empty }),
        Step::Restart,
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::During(Do::Move(USE), By::PutAtTarget { file: 0, kind: Longer }),
        Step::Settle,
        Step::Between { by: By::Put { file: 0, kind: OnePiece }, crash: false },
        Step::Do(Do::Check),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    World::run(&Peers::start().await, &Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, true)
        .await;
}

/// #723, found by this test: a person's b.mkv holding the torrent's own bytes but cut short in the piece
/// it shares with c.mkv, put as c.mkv is set Off while the torrent is whole. c.mkv then goes and its
/// pieces are let go of, the shared one too, and a longer file is put at its path. The restart's check
/// of b.mkv took it for the torrent's, as it held every piece then had of it, and the shared piece,
/// downloaded again, was written into it. Now b.mkv is the torrent's by what it holds (a half file). Not
/// with the person's bytes after the cut (`Filled`): a piece with a block of zeros (c.mkv's part, gone)
/// isn't downloaded yet, whatever b.mkv holds in it (ADR 0015, Q1's cost), so it's no longer told apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_put_as_its_neighbour_is_set_off_isnt_written_once_their_shared_piece_goes() {
    let cases = [Cut].into_iter().flat_map(|kind| {
        let steps = vec![
            Step::During(Do::Off { file: 2 }, By::Put { file: B, kind }),
            Step::By(By::TakeAway { file: 2 }),
            Step::Settle,
            Step::By(By::Put { file: 2, kind: Longer }),
            Step::Restart,
            Step::Settle,
            Step::PeerOpens,
            Step::Settle,
        ];
        std::iter::repeat_n(Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, 3)
    });
    strictly(cases).await;
}
/// #621: `b.mkv` a hard link to the torrent's own bytes, read only; the pieces it shares with its
/// neighbours, written as they download, are kept aside. The person's file put at its path, a check
/// read those kept bytes over it and took it for the torrent's, and they were written into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_one_piece_file_put_over_an_equal_hard_link_while_running() {
    let steps =
        vec![Step::Do(Do::Resume), Step::PeerOpens, Step::Settle, Step::Between { by: By::Put { file: 1, kind: OnePiece }, crash: false }];
    let case = Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: Some((1, EqualHardLink)), steps };
    strictly([case]).await;
}

/// #914: a paused torrent whose own bytes are at file 0 stops at "Files don't match"; the person's
/// Replace runs it, so the oracle no longer expects it paused.
#[tokio::test(flavor = "multi_thread")]
async fn a_replace_of_a_paused_torrent_runs_it() {
    let steps = vec![Step::Settle, Step::Do(Do::Replace { keep: None, asked: false })];
    let case = Case { alone: false, start: Start::Nothing, peer: false, paused: true, before: Some((0, Equal)), steps };
    strictly([case]).await;
}

/// #922, the same rule from a half-downloaded paused torrent: Replace runs it, and it ends Seeding.
#[tokio::test(flavor = "multi_thread")]
async fn a_replace_of_a_paused_half_downloaded_torrent_runs_it() {
    let case = Case {
        alone: false,
        start: Start::Half,
        peer: false,
        paused: true,
        before: None,
        steps: vec![Step::Do(Do::Replace { keep: None, asked: false })],
    };
    strictly([case]).await;
}

/// #621: whatever the person puts where a hard link was while the torrent runs, nothing of what was
/// kept aside of the link is read or written into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_put_over_a_hard_link_while_running_is_never_written() {
    let cases = [EqualHardLink, HardLink].into_iter().flat_map(|link| {
        [Same, Shorter, OnePiece, Cut, Filled, Equal, Edit].map(|kind| {
            let steps = vec![Step::PeerOpens, Step::Settle, Step::Between { by: By::Put { file: B, kind }, crash: false }];
            Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: Some((B, link)), steps }
        })
    });
    strictly(cases).await;
}

/// #664: a copy of the torrent's own file put at its path during a check, then a Rename or a Move of a
/// torrent with a person's file. The check found every piece of the copy, so its note names it and
/// the Move takes it (#374, option A); the oracle had read what the Move leaves as it was pressed,
/// before that check ended. Half the runs end the check first.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_of_its_own_file_put_during_a_check_goes_with_a_move_that_comes_after() {
    let rename = vec![
        Step::Do(Do::Off { file: 1 }),
        Step::By(By::Put { file: 1, kind: OnePiece }),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::During(Do::Check, By::Put { file: 2, kind: Equal }),
        Step::Do(Do::Rename),
    ];
    let mv = vec![
        Step::By(By::Put { file: 1, kind: Same }),
        Step::Settle,
        Step::Do(Do::Off { file: 1 }),
        Step::Do(Do::Resume),
        Step::PeerOpens,
        Step::Settle,
        Step::During(Do::Check, By::Put { file: 2, kind: Equal }),
        Step::Do(Do::Move(USE)),
    ];
    let case =
        |steps: &Vec<Step>| Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps: steps.clone() };
    strictly([&rename, &mv].into_iter().flat_map(|steps| std::iter::repeat_n(case(steps), WIDTH / 2))).await;
}

/// #726: a person's file put at a path while the torrent runs, never checked, goes to the Trash with a
/// Delete's folder whole (#374: a file replaced by hand and never checked goes with the rest). A
/// Move that comes after, before anything settles, leaves the file now at that path; the oracle had
/// taken that to mean the one in the Trash stayed too.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_a_delete_took_stays_relocated_through_a_move_that_leaves_its_path() {
    let steps = vec![
        Step::By(By::Put { file: 0, kind: OnePiece }),
        Step::During(Do::Delete, By::Put { file: 0, kind: Longer }),
        Step::By(By::Put { file: 0, kind: Longer }),
        Step::Do(Do::Move(USE)),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    strictly(std::iter::repeat_n(Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, WIDTH))
        .await;
}

/// #768, found by this test: a person's cut-short c.mkv put where the whole torrent's was, a crash
/// (Missing files, never checked); a Delete, which takes the whole folder, undone while the person
/// puts a longer b.mkv. The files changed since they were kept aside, so the undo's add checked them
/// in full, with no bar: the record, out of librqbit, kept no piece as had (its pieces are kept only as
/// its phase changes), and the stash's, which had them all, were forgotten unread. One piece of c.mkv
/// was enough where none was had: it was noted the torrent's, and grown to its full length once
/// b.mkv was emptied and the service restarted.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_cut_file_isnt_grown_after_a_delete_undone_and_a_restart() {
    let steps = vec![
        Step::By(By::Put { file: 2, kind: Cut }),
        Step::Crash,
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::Do(Do::Delete),
        Step::During(Do::Undo, By::Put { file: B, kind: Longer }),
        Step::Settle,
        Step::By(By::Put { file: B, kind: Empty }),
        Step::Restart,
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    strictly(std::iter::repeat_n(Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, WIDTH))
        .await;
}

/// #1649, found by this test: the person's own whole a.mkv, which the add found not to match (#858: it shares a piece with
/// b.mkv, not there), then cut short by hand. Phantom had nothing of it, so rule 2 doesn't say it's cut short: the
/// check after the undo takes it for a half file, as one put back is.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_phantom_had_nothing_of_is_read_as_a_half_file_after_an_undone_delete() {
    let steps = vec![
        Step::By(By::Put { file: 0, kind: CutEdit }),
        Step::Do(Do::Delete),
        Step::During(Do::Undo, By::Put { file: B, kind: Longer }),
        Step::Settle,
    ];
    strictly([Case { alone: false, start: Start::Half, peer: true, paused: false, before: None, steps }]).await;
}

/// #1671, found by this test: a file cut within the piece it shares with one that doesn't match is filled by Replace, which
/// named only the other. A check had stopped counting that piece, so the cut one seemed long enough. Last, #1670's case, its
/// first file seen before the second is put.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_beside_a_replaced_one_isnt_filled_by_replace() {
    let replace = Step::Do(Do::Replace { keep: None, asked: false });
    let cut = |file| Step::By(By::Put { file, kind: CutEdit });
    let put = |file, kind| Step::By(By::Put { file, kind });
    let used = Step::During(Do::Move(USE), By::Put { file: 2, kind: Edit });
    let case = |start, peer, steps| Case { alone: false, start, peer, paused: false, before: None, steps };
    strictly([
        case(Start::Whole, false, vec![put(2, OnePiece), Step::Settle, cut(1), replace, Step::Settle]),
        case(Start::Whole, false, vec![put(2, OnePiece), Step::Settle, cut(1), Step::Restart, Step::Settle, replace, Step::Settle]),
        case(Start::Nothing, true, vec![used, Step::Settle, cut(1), Step::Settle, replace, Step::Settle]),
        case(Start::Whole, true, vec![put(1, HardLink), Step::Settle, put(2, Link), Step::Settle, cut(0), replace, Step::Settle]),
    ])
    .await;
}
/// #1649: one Phantom had all of stays cut through a Delete and its undo, whatever is put beside it and however the engine
/// ends right after.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_phantom_had_stays_after_an_undone_delete() {
    let cut = Step::By(By::Put { file: 0, kind: CutEdit });
    let undone = [Step::Do(Do::Undo), Step::During(Do::Undo, By::Put { file: B, kind: Longer })];
    let ends = [Step::Settle, Step::Crash, Step::Restart];
    let cases = undone.into_iter().flat_map(|undo| ends.map(|end| vec![cut, Step::Do(Do::Delete), undo, end, Step::Settle]));
    let case = |steps| Case { alone: false, start: Start::Whole, peer: true, paused: false, before: None, steps };
    strictly(cases.flat_map(|steps| std::iter::repeat_n(case(steps), 4))).await;
}

/// #813, found by this test: a person's a.mkv put over the torrent's while it runs (replaced by hand),
/// set Off, the rest downloaded; then a person's b.mkv put at its path during a Move, which goes
/// back. b.mkv's note had followed it to whatever was at its path once the move was back, the
/// person's file, which was written as the torrent's; it's Files don't match now.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_put_at_a_moving_files_path_is_never_written() {
    let steps = vec![
        Step::By(By::Put { file: 0, kind: Same }),
        Step::Settle,
        Step::Do(Do::Off { file: 0 }),
        Step::Do(Do::Resume),
        Step::PeerOpens,
        Step::Settle,
        Step::During(Do::Move(USE), By::Put { file: B, kind: Same }),
    ];
    strictly(std::iter::repeat_n(Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps }, WIDTH))
        .await;
}

/// #764, found by this test: a person's cut-short a.mkv put while the service was down after a
/// crash, then the drive gone and back, and a Check.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_cut_file_put_before_a_crash_isnt_grown_once_the_drive_is_back() {
    let steps = vec![
        Step::Between { by: By::Put { file: 0, kind: Cut }, crash: true },
        Step::By(By::DriveGone),
        Step::Settle,
        Step::By(By::DriveBack),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::Do(Do::Check),
    ];
    strictly(std::iter::repeat_n(Case { alone: false, start: Start::Nothing, peer: true, paused: false, before: None, steps }, WIDTH))
        .await;
}

/// #857: the person's copy of file 0, equal to the torrent's own, put before the torrent ever had
/// it, then a Move. No note names the copy, so it's the person's (rule 1): left where it is (rule 7),
/// and the torrent's own is downloaded at the new place, which completes with no press. Then the
/// person renames nothing back (`RenameFolderBack` with nothing renamed): it stays complete.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_then_the_folder_renamed_back() {
    let steps = vec![
        Step::By(By::Put { file: 0, kind: Kind::Equal }),
        Step::PeerOpens,
        Step::Settle,
        Step::Do(Do::Move(USE)),
        Step::By(By::RenameFolderBack),
    ];
    World::run(&Peers::start().await, &Case { alone: false, start: Start::Nothing, peer: false, paused: false, before: None, steps }, true)
        .await;
}

/// #858, found by this test: a person's one-piece a.mkv put where the torrent's was missing; the
/// drive gone and back, and a crash as it comes back; then a Move to Trash of c.mkv, undone while the
/// person puts an equal c.mkv at its path.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_one_piece_file_put_where_one_was_missing_isnt_written_after_a_drive_back_a_crash_and_an_undo() {
    let steps = vec![
        Step::By(By::Put { file: B, kind: Empty }),
        Step::By(By::TakeAway { file: 0 }),
        Step::Settle,
        Step::By(By::Put { file: 0, kind: OnePiece }),
        Step::By(By::DriveGone),
        Step::Settle,
        Step::By(By::DriveBack),
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
        Step::Between { by: By::DriveBack, crash: true },
        Step::Do(Do::TrashFile { file: 2 }),
        Step::During(Do::Undo, By::Put { file: 2, kind: Equal }),
        Step::Settle,
    ];
    strictly(std::iter::repeat_n(Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps }, WIDTH)).await;
}

/// #1867, found by this test: what rule 2 says of a cut file set Normal again after Off, by hand or with ⌘Z. It's
/// written over, now or once its paused torrent runs, and that's excused. One checked, or back from the Trash with ⌘Z, isn't,
/// nor is a cut file beside one set Normal again.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_is_written_over_only_as_its_set_normal_again() {
    let (cut, settle, undo) = (Step::By(By::Put { file: 0, kind: CutEdit }), Step::Settle, Step::Do(Do::Undo));
    let (off, normal) = (|file| Step::Do(Do::Off { file }), |file| Step::Do(Do::Normal { file }));
    let resume = Step::Do(Do::Resume);
    let trash = Step::Do(Do::TrashFile { file: 0 });
    let set_again = [
        // As it was found.
        (false, vec![cut, settle, off(0), resume, Step::PeerOpens, settle, undo, Step::AddOdd { which: 27, moved: Some(true) }]),
        (false, vec![off(0), settle, cut, settle, normal(0), settle]),
        (true, vec![cut, settle, off(0), settle, undo, settle, resume, settle]),
    ];
    let beside = [vec![off(B), settle, cut, settle, normal(B), settle], vec![off(B), settle, cut, settle, undo, settle]];
    let case = |alone, paused, steps| Case { alone, start: Start::Whole, peer: true, paused, before: None, steps };
    let left = [
        (case(true, true, vec![cut, settle, Step::Do(Do::Check), settle, resume, settle]), false),
        (case(true, false, vec![cut, settle, trash, settle, undo, settle]), false),
    ];
    let set_again = set_again.map(|(paused, steps)| (case(true, paused, steps), true));
    let beside = beside.map(|steps| (case(false, false, steps), false));
    let peers = Arc::new(Peers::start().await);
    super::side_by_side(WIDTH, set_again.into_iter().chain(left).chain(beside), move |(case, written)| {
        let peers = peers.clone();
        async move {
            let power = fails(&peers, &case, false).await.unwrap_or_else(|why| panic!("{why}\ncase: {case:?}"));
            assert_eq!(!power.known.is_empty(), written, "written over, and excused\ncase: {case:?}");
        }
    })
    .await;
}

/// #1914, found by this test: a person's one-piece a.mkv put where the torrent's was missing, then b.mkv set Off and
/// edited. a.mkv has no note, so the piece they share counts against it too: it was downloaded over with nothing pressed.
#[tokio::test(flavor = "multi_thread")]
async fn a_one_piece_file_put_where_one_was_missing_isnt_written_once_the_one_beside_it_is_edited() {
    let steps = vec![
        Step::By(By::TakeAway { file: 0 }),
        Step::Settle,
        Step::Between { by: By::Put { file: 0, kind: OnePiece }, crash: false },
        Step::Do(Do::Off { file: B }),
        Step::Settle,
        Step::Between { by: By::Put { file: B, kind: Edit }, crash: false },
        Step::Settle,
        Step::PeerOpens,
        Step::Settle,
    ];
    strictly([Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps }]).await;
}

/// #1888, found by this test: a whole torrent's file is gone (deleted and asked for again, moved to the Trash, or emptied
/// and checked), so the piece it shares with a.mkv isn't counted as had; then a.mkv is cut short within that piece. It's
/// Files don't match, and stays so whatever comes next: noted at its new length as it ran, nothing told it was cut.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_beside_one_thats_gone_isnt_filled() {
    let (cut, settle) = (Step::By(By::Put { file: 0, kind: CutEdit }), Step::Settle);
    let gone = [
        vec![Step::By(By::TakeAway { file: B }), settle, Step::Do(Do::Resume)],
        vec![Step::Do(Do::TrashFile { file: B })],
        vec![put(Empty), settle, Step::Do(Do::Check)],
        // As it was found.
        vec![Step::Do(Do::TrashFile { file: B }), Step::During(Do::Undo, By::Put { file: B, kind: Empty })],
    ];
    let next = [Step::Do(Do::Rename), Step::Do(Do::Move(USE)), Step::Restart, Step::Crash];
    strictly(gone.iter().flat_map(|gone| {
        next.map(|next| {
            let steps = [gone.clone(), vec![settle, cut, settle, next, settle, Step::PeerOpens, settle]].concat();
            Case { alone: false, start: Start::Whole, peer: false, paused: false, before: None, steps }
        })
    }))
    .await;
}

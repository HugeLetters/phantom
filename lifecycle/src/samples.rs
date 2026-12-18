//! Samples of every state, event and input of the torrent's machine, for tables ([`Every`]): files
//! 0 and 1, each 10 bytes, of which librqbit had 5. Feature `harness`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use proto::{AbsolutePath, Action, Kept, KeptWhy, NotMoved, Ratio, Reached, SeedTime, Unavailable};

use crate::disk::{Disk, Expected, Found, Gone, Noted, Stamp};
use crate::moving::{self, Stage};
use crate::{Broke, Do, Event, Librqbit, Observation, Phase, State, Wants};
use machine::Every;
use machine::every;
use machine::proptest::prelude::*;
use machine::proptest::sample::select;
use machine::samples;

pub fn stamp(inode: u64, len: u64) -> Stamp {
    Stamp { inode, len, modified: None }
}

/// What was at a missing file's path when it went, and another file of a size it can have.
pub const WAS: u64 = 1;
pub const OTHER: u64 = 2;

pub fn gone_as() -> Gone {
    Gone { path: PathBuf::from("/x/a"), size_bytes: 10, progress_bytes: 5 }
}

pub fn gone() -> BTreeMap<usize, Gone> {
    [(0, gone_as())].into()
}

pub fn found(index: usize, at: Option<Stamp>) -> (usize, Found) {
    let file = Expected { index, path: PathBuf::from(format!("/x/{index}")), size_bytes: 10, progress_bytes: 5 };
    (index, Found::of(file, at))
}

pub fn disk(files: impl IntoIterator<Item = (usize, Option<Stamp>)>) -> Disk {
    Disk { files: files.into_iter().map(|(i, at)| found(i, at)).collect(), as_kept: false, pieces: false }
}

/// A file Delete couldn't move to the Trash.
pub fn kept() -> Vec<Kept> {
    vec![Kept { path: AbsolutePath::new("/x/a").unwrap(), why: KeptWhy::Failed { detail: "locked".into() } }]
}

/// Where a move takes a torrent.
pub fn elsewhere() -> AbsolutePath {
    AbsolutePath::new("/y").unwrap()
}

/// The person's file a move left where it was (#374): missing at the new place, none of it had.
/// A move at each stage.
pub fn stages() -> Vec<Stage> {
    vec![
        Stage::TakingOut,
        Stage::Copying { done: 3, total: 10 },
        Stage::RemovingOld { adopted: [].into() },
        Stage::RemovingOld { adopted: [0].into() },
        Stage::RemovingOld { adopted: [1].into() },
        Stage::Restoring { why: NotMoved::Cancelled },
    ]
}

/// What a check comes from, which a Cancel check puts back: Unchecked (Phantom's own, or the
/// person's of one Unchecked), Ready, Missing files, Files don't match, or an error.
pub fn checked_from() -> Vec<Phase> {
    vec![
        Phase::Unchecked,
        Phase::Ready,
        Phase::missing(gone()),
        Phase::FilesDontMatch { files: [1].into(), gone: BTreeMap::new(), resume_checks: false },
        Phase::Error { failure: Broke::DiskFull },
    ]
}

pub fn drive() -> Unavailable {
    Unavailable::DriveNotConnected { name: "MyDisk".into() }
}

every!(Phase {
    Phase::FetchingInfo => [Phase::FetchingInfo],
    Phase::FetchFailed { .. } => [Phase::FetchFailed { detail: "no peers".into() }],
    // From where each kind of check comes (`lifecycle::check_from`): Phantom's own, and the person's.
    Phase::CheckDue { .. } => checked_from().into_iter().map(|was| Phase::CheckDue { was: Box::new(was) }),
    Phase::Checking { .. } => checked_from().into_iter().map(|was| Phase::Checking { was: Box::new(was) }),
    Phase::Ready => [Phase::Ready],
    Phase::Unchecked => [Phase::Unchecked],
    Phase::FilesDontMatch { .. } => [
        Phase::missing(gone()),
        Phase::missing([(0, gone_as()), (1, gone_as())].into()),
        // Files there that aren't its own (#374): one alone, and beside one missing.
        Phase::FilesDontMatch { files: [1].into(), gone: BTreeMap::new(), resume_checks: false },
        Phase::FilesDontMatch { files: [1].into(), gone: gone(), resume_checks: false },
        // One changed since read, at full size: Resume checks it.
        Phase::FilesDontMatch { files: [1].into(), gone: BTreeMap::new(), resume_checks: true },
    ],
    Phase::DestinationUnavailable { .. } => [
        Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone: BTreeMap::new() },
        Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone: [(0, gone_as()), (1, gone_as())].into() },
        // A file not its own beside one missing, as it went (#374).
        Phase::DestinationUnavailable { reason: drive(), files: [1].into(), gone: gone() },
    ],
    Phase::Error { .. } => [Phase::Error { failure: Broke::Librqbit { detail: "disk full".into() } }],
    Phase::DeleteFailed { .. } => [
        Phase::DeleteFailed { kept: kept(), away: None, unchecked: false },
        Phase::DeleteFailed { kept: kept(), away: Some(drive()), unchecked: true },
    ],
    Phase::Deleting { .. } => [
        Phase::Deleting { was: Box::new(Phase::Ready) },
        Phase::Deleting { was: Box::new(Phase::missing(BTreeMap::from([(0, gone_as())]))) },
        Phase::Deleting { was: Box::new(Phase::Unchecked) },
    ],
    Phase::Deleted => [Phase::Deleted],
    Phase::Moving { .. } => {
        let from = [
            Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone: BTreeMap::new() },
            Phase::Ready,
            Phase::Checking { was: Box::new(Phase::Unchecked) },
            Phase::Checking { was: Box::new(Phase::Ready) },
            Phase::Unchecked,
            Phase::missing(gone()),
            Phase::FilesDontMatch { files: [1].into(), gone: BTreeMap::new(), resume_checks: false },
            Phase::Error { failure: Broke::Librqbit { detail: "disk full".into() } },
        ];
        let at = |stage: Stage| from.clone().into_iter().map(move |was| Phase::Moving { to: elsewhere(), stage: stage.clone(), was: Box::new(was) });
        stages().into_iter().flat_map(at).collect::<Vec<_>>()
    },
});

/// A limit reached: each kind.
pub fn reached() -> [Reached; 2] {
    [Reached::Ratio(Ratio::new(200).unwrap()), Reached::Time(SeedTime::new(60).unwrap())]
}

/// Every kind of what's wanted.
pub fn wants() -> Vec<Wants> {
    Wants::every()
}

every!(Wants {
    Wants::Run => [Wants::Run],
    Wants::Stop => [Wants::Stop],
    Wants::Seeded { .. } => reached().map(|reached| Wants::Seeded { reached }),
});

/// Every phase, wanted running and stopped. A new field doesn't compile here.
impl Every for State {
    fn every() -> Vec<Self> {
        let all = |phase: Phase| Wants::every().into_iter().map(move |wants| State { wants, phase: phase.clone() });
        let states: Vec<State> = Phase::every().into_iter().flat_map(all).collect();
        for State { wants: _, phase: _ } in &states {}
        states
    }
}

/// Every action, one sample each. `Action` is `proto`'s, so it can't implement [`Every`] here; this
/// does what `every!` does, and a new variant doesn't compile until it is listed.
pub fn actions() -> Vec<Action> {
    fn covers(action: &Action) {
        match action {
            Action::Pause
            | Action::Resume
            | Action::Check
            | Action::CancelCheck
            | Action::SetPriority
            | Action::TrashFiles
            | Action::Remove
            | Action::Delete
            | Action::Move
            | Action::Rename
            | Action::PlaceFiles
            | Action::CancelMove
            | Action::Replace
            | Action::Open
            | Action::Reveal => {}
        }
    }
    let all = vec![
        Action::Pause,
        Action::Resume,
        Action::Check,
        Action::CancelCheck,
        Action::SetPriority,
        Action::TrashFiles,
        Action::Remove,
        Action::Delete,
        Action::Move,
        Action::Rename,
        Action::PlaceFiles,
        Action::CancelMove,
        Action::Replace,
        Action::Open,
        Action::Reveal,
    ];
    all.iter().for_each(covers);
    all
}

// Every observation, each message also the same as and other than the one in the phases,
// since a repeated message may be decided differently; and disks with each file missing,
// back, as it was, or no longer got (Off).
every!(Observation {
    Observation::InfoArrived { .. } => [Observation::InfoArrived { checking: true }, Observation::InfoArrived { checking: false }],
    Observation::FetchFailed(_) => [Observation::FetchFailed("no peers".into())],
    Observation::Checking => [Observation::Checking],
    Observation::Idle { .. } => [
        Observation::Idle { have: vec![] },
        Observation::Idle { have: vec![10, 10] },
        Observation::Idle { have: vec![0, 10] },
        // Exactly what librqbit had of each file before it went.
        Observation::Idle { have: vec![5, 5] },
    ],
    Observation::Failed(_) => [
        Observation::Failed(Broke::Librqbit { detail: "disk full".into() }),
        Observation::Failed(Broke::AddAgainFailed { detail: "no space".into() }),
    ],
    Observation::AddedAgain => [Observation::AddedAgain],
    Observation::Files(_) => {
        let fits = Some(stamp(OTHER, 10));
        [
            disk([]),
            disk([(0, fits), (1, fits)]),
            disk([(0, None), (1, fits)]),
            disk([(0, Some(stamp(OTHER, 2))), (1, fits)]),
            disk([(0, Some(stamp(WAS, 10))), (1, fits)]),
            disk([(0, fits), (1, None)]),
            disk([(1, fits)]),
            disk([(1, None)]),
            // A hard link where an incomplete file goes (#374).
            Disk {
                files: [(0, Found { links: 2, ..found(0, Some(stamp(OTHER, 10))).1 }), found(1, Some(stamp(OTHER, 10)))].into(),
                as_kept: false,
                pieces: false,
            },
            // Changed since read, at full size and short: a Resume at Files don't match checks the first.
            Disk { files: [(1, Found { changed: true, ..found(1, fits).1 })].into(), as_kept: false, pieces: false },
            Disk { files: [(1, Found { changed: true, ..found(1, Some(stamp(OTHER, 2))).1 })].into(), as_kept: false, pieces: false },
            // Each file as its note has it (rule 10), its pieces at hand or not (#906).
            Disk { as_kept: true, pieces: true, ..disk([(0, fits), (1, fits)]) },
            Disk { as_kept: true, pieces: true, ..disk([(0, None), (1, fits)]) },
            Disk { as_kept: true, pieces: false, ..disk([(0, fits), (1, fits)]) },
        ]
        .map(Observation::Files)
    },
    Observation::Trashed { .. } => [
        Observation::Trashed { kept: Vec::new(), moved: true },
        Observation::Trashed { kept: kept(), moved: false },
        Observation::Trashed { kept: kept(), moved: true },
    ],
    Observation::PutBack { .. } => [Observation::PutBack { kept: kept() }, Observation::PutBack { kept: Vec::new() }],
    Observation::DestinationGone { .. } => [
        Observation::DestinationGone { reason: drive() },
        Observation::DestinationGone { reason: Unavailable::NoPermission { path: AbsolutePath::new("/x").unwrap() } },
    ],
    Observation::LimitReached(_) => reached().map(Observation::LimitReached),
    Observation::MoveStarted { .. } => stages().into_iter().map(|stage| Observation::MoveStarted { to: elsewhere(), stage }),
    Observation::Move(_) => [
        moving::Event::Copied { done: 5, total: 10 },
        moving::Event::Placed { adopted: [].into() },
        moving::Event::Placed { adopted: [0].into() },
        moving::Event::Failed(NotMoved::DiskFull),
        moving::Event::Blocked(NotMoved::Cancelled),
        moving::Event::Ended { here: None, left: [].into() },
        moving::Event::Ended { here: Some(disk([(0, Some(stamp(OTHER, 10))), (1, None)])), left: [].into() },
        moving::Event::Ended { here: Some(disk([(0, None), (1, None)])), left: [0].into() },
        moving::Event::Ended { here: Some(Disk { as_kept: true, pieces: true, ..disk([(0, Some(stamp(OTHER, 10))), (1, Some(stamp(OTHER, 10)))]) }), left: [].into() },
        moving::Event::Ended { here: Some(Disk { files: [(0, Found { noted: Noted::Same, ..found(0, Some(stamp(OTHER, 10))).1 }), found(1, Some(stamp(OTHER, 10)))].into(), ..Disk::default() }), left: [].into() },
        moving::Event::Ended { here: Some(Disk { as_kept: true, pieces: true, ..disk([(0, None), (1, Some(stamp(OTHER, 10)))]) }), left: [].into() },
        moving::Event::Ended { here: Some(Disk { as_kept: true, ..disk([(0, None), (1, Some(stamp(OTHER, 10)))]) }), left: [].into() },
    ]
    .map(Observation::Move),
    Observation::DontMatch { .. } => [Observation::DontMatch { files: [1].into() }, Observation::DontMatch { files: [0, 1].into() }],
}, generated: observations());

/// The sizes the samples' files (10 bytes, 5 of them had) can be judged by: each side of what a
/// file has, what it had, and nothing.
fn sizes() -> impl Strategy<Value = u64> {
    prop_oneof![5 => select(vec![0, 4, 5, 6, 9, 10, 11]), 1 => 0..=20u64]
}

/// Observations with sizes about the samples' files', not only the samples' few: what librqbit had
/// of each file (`Idle`), what's on disk (`Files`: a stamp's length and which file it is), how far a
/// copy is (#275). The variants with no numbers are the samples.
fn observations() -> impl Strategy<Value = Observation> {
    let stamps = (select(vec![WAS, OTHER, 0]), sizes()).prop_map(|(inode, len)| stamp(inode, len));
    let files = machine::proptest::collection::btree_map(0..=2usize, machine::proptest::option::of(stamps), 0..=3)
        .prop_map(|files| Observation::Files(disk(files)));
    let idle = machine::proptest::collection::vec(sizes(), 0..=3).prop_map(|have| Observation::Idle { have });
    let copied = (sizes(), sizes()).prop_map(|(done, total)| Observation::Move(moving::Event::Copied { done, total }));
    prop_oneof![3 => samples::<Observation>(), 2 => idle, 3 => files, 1 => copied]
}

every!(Event {
    Event::Command(_) => actions().into_iter().map(Event::Command),
    Event::Observed(_) => Observation::every().into_iter().map(Event::Observed),
}, generated: prop_oneof![1 => select(actions()).prop_map(Event::Command), 4 => observations().prop_map(Event::Observed)]);

every!(Librqbit {
    Librqbit::Checking => [Librqbit::Checking],
    Librqbit::Running => [Librqbit::Running],
    Librqbit::Stopped => [Librqbit::Stopped],
    Librqbit::Failed => [Librqbit::Failed],
});

every!(Do { Do::Start => [Do::Start], Do::Stop => [Do::Stop], Do::AddAgain => [Do::AddAgain] });

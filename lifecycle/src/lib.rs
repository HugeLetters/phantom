//! A torrent's lifecycle as a state machine ([ADR 0006]): its [`State`] is what the user wants of it
//! ([`Wants`]) and what it's doing ([`Phase`]); its Status follows from the two and whether it's
//! complete. [`decide`] says what an [`Event`] does, one written decision per state and event: a
//! client's command sets what's wanted (and may start a check), or is refused with a
//! [`Refusal`]; an [`Observation`] of librqbit or of the disk changes only the phase, and is never
//! refused. The actor reports raw facts (what librqbit is doing, what's on disk) and the rules of
//! what they mean live here. [`next`] says what makes librqbit match: the [`Do`] the actor carries
//! out. Pure: an actor carries both out (the engine's in `service/src/engine/actor.rs`).
//!
//! The reference machine: every machine (a [`machine::Machine`]) names these the same, and its `decide` matches every
//! `(state, event)` pair with no `_` arm, so a new state or event fails to compile until decided.
//!
//! Shared ([#95]): the engine runs it against librqbit and the disk; the GUI's fake service runs
//! it against a pretend librqbit and disk, so the GUI's tests meet the engine's own rules.
//! [`disk`] is what a size check finds, as plain data; [`undo`], the undo stack, which the engine
//! and the fake run too. Every machine is built on [`machine::Machine`].
//!
//! [ADR 0006]: ../../docs/adr/0006-torrent-lifecycle-as-an-actor.md
//! [#95]: https://github.com/HugeLetters/phantom/issues/95

#![deny(clippy::wildcard_enum_match_arm)]

pub mod disk;
pub mod gate;
pub mod moving;
#[cfg(any(test, feature = "harness"))]
pub mod samples;
pub mod seeding;
pub mod settings;
pub mod undo;

use std::collections::{BTreeMap, BTreeSet};

use proto::{AbsolutePath, Action, Actions, Answer, Kept, NotMoved, Reached, Status, TorrentFailure, Unavailable, Why};
use serde::{Deserialize, Serialize};

use disk::{Disk, Gone, Seen};
use machine::Machine;

/// Run or stop: set by Pause and Resume (and the add), and by a seeding limit reached while it
/// seeds (#123), and by nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wants {
    Run,
    #[default]
    Stop,
    /// Stopped because it `reached` a seeding limit: Done, saying which, until Resume.
    Seeded {
        reached: Reached,
    },
}

impl Wants {
    /// Wanted running, rather than stopped for whatever reason.
    pub fn runs(self) -> bool {
        match self {
            Wants::Run => true,
            Wants::Stop | Wants::Seeded { .. } => false,
        }
    }
}

/// What a torrent is doing, whatever is wanted of it.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// librqbit doesn't have it yet.
    FetchingInfo,
    /// Fetching its info failed. It stays in the list until it's removed.
    FetchFailed { detail: String },
    /// To be checked: librqbit is added again, which checks it (librqbit can't check a torrent it
    /// has). `returning`: missing files put back, which the check tells are what they were or not.
    CheckDue { returning: BTreeMap<usize, Gone> },
    /// librqbit is checking its files, with those `returning`.
    Checking { returning: BTreeMap<usize, Gone> },
    /// In librqbit, running or stopped as wanted.
    Ready,
    /// Its check was cancelled (#88): stopped in librqbit, with nothing known of what's on disk
    /// until it's checked again, by Check or Resume (or once its destination is back). Never
    /// Ready on its own. `gone`: the files that were returning when the check was cancelled, which
    /// it learned nothing of: its Status is Missing files while there are any, else Unchecked.
    Unchecked { gone: BTreeMap<usize, Gone> },
    /// Files it's getting (by index) aren't its own as they must be (#374): `files`, at their paths,
    /// aren't the torrent's (a check found too little of them in each, or nothing writes into them),
    /// and `gone` are gone from disk. Stopped in librqbit, which still holds the old files open. Its
    /// Status is Files don't match while there are `files`, else Missing files.
    FilesDontMatch { files: BTreeSet<usize>, gone: BTreeMap<usize, Gone> },
    /// Its destination can't be reached; stopped in librqbit. `gone`: the files known missing (or
    /// returning) as it went, which it learns nothing of while it's away: once it's back they're
    /// judged as missing files are, not checked as its own (#464). `files`: those it gets that weren't
    /// its own as it went: while they're there they still aren't (#374).
    DestinationUnavailable { reason: Unavailable, files: BTreeSet<usize>, gone: BTreeMap<usize, Gone> },
    /// librqbit stopped it with an error, or adding it again failed.
    Error { failure: Broke },
    /// Delete moved some of its files to the Trash but not these: stopped in librqbit, still in
    /// the list, until Delete is tried again or it's removed. Nothing makes the trashed files
    /// again: it's never resumed or checked. `away`: its destination can't be reached now.
    /// `unchecked`: it was Unchecked when the Delete began, and still nothing is known of what it
    /// has (#195).
    DeleteFailed { kept: Vec<Kept>, away: Option<Unavailable>, unchecked: bool },
    /// Delete is moving its files to the Trash, from `was`: stopped in librqbit, and every
    /// command is refused until the trash says how it went. Internal (#190): it isn't listed, as
    /// clients see the torrent gone from the moment its Delete came, and its other commands are
    /// refused (not in the list, or being put back once ⌘Z took the Delete back: #468), so none
    /// reaches it here.
    Deleting { was: Box<Phase> },
    /// All its files are in the Trash: the actor takes it off the list.
    Deleted,
    /// Its files are moving to the destination `to` (#24), from `was`: out of librqbit, and back
    /// in `was` once it's moved or back where it was ([`moving`]). Pause and Resume set what's
    /// wanted then; Check and another Move are refused; a priority waits on its lane.
    Moving { to: AbsolutePath, stage: moving::Stage, was: Box<Phase> },
}

impl Phase {
    /// Missing files `gone`, every file there its own.
    pub fn missing(gone: BTreeMap<usize, Gone>) -> Phase {
        Phase::FilesDontMatch { files: BTreeSet::new(), gone }
    }

    /// Whether its check was cancelled and nothing has checked it since, a Delete under way or
    /// partly done or not: nothing is known of its progress, and its priorities are held.
    pub fn unchecked(&self) -> bool {
        match self {
            Phase::Unchecked { .. } => true,
            Phase::DeleteFailed { unchecked, .. } => *unchecked,
            // As it was, until the trash says how it went, or the move ends.
            Phase::Deleting { was } | Phase::Moving { was, .. } => was.unchecked(),
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::Deleted => false,
        }
    }
}

/// What went wrong with a torrent in [`Phase::Error`]: only what can, unlike the wider
/// [`TorrentFailure`] clients see (a failed fetch is [`Phase::FetchFailed`]'s, a partial Delete
/// [`Phase::DeleteFailed`]'s).
#[derive(Debug, Clone, PartialEq)]
pub enum Broke {
    /// Adding it to librqbit again, as a check does, failed after taking it out.
    AddAgainFailed { detail: String },
    /// librqbit stopped it with this error.
    Librqbit { detail: String },
    /// Its disk is full (ENOSPC).
    DiskFull,
}

impl From<Broke> for TorrentFailure {
    fn from(broke: Broke) -> Self {
        match broke {
            Broke::AddAgainFailed { detail } => TorrentFailure::AddAgainFailed { detail },
            Broke::Librqbit { detail } => TorrentFailure::Librqbit { detail },
            Broke::DiskFull => TorrentFailure::DiskFull,
        }
    }
}

/// A torrent's lifecycle: what's wanted of it, and its phase.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub wants: Wants,
    pub phase: Phase,
}

/// Something that happens to a torrent, by where it comes from: a client's command (its arguments,
/// which files and which priority, don't change the decision, so the actor keeps them) or what the
/// actor sees.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Command(Action),
    Observed(Observation),
}

/// What the actor sees of a torrent: facts, not what they mean for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Observation {
    /// librqbit has the torrent and its info; `checking`: it's checking the files.
    InfoArrived {
        checking: bool,
    },
    FetchFailed(String),
    /// librqbit is checking the files.
    Checking,
    /// librqbit is running it or has it stopped, with `have` bytes of each file, by index.
    Idle {
        have: Vec<u64>,
    },
    /// librqbit stopped it with an error, or adding it again failed.
    Failed(Broke),
    /// The actor added it to librqbit again, which checks it.
    AddedAgain,
    /// A size check: the destination can be reached, and these are its files on disk.
    Files(Disk),
    /// A size check: the destination can't be reached.
    DestinationGone {
        reason: Unavailable,
    },
    /// How Delete's trashing went: `kept`, what couldn't go, and whether anything `moved`.
    Trashed {
        kept: Vec<Kept>,
        moved: bool,
    },
    /// Seeding, it reached a seeding limit ([`seeding::reached`]).
    LimitReached(Reached),
    /// The actor started moving its files to `to`, a Move having been decided.
    MoveStarted {
        to: AbsolutePath,
    },
    /// How its move goes.
    Move(moving::Event),
    /// The files at these paths aren't the torrent's (#374): a check that just ended found too
    /// little of each, or nothing may write into them.
    DontMatch {
        files: BTreeSet<usize>,
    },
}

/// Why a command for a torrent is refused: data for the client, which words it.
pub use proto::TorrentRefusal as Refusal;

/// What librqbit is doing with a torrent that has info.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lib {
    Checking,
    Running,
    Stopped,
    Failed,
}

/// What makes librqbit match: what the actor carries out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Start,
    Stop,
    /// Take it out of librqbit and add it again, stopped, so it opens the files afresh and checks
    /// them: librqbit can't check a torrent it has.
    AddAgain,
}

impl State {
    pub fn new(wants: Wants, phase: Phase) -> Self {
        Self { wants, phase }
    }

    /// What clients see. `complete`: it has every file it's getting. None while its Delete is under
    /// way or done: it's not listed from the moment the Delete came (#190).
    pub fn status(&self, complete: bool) -> Option<Status> {
        Some(match (&self.phase, self.wants) {
            (Phase::FetchingInfo, _) => Status::FetchingInfo,
            (Phase::CheckDue { .. } | Phase::Checking { .. }, _) => Status::Checking,
            (Phase::Ready, Wants::Run) if complete => Status::Seeding,
            (Phase::Ready, Wants::Run) => Status::Downloading,
            (Phase::Ready, Wants::Stop) if complete => Status::Done { reached: None },
            (Phase::Ready, Wants::Seeded { reached }) if complete => Status::Done { reached: Some(reached) },
            (Phase::Ready, Wants::Stop | Wants::Seeded { .. }) => Status::Paused,
            (Phase::Unchecked { gone }, _) if gone.is_empty() => Status::Unchecked,
            (Phase::Unchecked { .. }, _) => Status::MissingFiles,
            (Phase::FilesDontMatch { files, .. }, _) if !files.is_empty() => Status::FilesDontMatch,
            (Phase::FilesDontMatch { .. }, _) => Status::MissingFiles,
            (Phase::DestinationUnavailable { reason, .. }, _) => Status::DestinationUnavailable { reason: reason.clone() },
            (Phase::FetchFailed { detail }, _) => Status::Error { failure: TorrentFailure::FetchFailed { detail: detail.clone() } },
            (Phase::Error { failure }, _) => Status::Error { failure: failure.clone().into() },
            (Phase::DeleteFailed { away: Some(reason), .. }, _) => Status::DestinationUnavailable { reason: reason.clone() },
            (Phase::DeleteFailed { kept, away: None, .. }, _) => {
                Status::Error { failure: TorrentFailure::NotTrashed { kept: kept.clone() } }
            }
            (Phase::Moving { stage: moving::Stage::Copying { done, total }, .. }, _) => Status::Moving { done: *done, total: *total },
            (Phase::Moving { .. }, _) => Status::Moving { done: 0, total: 0 },
            (Phase::Deleting { .. } | Phase::Deleted, _) => return None,
        })
    }

    /// What each action would do to it now ([`answer`]).
    pub fn actions(&self) -> Actions {
        Actions::new(|action| answer(self, action))
    }
}

/// What `action` would do to torrent `s` (#89): one place decides it, from [`decide`] for the
/// commands. A command answered Ok that changes nothing does nothing, with why; Set priority,
/// Remove and Delete always do something (the actor carries them out), but Delete on a torrent
/// with no files yet, which only removes it. Open and Reveal aren't commands: a client does them
/// itself, as far as what it finds on disk allows (Reveal shows where the files will go, too).
pub fn answer(s: &State, action: Action) -> Answer {
    use Action as A;
    use Phase as P;
    let refused = |why| Answer::Refused { why };
    let nothing = |why| Answer::DoesNothing { why };
    match (&s.phase, action) {
        (
            P::CheckDue { .. } | P::Checking { .. } | P::Ready | P::Error { .. } | P::DeleteFailed { away: None, .. },
            A::Open | A::Reveal,
        ) => Answer::Does,
        (P::Unchecked { gone }, A::Open | A::Reveal) if gone.is_empty() => Answer::Does,
        // Its files are there, only not its own.
        (P::FilesDontMatch { files, .. }, A::Open | A::Reveal) if !files.is_empty() => Answer::Does,
        (P::FilesDontMatch { .. } | P::Unchecked { .. }, A::Open | A::Reveal) => nothing(Why::FilesMissing),
        (P::DestinationUnavailable { reason, .. } | P::DeleteFailed { away: Some(reason), .. }, A::Open | A::Reveal) => {
            refused(Refusal::DestinationUnavailable { action, reason: reason.clone() })
        }
        (P::FetchingInfo, A::Open | A::Reveal) => refused(Refusal::NoInfoYet),
        (P::FetchFailed { .. }, A::Open | A::Reveal) => refused(Refusal::FetchFailed),
        // Its files are on their way to the Trash, or to a new destination.
        (P::Deleting { .. }, A::Open | A::Reveal) => refused(Refusal::Deleting),
        (P::Moving { .. }, A::Open | A::Reveal) => refused(Refusal::Moving),
        (P::Deleted, A::Open | A::Reveal) => refused(Refusal::NotInList),
        (P::FetchingInfo | P::FetchFailed { .. }, A::Delete) => nothing(Why::NoFilesYet),
        (
            _,
            A::Pause
            | A::Resume
            | A::Check
            | A::CancelCheck
            | A::SetPriority
            | A::TrashFiles
            | A::Remove
            | A::Delete
            | A::Move
            | A::Rename
            | A::CancelMove
            | A::DownloadOver,
        ) => match decide(s, &Event::Command(action)) {
            Err(why) => refused(why),
            Ok(n) if n != *s || matches!(action, A::SetPriority | A::TrashFiles | A::Remove | A::Delete | A::Move | A::Rename) => {
                Answer::Does
            }
            Ok(_) => nothing(match action {
                A::Pause => Why::AlreadyStopped,
                A::Resume => Why::AlreadyRunning,
                A::Check => Why::AlreadyChecking,
                // The guard above answers these: they always do something.
                A::CancelCheck
                | A::SetPriority
                | A::TrashFiles
                | A::Remove
                | A::Delete
                | A::Move
                | A::Rename
                | A::CancelMove
                | A::DownloadOver
                | A::Open
                | A::Reveal => {
                    unreachable!("{action:?} does something")
                }
            }),
        },
    }
}

/// Whether a torrent counts against its disk's free space (#127): it's wanted running and its
/// destination can be reached. One whose destination is unavailable is left out because it is,
/// whatever statfs says of its path: a folder left at `/Volumes/<name>` is on the startup disk,
/// and the drive's torrents mustn't count there. The engine and the GUI's fake both ask this.
/// A torrent stopped at a seeding limit ([`Wants::Seeded`]) isn't wanted running, so it never counts.
pub fn counts(s: &State) -> bool {
    match &s.phase {
        Phase::DestinationUnavailable { .. }
        | Phase::Deleting { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleted
        | Phase::Moving { .. } => false,
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::CheckDue { .. }
        | Phase::Checking { .. }
        | Phase::Ready
        | Phase::Unchecked { .. }
        | Phase::FilesDontMatch { .. }
        | Phase::Error { .. } => s.wants == Wants::Run,
    }
}

/// What `event` does to torrent `s`: what it becomes, or why a command is refused. One arm per
/// phase and event, by phase.
pub fn decide(s: &State, event: &Event) -> Result<State, Refusal> {
    use Action as C;
    use Event::{Command, Observed};
    use Observation as O;
    use Phase as P;
    let stays = || Ok(s.clone());
    let wants = |wants| Ok(State { wants, phase: s.phase.clone() });
    // Pause stops it; one stopped at a seeding limit is stopped already, and stays Done saying so.
    let pause = || match s.wants {
        Wants::Run | Wants::Stop => wants(Wants::Stop),
        Wants::Seeded { .. } => stays(),
    };
    let phase = |phase| Ok(State { wants: s.wants, phase });
    let to = |wants, phase| Ok(State { wants, phase });
    let unavailable = |action, reason: &Unavailable| Err(Refusal::DestinationUnavailable { action, reason: reason.clone() });
    match (&s.phase, event) {
        // Done by the client, never sent: no phase decides it.
        (_, Command(C::Open | C::Reveal)) => stays(),
        // A Move that waits its turn is the steps' (`undo::view`), not the torrent's: it never is
        // one the lifecycle knows of.
        (_, Command(C::CancelMove)) => Err(Refusal::NotWaitingToMove),
        // Download over them (#374): the actor moves the files that aren't its own to the Trash
        // first; then it's checked, and a torrent wanted running downloads them from nothing. Only where files
        // don't match.
        (P::FilesDontMatch { files, .. }, Command(C::DownloadOver)) if !files.is_empty() => phase(check_due()),
        (P::FetchingInfo, Command(C::DownloadOver)) => Err(Refusal::NoInfoYet),
        (P::FetchFailed { .. }, Command(C::DownloadOver)) => Err(Refusal::FetchFailed),
        (P::Moving { .. }, Command(C::DownloadOver)) => Err(Refusal::Moving),
        (P::Deleting { .. }, Command(C::DownloadOver)) => Err(Refusal::Deleting),
        (P::DeleteFailed { .. }, Command(C::DownloadOver)) => Err(Refusal::PartlyDeleted),
        (P::Deleted, Command(C::DownloadOver)) => Err(Refusal::NotInList),
        (
            P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked { .. }
            | P::FilesDontMatch { .. }
            | P::DestinationUnavailable { .. }
            | P::Error { .. },
            Command(C::DownloadOver),
        ) => Err(Refusal::NothingToDownloadOver),
        // Files found not its own (#374) stop it: a check's end and the gate say so of a torrent
        // that's Ready, or whose files don't match already. A stale word anywhere else.
        (P::Ready, Observed(O::DontMatch { files })) if !files.is_empty() => {
            phase(P::FilesDontMatch { files: files.clone(), gone: BTreeMap::new() })
        }
        (P::FilesDontMatch { files: were, gone }, Observed(O::DontMatch { files })) => {
            let files: BTreeSet<usize> = were.union(files).copied().collect();
            let gone = gone.iter().filter(|(i, _)| !files.contains(i)).map(|(&i, g)| (i, g.clone())).collect();
            phase(P::FilesDontMatch { files, gone })
        }
        (
            P::FetchingInfo
            | P::FetchFailed { .. }
            | P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked { .. }
            | P::DestinationUnavailable { .. }
            | P::Error { .. }
            | P::DeleteFailed { .. }
            | P::Deleting { .. }
            | P::Deleted
            | P::Moving { .. },
            Observed(O::DontMatch { .. }),
        ) => stays(),
        // librqbit doesn't have it: only Remove and Delete apply, and stop fetching. What's wanted
        // is remembered: once its info arrives it runs or stays stopped as wanted.
        (P::FetchingInfo, Command(C::Pause)) => pause(),
        (P::FetchingInfo, Command(C::Resume)) => wants(Wants::Run),
        (P::FetchingInfo, Command(C::Check | C::CancelCheck | C::SetPriority | C::TrashFiles)) => Err(Refusal::NoInfoYet),
        (P::FetchingInfo, Command(C::Remove | C::Delete)) => stays(),
        (P::FetchingInfo, Observed(O::InfoArrived { checking: true })) => phase(checking()),
        (P::FetchingInfo, Observed(O::InfoArrived { checking: false })) => phase(P::Ready),
        (P::FetchingInfo, Observed(O::FetchFailed(detail))) => phase(P::FetchFailed { detail: detail.clone() }),
        // Neither librqbit nor the disk has anything of it yet.
        (
            P::FetchingInfo,
            Observed(
                O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::Files(_)
                | O::DestinationGone { .. }
                | O::Trashed { .. }
                | O::LimitReached(_),
            ),
        ) => stays(),

        (P::FetchFailed { .. }, Command(C::Pause | C::Resume | C::Check | C::CancelCheck | C::SetPriority | C::TrashFiles)) => {
            Err(Refusal::FetchFailed)
        }
        (P::FetchFailed { .. }, Command(C::Remove | C::Delete)) => stays(),
        (
            P::FetchFailed { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::Files(_)
                | O::DestinationGone { .. }
                | O::Trashed { .. }
                | O::LimitReached(_),
            ),
        ) => stays(),

        // A Move (#24) goes from wherever its files are known to be; the actor carries it out and
        // says when it starts. Refused as any command is where it can't, and while it moves. A
        // Rename (#331) is a move within its destination, under a new name: decided as one.
        (
            P::CheckDue { .. } | P::Checking { .. } | P::Ready | P::Unchecked { .. } | P::FilesDontMatch { .. } | P::Error { .. },
            Command(C::Move | C::Rename),
        ) => stays(),
        (P::FetchingInfo, Command(C::Move | C::Rename)) => Err(Refusal::NoInfoYet),
        (P::FetchFailed { .. }, Command(C::Move | C::Rename)) => Err(Refusal::FetchFailed),
        (P::DestinationUnavailable { reason, .. }, Command(action @ (C::Move | C::Rename))) => unavailable(*action, reason),
        (P::DeleteFailed { .. }, Command(C::Move | C::Rename)) => Err(Refusal::PartlyDeleted),
        (P::Deleting { .. }, Command(C::Move | C::Rename)) => Err(Refusal::Deleting),
        (P::Deleted, Command(C::Move | C::Rename)) => Err(Refusal::NotInList),
        (
            P::CheckDue { .. } | P::Checking { .. } | P::Ready | P::Unchecked { .. } | P::FilesDontMatch { .. } | P::Error { .. },
            Observed(O::MoveStarted { to }),
        ) => phase(P::Moving { to: to.clone(), stage: moving::Stage::TakingOut, was: Box::new(s.phase.clone()) }),
        (
            P::FetchingInfo
            | P::FetchFailed { .. }
            | P::DestinationUnavailable { .. }
            | P::DeleteFailed { .. }
            | P::Deleting { .. }
            | P::Deleted
            | P::Moving { .. },
            Observed(O::MoveStarted { .. }),
        ) => stays(),
        // News of a move that's over.
        (
            P::FetchingInfo
            | P::FetchFailed { .. }
            | P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked { .. }
            | P::FilesDontMatch { .. }
            | P::DestinationUnavailable { .. }
            | P::Error { .. }
            | P::DeleteFailed { .. }
            | P::Deleting { .. }
            | P::Deleted,
            Observed(O::Move(_)),
        ) => stays(),

        // Its files are moving: what's wanted is set for when it's back; its files can't be checked
        // nor moved again meanwhile; a priority waits its turn on its lane. A Remove or a Delete
        // cancels a move whose files aren't in place yet, and runs once it's back where it was.
        (P::Moving { .. }, Command(C::Pause)) => pause(),
        (P::Moving { .. }, Command(C::Resume)) => wants(Wants::Run),
        (P::Moving { .. }, Command(C::Check | C::Move | C::Rename)) => Err(Refusal::Moving),
        (P::Moving { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        (P::Moving { .. }, Command(C::SetPriority | C::TrashFiles)) => stays(),
        (P::Moving { to, stage: moving::Stage::TakingOut | moving::Stage::Copying { .. }, was }, Command(C::Remove | C::Delete)) => {
            phase(P::Moving { to: to.clone(), stage: moving::Stage::Restoring { why: NotMoved::Cancelled }, was: was.clone() })
        }
        (P::Moving { stage: moving::Stage::RemovingOld { .. } | moving::Stage::Restoring { .. }, .. }, Command(C::Remove | C::Delete)) => {
            stays()
        }
        (P::Moving { to, stage, was }, Observed(O::Move(event))) => match moving::decide(stage, event) {
            Some(stage) => phase(P::Moving { to: to.clone(), stage, was: was.clone() }),
            None => phase(moved(was, stage)),
        },
        // Where its files come from goes: they stay there, and what was copied goes.
        (
            P::Moving { to, stage: moving::Stage::TakingOut | moving::Stage::Copying { .. }, was },
            Observed(O::DestinationGone { reason }),
        ) => phase(P::Moving {
            to: to.clone(),
            stage: moving::Stage::Restoring { why: NotMoved::Unavailable { reason: reason.clone() } },
            was: was.clone(),
        }),
        // Past the point of no return, or going back already: the size check once it's over says.
        (
            P::Moving { stage: moving::Stage::RemovingOld { .. } | moving::Stage::Restoring { .. }, .. },
            Observed(O::DestinationGone { .. }),
        ) => stays(),
        // Out of librqbit, its files moving on purpose: what's seen meanwhile is stale.
        (
            P::Moving { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::Files(_)
                | O::Trashed { .. }
                | O::LimitReached(_),
            ),
        ) => stays(),

        // Delete trashes its files, wherever it was: it's stopped meanwhile (`next`), and the actor
        // reports how it went. Not where the destination can't be reached (below).
        (
            P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked { .. }
            | P::FilesDontMatch { .. }
            | P::Error { .. }
            | P::DeleteFailed { away: None, .. },
            Command(C::Delete),
        ) => phase(P::Deleting { was: Box::new(s.phase.clone()) }),
        (P::DeleteFailed { away: Some(reason), .. }, Command(action @ C::Delete)) => unavailable(*action, reason),
        // What's done to it is the trash's until it's done.
        (
            P::Deleting { .. },
            Command(C::Pause | C::Resume | C::Check | C::CancelCheck | C::SetPriority | C::TrashFiles | C::Remove | C::Delete),
        ) => Err(Refusal::Deleting),
        // All of it went; nothing went, so it's as it was; or it waits, stopped, with what's left.
        (P::Deleting { was }, Observed(O::Trashed { kept, moved })) => phase(match (kept.is_empty(), moved) {
            (true, _) => P::Deleted,
            (false, false) => (**was).clone(),
            (false, true) => P::DeleteFailed { kept: kept.clone(), away: None, unchecked: was.unchecked() },
        }),
        // Its files are moving on purpose, and librqbit is stopped: what's seen meanwhile is stale.
        (
            P::Deleting { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::Files(_)
                | O::DestinationGone { .. }
                | O::LimitReached(_),
            ),
        ) => stays(),
        // Off the list as soon as it's decided: nothing reaches it.
        (
            P::Deleted,
            Command(C::Pause | C::Resume | C::Check | C::CancelCheck | C::SetPriority | C::TrashFiles | C::Remove | C::Delete),
        ) => Err(Refusal::NotInList),
        (
            P::Deleted,
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::Files(_)
                | O::DestinationGone { .. }
                | O::Trashed { .. }
                | O::LimitReached(_),
            ),
        ) => stays(),
        // A stale outcome, for a Delete that's over: nothing.
        (
            P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked { .. }
            | P::FilesDontMatch { .. }
            | P::DestinationUnavailable { .. }
            | P::Error { .. }
            | P::DeleteFailed { .. },
            Observed(O::Trashed { .. }),
        ) => stays(),

        (P::DeleteFailed { .. }, Command(C::Pause)) => pause(),
        // Each would have librqbit make the trashed files again: refused, whatever the drive does.
        (P::DeleteFailed { .. }, Command(C::Resume | C::Check | C::SetPriority | C::TrashFiles)) => Err(Refusal::PartlyDeleted),
        (P::DeleteFailed { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        // The actor does it.
        (P::DeleteFailed { .. }, Command(C::Remove)) => stays(),
        // Its files are partly in the Trash on purpose: nothing librqbit says changes it.
        (
            P::DeleteFailed { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::LimitReached(_),
            ),
        ) => stays(),
        // The drive goes and comes back, and it waits all the same, with the Trash's work as it was.
        (P::DeleteFailed { kept, unchecked, .. }, Observed(O::DestinationGone { reason })) => {
            phase(P::DeleteFailed { kept: kept.clone(), away: Some(reason.clone()), unchecked: *unchecked })
        }
        (P::DeleteFailed { kept, unchecked, .. }, Observed(O::Files(_))) => {
            phase(P::DeleteFailed { kept: kept.clone(), away: None, unchecked: *unchecked })
        }

        // A check due waits for librqbit to have the torrent again; nothing it does before matters.
        (P::CheckDue { .. }, Command(C::Pause)) => pause(),
        (P::CheckDue { .. }, Command(C::Resume)) => wants(Wants::Run),
        (P::CheckDue { .. }, Command(C::Check | C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        // It's not under way yet: there's nothing to cancel.
        (P::CheckDue { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        (P::CheckDue { .. }, Observed(O::InfoArrived { .. } | O::FetchFailed(_) | O::Idle { .. } | O::Files(_) | O::LimitReached(_))) => {
            stays()
        }
        // Adding it again failed.
        (P::CheckDue { .. }, Observed(O::Failed(failure))) => phase(P::Error { failure: failure.clone() }),
        // librqbit checks it already, or now that it has it again.
        (P::CheckDue { returning }, Observed(O::Checking | O::AddedAgain)) => phase(P::Checking { returning: returning.clone() }),
        (P::CheckDue { returning }, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), returning)),

        // Nothing interrupts a check; a priority change during one is held until it ends.
        (P::Checking { .. }, Command(C::Pause)) => pause(),
        (P::Checking { .. }, Command(C::Resume)) => wants(Wants::Run),
        (P::Checking { .. }, Command(C::Check | C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        // Its work is lost: nothing is known of its files, but for those missing before, which the
        // check learned nothing of: they're kept (a size check changes nothing of a torrent not
        // checked), and its Status says Missing files while there are any.
        (P::Checking { returning }, Command(C::CancelCheck)) => phase(P::Unchecked { gone: returning.clone() }),
        (P::Checking { .. }, Observed(O::InfoArrived { .. } | O::FetchFailed(_) | O::Checking | O::AddedAgain | O::LimitReached(_))) => {
            stays()
        }
        // A check ends: files put back that aren't what they were are missing again.
        (P::Checking { returning }, Observed(O::Idle { have })) => phase(check_ended(returning, have)),
        (P::Checking { .. }, Observed(O::Failed(failure))) => phase(P::Error { failure: failure.clone() }),
        // A check finds missing files for itself; they're caught once it ends.
        (P::Checking { .. }, Observed(O::Files(_))) => stays(),
        (P::Checking { returning }, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), returning)),

        (P::Ready, Command(C::Pause)) => pause(),
        (P::Ready, Command(C::Resume)) => wants(Wants::Run),
        (P::Ready, Command(C::Check)) => phase(check_due()),
        (P::Ready, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        // The actor does these.
        (P::Ready, Command(C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        (P::Ready, Observed(O::InfoArrived { .. } | O::FetchFailed(_) | O::Idle { .. } | O::AddedAgain)) => stays(),
        // librqbit checks again by itself.
        (P::Ready, Observed(O::Checking)) => phase(checking()),
        (P::Ready, Observed(O::Failed(failure))) => phase(P::Error { failure: failure.clone() }),
        (P::Ready, Observed(O::Files(disk))) => phase(dont_match(&BTreeSet::new(), &BTreeMap::new(), disk)),
        (P::Ready, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), &BTreeMap::new())),
        // Seeding, it reached a seeding limit: it stops, saying which. One stopped already stays.
        (P::Ready, Observed(O::LimitReached(reached))) => match s.wants {
            Wants::Run => wants(Wants::Seeded { reached: *reached }),
            Wants::Stop | Wants::Seeded { .. } => stays(),
        },

        // Stopped in librqbit, with nothing known of its files: a check is the way out, by Check,
        // or Resume, as from Missing files. A priority is held until then.
        (P::Unchecked { .. }, Command(C::Pause)) => pause(),
        (P::Unchecked { .. }, Command(C::Resume)) => to(Wants::Run, check_due()),
        (P::Unchecked { .. }, Command(C::Check)) => phase(check_due()),
        (P::Unchecked { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        (P::Unchecked { .. }, Command(C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        // Stopped, whatever librqbit says: only a check says what's on disk. A size check changes
        // nothing either: it's no check of the pieces.
        (
            P::Unchecked { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::Files(_)
                | O::LimitReached(_),
            ),
        ) => stays(),
        // Checked once the destination is back, as any other.
        (P::Unchecked { gone }, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), gone)),

        (P::FilesDontMatch { .. }, Command(C::Pause)) => pause(),
        // A check is the way back into librqbit: it opens the files afresh, keeps what's valid,
        // and then it downloads the rest.
        (P::FilesDontMatch { .. }, Command(C::Resume)) => to(Wants::Run, check_due()),
        (P::FilesDontMatch { .. }, Command(C::Check)) => phase(check_due()),
        (P::FilesDontMatch { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        // Files set Off are no longer missing: the next size check doesn't list them.
        (P::FilesDontMatch { .. }, Command(C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        // Stopped in librqbit, which doesn't know the files went.
        (
            P::FilesDontMatch { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::LimitReached(_),
            ),
        ) => stays(),
        (P::FilesDontMatch { files, gone }, Observed(O::Files(disk))) => phase(dont_match(files, gone, disk)),
        // What was missing is out of reach too: it's checked once the destination is back, which
        // finds again the files that aren't its own.
        (P::FilesDontMatch { files, gone }, Observed(O::DestinationGone { reason })) => phase(away(reason, files, gone)),

        // Its files are out of reach; once they're back it runs again if it's wanted to.
        (P::DestinationUnavailable { .. }, Command(C::Pause)) => pause(),
        (P::DestinationUnavailable { reason, .. }, Command(action @ (C::Resume | C::Check | C::Delete | C::TrashFiles))) => {
            unavailable(*action, reason)
        }
        (P::DestinationUnavailable { .. }, Command(C::SetPriority | C::Remove)) => stays(),
        (P::DestinationUnavailable { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        // Stopped in librqbit, which can't reach the files either.
        (
            P::DestinationUnavailable { .. },
            Observed(
                O::InfoArrived { .. }
                | O::FetchFailed(_)
                | O::Checking
                | O::Idle { .. }
                | O::Failed(_)
                | O::AddedAgain
                | O::LimitReached(_),
            ),
        ) => stays(),
        // Its files can be size-checked again: the destination is back. Those known missing as it
        // went are judged as missing files are: a check would take what's at their paths for its own
        // (#464). Else checked, but a file it had or noted that isn't there, or one of a size it can't
        // have, is Missing files, as with the destination there (#374, #385). One never had nor
        // noted is made as it starts.
        (P::DestinationUnavailable { files, gone, .. }, Observed(O::Files(disk))) if !gone.is_empty() => {
            phase(dont_match(files, gone, disk))
        }
        (P::DestinationUnavailable { .. }, Observed(O::Files(disk))) => {
            let found = dont_match(&BTreeSet::new(), &BTreeMap::new(), disk);
            phase(if found == P::Ready { check_due() } else { found })
        }
        (P::DestinationUnavailable { files, gone, .. }, Observed(O::DestinationGone { reason })) => phase(away(reason, files, gone)),

        (P::Error { .. }, Command(C::Pause)) => pause(),
        (P::Error { .. }, Command(C::Resume)) => to(Wants::Run, check_due()),
        (P::Error { .. }, Command(C::Check)) => phase(check_due()),
        (P::Error { .. }, Command(C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        (P::Error { .. }, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        (P::Error { .. }, Observed(O::InfoArrived { .. } | O::FetchFailed(_) | O::AddedAgain | O::LimitReached(_))) => stays(),
        // librqbit is past the error.
        (P::Error { .. }, Observed(O::Checking)) => phase(checking()),
        (P::Error { .. }, Observed(O::Idle { .. })) => phase(P::Ready),
        (P::Error { .. }, Observed(O::Failed(failure))) => phase(P::Error { failure: failure.clone() }),
        (P::Error { .. }, Observed(O::Files(disk))) => {
            let found = dont_match(&BTreeSet::new(), &BTreeMap::new(), disk);
            if found == P::Ready { stays() } else { phase(found) }
        }
        (P::Error { .. }, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), &BTreeMap::new())),
    }
}

/// What a torrent moving from `was` is once its move, at `stage`, is over: as it was, but a check
/// under way (librqbit let go of it, which ends it) is due again, and one that took files already
/// in the new destination is checked there. Not one still missing others, whose files a check would
/// take for its own (#406): that waits, as it did, for what checks it in full. One that left files
/// where they were, the person's ([`gate::takes`]), is missing them at the new place, with those it
/// was missing already: Resume checks it and downloads them (#374).
fn moved(was: &Phase, stage: &moving::Stage) -> Phase {
    let none = (&BTreeSet::new(), &BTreeMap::new());
    let (adopted, left) = match stage {
        moving::Stage::RemovingOld { adopted, left } => (adopted, left),
        moving::Stage::TakingOut | moving::Stage::Copying { .. } | moving::Stage::Restoring { .. } => none,
    };
    if !left.is_empty() {
        let known = match was {
            Phase::CheckDue { returning: gone }
            | Phase::Checking { returning: gone }
            | Phase::FilesDontMatch { gone, .. }
            | Phase::Unchecked { gone }
            | Phase::DestinationUnavailable { gone, .. } => still_gone(gone, adopted).unwrap_or_default(),
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::Ready
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleting { .. }
            | Phase::Deleted
            | Phase::Moving { .. } => BTreeMap::new(),
        };
        return Phase::missing(known.into_iter().chain(left.iter().map(|(&i, g)| (i, g.clone()))).collect());
    }
    match was {
        Phase::CheckDue { returning } | Phase::Checking { returning } => Phase::CheckDue { returning: returning.clone() },
        was if adopted.is_empty() => was.clone(),
        // Those that aren't its own came along: they still aren't.
        Phase::FilesDontMatch { files, gone } if !files.is_empty() => {
            Phase::FilesDontMatch { files: files.clone(), gone: still_gone(gone, adopted).unwrap_or_default() }
        }
        Phase::FilesDontMatch { gone, .. } => still_gone(gone, adopted).map_or_else(check_due, Phase::missing),
        Phase::Unchecked { gone } => still_gone(gone, adopted).map_or_else(check_due, |gone| Phase::Unchecked { gone }),
        Phase::DestinationUnavailable { reason, files, gone } => away(reason, files, &still_gone(gone, adopted).unwrap_or_default()),
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::Ready
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleting { .. }
        | Phase::Deleted
        | Phase::Moving { .. } => check_due(),
    }
}

/// Those of `gone` a move didn't take from the new destination, if any.
fn still_gone(gone: &BTreeMap<usize, Gone>, adopted: &BTreeSet<usize>) -> Option<BTreeMap<usize, Gone>> {
    let still: BTreeMap<usize, Gone> = gone.iter().filter(|(i, _)| !adopted.contains(i)).map(|(&i, g)| (i, g.clone())).collect();
    (!still.is_empty()).then_some(still)
}

/// Its destination out of reach for `reason`, with the files known not its own, `files`, and those
/// known missing, `gone`.
fn away(reason: &Unavailable, files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>) -> Phase {
    Phase::DestinationUnavailable { reason: reason.clone(), files: files.clone(), gone: gone.clone() }
}

fn check_due() -> Phase {
    Phase::CheckDue { returning: BTreeMap::new() }
}

fn checking() -> Phase {
    Phase::Checking { returning: BTreeMap::new() }
}

/// A torrent missing `gone` size-checked: those it's no longer getting (set Off) drop out, those
/// not judged yet are judged as they are now, and others found missing join them. None left:
/// Ready; every one back: checked, which tells whether they're what they were.
fn missing_files(gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
    let mut now: BTreeMap<usize, Gone> = gone
        .iter()
        .filter_map(|(i, g)| {
            let found = disk.files.get(i)?;
            let seen = if g.seen == Seen::NotYet { Seen::Was(found.at) } else { g.seen };
            Some((*i, Gone { seen, ..g.clone() }))
        })
        .collect();
    for (i, f) in disk.files.iter().filter(|(i, f)| !gone.contains_key(i) && f.is_missing()) {
        now.insert(*i, Gone::found(f));
    }
    if now.is_empty() {
        Phase::Ready
    } else if now.iter().all(|(i, g)| g.is_back(disk.files[i].at)) {
        Phase::CheckDue { returning: now }
    } else {
        Phase::missing(now)
    }
}

/// What a size check of `disk` makes of a torrent whose `files` aren't its own and that's missing `gone`
/// (both empty: of one Ready): those still at their paths still aren't its own (a check says otherwise,
/// not a size check), and a hard link where an incomplete file goes joins them; one gone from its path,
/// or set Off, leaves them, and is judged as any file is. The rest is [`missing_files`]'s.
fn dont_match(files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
    let there = |i: &usize| disk.files.get(i).is_some_and(|f| f.at.is_some());
    let linked = disk.files.iter().filter(|(_, f)| f.doesnt_match()).map(|(&i, _)| i);
    let files: BTreeSet<usize> = files.iter().copied().filter(there).chain(linked).collect();
    let rest = Disk { files: disk.files.iter().filter(|(i, _)| !files.contains(i)).map(|(&i, f)| (i, f.clone())).collect() };
    let after = missing_files(gone, &rest);
    if files.is_empty() {
        return after;
    }
    let gone = match after {
        Phase::CheckDue { returning: gone } | Phase::FilesDontMatch { gone, .. } => gone,
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::Checking { .. }
        | Phase::Ready
        | Phase::Unchecked { .. }
        | Phase::DestinationUnavailable { .. }
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleting { .. }
        | Phase::Deleted
        | Phase::Moving { .. } => BTreeMap::new(),
    };
    Phase::FilesDontMatch { files, gone }
}

/// A check of the files put back, `returning`, ended with librqbit having `have` bytes of each:
/// those holding less than they did before they went aren't the files that went, and what's at
/// their paths is judged at the next size check.
fn check_ended(returning: &BTreeMap<usize, Gone>, have: &[u64]) -> Phase {
    let not_back: BTreeMap<usize, Gone> = returning
        .iter()
        .filter(|(i, g)| have.get(**i).copied().unwrap_or(0) < g.progress_bytes)
        .map(|(i, g)| (*i, Gone { seen: Seen::NotYet, ..g.clone() }))
        .collect();
    if not_back.is_empty() { Phase::Ready } else { Phase::missing(not_back) }
}

/// What makes librqbit, doing `lib`, match `s`. A check due is entered by adding the torrent
/// again, unless librqbit is checking it already. Nothing interrupts a check: one that ended is
/// stopped, until the actor sees so.
pub fn next(s: &State, lib: Lib) -> Option<Do> {
    use Lib as L;
    use Phase as P;
    // What's wanted, as librqbit sees it: stopped at a seeding limit is stopped.
    enum Runs {
        Run,
        Stop,
    }
    use Runs::{Run, Stop};
    let wants = if s.wants.runs() { Run } else { Stop };
    match (&s.phase, wants, lib) {
        (P::CheckDue { .. }, Run | Stop, L::Checking) => None,
        (P::CheckDue { .. }, Run | Stop, L::Running | L::Stopped | L::Failed) => Some(Do::AddAgain),
        // A check halted is heard first, and made due again.
        (P::Checking { .. }, Run | Stop, L::Checking | L::Running | L::Stopped | L::Failed) => None,
        (P::Ready, Run, L::Stopped) => Some(Do::Start),
        (P::Ready, Stop, L::Running) => Some(Do::Stop),
        (P::Ready, Run, L::Checking | L::Running | L::Failed) => None,
        (P::Ready, Stop, L::Checking | L::Stopped | L::Failed) => None,
        // Its check was cancelled: it's stopped, which is what stops a check under way.
        (P::Unchecked { .. }, Run | Stop, L::Running | L::Checking) => Some(Do::Stop),
        (P::Unchecked { .. }, Run | Stop, L::Stopped | L::Failed) => None,
        // Nothing more is written into deleted files, nor into files on their way to the Trash.
        (P::FilesDontMatch { .. } | P::DeleteFailed { .. }, Run | Stop, L::Running) => Some(Do::Stop),
        // Its check isn't stopped: librqbit's own, as it restores a torrent, ends by itself. Only a
        // check cancelled is (Unchecked).
        (P::FilesDontMatch { .. } | P::DeleteFailed { .. }, Run | Stop, L::Checking | L::Stopped | L::Failed) => None,
        // Nothing is written where the destination was, nor read: a check under way there ends (the
        // engine takes it out of librqbit), and it's checked again once the destination is back.
        (P::DestinationUnavailable { .. }, Run | Stop, L::Running | L::Checking) => Some(Do::Stop),
        (P::DestinationUnavailable { .. }, Run | Stop, L::Stopped | L::Failed) => None,
        // A check reads files on their way to the Trash, and once it ends librqbit would write
        // into them: stopped too.
        (P::Deleting { .. }, Run | Stop, L::Running | L::Checking) => Some(Do::Stop),
        (P::Deleting { .. }, Run | Stop, L::Stopped | L::Failed) => None,
        // Its files move: librqbit lets go of them (`reconcile` takes it out).
        (P::Moving { .. }, Run | Stop, L::Running | L::Checking) => Some(Do::Stop),
        (P::Moving { .. }, Run | Stop, L::Stopped | L::Failed) => None,
        // librqbit doesn't have it, or it's an error until Resume or Check, or it's leaving the list.
        (
            P::FetchingInfo | P::FetchFailed { .. } | P::Error { .. } | P::Deleted,
            Run | Stop,
            L::Checking | L::Running | L::Stopped | L::Failed,
        ) => None,
    }
}

/// The torrent's lifecycle as a [`Machine`]: [`decide`] and [`next`].
pub struct Torrent;

impl Machine for Torrent {
    type State = State;
    type Event = Event;
    type Refusal = Refusal;
    type World = Lib;
    type Do = Do;

    fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
        decide(state, event)
    }

    fn next(state: &State, lib: &Lib) -> Option<Do> {
        next(state, *lib)
    }
}

#[cfg(test)]
#[cfg_attr(test, allow(clippy::wildcard_enum_match_arm))]
mod tests {

    use proptest::prelude::*;

    use super::disk::Stamp;
    use super::samples::{OTHER, WAS, disk, drive, gone_as, stamp};
    use super::*;
    use machine::{Every, check, decide_table, sequences, table};

    #[test]
    fn a_move_ended_while_away_keeps_what_was_missing() {
        let gone: BTreeMap<usize, Gone> = [(0, gone_as(Seen::Was(None))), (1, gone_as(Seen::Was(None)))].into();
        let was = Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone };
        let to = AbsolutePath::new("/y").unwrap();
        let stage = moving::Stage::RemovingOld { adopted: [0].into(), left: BTreeMap::new() };
        let s = State::new(Wants::Run, Phase::Moving { to, stage, was: Box::new(was) });
        let after = decide(&s, &Event::Observed(Observation::Move(moving::Event::Ended))).unwrap();
        let kept: Vec<usize> = match &after.phase {
            Phase::DestinationUnavailable { gone, .. } | Phase::FilesDontMatch { gone, .. } => gone.keys().copied().collect(),
            Phase::CheckDue { returning } => returning.keys().copied().collect(),
            _ => Vec::new(),
        };
        assert_eq!(kept, vec![1], "b.bin's being missing is forgotten: {:?}", after.phase);
    }

    fn has_info(phase: &Phase) -> bool {
        !matches!(phase, Phase::FetchingInfo | Phase::FetchFailed { .. })
    }

    fn deleting(phase: &Phase) -> bool {
        matches!(phase, Phase::Deleting { .. } | Phase::Deleted)
    }

    /// Its files moving to a new destination (#24).
    fn moving(phase: &Phase) -> bool {
        matches!(phase, Phase::Moving { .. })
    }

    /// With info, not on its way out by Delete, and not moving.
    fn active(phase: &Phase) -> bool {
        has_info(phase) && !deleting(phase) && !moving(phase)
    }

    /// A move whose files aren't in place yet: a failure, a Remove or a Delete restores it.
    fn unplaced(phase: &Phase) -> bool {
        matches!(phase, Phase::Moving { stage: moving::Stage::TakingOut | moving::Stage::Copying { .. }, .. })
    }

    fn unchecked(phase: &Phase) -> bool {
        matches!(phase, Phase::Unchecked { .. })
    }

    fn partly(phase: &Phase) -> bool {
        matches!(phase, Phase::DeleteFailed { .. })
    }

    /// Over every state: a torrent counts against its disk exactly when it's wanted running and
    /// its destination isn't unavailable, checking or not (#127); nor while it's being deleted
    /// or its delete failed.
    #[test]
    fn a_torrent_counts_against_its_disk_when_wanted_running_and_reachable() {
        for s in State::every() {
            let reachable = !matches!(
                s.phase,
                Phase::DestinationUnavailable { .. }
                    | Phase::Deleting { .. }
                    | Phase::DeleteFailed { .. }
                    | Phase::Deleted
                    | Phase::Moving { .. }
            );
            assert_eq!(counts(&s), s.wants == Wants::Run && reachable, "{s:?}");
        }
    }

    // The table: every state and event is in exactly one row, whose property what `decide` says of
    // it must have. A new phase or event needs a row before this passes.

    type Decided = Result<State, Refusal>;
    type Row = machine::DecideRow<Torrent>;

    fn command(event: &Event) -> Option<Action> {
        match event {
            Event::Command(c) => Some(*c),
            Event::Observed(_) => None,
        }
    }

    /// Done by the client with what it's told of the torrent; the machine only lists them.
    fn client_side(c: Action) -> bool {
        matches!(c, Action::Open | Action::Reveal)
    }

    /// Not what a phase decides: the client's (Open, Reveal), or the steps' (Cancel move).
    fn outside(c: Action) -> bool {
        client_side(c) || c == Action::CancelMove
    }

    fn observed(event: &Event) -> Option<&Observation> {
        match event {
            Event::Command(_) => None,
            Event::Observed(o) => Some(o),
        }
    }

    fn is(c: Action) -> impl Fn(&State, &Event) -> bool {
        move |s, e| active(&s.phase) && command(e) == Some(c)
    }

    /// What Pause leaves wanted: stopped, or stopped at a limit as it was.
    fn paused(wants: Wants) -> Wants {
        match wants {
            Wants::Seeded { .. } => wants,
            Wants::Run | Wants::Stop => Wants::Stop,
        }
    }

    fn stays(s: &State, r: &Decided) -> bool {
        r.as_ref() == Ok(s)
    }

    fn becomes(s: &State, r: &Decided, phase: Phase) -> bool {
        r.as_ref() == Ok(&State::new(s.wants, phase))
    }

    fn unavailable(s: &State, e: &Event, r: &Decided) -> bool {
        let Phase::DestinationUnavailable { reason, .. } = &s.phase else { return false };
        *r == Err(Refusal::DestinationUnavailable { action: command(e).unwrap(), reason: reason.clone() })
    }

    /// What a size check of `disk` makes of a torrent missing `gone`, row by row of the rule.
    fn after_size_check(gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
        let judged = |i: &usize, g: &Gone| match g.seen {
            Seen::NotYet => Gone { seen: Seen::Was(disk.files[i].at), ..g.clone() },
            Seen::Was(_) => g.clone(),
        };
        let still: BTreeMap<usize, Gone> =
            gone.iter().filter(|(i, _)| disk.files.contains_key(i)).map(|(i, g)| (*i, judged(i, g))).collect();
        let more: BTreeMap<usize, Gone> =
            disk.files.iter().filter(|(i, f)| !gone.contains_key(i) && f.is_missing()).map(|(i, f)| (*i, Gone::found(f))).collect();
        let back = more.is_empty() && still.iter().all(|(i, g)| g.is_back(disk.files[i].at));
        let now: BTreeMap<usize, Gone> = still.into_iter().chain(more).collect();
        match (now.is_empty(), back) {
            (true, _) => Phase::Ready,
            (false, true) => Phase::CheckDue { returning: now },
            (false, false) => Phase::missing(now),
        }
    }

    /// What a size check of `disk` makes of a torrent whose `files` aren't its own, missing `gone`,
    /// stated from the rule, not from `dont_match`: those still at their paths still aren't its own,
    /// nor is a hard link to an incomplete one; what the check makes of the rest is what it makes of
    /// a torrent missing `gone` alone, asked of `decide` itself (with no file that isn't its own, the
    /// rule for Missing files, [`after_size_check`]). Only the files known missing carry over.
    fn judged_now(wants: Wants, files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
        let still: BTreeSet<usize> =
            disk.files.iter().filter(|(i, f)| (files.contains(i) && f.at.is_some()) || f.doesnt_match()).map(|(i, _)| *i).collect();
        if still.is_empty() {
            return after_size_check(gone, disk);
        }
        let rest = Disk { files: disk.files.iter().filter(|(i, _)| !still.contains(i)).map(|(&i, f)| (i, f.clone())).collect() };
        let alone = match gone.is_empty() {
            true => State::new(wants, Phase::Ready),
            false => State::new(wants, Phase::FilesDontMatch { files: BTreeSet::new(), gone: gone.clone() }),
        };
        let judged = decide(&alone, &Event::Observed(Observation::Files(rest))).expect("never refused").phase;
        let missing = match judged {
            Phase::CheckDue { returning } => returning,
            Phase::FilesDontMatch { gone, .. } => gone,
            _ => BTreeMap::new(),
        };
        Phase::FilesDontMatch { files: still, gone: missing }
    }

    fn rows() -> Vec<Row> {
        vec![
            Row {
                says: "Download over them checks one whose files don't match, keeping what's wanted, once the actor moved them to the Trash; \
                       refused anywhere else: nothing is to download over, or it's partly in the Trash",
                when: |s, e| active(&s.phase) && command(e) == Some(Action::DownloadOver),
                then: |s, _, r| match &s.phase {
                    Phase::FilesDontMatch { files, .. } if !files.is_empty() => becomes(s, r, check_due()),
                    Phase::DeleteFailed { .. } => *r == Err(Refusal::PartlyDeleted),
                    _ => *r == Err(Refusal::NothingToDownloadOver),
                },
            },
            Row {
                says: "files found not its own stop one Ready with them, and join those of one whose files don't match already \
                       (missing no more); elsewhere it's stale",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::DontMatch { .. })),
                then: |s, e, r| {
                    let Some(Observation::DontMatch { files }) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::Ready if !files.is_empty() => {
                            becomes(s, r, Phase::FilesDontMatch { files: files.clone(), gone: BTreeMap::new() })
                        }
                        Phase::FilesDontMatch { files: were, gone } => {
                            let all: BTreeSet<usize> = were.union(files).copied().collect();
                            let gone = gone.iter().filter(|(i, _)| !all.contains(i)).map(|(&i, g)| (i, g.clone())).collect();
                            becomes(s, r, Phase::FilesDontMatch { files: all, gone })
                        }
                        _ => stays(s, r),
                    }
                },
            },
            Row {
                says: "without info, Pause and Resume are remembered for when it arrives, Remove and Delete apply, the rest are refused",
                when: |s, e| !has_info(&s.phase) && command(e).is_some_and(|c| !outside(c)),
                then: |s, e, r| match (&s.phase, command(e).unwrap()) {
                    (Phase::FetchingInfo, Action::Pause) => *r == Ok(State::new(paused(s.wants), Phase::FetchingInfo)),
                    (Phase::FetchingInfo, Action::Resume) => *r == Ok(State::new(Wants::Run, Phase::FetchingInfo)),
                    (_, Action::Remove | Action::Delete) => stays(s, r),
                    (Phase::FetchingInfo, _) => *r == Err(Refusal::NoInfoYet),
                    _ => *r == Err(Refusal::FetchFailed),
                },
            },
            Row {
                says: "without info, only its info arriving (checking or not) or failing to moves it",
                when: |s, e| !has_info(&s.phase) && observed(e).is_some(),
                then: |s, e, r| match (&s.phase, observed(e).unwrap()) {
                    (Phase::FetchingInfo, Observation::InfoArrived { checking: true }) => becomes(s, r, checking()),
                    (Phase::FetchingInfo, Observation::InfoArrived { checking: false }) => becomes(s, r, Phase::Ready),
                    (Phase::FetchingInfo, Observation::FetchFailed(m)) => becomes(s, r, Phase::FetchFailed { detail: m.clone() }),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "Pause stops it where it is",
                when: |s, e| is(Action::Pause)(s, e),
                then: |s, _, r| *r == Ok(State::new(paused(s.wants), s.phase.clone())),
            },
            Row {
                says: "Resume runs it, checking one Missing files, Unchecked or in Error (the way back into librqbit); refused while its destination is unavailable",
                when: |s, e| is(Action::Resume)(s, e) && !partly(&s.phase),
                then: |s, e, r| match &s.phase {
                    Phase::DestinationUnavailable { .. } => unavailable(s, e, r),
                    Phase::FilesDontMatch { .. } | Phase::Unchecked { .. } | Phase::Error { .. } => {
                        *r == Ok(State::new(Wants::Run, check_due()))
                    }
                    _ => *r == Ok(State::new(Wants::Run, s.phase.clone())),
                },
            },
            Row {
                says: "Check checks it, keeping what's wanted; one going on goes on; refused while its destination is unavailable",
                when: |s, e| is(Action::Check)(s, e) && !partly(&s.phase),
                then: |s, e, r| match &s.phase {
                    Phase::DestinationUnavailable { .. } => unavailable(s, e, r),
                    Phase::CheckDue { .. } | Phase::Checking { .. } => stays(s, r),
                    _ => becomes(s, r, check_due()),
                },
            },
            Row {
                says: "Cancel check ends a check under way: Unchecked, the files that were returning still gone (then it says Missing \
                       files); refused anywhere else, a check due too",
                when: |s, e| is(Action::CancelCheck)(s, e),
                then: |s, _, r| match &s.phase {
                    Phase::Checking { returning } => becomes(s, r, Phase::Unchecked { gone: returning.clone() }),
                    _ => *r == Err(Refusal::NotChecking),
                },
            },
            Row {
                says: "Cancel move is refused in every phase: a Move waiting its turn is the steps' (`undo::view`), not a phase",
                when: |_, e| command(e) == Some(Action::CancelMove),
                then: |_, _, r| *r == Err(Refusal::NotWaitingToMove),
            },
            Row {
                says: "Open and Reveal are the client's: they change nothing",
                when: |_, e| command(e).is_some_and(client_side),
                then: |s, _, r| stays(s, r),
            },
            Row {
                says: "priorities and Remove are the actor's to carry out; Delete starts trashing, from wherever it is, \
                       but is refused while its destination is unavailable",
                when: |s, e| {
                    active(&s.phase)
                        && match command(e) {
                            Some(Action::SetPriority | Action::TrashFiles) => !partly(&s.phase),
                            c => matches!(c, Some(Action::Remove | Action::Delete)),
                        }
                },
                then: |s, e, r| match (&s.phase, command(e).unwrap()) {
                    (Phase::DestinationUnavailable { .. }, Action::Delete | Action::TrashFiles) => unavailable(s, e, r),
                    (Phase::DeleteFailed { away: Some(reason), .. }, Action::Delete) => {
                        *r == Err(Refusal::DestinationUnavailable { action: Action::Delete, reason: reason.clone() })
                    }
                    (_, Action::Delete) => becomes(s, r, Phase::Deleting { was: Box::new(s.phase.clone()) }),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "partly deleted, Resume, Check and priorities are refused: each would make the trashed files again",
                when: |s, e| {
                    partly(&s.phase)
                        && matches!(command(e), Some(Action::Resume | Action::Check | Action::SetPriority | Action::TrashFiles))
                },
                then: |_, _, r| *r == Err(Refusal::PartlyDeleted),
            },
            Row {
                says: "partly deleted, its drive going or coming back only says so: what the Trash has stays there",
                when: |s, e| partly(&s.phase) && matches!(observed(e), Some(Observation::Files(_) | Observation::DestinationGone { .. })),
                then: |s, e, r| {
                    let Phase::DeleteFailed { kept, unchecked, .. } = &s.phase else { unreachable!() };
                    let away = match observed(e) {
                        Some(Observation::DestinationGone { reason }) => Some(reason.clone()),
                        _ => None,
                    };
                    becomes(s, r, Phase::DeleteFailed { kept: kept.clone(), away, unchecked: *unchecked })
                },
            },
            Row {
                says: "while it's being deleted every command is refused, and once deleted it's not in the list",
                when: |s, e| deleting(&s.phase) && command(e).is_some_and(|c| !outside(c)),
                then: |s, _, r| match &s.phase {
                    Phase::Deleted => *r == Err(Refusal::NotInList),
                    _ => *r == Err(Refusal::Deleting),
                },
            },
            Row {
                says: "while it's being deleted, or once deleted, nothing librqbit or the disk says changes it",
                when: |s, e| deleting(&s.phase) && observed(e).is_some_and(|o| !matches!(o, Observation::Trashed { .. })),
                then: |s, _, r| stays(s, r),
            },
            Row {
                says: "the trash's outcome: everything went, it's deleted; nothing went, it's as it was; some went, it waits stopped \
                       with what's left. Outside a Delete it's stale",
                when: |s, e| has_info(&s.phase) && !moving(&s.phase) && matches!(observed(e), Some(Observation::Trashed { .. })),
                then: |s, e, r| {
                    let Some(Observation::Trashed { kept, moved }) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::Deleting { was } if kept.is_empty() => becomes(s, r, Phase::Deleted),
                        Phase::Deleting { was } if !moved => becomes(s, r, (**was).clone()),
                        Phase::Deleting { was } => {
                            becomes(s, r, Phase::DeleteFailed { kept: kept.clone(), away: None, unchecked: was.unchecked() })
                        }
                        _ => stays(s, r),
                    }
                },
            },
            Row {
                says: "its info arriving or failing again changes nothing",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::InfoArrived { .. } | Observation::FetchFailed(_))),
                then: |s, _, r| stays(s, r),
            },
            Row {
                says: "librqbit checking by itself checks one Ready or in Error, or one whose check is due, and nothing else",
                when: |s, e| active(&s.phase) && observed(e) == Some(&Observation::Checking),
                then: |s, _, r| match &s.phase {
                    Phase::Ready | Phase::Error { .. } => becomes(s, r, checking()),
                    Phase::CheckDue { returning } => becomes(s, r, Phase::Checking { returning: returning.clone() }),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "added again, a check due is librqbit's, with the same files returning; nothing else is added again",
                when: |s, e| active(&s.phase) && observed(e) == Some(&Observation::AddedAgain),
                then: |s, _, r| match &s.phase {
                    Phase::CheckDue { returning } => becomes(s, r, Phase::Checking { returning: returning.clone() }),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "librqbit idle ends a check: a file put back is back if librqbit holds at least what it had before it went, \
                       and missing again, not judged yet, if not; none missing, it's Ready. It clears an Error",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::Idle { .. })),
                then: |s, e, r| {
                    let Some(Observation::Idle { have }) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::Checking { returning } => {
                            let none = BTreeMap::new();
                            let again = match r.as_ref().map(|n| &n.phase) {
                                Ok(Phase::Ready) => &none,
                                Ok(Phase::FilesDontMatch { files, gone }) if files.is_empty() => gone,
                                _ => return false,
                            };
                            let holds_all = |i: &usize, g: &Gone| have.get(*i).is_some_and(|&h| h >= g.progress_bytes);
                            r.as_ref().is_ok_and(|n| n.wants == s.wants)
                                && again.keys().all(|i| returning.contains_key(i))
                                && returning.iter().all(|(i, g)| match again.get(i) {
                                    None => holds_all(i, g),
                                    Some(missing) => !holds_all(i, g) && *missing == Gone { seen: Seen::NotYet, ..g.clone() },
                                })
                        }
                        Phase::Error { .. } => becomes(s, r, Phase::Ready),
                        _ => stays(s, r),
                    }
                },
            },
            Row {
                says: "librqbit failing is an Error, unless what's wrong is known already: its files or destination",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::Failed(_))),
                then: |s, e, r| {
                    let Some(Observation::Failed(failure)) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::FilesDontMatch { .. }
                        | Phase::Unchecked { .. }
                        | Phase::DestinationUnavailable { .. }
                        | Phase::DeleteFailed { .. } => stays(s, r),
                        _ => becomes(s, r, Phase::Error { failure: failure.clone() }),
                    }
                },
            },
            Row {
                says: "a seeding limit reached stops one Ready and wanted running, saying which; anything else stays as it is, \
                       one partly deleted too (one being deleted is the deleting row's)",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::LimitReached(_))),
                then: |s, e, r| match (observed(e), &s.phase, s.wants) {
                    (Some(Observation::LimitReached(reached)), Phase::Ready, Wants::Run) => {
                        *r == Ok(State::new(Wants::Seeded { reached: *reached }, Phase::Ready))
                    }
                    _ => stays(s, r),
                },
            },
            Row {
                says: "a size check: files gone make it Missing files, set Off or not judged yet are dropped or judged, all back is checked; \
                       a check catches them itself, and Unchecked stays so; the destination back judges the files known missing \
                       as it went as Missing files does (#464), else it's checked, unless a file it had or noted isn't there, \
                       or one there is of a size it can't have: Missing files (#385); files that don't match still don't while they're there (#374)",
                when: |s, e| active(&s.phase) && !partly(&s.phase) && matches!(observed(e), Some(Observation::Files(_))),
                then: |s, e, r| {
                    let Some(Observation::Files(disk)) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::CheckDue { .. } | Phase::Checking { .. } | Phase::Unchecked { .. } => stays(s, r),
                        Phase::DestinationUnavailable { files, gone, .. } if !gone.is_empty() => {
                            becomes(s, r, judged_now(s.wants, files, gone, disk))
                        }
                        Phase::DestinationUnavailable { .. } => match judged_now(s.wants, &BTreeSet::new(), &BTreeMap::new(), disk) {
                            Phase::Ready => becomes(s, r, check_due()),
                            phase => becomes(s, r, phase),
                        },
                        Phase::FilesDontMatch { files, gone } => becomes(s, r, judged_now(s.wants, files, gone, disk)),
                        // A file found missing now is what's there now: it isn't back.
                        _ => match judged_now(s.wants, &BTreeSet::new(), &BTreeMap::new(), disk) {
                            Phase::Ready => stays(s, r),
                            phase => matches!(phase, Phase::FilesDontMatch { .. }) && becomes(s, r, phase),
                        },
                    }
                },
            },
            Row {
                says: "its destination gone makes it Destination unavailable, with why, whatever it was doing, keeping the files \
                       known missing or returning (#464), and those not its own (#374)",
                when: |s, e| active(&s.phase) && !partly(&s.phase) && matches!(observed(e), Some(Observation::DestinationGone { .. })),
                then: |s, e, r| {
                    let Some(Observation::DestinationGone { reason }) = observed(e) else { unreachable!() };
                    let (files, gone) = match &s.phase {
                        Phase::FilesDontMatch { files, gone } | Phase::DestinationUnavailable { files, gone, .. } => {
                            (files.clone(), gone.clone())
                        }
                        Phase::Unchecked { gone } => (BTreeSet::new(), gone.clone()),
                        Phase::CheckDue { returning } | Phase::Checking { returning } => (BTreeSet::new(), returning.clone()),
                        _ => (BTreeSet::new(), BTreeMap::new()),
                    };
                    becomes(s, r, Phase::DestinationUnavailable { reason: reason.clone(), files, gone })
                },
            },
            // Moving (#24).
            Row {
                says: "a Move, or a Rename (#331), goes from wherever its files are known to be (the actor carries it out); refused \
                       while its destination is unavailable or it's partly in the Trash",
                when: |s, e| active(&s.phase) && matches!(command(e), Some(Action::Move | Action::Rename)),
                then: |s, e, r| match &s.phase {
                    Phase::DestinationUnavailable { .. } => unavailable(s, e, r),
                    Phase::DeleteFailed { .. } => *r == Err(Refusal::PartlyDeleted),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "the actor starting a move takes it moving from where it is, where a Move goes; elsewhere it's stale",
                when: |s, e| has_info(&s.phase) && !deleting(&s.phase) && matches!(observed(e), Some(Observation::MoveStarted { .. })),
                then: |s, e, r| {
                    let Some(Observation::MoveStarted { to }) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::DestinationUnavailable { .. } | Phase::DeleteFailed { .. } | Phase::Moving { .. } => stays(s, r),
                        was => becomes(s, r, Phase::Moving { to: to.clone(), stage: moving::Stage::TakingOut, was: Box::new(was.clone()) }),
                    }
                },
            },
            Row {
                says: "news of a move that's over is stale",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::Move(_))),
                then: |s, _, r| stays(s, r),
            },
            Row {
                says: "moving, Pause and Resume set what's wanted for when it's back, Check, another Move and a Rename are refused, there's no \
                       check to cancel, and a priority or a Move to Trash waits its turn",
                when: |s, e| moving(&s.phase) && command(e).is_some_and(|c| !outside(c) && !matches!(c, Action::Remove | Action::Delete)),
                then: |s, e, r| match command(e).unwrap() {
                    Action::Pause => *r == Ok(State::new(paused(s.wants), s.phase.clone())),
                    Action::Resume => *r == Ok(State::new(Wants::Run, s.phase.clone())),
                    Action::Check | Action::Move | Action::Rename | Action::DownloadOver => *r == Err(Refusal::Moving),
                    Action::CancelCheck => *r == Err(Refusal::NotChecking),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "moving, a Remove or a Delete cancels a move whose files aren't in place yet: what moved goes back; once they \
                       are, or it's going back already, it waits for the move to end",
                when: |s, e| moving(&s.phase) && matches!(command(e), Some(Action::Remove | Action::Delete)),
                then: |s, _, r| match &s.phase {
                    Phase::Moving { to, was, .. } if unplaced(&s.phase) => becomes(
                        s,
                        r,
                        Phase::Moving { to: to.clone(), stage: moving::Stage::Restoring { why: NotMoved::Cancelled }, was: was.clone() },
                    ),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "moving, its move's news goes by the move's own stages; once it's over the torrent is as it was, but a check \
                       under way is due again, and one that took files already there is checked, unless it's still missing \
                       others: then it's missing just those (#406); one that left the person's files where they were is \
                       missing them at the new place, with those it was missing and didn't take (#374)",
                when: |s, e| moving(&s.phase) && matches!(observed(e), Some(Observation::Move(_))),
                then: |s, e, r| {
                    let (Phase::Moving { to, stage, was }, Some(Observation::Move(event))) = (&s.phase, observed(e)) else {
                        unreachable!()
                    };
                    match moving::decide(stage, event) {
                        Some(stage) => becomes(s, r, Phase::Moving { to: to.clone(), stage, was: was.clone() }),
                        None => {
                            let (adopted, left) = match stage {
                                moving::Stage::RemovingOld { adopted, left } => (adopted.clone(), left.clone()),
                                _ => (BTreeSet::new(), BTreeMap::new()),
                            };
                            let others = |gone: &BTreeMap<usize, Gone>| {
                                let mut gone = gone.clone();
                                gone.retain(|i, _| !adopted.contains(i));
                                gone
                            };
                            if !left.is_empty() {
                                let r = match r {
                                    Ok(State { phase: Phase::FilesDontMatch { files, gone }, wants })
                                        if files.is_empty() && *wants == s.wants =>
                                    {
                                        gone
                                    }
                                    _ => return false,
                                };
                                let known = match &**was {
                                    Phase::CheckDue { returning: gone }
                                    | Phase::Checking { returning: gone }
                                    | Phase::FilesDontMatch { gone, .. }
                                    | Phase::Unchecked { gone }
                                    | Phase::DestinationUnavailable { gone, .. } => others(gone),
                                    _ => BTreeMap::new(),
                                };
                                // Each it left is missing, as it is at the new place, as are those it was missing and
                                // didn't take; nothing else.
                                return left.iter().all(|(i, g)| r.get(i) == Some(g))
                                    && known.iter().filter(|(i, _)| !left.contains_key(i)).all(|(i, g)| r.get(i) == Some(g))
                                    && r.keys().all(|i| left.contains_key(i) || known.contains_key(i));
                            }
                            let back = match &**was {
                                Phase::Checking { returning } | Phase::CheckDue { returning } => {
                                    Phase::CheckDue { returning: returning.clone() }
                                }
                                was if adopted.is_empty() => was.clone(),
                                Phase::FilesDontMatch { files, gone } if !files.is_empty() => {
                                    Phase::FilesDontMatch { files: files.clone(), gone: others(gone) }
                                }
                                Phase::FilesDontMatch { gone, .. } if !others(gone).is_empty() => Phase::missing(others(gone)),
                                Phase::Unchecked { gone } if !others(gone).is_empty() => Phase::Unchecked { gone: others(gone) },
                                _ => check_due(),
                            };
                            becomes(s, r, back)
                        }
                    }
                },
            },
            Row {
                says: "moving, where its files come from going restores a move whose files aren't in place yet, and nothing else",
                when: |s, e| moving(&s.phase) && matches!(observed(e), Some(Observation::DestinationGone { .. })),
                then: |s, e, r| match (&s.phase, observed(e)) {
                    (Phase::Moving { to, was, .. }, Some(Observation::DestinationGone { reason })) if unplaced(&s.phase) => becomes(
                        s,
                        r,
                        Phase::Moving {
                            to: to.clone(),
                            stage: moving::Stage::Restoring { why: NotMoved::Unavailable { reason: reason.clone() } },
                            was: was.clone(),
                        },
                    ),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "moving, nothing librqbit or the disk says changes it: no file it misses or gets back is missing files",
                when: |s, e| {
                    moving(&s.phase)
                        && observed(e).is_some_and(|o| {
                            !matches!(o, Observation::Move(_) | Observation::DestinationGone { .. } | Observation::MoveStarted { .. })
                        })
                },
                then: |s, _, r| stays(s, r),
            },
        ]
    }

    /// Properties of every state and event, whatever its row.
    fn always() -> Vec<Row> {
        let all = |_: &State, _: &Event| true;
        vec![
            Row {
                says: "Pause and Resume set what's wanted, and a seeding limit reached while seeding, and nothing else does",
                when: all,
                then: |s, e, r| {
                    let wants = match command(e) {
                        Some(Action::Pause) => paused(s.wants),
                        Some(Action::Resume) => Wants::Run,
                        _ if s.phase == Phase::Ready && s.wants == Wants::Run => match observed(e) {
                            Some(Observation::LimitReached(reached)) => Wants::Seeded { reached: *reached },
                            _ => s.wants,
                        },
                        _ => s.wants,
                    };
                    r.as_ref().ok().is_none_or(|n| n.wants == wants)
                },
            },
            Row { says: "what the actor sees is never refused", when: all, then: |_, e, r| command(e).is_some() || r.is_ok() },
            Row {
                says: "a command given twice does nothing the second time; Delete's second is refused, as it's deleting, Cancel \
                       check's, as it's not checking any more, and Download over them's, as nothing is left to download over",
                when: all,
                then: |s, e, r| {
                    command(e).is_none()
                        || r.as_ref().ok().is_none_or(|n| match &n.phase {
                            Phase::Deleting { .. } if n != s => decide(n, e) == Err(Refusal::Deleting),
                            _ if command(e) == Some(Action::CancelCheck) => decide(n, e) == Err(Refusal::NotChecking),
                            _ if command(e) == Some(Action::DownloadOver) => decide(n, e) == Err(Refusal::NothingToDownloadOver),
                            _ => decide(n, e).as_ref() == Ok(n),
                        })
                },
            },
            Row {
                says: "nothing takes a torrent that's Unchecked to Ready: it takes a check",
                when: all,
                then: |s, _, r| !unchecked(&s.phase) || r.as_ref().ok().is_none_or(|n| n.phase != Phase::Ready),
            },
            Row {
                says: "only Check, Resume, its destination going, or Delete leave Unchecked; and Delete's way back is as it was",
                when: all,
                then: |s, e, r| {
                    let Ok(n) = r else { return true };
                    if !unchecked(&s.phase) {
                        return true;
                    }
                    // Moving, it's as unchecked as it was until it's back.
                    let left = !unchecked(&n.phase) && !matches!(&n.phase, Phase::Moving { was, .. } if unchecked(was));
                    let leaves = matches!(
                        (command(e), observed(e)),
                        (Some(Action::Check | Action::Resume | Action::Delete), _) | (_, Some(Observation::DestinationGone { .. }))
                    );
                    left == leaves
                        && (!matches!(n.phase, Phase::Deleting { .. }) || n.phase == Phase::Deleting { was: Box::new(s.phase.clone()) })
                },
            },
            Row {
                says: "Cancel check is only ever answered by a check under way, which it leaves Unchecked or Missing files",
                when: all,
                then: |s, e, r| command(e) != Some(Action::CancelCheck) || r.is_ok() == matches!(s.phase, Phase::Checking { .. }),
            },
            Row {
                says: "only its move's end takes a torrent out of Moving, and then to where it was, missing no more than it did \
                       but for the files it left where they were, or a check",
                when: all,
                then: |s, e, r| {
                    let Ok(n) = r else { return true };
                    match (&s.phase, &n.phase) {
                        (Phase::Moving { .. }, Phase::Moving { .. }) => true,
                        (
                            Phase::Moving { stage: moving::Stage::RemovingOld { left, .. }, was, .. },
                            Phase::FilesDontMatch { files, gone },
                        ) if !left.is_empty() => {
                            let known = |i: &usize| match &**was {
                                Phase::CheckDue { returning: gone }
                                | Phase::Checking { returning: gone }
                                | Phase::FilesDontMatch { gone, .. }
                                | Phase::Unchecked { gone }
                                | Phase::DestinationUnavailable { gone, .. } => gone.contains_key(i),
                                _ => false,
                            };
                            observed(e) == Some(&Observation::Move(moving::Event::Ended))
                                && files.is_empty()
                                && gone.keys().all(|i| left.contains_key(i) || known(i))
                        }
                        (Phase::Moving { was, .. }, back) => {
                            observed(e) == Some(&Observation::Move(moving::Event::Ended))
                                && (*back == **was
                                    || matches!(back, Phase::CheckDue { .. })
                                    || match (&**was, back) {
                                        (Phase::FilesDontMatch { gone: was, .. }, Phase::FilesDontMatch { gone, .. })
                                        | (Phase::Unchecked { gone: was }, Phase::Unchecked { gone }) => {
                                            gone.iter().all(|(i, g)| was.get(i) == Some(g))
                                        }
                                        _ => false,
                                    })
                        }
                        (_, Phase::Moving { was, .. }) => matches!(observed(e), Some(Observation::MoveStarted { .. })) && **was == s.phase,
                        (_, _) => true,
                    }
                },
            },
            Row {
                says: "a torrent never goes back to fetching info, and only its info arriving gives it info",
                when: all,
                then: |s, e, r| {
                    r.as_ref().ok().is_none_or(|n| match (has_info(&s.phase), has_info(&n.phase)) {
                        (true, has) => has,
                        (false, true) => matches!(observed(e), Some(Observation::InfoArrived { .. })),
                        (false, false) => true,
                    })
                },
            },
        ]
    }

    #[test]
    fn every_state_and_event_is_decided_as_its_row_says() {
        decide_table::<Torrent>(&rows(), &always());
    }

    #[test]
    fn every_state_reached_from_an_add_is_decided_as_its_row_says() {
        let added = Wants::every().into_iter().map(|wants| State::new(wants, Phase::FetchingInfo)).collect();
        sequences::<Torrent>(added, 30, &rows(), &always());
    }

    // Size checks over generated files: three files, each missing or not, judged as what was there,
    // another file, or not yet, and found as no file, the one judged, another or one too short.

    fn seen() -> impl Strategy<Value = Seen> {
        prop_oneof![
            Just(Seen::NotYet),
            Just(Seen::Was(None)),
            Just(Seen::Was(Some(stamp(WAS, 10)))),
            Just(Seen::Was(Some(stamp(OTHER, 10))))
        ]
    }

    fn at() -> impl Strategy<Value = Option<Stamp>> {
        prop_oneof![Just(None), Just(Some(stamp(WAS, 10))), Just(Some(stamp(OTHER, 10))), Just(Some(stamp(OTHER, 2)))]
    }

    fn missing_state() -> impl Strategy<Value = State> {
        let gone = proptest::collection::btree_map(0..3usize, seen().prop_map(gone_as), 0..=3);
        let phase = prop_oneof![
            Just(Phase::Ready),
            Just(Phase::Unchecked { gone: BTreeMap::new() }),
            Just(Phase::Error { failure: Broke::Librqbit { detail: "x".into() } }),
            Just(check_due()),
            Just(checking()),
            Just(Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone: BTreeMap::new() }),
            gone.prop_filter_map("missing some", |gone| (!gone.is_empty()).then_some(Phase::missing(gone))),
        ];
        (phase, proptest::sample::select(Wants::every())).prop_map(|(phase, wants)| State::new(wants, phase))
    }

    fn files_seen() -> impl Strategy<Value = Event> {
        proptest::collection::btree_map(0..3usize, at(), 0..=3).prop_map(|files| Event::Observed(Observation::Files(disk(files))))
    }

    proptest! {
        #[test]
        fn a_size_check_is_decided_as_its_row_says(s in missing_state(), e in files_seen()) {
            let _ = check(decide, &rows(), &always(), &s, &e);
        }
    }

    // The rest of the machine.

    #[test]
    fn a_status_follows_from_the_torrent_alone() {
        for s in State::every() {
            for complete in [false, true] {
                let failed = matches!(s.phase, Phase::FetchFailed { .. } | Phase::Error { .. } | Phase::DeleteFailed { away: None, .. });
                assert_eq!(failed, matches!(s.status(complete), Some(Status::Error { .. })), "{s:?}");
            }
        }
    }

    /// Every state × action: what it answers, in exactly one row with its property.
    #[test]
    fn every_action_is_answered_as_its_row_says() {
        type AnswerRow = machine::Row<State, Action, Answer>;
        let rows: [AnswerRow; 4] = [
            AnswerRow {
                says: "Open and Reveal do something while the files are on disk to see (files that don't match too), nothing while they're missing, and are refused as a command would be otherwise (while they go to the Trash, too)",
                when: |_, a| matches!(a, Action::Open | Action::Reveal),
                then: |s, a, r| match &s.phase {
                    Phase::CheckDue { .. }
                    | Phase::Checking { .. }
                    | Phase::Ready
                    | Phase::Error { .. }
                    | Phase::DeleteFailed { away: None, .. } => *r == Answer::Does,
                    Phase::Unchecked { gone } if gone.is_empty() => *r == Answer::Does,
                    Phase::FilesDontMatch { files, .. } if !files.is_empty() => *r == Answer::Does,
                    Phase::FilesDontMatch { .. } | Phase::Unchecked { .. } => *r == Answer::DoesNothing { why: Why::FilesMissing },
                    Phase::DestinationUnavailable { reason, .. } | Phase::DeleteFailed { away: Some(reason), .. } => {
                        *r == Answer::Refused { why: Refusal::DestinationUnavailable { action: *a, reason: reason.clone() } }
                    }
                    Phase::FetchingInfo => *r == Answer::Refused { why: Refusal::NoInfoYet },
                    Phase::FetchFailed { .. } => *r == Answer::Refused { why: Refusal::FetchFailed },
                    Phase::Deleting { .. } => *r == Answer::Refused { why: Refusal::Deleting },
                    Phase::Deleted => *r == Answer::Refused { why: Refusal::NotInList },
                    Phase::Moving { .. } => *r == Answer::Refused { why: Refusal::Moving },
                },
            },
            AnswerRow {
                says: "Delete on a torrent without files does nothing more than Remove",
                when: |s, a| *a == Action::Delete && matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. }),
                then: |_, _, r| *r == Answer::DoesNothing { why: Why::NoFilesYet },
            },
            AnswerRow {
                says: "a command refused is answered with the refusal the command gets",
                when: |s, a| {
                    !matches!(a, Action::Open | Action::Reveal)
                        && !(*a == Action::Delete && matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. }))
                        && decide(s, &Event::Command(*a)).is_err()
                },
                then: |s, a, r| *r == Answer::Refused { why: decide(s, &Event::Command(*a)).unwrap_err() },
            },
            AnswerRow {
                says: "a command answered Ok does something if it changes the torrent or the actor carries it out, else nothing, saying it's already so",
                when: |s, a| {
                    !matches!(a, Action::Open | Action::Reveal)
                        && !(*a == Action::Delete && matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. }))
                        && decide(s, &Event::Command(*a)).is_ok()
                },
                then: |s, a, r| {
                    let n = decide(s, &Event::Command(*a)).unwrap();
                    match (
                        n != *s
                            || matches!(
                                a,
                                Action::SetPriority | Action::TrashFiles | Action::Remove | Action::Delete | Action::Move | Action::Rename
                            ),
                        a,
                    ) {
                        (true, _) => *r == Answer::Does,
                        (false, Action::Pause) => *r == Answer::DoesNothing { why: Why::AlreadyStopped } && !s.wants.runs(),
                        (false, Action::Resume) => *r == Answer::DoesNothing { why: Why::AlreadyRunning } && s.wants == Wants::Run,
                        (false, Action::Check) => {
                            *r == Answer::DoesNothing { why: Why::AlreadyChecking }
                                && matches!(s.phase, Phase::CheckDue { .. } | Phase::Checking { .. })
                        }
                        (false, _) => false,
                    }
                },
            },
        ];
        // `Action` is `proto`'s, so not `Every` here: `table`, by hand over its samples.
        for s in State::every() {
            for a in super::samples::actions() {
                check(|s, a| answer(s, *a), &rows, &[], &s, &a);
                assert_eq!(s.actions().get(a), &answer(&s, a), "{a:?} on {s:?}");
            }
        }
    }

    /// Every state × what librqbit is doing, in exactly one row.
    #[test]
    fn librqbit_is_made_to_match_as_its_row_says() {
        type NextRow = machine::Row<State, Lib, Option<Do>>;
        let rows: [NextRow; 9] = [
            NextRow {
                says: "a check due is added again, unless librqbit is checking it already",
                when: |s, _| matches!(s.phase, Phase::CheckDue { .. }),
                then: |_, lib, todo| *todo == (*lib != Lib::Checking).then_some(Do::AddAgain),
            },
            NextRow {
                says: "nothing interrupts a check, nor starts one again once it ended",
                when: |s, _| matches!(s.phase, Phase::Checking { .. }),
                then: |_, _, todo| todo.is_none(),
            },
            NextRow {
                says: "a ready one is started if wanted running and stopped, and stopped if wanted stopped (or stopped at a limit) and running",
                when: |s, _| s.phase == Phase::Ready,
                then: |s, lib, todo| {
                    *todo
                        == match (s.wants, lib) {
                            (wants, Lib::Stopped) if wants.runs() => Some(Do::Start),
                            (wants, Lib::Running) if !wants.runs() => Some(Do::Stop),
                            _ => None,
                        }
                },
            },
            NextRow {
                says: "one whose files are gone, or partly in the Trash, is stopped if it runs, whatever is wanted; \
                       the check librqbit does by itself (restoring it) is never stopped: only a check cancelled is",
                when: |s, _| matches!(s.phase, Phase::FilesDontMatch { .. } | Phase::DeleteFailed { .. }),
                then: |_, lib, todo| *todo == (*lib == Lib::Running).then_some(Do::Stop),
            },
            NextRow {
                says: "one whose destination is away is stopped, running or checking, whatever is wanted: nothing is read or \
                       written there (the engine takes it out), and it's checked again once it's back (#316)",
                when: |s, _| matches!(s.phase, Phase::DestinationUnavailable { .. }),
                then: |_, lib, todo| *todo == matches!(lib, Lib::Running | Lib::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "one not checked is stopped, whatever is wanted: that's what ends a check under way; one halted already isn't",
                when: |s, _| unchecked(&s.phase),
                then: |_, lib, todo| *todo == matches!(lib, Lib::Running | Lib::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "one being deleted is stopped, running or checking: its files are on their way to the Trash",
                when: |s, _| matches!(s.phase, Phase::Deleting { .. }),
                then: |_, lib, todo| *todo == matches!(lib, Lib::Running | Lib::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "one moving is stopped, running or checking: librqbit lets go of its files",
                when: |s, _| matches!(s.phase, Phase::Moving { .. }),
                then: |_, lib, todo| *todo == matches!(lib, Lib::Running | Lib::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "without info, in error until Resume or Check, or deleted, nothing is done",
                when: |s, _| matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. } | Phase::Error { .. } | Phase::Deleted),
                then: |_, _, todo| todo.is_none(),
            },
        ];
        table(|s, lib| next(s, *lib), &rows, &[]);
    }
}

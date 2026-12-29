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
//! [`disk`] is what a size check finds, as plain data; [`counting`], what progress counts of it; the undo stack, the `undo` crate, which the engine
//! and the fake run too, and the settings, the `settings_changes` crate. Every machine is built on [`machine::Machine`].
//!
//! [ADR 0006]: ../../docs/adr/0006-torrent-lifecycle-as-an-actor.md
//! [#95]: https://github.com/HugeLetters/phantom/issues/95

#![deny(clippy::wildcard_enum_match_arm)]

pub mod counting;
pub mod disk;
pub mod gate;
pub mod moving;
#[cfg(any(test, feature = "harness"))]
pub mod samples;
pub mod seeding;
pub mod streaming;

use std::collections::{BTreeMap, BTreeSet};

use proto::{AbsolutePath, Action, Actions, Answer, Kept, NotMoved, Reached, Status, TorrentFailure, Unavailable, Why};
use serde::{Deserialize, Serialize};

use disk::{Disk, Found, Gone};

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
    pub(crate) fn runs(self) -> bool {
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
    /// has). What its check finds at each path is the gate's to judge ([`gate::judged`]). `was`: the
    /// phase a Cancel check puts back ([`check_from`]).
    CheckDue { was: Box<Phase> },
    /// librqbit is checking its files, from `was`, as [`Phase::CheckDue`].
    Checking { was: Box<Phase> },
    /// In librqbit, running or stopped as wanted.
    Ready,
    /// A check Phantom started was cancelled (#88, rule 5): stopped in librqbit, with nothing known of what's on disk
    /// until it's checked again, by Check or Resume (or once its destination is back). Never
    /// Ready on its own.
    Unchecked,
    /// Files it's getting (by index) aren't its own as they must be (#374): `files`, at their paths,
    /// aren't the torrent's (a check found too little of them in each, or nothing writes into them),
    /// and `gone` are gone from disk. Stopped in librqbit, which still holds the old files open. Its
    /// Status is Files don't match while there are `files`, else Missing files. `resume_checks`: the last
    /// size check found one of either [changed since read, at full size](Found::changed_to_full_size),
    /// so a Resume checks instead of asking.
    FilesDontMatch { files: BTreeSet<usize>, gone: BTreeMap<usize, Gone>, resume_checks: bool },
    /// Its destination can't be reached; stopped in librqbit. `gone`: the files known missing as it
    /// went, which it learns nothing of while it's away: once it's back they're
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
    /// The phase it was in before its Delete or Move began, while one is under way; else itself.
    pub fn was(&self) -> &Phase {
        match self {
            Phase::Deleting { was } | Phase::Moving { was, .. } => was,
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleted => self,
        }
    }

    /// Its files gone from disk and those there that aren't its own: of one in
    /// [`Phase::FilesDontMatch`], or Deleting or Moving from it.
    fn wrong_files(&self) -> Option<(&BTreeSet<usize>, &BTreeMap<usize, Gone>)> {
        match self {
            Phase::FilesDontMatch { files, gone, .. } => Some((files, gone)),
            // As it was, until the trash says how it went, or the move ends.
            Phase::Deleting { was } | Phase::Moving { was, .. } => was.wrong_files(),
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleted => None,
        }
    }

    /// The files missing, by index: those of a torrent that's Missing files, a Delete or a Move of
    /// it under way or not.
    pub fn missing_files(&self) -> BTreeSet<usize> {
        self.wrong_files().map(|(_, gone)| gone.keys().copied().collect()).unwrap_or_default()
    }

    /// The files at their paths that aren't the torrent's own (#374), by index, a Delete or a Move
    /// of it under way or not.
    pub fn mismatched(&self) -> BTreeSet<usize> {
        self.wrong_files().map(|(files, _)| files.clone()).unwrap_or_default()
    }

    /// Missing files `gone`, every file there its own.
    pub fn missing(gone: BTreeMap<usize, Gone>) -> Phase {
        Phase::FilesDontMatch { files: BTreeSet::new(), gone, resume_checks: false }
    }

    /// Whether its check was cancelled and nothing has checked it since, a Delete under way or
    /// partly done or not: nothing is known of its progress, and its priorities are held.
    pub fn unchecked(&self) -> bool {
        match self {
            Phase::Unchecked => true,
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
    /// The undo of a Delete that failed partway put back what it moved. `kept`: what a Delete that
    /// failed before that one left, its files in the Trash still (none: it's whole again).
    PutBack {
        kept: Vec<Kept>,
    },
    /// Seeding, it reached a seeding limit ([`seeding::reached`]).
    LimitReached(Reached),
    /// The actor started moving its files to `to`, a Move having been decided, or goes on with one that
    /// waited for a drive, at `stage`.
    MoveStarted {
        to: AbsolutePath,
        stage: moving::Stage,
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
pub enum Librqbit {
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

    /// The torrent as it was before its Delete or Move began ([`Phase::was`]), what's wanted as now.
    pub fn as_it_was(&self) -> State {
        State::new(self.wants, self.phase.was().clone())
    }

    /// The seeding limit it stopped at, while it's whole: what Done says, and Moving keeps, so a
    /// Rename or a Move of it doesn't take the limit off its Info for the moment it runs.
    fn reached(&self, complete: bool) -> Option<proto::Reached> {
        match self.wants {
            Wants::Seeded { reached } if complete => Some(reached),
            Wants::Run | Wants::Stop | Wants::Seeded { .. } => None,
        }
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
            (Phase::Unchecked, _) => Status::Unchecked,
            (Phase::FilesDontMatch { files, .. }, _) if !files.is_empty() => Status::FilesDontMatch,
            (Phase::FilesDontMatch { .. }, _) => Status::MissingFiles,
            (Phase::DestinationUnavailable { reason, .. }, _) => Status::away(reason.clone()),
            (Phase::FetchFailed { detail }, _) => Status::Error { failure: TorrentFailure::FetchFailed { detail: detail.clone() } },
            (Phase::Error { failure }, _) => Status::Error { failure: failure.clone().into() },
            (Phase::DeleteFailed { away: Some(reason), .. }, _) => Status::away(reason.clone()),
            (Phase::DeleteFailed { kept, away: None, .. }, _) => {
                Status::Error { failure: TorrentFailure::NotTrashed { kept: kept.clone() } }
            }
            (Phase::Moving { stage: moving::Stage::Copying { done, total }, .. }, _) => {
                Status::Moving { done: *done, total: *total, reached: self.reached(complete) }
            }
            (Phase::Moving { .. }, _) => Status::Moving { done: 0, total: 0, reached: self.reached(complete) },
            (Phase::Deleting { .. } | Phase::Deleted, _) => return None,
        })
    }

    /// Why it shows no progress number, while it's halted (ADR 0015, rule 3): its Status's, or
    /// Unchecked while nothing is known of what it has (a Move or Delete from Unchecked under way, or
    /// partly deleted while Unchecked). None while it runs, checks or moves.
    pub fn halted(&self) -> Option<proto::Halted> {
        if self.phase.unchecked() {
            return Some(proto::Halted::Unchecked);
        }
        self.status(false).as_ref().and_then(Status::halted)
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
/// itself, as far as what it finds on disk allows (Reveal shows where the files will go, too, and
/// at Missing files what's left of them, else that).
pub fn answer(s: &State, action: Action) -> Answer {
    use Action as A;
    use Phase as P;
    let refused = |why| Answer::Refused { why };
    let nothing = |why| Answer::DoesNothing { why };
    match (&s.phase, action) {
        (
            P::CheckDue { .. } | P::Checking { .. } | P::Ready | P::Unchecked | P::Error { .. } | P::DeleteFailed { away: None, .. },
            A::Open | A::Reveal,
        ) => Answer::Does,
        // Its files are there, only not its own.
        (P::FilesDontMatch { files, .. }, A::Open | A::Reveal) if !files.is_empty() => Answer::Does,
        // Missing files: Reveal shows what of it is still there, else its destination (#611).
        (P::FilesDontMatch { .. }, A::Reveal) => Answer::Does,
        (P::FilesDontMatch { .. }, A::Open) => nothing(Why::FilesMissing),
        // Resume there is refused until it's asked (rule 4); a client offers it, and asks.
        (P::FilesDontMatch { files, .. }, A::Resume) if !files.is_empty() => Answer::Does,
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
            | A::PlaceFiles
            | A::CancelMove
            | A::Replace,
        ) => match decide(s, &Event::Command(action)) {
            Err(why) => refused(why),
            Ok(n)
                if n != *s
                    || matches!(action, A::SetPriority | A::TrashFiles | A::Remove | A::Delete | A::Move | A::Rename | A::PlaceFiles) =>
            {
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
                | A::PlaceFiles
                | A::CancelMove
                | A::Replace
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
        | Phase::Unchecked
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
        // Replace (#374): the actor moves the files that aren't its own to the Trash
        // first; then it's checked and downloads them from nothing. It's the answer to Resume's
        // question, so it runs the torrent. Only where files don't match.
        (P::FilesDontMatch { files, .. }, Command(C::Replace)) if !files.is_empty() => to(Wants::Run, check_due()),
        (P::FetchingInfo, Command(C::Replace)) => Err(Refusal::NoInfoYet),
        (P::FetchFailed { .. }, Command(C::Replace)) => Err(Refusal::FetchFailed),
        (P::Moving { .. }, Command(C::Replace)) => Err(Refusal::Moving),
        (P::Deleting { .. }, Command(C::Replace)) => Err(Refusal::Deleting),
        (P::DeleteFailed { .. }, Command(C::Replace)) => Err(Refusal::PartlyDeleted),
        (P::Deleted, Command(C::Replace)) => Err(Refusal::NotInList),
        (
            P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked
            | P::FilesDontMatch { .. }
            | P::DestinationUnavailable { .. }
            | P::Error { .. },
            Command(C::Replace),
        ) => Err(Refusal::NothingToReplace),
        // Files found not its own (#374) stop it: a check's end and the gate say so of a torrent
        // that's Ready, or whose files don't match already. A stale word anywhere else.
        (P::Ready, Observed(O::DontMatch { files })) if !files.is_empty() => {
            phase(P::FilesDontMatch { files: files.clone(), gone: BTreeMap::new(), resume_checks: false })
        }
        // A read just said so: nothing's changed since it, until a size check finds otherwise.
        (P::FilesDontMatch { files: were, gone, .. }, Observed(O::DontMatch { files })) => {
            let files: BTreeSet<usize> = were.union(files).copied().collect();
            let gone = gone.iter().filter(|(i, _)| !files.contains(i)).map(|(&i, g)| (i, g.clone())).collect();
            phase(P::FilesDontMatch { files, gone, resume_checks: false })
        }
        (
            P::FetchingInfo
            | P::FetchFailed { .. }
            | P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked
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
        // Rename (#331) is a move within its destination, under a new name: decided as one. It goes file
        // by file (rule 7, `moving::ladder`): a file missing, or the person's, never refuses it. Not
        // while Unchecked (rule 5): nothing is known of which files are its own until a Check.
        // Nor during a check from Unchecked (rule 5, #843): the files it would carry are a check's to say.
        (P::CheckDue { was } | P::Checking { was }, Command(C::Move | C::Rename | C::PlaceFiles)) if matches!(**was, P::Unchecked) => {
            Err(Refusal::Checking)
        }
        (
            P::CheckDue { .. } | P::Checking { .. } | P::Ready | P::FilesDontMatch { .. } | P::Error { .. },
            Command(C::Move | C::Rename | C::PlaceFiles),
        ) => stays(),
        (P::Unchecked, Command(C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::Unchecked),
        (P::FetchingInfo, Command(C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::NoInfoYet),
        (P::FetchFailed { .. }, Command(C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::FetchFailed),
        (P::DestinationUnavailable { reason, .. }, Command(action @ (C::Move | C::Rename | C::PlaceFiles))) => unavailable(*action, reason),
        (P::DeleteFailed { .. }, Command(C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::PartlyDeleted),
        (P::Deleting { .. }, Command(C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::Deleting),
        (P::Deleted, Command(C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::NotInList),
        (
            P::CheckDue { .. } | P::Checking { .. } | P::Ready | P::Unchecked | P::FilesDontMatch { .. } | P::Error { .. },
            Observed(O::MoveStarted { to, stage }),
        ) => phase(P::Moving { to: to.clone(), stage: stage.clone(), was: Box::new(s.phase.clone()) }),
        // One that waited for a drive goes on: the size check after it says the destination's there.
        (P::DestinationUnavailable { .. }, Observed(O::MoveStarted { to, stage })) if *stage != moving::Stage::TakingOut => {
            phase(P::Moving { to: to.clone(), stage: stage.clone(), was: Box::new(s.phase.clone()) })
        }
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
            | P::Unchecked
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
        (P::Moving { .. }, Command(C::Check | C::Move | C::Rename | C::PlaceFiles)) => Err(Refusal::Moving),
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
            None => {
                let none = BTreeSet::new();
                let (here, left) = match event {
                    moving::Event::Ended { here, left } => (here.as_ref(), left),
                    moving::Event::Copied { .. } | moving::Event::Placed { .. } | moving::Event::Failed(_) | moving::Event::Blocked(_) => {
                        (None, &none)
                    }
                };
                phase(moved(was, stage, here, left))
            }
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
            | P::Unchecked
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
            | P::Unchecked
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

        // Undone: partly deleted as the Delete before that one left it, or whole, as it was.
        (P::DeleteFailed { away, unchecked, .. }, Observed(O::PutBack { kept })) => phase(match (kept.is_empty(), unchecked) {
            (false, _) => P::DeleteFailed { kept: kept.clone(), away: away.clone(), unchecked: *unchecked },
            (true, true) => P::Unchecked,
            (true, false) => P::Ready,
        }),
        (_, Observed(O::PutBack { .. })) => stays(),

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
        (P::CheckDue { was }, Observed(O::Checking | O::AddedAgain)) => phase(P::Checking { was: was.clone() }),
        (P::CheckDue { .. }, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), &BTreeMap::new())),

        // Nothing interrupts a check; a priority change during one is held until it ends.
        (P::Checking { .. }, Command(C::Pause)) => pause(),
        (P::Checking { .. }, Command(C::Resume)) => wants(Wants::Run),
        (P::Checking { .. }, Command(C::Check | C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        // Its work is lost, and it's as it was before (rule 5): Unchecked, or what the person's Check
        // came from ([`check_from`]). The actor takes it out of librqbit first, which ends the check.
        (P::Checking { was }, Command(C::CancelCheck)) => phase((**was).clone()),
        (P::Checking { .. }, Observed(O::InfoArrived { .. } | O::FetchFailed(_) | O::Checking | O::AddedAgain | O::LimitReached(_))) => {
            stays()
        }
        // A check ends: what it read at each path is the gate's to judge (`gate::judged`), which the
        // actor tells as files that don't match.
        (P::Checking { .. }, Observed(O::Idle { .. })) => phase(P::Ready),
        (P::Checking { .. }, Observed(O::Failed(failure))) => phase(P::Error { failure: failure.clone() }),
        // A check finds missing files for itself; they're caught once it ends.
        (P::Checking { .. }, Observed(O::Files(_))) => stays(),
        (P::Checking { .. }, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), &BTreeMap::new())),

        (P::Ready, Command(C::Pause)) => pause(),
        (P::Ready, Command(C::Resume)) => wants(Wants::Run),
        (P::Ready, Command(C::Check)) => phase(asked(&s.phase)),
        (P::Ready, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        // The actor does these.
        (P::Ready, Command(C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        (P::Ready, Observed(O::InfoArrived { .. } | O::FetchFailed(_) | O::Idle { .. } | O::AddedAgain)) => stays(),
        // librqbit checks again by itself.
        (P::Ready, Observed(O::Checking)) => phase(checking()),
        (P::Ready, Observed(O::Failed(failure))) => phase(P::Error { failure: failure.clone() }),
        // Rule 3 (#1157): a file it gets, replaced by hand while it runs, isn't the one librqbit reads and
        // writes. It's checked, as when its grant finds one, and the gate judges whose the file there is.
        (P::Ready, Observed(O::Files(disk))) => {
            let found = dont_match(&BTreeSet::new(), &BTreeMap::new(), disk);
            let replaced = found == P::Ready && s.wants == Wants::Run && disk.files.values().any(Found::replaced);
            phase(if replaced { check_due() } else { found })
        }
        (P::Ready, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), &BTreeMap::new())),
        // Seeding, it reached a seeding limit: it stops, saying which. One stopped already stays.
        (P::Ready, Observed(O::LimitReached(reached))) => match s.wants {
            Wants::Run => wants(Wants::Seeded { reached: *reached }),
            Wants::Stop | Wants::Seeded { .. } => stays(),
        },

        // Stopped in librqbit, with nothing known of its files: a check is the way out, by Check,
        // or Resume, as from Missing files. A priority is held until then.
        (P::Unchecked, Command(C::Pause)) => pause(),
        (P::Unchecked, Command(C::Resume)) => to(Wants::Run, asked(&s.phase)),
        (P::Unchecked, Command(C::Check)) => phase(asked(&s.phase)),
        (P::Unchecked, Command(C::CancelCheck)) => Err(Refusal::NotChecking),
        (P::Unchecked, Command(C::SetPriority | C::TrashFiles | C::Remove)) => stays(),
        // Stopped, whatever librqbit says: only a check says what's on disk. A size check changes
        // nothing either: it's no check of the pieces.
        (
            P::Unchecked,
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
        (P::Unchecked, Observed(O::DestinationGone { reason })) => phase(away(reason, &BTreeSet::new(), &BTreeMap::new())),

        (P::FilesDontMatch { .. }, Command(C::Pause)) => pause(),
        // A check is the way back into librqbit: it opens the files afresh, keeps what's valid,
        // and then it downloads the rest.
        // A Resume there asks first (rule 4): only Replace answers it. Not once a listed or missing file
        // changed since read and is full size: that's checked (rule 2). With nothing listed, nothing is asked.
        (P::FilesDontMatch { files, resume_checks: false, .. }, Command(C::Resume)) if !files.is_empty() => {
            Err(Refusal::AsksFirst { yours: Vec::new() })
        }
        (P::FilesDontMatch { .. }, Command(C::Resume)) => to(Wants::Run, asked(&s.phase)),
        (P::FilesDontMatch { .. }, Command(C::Check)) => phase(asked(&s.phase)),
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
        (P::FilesDontMatch { files, gone, .. }, Observed(O::Files(disk))) => phase(dont_match(files, gone, disk)),
        // What was missing is out of reach too: it's checked once the destination is back, which
        // finds again the files that aren't its own.
        (P::FilesDontMatch { files, gone, .. }, Observed(O::DestinationGone { reason })) => phase(away(reason, files, gone)),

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
        // Its files can be size-checked again: the destination is back, and it's added back there
        // ([`added_back`]). Those known missing as it went are judged as missing files are: a check
        // would take what's at their paths for its own (#464). Files known not its own as it went and
        // still there outrank a file gone (rule 3, #884): Files don't match, missing that one too. With
        // neither, the files that didn't match are judged afresh: a check finds them again. A file it
        // had or noted that isn't there is Missing files, and one of a size it can't have doesn't
        // match, as with the destination there (#374, #385, #903). One never had nor noted is made as
        // it starts.
        (P::DestinationUnavailable { files, gone, .. }, Observed(O::Files(disk))) => {
            let known = !gone.is_empty() || (!files.is_empty() && disk.files.values().any(|f| f.is_missing()));
            let none = BTreeSet::new();
            phase(added_back(if known { files } else { &none }, gone, disk))
        }
        (P::DestinationUnavailable { files, gone, .. }, Observed(O::DestinationGone { reason })) => phase(away(reason, files, gone)),

        (P::Error { .. }, Command(C::Pause)) => pause(),
        (P::Error { .. }, Command(C::Resume)) => to(Wants::Run, asked(&s.phase)),
        (P::Error { .. }, Command(C::Check)) => phase(asked(&s.phase)),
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
/// under way (librqbit let go of it, which ends it) is due again. Moved (rule 7), one that took files
/// already in the new destination (Use existing) is checked there, and so is one whose files didn't
/// match or that broke: the person's files stayed at the old place, and what's at the new one is a
/// check's to say. One missing files is added back where it is now, size-checked as `here`
/// ([`added_back`]): what was missing stays missing there (rule 7), but a file found there that its note
/// names (#517: a folder moved in Finder, then the torrent moved to it), whatever its other files are
/// (#1126), and whether or not its pieces are at hand (#906: those and its notes decide only whether it
/// resumes, [`Disk::resumes`]). A file the Move `left` at the
/// old place (rule 7) is never had at the new one (#857): not missing there. Out of reach there, it's
/// as it was: the size check that follows says so. Any check due as it ends waits while a file is gone
/// where it is now, one a note names (ADR 0014: only the person's Check or Resume gets one from nothing;
/// #358 Q2: a file moved in Finder and then placed where it went is used as it is): it's Missing files,
/// or Files don't match, as a size check finds it. So does one cut short of what was had of it (rule 2, #1599), which
/// a check would have filled again. A gone file no note names was the person's (#900):
/// checked, it's downloaded there.
fn moved(was: &Phase, stage: &moving::Stage, here: Option<&Disk>, left: &BTreeSet<usize>) -> Phase {
    let back = moved_from(was, stage, here, left);
    match (&back, here) {
        (Phase::CheckDue { .. }, Some(disk)) if disk.files.values().any(|f| f.noted_gone() || f.cut_short()) => {
            let (files, gone) = if let Phase::FilesDontMatch { files, gone, .. } = was {
                (files.clone(), still_gone(gone, left, disk))
            } else {
                (BTreeSet::new(), BTreeMap::new())
            };
            let files_here = disk.files.iter().filter(|(i, _)| !left.contains(i)).map(|(&i, f)| (i, f.clone())).collect();
            let rest = Disk { files: files_here, as_kept: disk.as_kept, pieces: disk.pieces };
            dont_match(&files, &gone, &rest)
        }
        _ => back,
    }
}

/// What [`moved`] makes of a torrent before it looks for a file gone.
fn moved_from(was: &Phase, stage: &moving::Stage, here: Option<&Disk>, left: &BTreeSet<usize>) -> Phase {
    let (finished, adopted) = match stage {
        moving::Stage::RemovingOld { adopted } => (true, !adopted.is_empty()),
        moving::Stage::TakingOut | moving::Stage::Copying { .. } | moving::Stage::Restoring { .. } => (false, false),
    };
    match was {
        // A Move's end checks it as Phantom's own (rule 5's `was`: Unchecked).
        Phase::CheckDue { .. } | Phase::Checking { .. } => check_due(),
        Phase::FilesDontMatch { files, .. } if finished && !files.is_empty() => check_due(),
        Phase::Error { .. } if finished => check_due(),
        Phase::FilesDontMatch { files, gone, .. } if files.is_empty() && !adopted => match here {
            Some(disk) => added_back(files, &still_gone(gone, left, disk), disk),
            None => was.clone(),
        },
        was if !adopted => was.clone(),
        // A move a crash cut short, finished at a start with its destination out of reach: checked once
        // it's back.
        Phase::DestinationUnavailable { .. } => was.clone(),
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::Ready
        | Phase::Unchecked
        | Phase::FilesDontMatch { .. }
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleting { .. }
        | Phase::Deleted
        | Phase::Moving { .. } => check_due(),
    }
}

/// What a torrent added back with the pieces it had, where its files are now (its destination back,
/// or a Move's end), is once size-checked there as `disk` ([`dont_match`], with its `files` that
/// don't match and those missing, `gone`): a start's rule (rule 10). Found Ready, it resumes if no
/// file differs from its note and its pieces are at hand ([`Disk::resumes`]), and is checked if not.
fn added_back(files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
    let found = dont_match(files, gone, disk);
    if found == Phase::Ready && !disk.resumes() { check_due() } else { found }
}

/// The files of `gone` still gone once a Move ended where the torrent's are now, `disk`: not one it `left` at
/// the old place, never had at the new one (#857), nor one found there, the file its note names (#517, #358 Q2).
fn still_gone(gone: &BTreeMap<usize, Gone>, left: &BTreeSet<usize>, disk: &Disk) -> BTreeMap<usize, Gone> {
    let found = |i: &usize, g: &Gone| disk.files.get(i).is_some_and(|f| f.noted == disk::Noted::Same && g.fits(f));
    gone.iter().filter(|(i, g)| !left.contains(i) && !found(i, g)).map(|(&i, g)| (i, g.clone())).collect()
}

/// Its destination out of reach for `reason`, with the files known not its own, `files`, and those
/// known missing, `gone`.
fn away(reason: &Unavailable, files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>) -> Phase {
    Phase::DestinationUnavailable { reason: reason.clone(), files: files.clone(), gone: gone.clone() }
}

/// A check Phantom starts itself, or librqbit does: a Cancel check leaves it Unchecked ([`check_from`]).
fn check_due() -> Phase {
    Phase::CheckDue { was: Box::new(Phase::Unchecked) }
}

fn checking() -> Phase {
    Phase::Checking { was: Box::new(Phase::Unchecked) }
}

/// The check the person asks for, by Check or Resume, of a torrent at `phase`.
fn asked(phase: &Phase) -> Phase {
    Phase::CheckDue { was: Box::new(check_from(phase)) }
}

/// What a Cancel check of the person's Check or Resume, asked at `phase`, puts back (rule 5): Ready
/// (with the pieces it had, which the actor keeps in memory), Unchecked, its files not matching or
/// missing, or the same failure. Any other phase is Unchecked, as every check Phantom starts itself:
/// restoring a phase a size check left would only make the check due again.
pub fn check_from(phase: &Phase) -> Phase {
    match phase {
        Phase::Ready | Phase::Unchecked | Phase::FilesDontMatch { .. } | Phase::Error { .. } => phase.clone(),
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::CheckDue { .. }
        | Phase::Checking { .. }
        | Phase::DestinationUnavailable { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleting { .. }
        | Phase::Deleted
        | Phase::Moving { .. } => Phase::Unchecked,
    }
}

/// The files a torrent missing `gone` is missing once size-checked: those it's no longer getting
/// (set Off) drop out, and others found missing join them.
fn still_missing(gone: &BTreeMap<usize, Gone>, disk: &Disk) -> BTreeMap<usize, Gone> {
    let kept = gone.iter().filter(|(i, _)| disk.files.contains_key(i)).map(|(&i, g)| (i, g.clone()));
    let more = disk.files.iter().filter(|(i, f)| !gone.contains_key(i) && f.is_missing()).map(|(&i, f)| (i, Gone::found(f)));
    kept.chain(more).collect()
}

/// Whether a file is at the path of each of `gone` that it can be ([`Gone::fits`]): a check reads
/// them, and the gate judges whose each is (`gate::judged`).
fn all_there(gone: &BTreeMap<usize, Gone>, disk: &Disk) -> bool {
    gone.iter().all(|(i, g)| disk.files.get(i).is_some_and(|f| g.fits(f)))
}

/// A torrent missing `gone` size-checked ([`still_missing`]). None left: Ready; a file at each
/// path: checked, and the gate judges whose they are; else Missing files.
fn missing_files(gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
    let now = still_missing(gone, disk);
    if now.is_empty() {
        Phase::Ready
    } else if all_there(&now, disk) {
        check_due()
    } else {
        Phase::missing(now)
    }
}

/// What a size check of `disk` makes of a torrent whose `files` aren't its own and that's missing `gone`
/// (both empty: of one Ready): those still at their paths still aren't its own (a check says otherwise,
/// not a size check), and a file that can't be its own as it was joins them: a hard link where an
/// incomplete file goes, or one of a size it can't have, also at a missing one's path (rules 2, 3,
/// #903); one gone from its path, or set Off, leaves them, and is judged as any file is. The rest is
/// [`missing_files`]'s.
fn dont_match(files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
    let there = |i: &usize| disk.files.get(i).is_some_and(|f| f.at.is_some());
    let unfit = |i: &usize, f: &Found| f.at.is_some() && gone.get(i).is_some_and(|g| !g.fits(f));
    let linked = disk.files.iter().filter(|(i, f)| f.doesnt_match() || unfit(i, f)).map(|(&i, _)| i);
    let files: BTreeSet<usize> = files.iter().copied().filter(there).chain(linked).collect();
    let rest = Disk {
        files: disk.files.iter().filter(|(i, _)| !files.contains(i)).map(|(&i, f)| (i, f.clone())).collect(),
        as_kept: disk.as_kept,
        pieces: disk.pieces,
    };
    if files.is_empty() {
        return missing_files(gone, &rest);
    }
    // Not checked while any doesn't match: a file at a missing one's path waits for that check too.
    let gone = still_missing(gone, &rest);
    let resume_checks = files.iter().chain(gone.keys()).any(|i| disk.files.get(i).is_some_and(Found::changed_to_full_size));
    Phase::FilesDontMatch { files, gone, resume_checks }
}

/// What makes librqbit, doing `lib`, match `s`. A check due is entered by adding the torrent
/// again, unless librqbit is checking it already. Nothing interrupts a check: one that ended is
/// stopped, until the actor sees so.
pub fn next(s: &State, lib: Librqbit) -> Option<Do> {
    use Librqbit as L;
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
        (P::Unchecked, Run | Stop, L::Running | L::Checking) => Some(Do::Stop),
        (P::Unchecked, Run | Stop, L::Stopped | L::Failed) => None,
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

/// The torrent's lifecycle as a [`Machine`](machine::Machine): [`decide`] and [`next`]. Only the
/// tests' harness takes a machine by its type.
#[cfg(any(test, feature = "harness"))]
pub struct Torrent;

#[cfg(any(test, feature = "harness"))]
impl machine::Machine for Torrent {
    type State = State;
    type Event = Event;
    type Refusal = Refusal;
    type World = Librqbit;
    type Do = Do;

    fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
        decide(state, event)
    }

    fn next(state: &State, lib: &Librqbit) -> Option<Do> {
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
        matches!(phase, Phase::Unchecked)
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

    /// Resume where files don't match: refused as a command until asked, offered as an action.
    fn asks(s: &State, a: &Action) -> bool {
        *a == Action::Resume && matches!(&s.phase, Phase::FilesDontMatch { files, resume_checks: false, .. } if !files.is_empty())
    }

    fn becomes(s: &State, r: &Decided, phase: Phase) -> bool {
        r.as_ref() == Ok(&State::new(s.wants, phase))
    }

    fn unavailable(s: &State, e: &Event, r: &Decided) -> bool {
        let Phase::DestinationUnavailable { reason, .. } = &s.phase else { return false };
        *r == Err(Refusal::DestinationUnavailable { action: command(e).unwrap(), reason: reason.clone() })
    }

    /// What a size check of `disk` makes of a torrent missing `gone`, row by row of the rule: one
    /// set Off isn't missing, a new one gone is; a file of a size it can have at each missing one's
    /// path is checked, and the gate judges whose it is (the actor, at the check's end).
    fn after_size_check(gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
        let still: BTreeMap<usize, Gone> = gone.iter().filter(|(i, _)| disk.files.contains_key(i)).map(|(i, g)| (*i, g.clone())).collect();
        let more: BTreeMap<usize, Gone> =
            disk.files.iter().filter(|(i, f)| !gone.contains_key(i) && f.is_missing()).map(|(i, f)| (*i, Gone::found(f))).collect();
        let there = |i: &usize, g: &Gone| {
            let f = &disk.files[i];
            f.at.is_some_and(|at| at.len <= g.size_bytes && at.len >= g.progress_bytes) && !f.is_missing()
        };
        let back = more.is_empty() && still.iter().all(|(i, g)| there(i, g));
        let now: BTreeMap<usize, Gone> = still.into_iter().chain(more).collect();
        match (now.is_empty(), back) {
            (true, _) => Phase::Ready,
            (false, true) => check_due(),
            (false, false) => Phase::missing(now),
        }
    }

    /// Rule 10 for a torrent added back with the pieces it had, its files found as `found` there:
    /// Ready resumes only if no file differs from its note and its pieces are at hand, else it's checked.
    fn rule_10(found: Phase, disk: &Disk) -> Phase {
        if found == Phase::Ready && !(disk.as_kept && disk.pieces) { check_due() } else { found }
    }

    /// Rule 3 (#1157), stated from the rule: Ready and wanted running, a file it gets is at its path that
    /// its note doesn't name.
    fn replaced_while_it_runs(s: &State, disk: &Disk) -> bool {
        s.phase == Phase::Ready && s.wants == Wants::Run && disk.files.values().any(Found::replaced)
    }

    /// What a size check of `disk` makes of a torrent whose `files` aren't its own, missing `gone`,
    /// stated from the rule, not from `dont_match`: those still at their paths still aren't its own,
    /// nor is a hard link to an incomplete one, nor a file of a size it can't have, by what librqbit
    /// has of it or had before it went (#903); of the rest, those missing and still got stay missing,
    /// and others found missing join them, whatever is at the paths of those missing: nothing is
    /// checked while a file doesn't match (with none, the rule for Missing files, [`after_size_check`]).
    fn judged_now(files: &BTreeSet<usize>, gone: &BTreeMap<usize, Gone>, disk: &Disk) -> Phase {
        let sized = |i: &usize, f: &Found| {
            let len = f.at.map(|at| at.len);
            let had = gone.get(i).map_or(f.file.progress_bytes, |g| g.progress_bytes.max(f.file.progress_bytes));
            len.is_some_and(|len| len > f.file.size_bytes || len < had)
        };
        let still: BTreeSet<usize> = disk
            .files
            .iter()
            .filter(|(i, f)| (files.contains(i) && f.at.is_some()) || f.doesnt_match() || sized(i, f))
            .map(|(i, _)| *i)
            .collect();
        if still.is_empty() {
            return after_size_check(gone, disk);
        }
        let rest = |i: &usize| !still.contains(i);
        let kept = gone.iter().filter(|(i, _)| rest(i) && disk.files.contains_key(i)).map(|(&i, g)| (i, g.clone()));
        let more = disk.files.iter().filter(|(i, f)| rest(i) && !gone.contains_key(i) && f.is_missing()).map(|(&i, f)| (i, Gone::found(f)));
        let gone: BTreeMap<usize, Gone> = kept.chain(more).collect();
        let full = |f: &Found| f.at.is_some_and(|at| at.len == f.file.size_bytes);
        let resume_checks = disk.files.iter().any(|(i, f)| (still.contains(i) || gone.contains_key(i)) && f.changed && full(f));
        Phase::FilesDontMatch { files: still, gone, resume_checks }
    }

    fn rows() -> Vec<Row> {
        vec![
            Row {
                says: "Replace runs and checks one whose files don't match, once the actor moved them to the Trash; \
                       refused anywhere else: nothing is to replace, or it's partly in the Trash",
                when: |s, e| active(&s.phase) && command(e) == Some(Action::Replace),
                then: |s, _, r| match &s.phase {
                    Phase::FilesDontMatch { files, .. } if !files.is_empty() => *r == Ok(State::new(Wants::Run, check_due())),
                    Phase::DeleteFailed { .. } => *r == Err(Refusal::PartlyDeleted),
                    _ => *r == Err(Refusal::NothingToReplace),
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
                            becomes(s, r, Phase::FilesDontMatch { files: files.clone(), gone: BTreeMap::new(), resume_checks: false })
                        }
                        Phase::FilesDontMatch { files: were, gone, .. } => {
                            let all: BTreeSet<usize> = were.union(files).copied().collect();
                            let gone = gone.iter().filter(|(i, _)| !all.contains(i)).map(|(&i, g)| (i, g.clone())).collect();
                            becomes(s, r, Phase::FilesDontMatch { files: all, gone, resume_checks: false })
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
                says: "Resume runs it, checking one Missing files, Unchecked or in Error (the way back into librqbit); refused while its destination is unavailable, and at Files don't match, where it asks first (Replace answers) unless a listed or missing file changed since read and is full size: that's checked",
                when: |s, e| is(Action::Resume)(s, e) && !partly(&s.phase),
                then: |s, e, r| match &s.phase {
                    Phase::DestinationUnavailable { .. } => unavailable(s, e, r),
                    Phase::FilesDontMatch { files, resume_checks: false, .. } if !files.is_empty() => {
                        matches!(r, Err(Refusal::AsksFirst { .. }))
                    }
                    Phase::FilesDontMatch { .. } | Phase::Unchecked | Phase::Error { .. } => {
                        *r == Ok(State::new(Wants::Run, Phase::CheckDue { was: Box::new(s.phase.clone()) }))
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
                    _ => becomes(s, r, Phase::CheckDue { was: Box::new(s.phase.clone()) }),
                },
            },
            Row {
                says: "Cancel check ends a check under way: as it was before (rule 5); refused anywhere else, a check due too",
                when: |s, e| is(Action::CancelCheck)(s, e),
                then: |s, _, r| match &s.phase {
                    Phase::Checking { was } => becomes(s, r, (**was).clone()),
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
                says: "the undo of a failed Delete: partly deleted, it's as the Delete before that one left it, or, with none, \
                       whole: Ready, or Unchecked as it was. Anywhere else it's stale",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::PutBack { .. })),
                then: |s, e, r| match (&s.phase, observed(e)) {
                    (Phase::DeleteFailed { away, unchecked, .. }, Some(Observation::PutBack { kept })) if !kept.is_empty() => {
                        becomes(s, r, Phase::DeleteFailed { kept: kept.clone(), away: away.clone(), unchecked: *unchecked })
                    }
                    (Phase::DeleteFailed { unchecked: true, .. }, _) => becomes(s, r, Phase::Unchecked),
                    (Phase::DeleteFailed { .. }, _) => becomes(s, r, Phase::Ready),
                    _ => stays(s, r),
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
                    Phase::CheckDue { was } => becomes(s, r, Phase::Checking { was: was.clone() }),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "added again, a check due is librqbit's; nothing else is added again",
                when: |s, e| active(&s.phase) && observed(e) == Some(&Observation::AddedAgain),
                then: |s, _, r| match &s.phase {
                    Phase::CheckDue { was } => becomes(s, r, Phase::Checking { was: was.clone() }),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "librqbit idle ends a check: it's Ready, and what the check read is the gate's to judge (the actor tells \
                       the files that don't match). It clears an Error",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::Idle { .. })),
                then: |s, _, r| match &s.phase {
                    Phase::Checking { .. } | Phase::Error { .. } => becomes(s, r, Phase::Ready),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "librqbit failing is an Error, unless what's wrong is known already: its files or destination",
                when: |s, e| active(&s.phase) && matches!(observed(e), Some(Observation::Failed(_))),
                then: |s, e, r| {
                    let Some(Observation::Failed(failure)) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::FilesDontMatch { .. }
                        | Phase::Unchecked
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
                says: "a size check: files gone make it Missing files, set Off or not judged yet are dropped or judged, all back resumes if none differs from its note, else is checked; \
                       a check catches them itself, and Unchecked stays so; the destination back judges the files known missing \
                       as it went as Missing files does (#464), and files known not its own still there outrank one gone (rule 3, #884), else it resumes if none differs from its note and is checked if one does, unless a file it had or noted isn't there, \
                       Missing files (#385); files that don't match still don't while they're there (#374), and one there of a size it can't have joins them (#903); \
                       one Ready and running with a file there its note doesn't name is checked (rule 3, #1157)",
                when: |s, e| active(&s.phase) && !partly(&s.phase) && matches!(observed(e), Some(Observation::Files(_))),
                then: |s, e, r| {
                    let Some(Observation::Files(disk)) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::CheckDue { .. } | Phase::Checking { .. } | Phase::Unchecked => stays(s, r),
                        Phase::DestinationUnavailable { files, gone, .. }
                            if !gone.is_empty() || (!files.is_empty() && disk.files.values().any(|f| f.is_missing())) =>
                        {
                            becomes(s, r, rule_10(judged_now(files, gone, disk), disk))
                        }
                        Phase::DestinationUnavailable { .. } => {
                            becomes(s, r, rule_10(judged_now(&BTreeSet::new(), &BTreeMap::new(), disk), disk))
                        }
                        Phase::FilesDontMatch { files, gone, .. } => becomes(s, r, judged_now(files, gone, disk)),
                        // A file found missing now is what's there now: it isn't back.
                        _ => match judged_now(&BTreeSet::new(), &BTreeMap::new(), disk) {
                            Phase::Ready if replaced_while_it_runs(s, disk) => becomes(s, r, check_due()),
                            Phase::Ready => stays(s, r),
                            phase => matches!(phase, Phase::FilesDontMatch { .. }) && becomes(s, r, phase),
                        },
                    }
                },
            },
            Row {
                says: "its destination gone makes it Destination unavailable, with why, whatever it was doing, keeping the files \
                       known missing (#464), and those not its own (#374)",
                when: |s, e| active(&s.phase) && !partly(&s.phase) && matches!(observed(e), Some(Observation::DestinationGone { .. })),
                then: |s, e, r| {
                    let Some(Observation::DestinationGone { reason }) = observed(e) else { unreachable!() };
                    let (files, gone) = match &s.phase {
                        Phase::FilesDontMatch { files, gone, .. } | Phase::DestinationUnavailable { files, gone, .. } => {
                            (files.clone(), gone.clone())
                        }
                        _ => (BTreeSet::new(), BTreeMap::new()),
                    };
                    becomes(s, r, Phase::DestinationUnavailable { reason: reason.clone(), files, gone })
                },
            },
            // Moving (#24).
            Row {
                says: "a Move, or a Rename (#331), goes from wherever its files are known to be, a file missing or not its \
                       own too (rule 7: the actor carries it out file by file); refused while its destination is unavailable, \
                       it's partly in the Trash, or it's Unchecked or checked from Unchecked (rule 5, #843)",
                when: |s, e| active(&s.phase) && matches!(command(e), Some(Action::Move | Action::Rename | Action::PlaceFiles)),
                then: |s, e, r| match &s.phase {
                    Phase::DestinationUnavailable { .. } => unavailable(s, e, r),
                    Phase::DeleteFailed { .. } => *r == Err(Refusal::PartlyDeleted),
                    Phase::Unchecked => *r == Err(Refusal::Unchecked),
                    Phase::CheckDue { was } | Phase::Checking { was } if **was == Phase::Unchecked => *r == Err(Refusal::Checking),
                    _ => stays(s, r),
                },
            },
            Row {
                says: "the actor starting a move takes it moving from where it is, where a Move goes, and one that waited for a drive from a \
                       destination out of reach too; elsewhere it's stale",
                when: |s, e| has_info(&s.phase) && !deleting(&s.phase) && matches!(observed(e), Some(Observation::MoveStarted { .. })),
                then: |s, e, r| {
                    let Some(Observation::MoveStarted { to, stage }) = observed(e) else { unreachable!() };
                    match &s.phase {
                        Phase::DestinationUnavailable { .. } if *stage == moving::Stage::TakingOut => stays(s, r),
                        Phase::DeleteFailed { .. } | Phase::Moving { .. } => stays(s, r),
                        was => becomes(s, r, Phase::Moving { to: to.clone(), stage: stage.clone(), was: Box::new(was.clone()) }),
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
                    Action::Check | Action::Move | Action::Rename | Action::PlaceFiles | Action::Replace => *r == Err(Refusal::Moving),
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
                       under way is due again; moved, one that took files already there is checked (but one away, checked once \
                       it's back), and so is one whose files didn't match or that broke (rule 7: the person's stayed behind); \
                       one missing files is judged by the size check where it is now, missing what it did but those found there that their \
                       notes name (#517, #1126), and resumes only if none differs (rule 10); a file the Move left at \
                       the old place isn't missing at the new one, never had there (#857); a check due as it ends waits \
                       while a file is gone where it is now, or cut short of what was had (rule 2, #1599): missing files, or its \
                       files don't match (ADR 0014, #358 Q2)",
                when: |s, e| moving(&s.phase) && matches!(observed(e), Some(Observation::Move(_))),
                then: |s, e, r| {
                    let (Phase::Moving { to, stage, was }, Some(Observation::Move(event))) = (&s.phase, observed(e)) else {
                        unreachable!()
                    };
                    match moving::decide(stage, event) {
                        Some(stage) => becomes(s, r, Phase::Moving { to: to.clone(), stage, was: was.clone() }),
                        None => {
                            let (finished, adopted) = match stage {
                                moving::Stage::RemovingOld { adopted } => (true, adopted.clone()),
                                _ => (false, BTreeSet::new()),
                            };
                            let still = |gone: &BTreeMap<usize, Gone>, left: &BTreeSet<usize>, disk: &Disk| {
                                let found =
                                    |i: &usize, g: &Gone| disk.files.get(i).is_some_and(|f| f.noted == disk::Noted::Same && g.fits(f));
                                gone.iter().filter(|(i, g)| !left.contains(i) && !found(i, g)).map(|(&i, g)| (i, g.clone())).collect()
                            };
                            let back = match &**was {
                                Phase::Checking { .. } | Phase::CheckDue { .. } => check_due(),
                                Phase::FilesDontMatch { files, .. } if finished && !files.is_empty() => check_due(),
                                Phase::Error { .. } if finished => check_due(),
                                Phase::FilesDontMatch { files, gone, .. } if files.is_empty() && adopted.is_empty() => match event {
                                    moving::Event::Ended { here: Some(disk), left } => {
                                        rule_10(judged_now(files, &still(gone, left, disk), disk), disk)
                                    }
                                    _ => (**was).clone(),
                                },
                                was if adopted.is_empty() => was.clone(),
                                was @ Phase::DestinationUnavailable { .. } => was.clone(),
                                _ => check_due(),
                            };
                            // A file gone where it is now: no check, as a size check finds it (ADR 0014, #358 Q2).
                            let back = match event {
                                moving::Event::Ended { here: Some(disk), left }
                                    if back == check_due() && disk.files.values().any(|f| f.noted_gone() || f.cut_short()) =>
                                {
                                    let (files, gone) = match &**was {
                                        Phase::FilesDontMatch { files, gone, .. } => (files.clone(), still(gone, left, disk)),
                                        _ => (BTreeSet::new(), BTreeMap::new()),
                                    };
                                    let mut rest = disk.clone();
                                    rest.files.retain(|i, _| !left.contains(i));
                                    judged_now(&files, &gone, &rest)
                                }
                                _ => back,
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
                says: "Pause, Resume and Replace set what's wanted, and a seeding limit reached while seeding, and nothing else does",
                when: all,
                then: |s, e, r| {
                    let wants = match command(e) {
                        Some(Action::Pause) => paused(s.wants),
                        Some(Action::Resume | Action::Replace) => Wants::Run,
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
                       check's, as it's not checking any more, and Replace's, as nothing is left to replace",
                when: all,
                then: |s, e, r| {
                    command(e).is_none()
                        || r.as_ref().ok().is_none_or(|n| match &n.phase {
                            Phase::Deleting { .. } if n != s => decide(n, e) == Err(Refusal::Deleting),
                            _ if command(e) == Some(Action::CancelCheck) => decide(n, e) == Err(Refusal::NotChecking),
                            _ if command(e) == Some(Action::Replace) => decide(n, e) == Err(Refusal::NothingToReplace),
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
                says: "Cancel check is only ever answered by a check under way",
                when: all,
                then: |s, e, r| command(e) != Some(Action::CancelCheck) || r.is_ok() == matches!(s.phase, Phase::Checking { .. }),
            },
            Row {
                says: "only its move's end takes a torrent out of Moving, and then to where it was, missing no more than it did \
                       or than is missing where it is now, or a check",
                when: all,
                then: |s, e, r| {
                    let Ok(n) = r else { return true };
                    match (&s.phase, &n.phase) {
                        (Phase::Moving { .. }, Phase::Moving { .. }) => true,
                        (Phase::Moving { was, .. }, back) => {
                            matches!(observed(e), Some(Observation::Move(moving::Event::Ended { .. })))
                                && (*back == **was
                                    || matches!((&**was, back), (Phase::FilesDontMatch { files, .. }, Phase::Ready) if files.is_empty())
                                    || matches!(back, Phase::CheckDue { .. })
                                    || match back {
                                        // Missing what it did, or what's missing where it is now (ADR 0014: no check then).
                                        Phase::FilesDontMatch { gone, .. } => {
                                            let none = BTreeMap::new();
                                            let was = match &**was {
                                                Phase::FilesDontMatch { gone, .. } => gone,
                                                _ => &none,
                                            };
                                            let here = match observed(e) {
                                                Some(Observation::Move(moving::Event::Ended { here, .. })) => here.as_ref(),
                                                _ => None,
                                            };
                                            let missing_here =
                                                |i: &usize| here.is_some_and(|d| d.files.get(i).is_some_and(|f| f.is_missing()));
                                            gone.iter().all(|(i, g)| was.get(i) == Some(g) || missing_here(i))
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

    /// Rule 3: one file gone and another not matching is Files don't match, not Missing files; and the
    /// end of a Move doesn't turn it into Missing files (it's due a check at the new place).
    #[test]
    fn files_dont_match_wins_over_a_gone_file_and_a_move_doesnt_change_that() {
        let was = Phase::FilesDontMatch { files: BTreeSet::from([0]), gone: BTreeMap::from([(1, gone_as())]), resume_checks: true };
        let state = State::new(Wants::Run, was.clone());
        assert_eq!(state.status(false), Some(Status::FilesDontMatch));
        let finished = moving::Stage::RemovingOld { adopted: BTreeSet::new() };
        assert_eq!(moved(&was, &finished, None, &BTreeSet::new()), check_due());
    }

    /// #773 cause 6 (ADR 0014; #358 Q2, a file moved in Finder is used as it is once placed there): a
    /// move's end that would check the torrent waits while a file a note names is gone where it is now,
    /// Files don't match or Missing files as a size check finds it; with every file there, or the gone
    /// one the person's (no note, #900), it's checked as before.
    #[test]
    fn a_moves_end_checks_nothing_while_a_file_is_gone() {
        let finished = moving::Stage::RemovingOld { adopted: BTreeSet::new() };
        let mut gone = disk([(0, Some(stamp(OTHER, 10))), (1, None)]);
        gone.files.get_mut(&1).unwrap().noted = crate::disk::Noted::Differs;
        let there = disk([(0, Some(stamp(OTHER, 10))), (1, Some(stamp(OTHER, 10)))]);
        let none = BTreeSet::new();
        for was in [
            Phase::FilesDontMatch { files: BTreeSet::from([0]), gone: BTreeMap::new(), resume_checks: false },
            Phase::Error { failure: Broke::Librqbit { detail: "x".into() } },
            check_due(),
            checking(),
        ] {
            let Phase::FilesDontMatch { gone: missing, .. } = moved(&was, &finished, Some(&gone), &none) else {
                panic!("not checked, from {was:?}")
            };
            assert_eq!(missing.into_keys().collect::<Vec<_>>(), vec![1], "from {was:?}");
            assert_eq!(moved(&was, &finished, Some(&there), &none), check_due(), "from {was:?}");
        }
        // Gone with no note, it was the person's (#900): checked, and downloaded there.
        let mut persons = gone.clone();
        persons.files.get_mut(&1).unwrap().noted = crate::disk::Noted::None;
        assert_eq!(moved(&check_due(), &finished, Some(&persons), &none), check_due());
    }

    /// #1126 (rules 3 and 7; #517, #358 Q2): a file moved by hand to where a Move then put the torrent isn't
    /// missing there, the one its note names, beside one still gone and one not the torrent's. One with no
    /// note is still (it waits for a check), and so is one too short to be it: that one doesn't match (#903).
    #[test]
    fn a_file_found_where_a_move_ended_isnt_missing_beside_one_gone() {
        use crate::disk::Noted;
        let finished = moving::Stage::RemovingOld { adopted: BTreeSet::new() };
        let gone = BTreeMap::from([(0, gone_as()), (2, gone_as())]);
        for files in [BTreeSet::from([1]), BTreeSet::new()] {
            let was = Phase::FilesDontMatch { files: files.clone(), gone: gone.clone(), resume_checks: false };
            for (at, noted, missing, dont_match) in [
                (stamp(OTHER, 10), Noted::Same, vec![2], files.clone()),
                (stamp(OTHER, 10), Noted::None, vec![0, 2], files.clone()),
                (stamp(OTHER, 2), Noted::Same, vec![2], files.union(&BTreeSet::from([0])).copied().collect()),
            ] {
                let mut here = disk([(0, Some(at)), (1, Some(stamp(OTHER, 10))), (2, None)]);
                here.files.get_mut(&0).unwrap().noted = noted;
                here.files.get_mut(&2).unwrap().noted = Noted::Differs;
                let Phase::FilesDontMatch { files, gone, .. } = moved(&was, &finished, Some(&here), &BTreeSet::new()) else {
                    panic!("stopped, from {was:?}")
                };
                assert_eq!((files, gone.into_keys().collect::<Vec<_>>()), (dont_match, missing), "{noted:?}, from {was:?}");
            }
        }
    }

    // Size checks over generated files: three files, each missing or not, and found as no file, a
    // file of a size it can have, another one, or one too short.

    fn at() -> impl Strategy<Value = Option<Stamp>> {
        prop_oneof![Just(None), Just(Some(stamp(WAS, 10))), Just(Some(stamp(OTHER, 10))), Just(Some(stamp(OTHER, 2)))]
    }

    fn missing_state() -> impl Strategy<Value = State> {
        let gone = proptest::collection::btree_map(0..3usize, Just(gone_as()), 0..=3);
        let phase = prop_oneof![
            Just(Phase::Ready),
            Just(Phase::Unchecked),
            Just(Phase::Error { failure: Broke::Librqbit { detail: "x".into() } }),
            Just(check_due()),
            Just(checking()),
            Just(Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone: BTreeMap::new() }),
            gone.prop_filter_map("missing some", |gone| (!gone.is_empty()).then_some(Phase::missing(gone))),
        ];
        (phase, proptest::sample::select(Wants::every())).prop_map(|(phase, wants)| State::new(wants, phase))
    }

    fn files_seen() -> impl Strategy<Value = Event> {
        proptest::collection::btree_map(0..3usize, (at(), any::<bool>()), 0..=3).prop_map(|files| {
            let mut found = disk(files.iter().map(|(&i, &(at, _))| (i, at)));
            for (i, f) in &mut found.files {
                f.changed = files[i].1;
            }
            Event::Observed(Observation::Files(found))
        })
    }

    proptest! {
        #[test]
        fn a_size_check_is_decided_as_its_row_says(s in missing_state(), e in files_seen()) {
            let _ = check(decide, &rows(), &always(), &s, &e);
        }
    }

    /// A destination back and a Move's end read rule 10 alike, from the one `Disk` each brings: missing
    /// files whose missing one was set Off meanwhile resume only if no file differs from its note and its
    /// pieces are at hand (`Disk::resumes`), and are checked if not; before, both resumed. A Move's end judges what's
    /// there at once: a file missing at the new place is Missing files as it ends.
    #[test]
    fn missing_files_added_back_resume_only_if_no_file_differs() {
        let away = Phase::DestinationUnavailable { reason: drive(), files: BTreeSet::new(), gone: samples::gone() };
        let moving = Phase::Moving {
            to: samples::elsewhere(),
            stage: moving::Stage::RemovingOld { adopted: [].into() },
            was: Box::new(Phase::missing(samples::gone())),
        };
        // File 0, the missing one, is set Off: the size check doesn't list it.
        let off = disk([(1, Some(stamp(OTHER, 10)))]);
        for (as_kept, pieces, then) in
            [(false, true, check_due()), (true, false, check_due()), (false, false, check_due()), (true, true, Phase::Ready)]
        {
            let here = Disk { as_kept, pieces, ..off.clone() };
            let back = Event::Observed(Observation::Files(here.clone()));
            let ended = Event::Observed(Observation::Move(moving::Event::Ended { here: Some(here), left: BTreeSet::new() }));
            for (from, event) in [(&away, back), (&moving, ended)] {
                let s = decide(&State::new(Wants::Run, from.clone()), &event).unwrap();
                assert_eq!(s.phase, then, "as noted {as_kept}, pieces {pieces}, from {from:?}");
            }
        }
        // Moved where its files are as noted (#517), but file 0 isn't there: Missing files at once, file
        // 0 alone, its pieces at hand or not (#906).
        for pieces in [true, false] {
            let here = Disk { as_kept: true, pieces, ..disk([(0, None), (1, Some(stamp(OTHER, 10)))]) };
            let ended = Event::Observed(Observation::Move(moving::Event::Ended { here: Some(here.clone()), left: BTreeSet::new() }));
            let s = decide(&State::new(Wants::Run, moving.clone()), &ended).unwrap();
            assert_eq!(s.phase, Phase::missing(samples::gone()), "pieces {pieces}");
            // Still missing with none of it known had, and no note, as a cancelled Check leaves it (rules 5, 7).
            let mut here = here;
            here.files.get_mut(&0).unwrap().file.progress_bytes = 0;
            let ended = Event::Observed(Observation::Move(moving::Event::Ended { here: Some(here), left: BTreeSet::new() }));
            let s = decide(&State::new(Wants::Run, moving.clone()), &ended).unwrap();
            let Phase::FilesDontMatch { files, gone, .. } = s.phase else { panic!("missing files, pieces {pieces}") };
            assert_eq!((files, gone.into_keys().collect::<Vec<_>>()), (BTreeSet::new(), vec![0]), "pieces {pieces}");
        }
    }

    /// #857: a file the Move left at the old place isn't missing at the new one; the rest stay missing,
    /// and with none left missing it's checked there.
    #[test]
    fn a_file_a_move_left_behind_isnt_missing_at_the_new_place() {
        let was = Phase::missing(BTreeMap::from([(0, gone_as()), (2, gone_as())]));
        let finished = moving::Stage::RemovingOld { adopted: BTreeSet::new() };
        // Left behind, file 0 has no note and nothing had: not missing by itself.
        let mut here = disk([(0, None), (1, Some(stamp(OTHER, 10))), (2, None)]);
        here.files.get_mut(&0).unwrap().file.progress_bytes = 0;
        let Phase::FilesDontMatch { files, gone, .. } = moved(&was, &finished, Some(&here), &BTreeSet::from([0])) else {
            panic!("Missing files")
        };
        assert_eq!((files, gone.into_keys().collect::<Vec<_>>()), (BTreeSet::new(), vec![2]));
        let mut here = disk([(0, None), (1, Some(stamp(OTHER, 10))), (2, Some(stamp(OTHER, 10)))]);
        here.files.get_mut(&0).unwrap().file.progress_bytes = 0;
        assert_eq!(moved(&was, &finished, Some(&here), &BTreeSet::from([0, 2])), check_due());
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

    /// What clients see of one Ready, or Moving, by what's wanted and whether it has every file it's
    /// getting: a seeding limit it stopped at shows only while it's whole, and a Move keeps it.
    #[test]
    fn a_status_says_whats_wanted_and_a_limit_while_its_whole() {
        for s in State::every() {
            for complete in [false, true] {
                let limit = match s.wants {
                    Wants::Seeded { reached } if complete => Some(reached),
                    Wants::Run | Wants::Stop | Wants::Seeded { .. } => None,
                };
                let shown = match (&s.phase, s.wants) {
                    (Phase::Ready, Wants::Run) => Some(if complete { Status::Seeding } else { Status::Downloading }),
                    (Phase::Ready, Wants::Stop | Wants::Seeded { .. }) => {
                        Some(if complete { Status::Done { reached: limit } } else { Status::Paused })
                    }
                    (Phase::Moving { stage: moving::Stage::Copying { done, total }, .. }, _) => {
                        Some(Status::Moving { done: *done, total: *total, reached: limit })
                    }
                    (Phase::Moving { .. }, _) => Some(Status::Moving { done: 0, total: 0, reached: limit }),
                    _ => continue,
                };
                assert_eq!(s.status(complete), shown, "{s:?}, complete: {complete}");
            }
        }
    }

    /// Every state × action: what it answers, in exactly one row with its property.
    #[test]
    fn every_action_is_answered_as_its_row_says() {
        type AnswerRow = machine::Row<State, Action, Answer>;
        let rows: [AnswerRow; 5] = [
            AnswerRow {
                says: "Open and Reveal do something while the files are on disk to see (files that don't match too), Reveal also while they're missing (what's left, else the destination) and Open nothing, and are refused as a command would be otherwise (while they go to the Trash, too)",
                when: |_, a| matches!(a, Action::Open | Action::Reveal),
                then: |s, a, r| match &s.phase {
                    Phase::CheckDue { .. }
                    | Phase::Checking { .. }
                    | Phase::Ready
                    | Phase::Unchecked
                    | Phase::Error { .. }
                    | Phase::DeleteFailed { away: None, .. } => *r == Answer::Does,
                    Phase::FilesDontMatch { files, .. } if !files.is_empty() => *r == Answer::Does,
                    Phase::FilesDontMatch { .. } if *a == Action::Reveal => *r == Answer::Does,
                    Phase::FilesDontMatch { .. } => *r == Answer::DoesNothing { why: Why::FilesMissing },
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
                says: "Resume where files don't match does something: it's offered, and asks (rule 4) or checks (rule 2)",
                when: |s, a| asks(s, a),
                then: |_, _, r| *r == Answer::Does,
            },
            AnswerRow {
                says: "a command refused is answered with the refusal the command gets",
                when: |s, a| {
                    !matches!(a, Action::Open | Action::Reveal)
                        && !asks(s, a)
                        && !(*a == Action::Delete && matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. }))
                        && decide(s, &Event::Command(*a)).is_err()
                },
                then: |s, a, r| *r == Answer::Refused { why: decide(s, &Event::Command(*a)).unwrap_err() },
            },
            AnswerRow {
                says: "a command answered Ok does something if it changes the torrent or the actor carries it out, else nothing, saying it's already so",
                when: |s, a| {
                    !matches!(a, Action::Open | Action::Reveal)
                        && !asks(s, a)
                        && !(*a == Action::Delete && matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. }))
                        && decide(s, &Event::Command(*a)).is_ok()
                },
                then: |s, a, r| {
                    let n = decide(s, &Event::Command(*a)).unwrap();
                    match (
                        n != *s
                            || matches!(
                                a,
                                Action::SetPriority
                                    | Action::TrashFiles
                                    | Action::Remove
                                    | Action::Delete
                                    | Action::Move
                                    | Action::Rename
                                    | Action::PlaceFiles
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
        type NextRow = machine::Row<State, Librqbit, Option<Do>>;
        let rows: [NextRow; 9] = [
            NextRow {
                says: "a check due is added again, unless librqbit is checking it already",
                when: |s, _| matches!(s.phase, Phase::CheckDue { .. }),
                then: |_, lib, todo| *todo == (*lib != Librqbit::Checking).then_some(Do::AddAgain),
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
                            (wants, Librqbit::Stopped) if wants.runs() => Some(Do::Start),
                            (wants, Librqbit::Running) if !wants.runs() => Some(Do::Stop),
                            _ => None,
                        }
                },
            },
            NextRow {
                says: "one whose files are gone, or partly in the Trash, is stopped if it runs, whatever is wanted; \
                       the check librqbit does by itself (restoring it) is never stopped: only a check cancelled is",
                when: |s, _| matches!(s.phase, Phase::FilesDontMatch { .. } | Phase::DeleteFailed { .. }),
                then: |_, lib, todo| *todo == (*lib == Librqbit::Running).then_some(Do::Stop),
            },
            NextRow {
                says: "one whose destination is away is stopped, running or checking, whatever is wanted: nothing is read or \
                       written there (the engine takes it out), and it's checked again once it's back (#316)",
                when: |s, _| matches!(s.phase, Phase::DestinationUnavailable { .. }),
                then: |_, lib, todo| *todo == matches!(lib, Librqbit::Running | Librqbit::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "one not checked is stopped, whatever is wanted: that's what ends a check under way; one halted already isn't",
                when: |s, _| unchecked(&s.phase),
                then: |_, lib, todo| *todo == matches!(lib, Librqbit::Running | Librqbit::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "one being deleted is stopped, running or checking: its files are on their way to the Trash",
                when: |s, _| matches!(s.phase, Phase::Deleting { .. }),
                then: |_, lib, todo| *todo == matches!(lib, Librqbit::Running | Librqbit::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "one moving is stopped, running or checking: librqbit lets go of its files",
                when: |s, _| matches!(s.phase, Phase::Moving { .. }),
                then: |_, lib, todo| *todo == matches!(lib, Librqbit::Running | Librqbit::Checking).then_some(Do::Stop),
            },
            NextRow {
                says: "without info, in error until Resume or Check, or deleted, nothing is done",
                when: |s, _| matches!(s.phase, Phase::FetchingInfo | Phase::FetchFailed { .. } | Phase::Error { .. } | Phase::Deleted),
                then: |_, _, todo| todo.is_none(),
            },
        ];
        table(<Torrent as machine::Machine>::next, &rows, &[]);
    }

    /// What the person's Check or Resume keeps to put back at a Cancel check (rule 5): every phase.
    #[test]
    fn a_check_the_person_asks_for_keeps_where_it_came_from() {
        for phase in Phase::every() {
            let kept = check_from(&phase);
            match &phase {
                Phase::Ready | Phase::Unchecked | Phase::FilesDontMatch { .. } | Phase::Error { .. } => assert_eq!(kept, phase),
                _ => assert_eq!(kept, Phase::Unchecked, "{phase:?}"),
            }
        }
    }

    /// A check Phantom starts itself, or librqbit does, is cancelled to Unchecked; the person's to where it was.
    #[test]
    fn a_cancelled_check_is_put_back_as_it_was() {
        let cancel = Event::Command(Action::CancelCheck);
        for wants in super::samples::wants() {
            for from in [Phase::Ready, Phase::Unchecked, Phase::missing(super::samples::gone()), Phase::Error { failure: Broke::DiskFull }]
            {
                let asked = decide(&State::new(wants, from.clone()), &Event::Command(Action::Check)).unwrap();
                let checking = decide(&asked, &Event::Observed(Observation::AddedAgain)).unwrap();
                assert_eq!(decide(&checking, &cancel), Ok(State::new(wants, from.clone())), "{from:?}");
            }
            let own = decide(&State::new(wants, Phase::Ready), &Event::Observed(Observation::Checking)).unwrap();
            assert_eq!(decide(&own, &cancel).map(|s| s.phase), Ok(Phase::Unchecked));
        }
    }
}

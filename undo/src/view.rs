//! What clients see of the torrents as their steps make them (#190, ADR 0008's *Steps and lanes*):
//! one fold, the engine's and the GUI's fake's. Each torrent's row is folded from what it is now
//! through the steps on its lane, in turn, each by its part on that torrent (a step of a selection
//! has one per torrent, #235):
//!
//! | Step | Step phase | Its row |
//! |---|---|---|
//! | a Remove, a Delete | queued, running | not listed |
//! | a Remove, a Delete | aborting | listed as it was, while what it did is rolled back |
//! | a Move to Trash | queued, running | its files Off (they are already, once it's carried out) |
//! | a Move to Trash | aborting | its files back to the priorities they had |
//! | a priority change (#1032) | queued, running | done already, as a command is: its files' priorities set |
//! | a priority change | aborting | as it is: what it changed is rolled back by its undo |
//! | a Rename, or its undo | any | as it is: its name follows its files, once they're renamed |
//! | an undo bringing its torrent back | any | listed as it was, until it's back |
//! | an undo of a Move to Trash, or of a priority change | any | its files back to the priorities they had |
//! | an undo's part, or an aborted action's that changed something | any, aborting | being put back: what it would do is refused, and nothing waits for it (#468); behind a Move of it, refused as the Move's (Moving) |
//! | a Move waiting its turn (on no lane yet, or queued on its lane) | any | Waiting to move, its rates as they are (it runs meanwhile): its Move is refused, Cancel move is offered (#270); nothing else of it is shown done, as it's judged at its turn |
//! | a command | queued, running | done already: its lifecycle as the command leaves it (a check due under way), a priority set |
//! | an action's part over, its other parts running | running | as that part left it |
//! | an undo's part over, its other parts running | running | on its torrent's lane no more: as it is (#468) |
//! | an action's part over that changed something, its other parts running | aborting | as its rollback there will leave it |
//!
//! The adapter ([`Torrents`]) says what each torrent is now and what each step kept; the fold
//! decides the rest. A command for a torrent is judged on its row: not listed, it's refused as not
//! in the list; being put back ([`put_back_why`]), every command is refused, whatever its row says.

use std::collections::{BTreeMap, BTreeSet};

use proto::{Answer, Priority, TorrentCommand, TorrentInfo, TorrentRefusal};

use super::{Part, Serial, State as Machine, StepPhase, TorrentId, What};
use lifecycle::{Event, State};

/// What clients see of a torrent.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown<'a> {
    /// Listed as it was when a step kept it (an undo bringing it back, an aborted Remove or Delete),
    /// until it's back; none: as it is.
    pub was: Option<&'a TorrentInfo>,
    /// Its files' priorities as the steps on its lane make them, where they change them.
    pub priorities: BTreeMap<usize, Priority>,
    /// Its lifecycle as the steps on its lane will leave it, the commands waiting there carried
    /// out: what its status and actions show. None: its row's own.
    pub state: Option<State>,
    /// Its Move waits its turn: it hasn't started (#270).
    pub waiting: bool,
    /// An undo is putting it back: why its commands are refused meanwhile ([`put_back_why`]).
    pub put_back: Option<TorrentRefusal>,
}

/// A torrent as a step kept it, and the lifecycle it shows meanwhile (none: its row's own).
#[derive(Debug, Clone, PartialEq)]
pub struct Was<'a> {
    pub info: &'a TorrentInfo,
    pub state: Option<State>,
}

/// What an action on a torrent's lane is to its row.
#[derive(Debug, Clone, PartialEq)]
pub enum Acting<'a> {
    /// A Remove or a Delete: off the list; aborted, listed as it `was` (if kept) while it's rolled back.
    Leaves { was: Option<Was<'a>> },
    /// A Move to Trash of the files `asked`, which had the priorities `previous` once it started.
    Trashes { asked: &'a [usize], previous: Vec<(usize, Priority)> },
    /// A Rename (#331): as it is, Moving while it's renamed, with its new name once it is.
    Renames,
    /// A priority change (#1032) of the files `asked`: done already, as the command is.
    Sets { asked: &'a [usize], priority: Priority },
}

/// What an undo on a torrent's lane is to its row.
#[derive(Debug, Clone, PartialEq)]
pub enum Undoing<'a> {
    /// It brings its torrent back: listed as it `was` (if kept) until it's back.
    BringsBack { was: Option<Was<'a>> },
    /// It puts back a Move to Trash, or a priority change: its files get the priorities `previous`.
    Restores { previous: Vec<(usize, Priority)> },
    /// It renames its torrent back: as it is.
    Renames,
}

/// The adapter's side: the torrents as they are, and what its steps (actions `R`, undos of `E`) kept.
pub trait Torrents<R, E> {
    /// The torrents in the list, by id.
    fn ids(&self) -> BTreeSet<TorrentId>;
    /// Torrent `id`'s lifecycle as it is, if it's listed (not gone from the list nor being deleted).
    fn now(&self, id: TorrentId) -> Option<State>;
    /// Torrent `id`'s row as it is, with these `priorities` where they change its files', and the
    /// status and actions `state` gives it (none: its own).
    fn row(&self, id: TorrentId, priorities: &BTreeMap<usize, Priority>, state: Option<&State>) -> Option<TorrentInfo>;
    fn acting<'a>(&'a self, action: &'a R) -> Acting<'a>;
    fn undoing<'a>(&'a self, entry: &'a E) -> Undoing<'a>;
}

/// What clients see of torrent `id`, the steps of `machine` on its lane folded in: none while it
/// isn't listed.
pub fn shown<'a, R, E, T: Torrents<R, E>>(torrents: &'a T, machine: &'a Machine<R, E, TorrentCommand>, id: TorrentId) -> Option<Shown<'a>> {
    let mut shown =
        torrents.now(id).map(|now| Shown { was: None, priorities: BTreeMap::new(), state: Some(now), waiting: false, put_back: None });
    let back = |was: Option<Was<'a>>| {
        was.map(|w| Shown { was: Some(w.info), priorities: BTreeMap::new(), state: w.state, waiting: false, put_back: None })
    };
    for (_, step) in machine.lane(id) {
        match (&step.what, step.phase) {
            (What::Action(parts), phase) => match (parts.get(&id), phase) {
                (Some(Part::Doing(action)), phase) => match (torrents.acting(action), phase) {
                    (Acting::Leaves { .. }, StepPhase::Queued | StepPhase::Running) => shown = None,
                    (Acting::Leaves { was }, StepPhase::Aborting) => shown = back(was).or(shown),
                    // Under way, its files are Off already, or will be as soon as the adapter starts it
                    // (it may hold a step while something no client asked runs on the torrent).
                    (Acting::Trashes { asked, .. }, StepPhase::Queued | StepPhase::Running) => {
                        set(&mut shown, asked.iter().map(|i| (*i, Priority::Off)))
                    }
                    (Acting::Trashes { previous, .. }, StepPhase::Aborting) => set(&mut shown, previous),
                    (Acting::Sets { asked, priority }, StepPhase::Queued | StepPhase::Running) => {
                        done(&mut shown, &TorrentCommand::SetPriority { files: asked.to_vec(), priority })
                    }
                    (Acting::Renames, StepPhase::Queued | StepPhase::Running | StepPhase::Aborting)
                    | (Acting::Sets { .. }, StepPhase::Aborting) => {}
                },
                // Its part here is over while others run: aborted, it's rolled back here too.
                (Some(Part::Over(Some(entry))), StepPhase::Aborting) => undo(&mut shown, torrents.undoing(entry)),
                // Otherwise it's as that part left it.
                (Some(Part::Over(Some(_))), StepPhase::Queued | StepPhase::Running) | (Some(Part::Over(None)) | None, _) => {}
            },
            (What::Undo { parts, .. }, _) => match parts.get(&id) {
                Some(Part::Doing(entry)) => undo(&mut shown, torrents.undoing(entry)),
                // Once it's back that part is over, and it's shown as it is.
                Some(Part::Over(_)) | None => {}
            },
            // Shown done already: its outcome is known, whether it waits its turn or the adapter holds
            // it as it starts (while something no client asked runs on the torrent): a command is
            // otherwise carried out at once. If it fails once it's carried out, the row follows, and
            // its client hears why.
            // A Move at its turn that hasn't started is judged then: nothing of it is done yet.
            (What::Command(_), StepPhase::Queued) if step.alone() => {}
            (What::Command(command), StepPhase::Queued | StepPhase::Running) => done(&mut shown, command),
            (What::Command(_), StepPhase::Aborting) => {}
        }
    }
    // A Move waiting its turn is on no lane till then (`undo`'s `promote`).
    if let Some(shown) = &mut shown {
        shown.waiting = machine.waiting(id).is_some();
        shown.put_back = put_back_why(machine, id);
    }
    shown
}

/// Why torrent `id`'s commands are refused while an undo puts it back (#468), if one does: its part
/// of an undo isn't over, or an aborted action's part changed it and is still to be rolled back.
/// Nothing waits for that: each of its commands is refused meanwhile, so none runs behind the
/// put-back, and it's free once its own part is over, whatever the undo's other torrents do. As
/// being put back, but for an undo behind a Move of it on its lane (one of a Move to Trash, which
/// the Move will leave refused as moved): refused as that Move's, Moving (Waiting to move while it
/// waits there), for as long as the Move runs.
pub fn put_back_why<R, E, C: Serial>(machine: &Machine<R, E, C>, id: TorrentId) -> Option<TorrentRefusal> {
    let mut moving = None;
    for (_, step) in machine.lane(id) {
        let putting_back = match (&step.what, step.phase) {
            (What::Undo { parts, .. }, _) => matches!(parts.get(&id), Some(Part::Doing(_))),
            (What::Action(parts), StepPhase::Aborting) => matches!(parts.get(&id), Some(Part::Doing(_) | Part::Over(Some(_)))),
            (What::Command(command), phase) => {
                if command.serial() && moving.is_none() {
                    moving = Some(phase);
                }
                false
            }
            (What::Action(_), StepPhase::Queued | StepPhase::Running) => false,
        };
        if putting_back {
            return Some(match moving {
                None => TorrentRefusal::BeingPutBack,
                Some(StepPhase::Queued) => TorrentRefusal::WaitingToMove,
                Some(StepPhase::Running | StepPhase::Aborting) => TorrentRefusal::Moving,
            });
        }
    }
    None
}

/// Why Cancel move of torrent `id` is refused, `listed` if clients see it; none: its Move waits its
/// turn, and the shell dequeues it ([`Command::Dequeue`](super::Command::Dequeue)). Behind a Move
/// waiting on its lane, an undo leaves that Move to cancel. The engine's and the fake's.
pub fn cancel_move_refusal<R, E, C: Serial>(machine: &Machine<R, E, C>, listed: bool, id: TorrentId) -> Option<TorrentRefusal> {
    match (listed, put_back_why(machine, id)) {
        (false, _) => Some(TorrentRefusal::NotInList),
        (true, Some(TorrentRefusal::BeingPutBack)) => Some(TorrentRefusal::BeingPutBack),
        (true, _) if machine.waiting(id).is_some() => None,
        (true, _) => Some(TorrentRefusal::NotWaitingToMove),
    }
}

/// Torrent `id`'s row as clients see it, if they do.
pub fn listed<R, E, T: Torrents<R, E>>(torrents: &T, machine: &Machine<R, E, TorrentCommand>, id: TorrentId) -> Option<TorrentInfo> {
    let shown = shown(torrents, machine, id)?;
    let info = match shown.was {
        Some(was) => seen_as(was.clone(), shown.state.as_ref()),
        None => torrents.row(id, &shown.priorities, shown.state.as_ref())?,
    };
    let info = if shown.waiting { waits(info) } else { info };
    Some(match shown.put_back {
        Some(why) => put_back(info, why),
        None => info,
    })
}

/// `info` as it's shown while an undo puts it back (#468): what it would do is refused for `why`
/// ([`put_back_why`]), as it's coming back; what it wouldn't do says so as before. Behind a Move
/// waiting there, Cancel move still takes the Move out.
pub fn put_back(mut info: TorrentInfo, why: TorrentRefusal) -> TorrentInfo {
    info.actions = proto::Actions::new(|action| match info.actions.get(action) {
        Answer::Does if action == proto::Action::CancelMove && why != TorrentRefusal::BeingPutBack => Answer::Does,
        Answer::Does => Answer::Refused { why: why.clone() },
        other @ (Answer::DoesNothing { .. } | Answer::Refused { .. }) => other.clone(),
    });
    info
}

/// `info` as it's shown while its Move waits its turn (#270): Waiting to move, with the seeding limit
/// it stopped at, if it did (so Info keeps it), its rates and peers
/// as they are, as it runs meanwhile; its Move is refused (it's in the queue), and Cancel move takes
/// it out.
fn waits(mut info: TorrentInfo) -> TorrentInfo {
    info.status = proto::Status::WaitingToMove { reached: info.status.reached() };
    info.actions.move_to = proto::Answer::Refused { why: proto::TorrentRefusal::WaitingToMove };
    info.actions.cancel_move = proto::Answer::Does;
    info
}

/// Every row clients see, by id: the torrents in the list and those an undo is bringing back.
pub fn listing<R, E, T: Torrents<R, E>>(torrents: &T, machine: &Machine<R, E, TorrentCommand>) -> Vec<TorrentInfo> {
    let mut ids = torrents.ids();
    ids.extend(machine.lanes.keys());
    ids.into_iter().filter_map(|id| listed(torrents, machine, id)).collect()
}

/// `info` with the status and actions `state` gives it, if known: a status librqbit isn't in yet
/// has no rates or peers, and a halted one no progress number.
pub fn seen_as(mut info: TorrentInfo, state: Option<&State>) -> TorrentInfo {
    if let Some(state) = state {
        let complete = info.content.is_some_and(|c| c.complete());
        if let Some(status) = state.status(complete).filter(|s| *s != info.status) {
            (info.download_bytes_per_sec, info.upload_bytes_per_sec, info.live_peers) = (0, 0, 0);
            info.status = status;
        }
        if let (Some(c), Some(_)) = (&mut info.content, state.halted()) {
            c.progress_bytes = None;
        }
        info.actions = state.actions();
    }
    info
}

/// What a command does to the row, shown done already: the lifecycle it leaves, the priorities it sets.
fn done(shown: &mut Option<Shown<'_>>, command: &TorrentCommand) {
    let Some(shown) = shown else { return };
    if let Some(mut next) = shown.state.as_ref().and_then(|s| lifecycle::decide(s, &Event::Command(command.action())).ok()) {
        // A check due is under way as soon as it runs: the adapter hands it to librqbit then. So it
        // can be cancelled, as it shows.
        if let lifecycle::Phase::CheckDue { was } = next.phase {
            next.phase = lifecycle::Phase::Checking { was };
        }
        shown.state = Some(next);
    }
    if let TorrentCommand::SetPriority { files, priority } = command {
        shown.priorities.extend(files.iter().map(|i| (*i, *priority)));
    }
}

/// What an undo of a part does to the row: back as it was until it's back, or its files' priorities.
fn undo<'a>(shown: &mut Option<Shown<'a>>, undoing: Undoing<'a>) {
    match undoing {
        Undoing::BringsBack { was } => {
            if let Some(w) = was {
                *shown = Some(Shown { was: Some(w.info), priorities: BTreeMap::new(), state: w.state, waiting: false, put_back: None });
            }
        }
        Undoing::Restores { previous } => set(shown, previous),
        Undoing::Renames => {}
    }
}

fn set(shown: &mut Option<Shown<'_>>, priorities: impl IntoIterator<Item = (usize, Priority)>) {
    if let Some(shown) = shown {
        shown.priorities.extend(priorities);
    }
}

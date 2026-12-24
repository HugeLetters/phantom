//! Undo's machine (#150, #190, [ADR 0008]): one pure machine, as the lifecycle is, holding the undo
//! stack, which decides which step a ⌘Z takes, and a lane per torrent, which decides when steps run.
//!
//! A **step** is an action (a Remove, a Delete, a Move to Trash, a Rename, a Place or a priority
//! change, #1032), an undo, or another command for
//! a torrent. It goes into the lane of every torrent it touches, all at once, as it arrives (a
//! Move only at its turn, below), so lanes that share steps always agree on their order; it runs
//! once it's first in all of them. An
//! action also goes on the stack as it arrives, in the order the commands came, so which step a ⌘Z
//! takes never depends on timing; only the work overlaps, and only across torrents. One press is
//! one step (#235): a Remove or a Delete of a selection is one action, with a **part** per torrent,
//! one entry on the stack, and one ⌘Z takes all of it back.
//!
//! A step is `Queued`, then `Running` once it's first in all its lanes (the actor starts each
//! part), then over once every part is: an action is `Committed` with what undoes each part that
//! changed something (it stays on the stack: one that failed in part holds what did happen), or
//! `Gone` if none did; an undo or a command just ends. ⌘Z on the action on top: one queued is gone
//! at once; one running is `Aborting` (each part ends after the item in flight, or, one a ⌘Z waits
//! for (a Move to Trash), runs to its end; then what they did is rolled back in its place
//! in its lanes); one committed gets its undo, a new step, in the
//! lanes of the torrents it changed. An action rolled back, or whose undo couldn't be carried out,
//! is gone from the stack: no Undo ever waits for another action.
//!
//! The actor does the file moves and reports them, part by part: [`Observed::Moved`] (written
//! ahead), then [`Observed::ActionOver`], [`Observed::UndoOver`] or [`Observed::CommandOver`]. [`next`] says which parts to start
//! now, and which steps to abort. A stop drops what waits but the undos ([`Observed::Stopping`]);
//! the next start drops it too, after a crash, and the actions that were running are ended from
//! their log ([`Observed::Restarted`]). What a crash cut short leaves nothing to undo: an undo
//! under way or waiting is gone, and so are the entries of every torrent an action or an undo was
//! under way on (rule 9). (A crash itself is no event: the machine goes with the process.)
//!
//! | Step | Event | Becomes |
//! |---|---|---|
//! | none (the stack empty) | Undo | refused: Nothing |
//! | an action queued, on top | Undo | gone |
//! | an action running, on top | Undo | aborting, off the stack (stopped after the item in flight; one a ⌘Z waits for, a Move to Trash, runs to its end: ADR 0015) |
//! | an action committed, on top | Undo | off the stack; its undo arrives, a part per torrent it changed |
//! | a command that runs alone (a Move) queued | Dequeue | gone; it never started |
//! | none of the torrent's waiting | Dequeue | refused: NotWaiting |
//! | any | Arrived | queued in each of its lanes (an action on the stack too, past [`DEPTH`] the oldest off it), running if first in all; an action of no torrent is nothing; a command that runs alone, on no lane till its turn; a command that ends its torrent's chain (a Move, a Replace), every entry of that torrent off the stack (left: changed) |
//! | an action's part running or aborting | Moved(r) | that part holding `r` |
//! | an action's part running or aborting | ActionOver(e) | that part over, with `e` (none: it changed nothing) |
//! | an action running, every part over | | committed with what its parts hold, in its place on the stack; none: gone (left: dropped) |
//! | an action aborting, every part over | | rolled back: its undo, of what its parts hold, running in its place, under its seq; none: gone (left: undone) |
//! | an undo's part running | UndoOver(Ok(stayed)), UndoOver(Err(why)) | that part over: back (but what stayed in the Trash), or refused for `why`; out of its torrent's lane, so what's next there runs (#468) |
//! | an undo, every part over | | over; its action left: undone if a part came back (with each part refused, and why: #235, and what stayed in the Trash), else refused for the first part's `why` |
//! | a command running | CommandOver | over |
//! | a part queued, over, or not the step's; news of another kind of step's end; an undo's or a command's (Moved) | Moved, ActionOver, UndoOver, CommandOver | as it was |
//! | any | Stopping | the actions and commands queued gone |
//! | any | Restarting | no command that runs alone joins its lane any more; one queued there leaves it |
//! | any | Restarted(touched) | the actions and commands queued, and the commands running, gone; each undo, queued or running, gone (its action left: dropped); each committed entry without its parts on the torrents `touched` or under way in an action or an undo, one left with none off the stack (left: dropped); commands that run alone join their lanes again |
//!
//! After each, a command that runs alone (a Move, #270) joins its lane at its turn: once every
//! older one has ended (the Moves of a selection go one after another, in order), and not while an
//! engine restart for new settings waits for what's under way (`Restarting`). Till then it's on no
//! lane, so what comes for its torrent meanwhile runs as it would without it: a Move waiting its
//! turn holds no lane. Then every step first in all its lanes is running.
//!
//! **A torrent's entries are a chain** (#1032): newest first, each undone before the one under it,
//! which then finds its torrent as it left it. Only a Move of the whole torrent and Replace end the
//! chain: as one arrives, every entry of its torrent leaves the stack, an
//! entry of several torrents whole, and none comes back if it's cancelled later. Nothing else drops
//! an entry for what came after it: a priority change, a Rename, a Place, or what Phantom does on its
//! own.
//!
//! **Why an entry left the stack** (#200) is kept as it happens, in `left`, the last
//! [`Left::KEPT`](proto::Left::KEPT), for clients to read: undone (its undo finished, or a ⌘Z took
//! it before it ran or while it ran), refused (its undo was), aged (past [`DEPTH`]), changed (a
//! Move or a Replace of its torrent came) or dropped (it changed nothing, a stop dropped it, or a crash cut short what it or its torrent was doing).
//!
//! [ADR 0008]: ../../docs/adr/0008-undo-is-inverse-commands-in-the-service.md

#![deny(clippy::wildcard_enum_match_arm)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use proto::{CantUndo, Leave, Left, TorrentCommand, TorrentId, UndoAction};
use serde::{Deserialize, Serialize};

mod answers;
pub mod view;

pub use answers::Tally;

pub use proto::UNDO_DEPTH as DEPTH;

/// The seqs and the torrent ids a list read from disk may hold ([`State::loaded`]): each leaves room
/// for the ones given after it. Seqs are numbered from the clock, in nanoseconds; ids count up from 0.
const MAX_SEQ: u64 = i64::MAX as u64;
const MAX_ID: TorrentId = u32::MAX as TorrentId;

/// What the machine needs of what a step holds of one torrent: an action's part under way, or what
/// undoes it there (the entry).
pub trait Holds: Clone {
    /// Of this torrent's part, what it does and the torrent, as clients name it: what a refusal of
    /// undoing it says (#235).
    fn named(&self) -> (UndoAction, proto::Named);

    /// Whether it holds what carrying it out on torrent `t` relies on ([`State::loaded`]).
    fn fits(&self, t: TorrentId) -> bool {
        self.named().1.id == t
    }
}

/// What `command` is on the undo stack; none: it can't be undone.
pub fn action_of(command: &TorrentCommand) -> Option<UndoAction> {
    match command {
        TorrentCommand::Remove => Some(UndoAction::Remove),
        TorrentCommand::Delete => Some(UndoAction::Delete),
        TorrentCommand::TrashFiles { files } => Some(UndoAction::TrashFiles { count: files.len() }),
        TorrentCommand::Rename { .. } => Some(UndoAction::Rename),
        TorrentCommand::PlaceFiles { to, .. } => Some(UndoAction::PlaceFiles { count: to.len() }),
        // A priority change is a step of its own on the stack (#1032).
        TorrentCommand::SetPriority { files, .. } => Some(UndoAction::SetPriority { count: files.len() }),
        TorrentCommand::Pause
        | TorrentCommand::Resume
        | TorrentCommand::Check
        | TorrentCommand::CancelCheck
        | TorrentCommand::Move { .. }
        | TorrentCommand::CancelMove
        | TorrentCommand::Replace { .. } => None,
    }
}

/// Whether `command` runs alone among those that do: a Move (#270) starts only once every one before
/// it, of any torrent, has ended, so the Moves of a selection run one after another, in the order
/// they came.
fn runs_alone(command: &TorrentCommand) -> bool {
    matches!(command, TorrentCommand::Move { .. })
}

/// Whether `command` ends its torrent's chain (#1032): a Move of the whole torrent, or Replace. As it
/// arrives, every entry of the torrent leaves the stack: what they'd put back no longer fits where
/// the torrent's files are, or what's at its paths.
fn ends_chain(command: &TorrentCommand) -> bool {
    matches!(command, TorrentCommand::Move { .. } | TorrentCommand::Replace { .. })
}

/// What a step is.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum What<R, E> {
    /// A Remove, Delete or Move to Trash, a part per torrent it touches: holding `R` while that
    /// part runs (what it did so far), then what undoes it there (none: it changed nothing there).
    Action(BTreeMap<TorrentId, Part<R, Option<E>>>),
    /// Putting back what action `of` did, a part per torrent it changed: `E` while that part runs,
    /// then how it went. An Undo of it once committed, or its rollback once aborted.
    Undo { of: u64, parts: BTreeMap<TorrentId, Part<E, Undid>> },
    /// Any other command, for one torrent, which waits its turn there and is on no stack.
    Command(TorrentCommand),
}

/// A step's work on one of its torrents: under way, holding `T`, or over, as `O` says.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Part<T, O> {
    Doing(T),
    Over(O),
}

impl<T, O> Part<T, O> {
    /// What it holds while it's under way.
    pub fn doing(&self) -> Option<&T> {
        match self {
            Part::Doing(t) => Some(t),
            Part::Over(_) => None,
        }
    }
}

/// How an undo's part ended.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Undid {
    /// Its torrent, or its files, are back, but `stayed`.
    Back {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stayed: Vec<proto::InTrash>,
    },
    /// Refused: that torrent, what it undid of it, and why.
    Refused { not: proto::NotBack },
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StepPhase {
    Queued,
    Running,
    /// An action running whose ⌘Z came: it ends after the item in flight (a Move to Trash's, at its
    /// end: ADR 0015), then is rolled back.
    Aborting,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Step<R, E> {
    /// The torrents it touches: it's in each one's lane. An action's or an undo's are its parts'.
    pub torrents: BTreeSet<TorrentId>,
    pub what: What<R, E>,
    pub phase: StepPhase,
}

impl<R, E> Step<R, E> {
    /// Whether its part on torrent `t` is under way: a command's while it runs.
    fn doing(&self, t: TorrentId) -> bool {
        let doing = match &self.what {
            What::Action(parts) => matches!(parts.get(&t), Some(Part::Doing(_))),
            What::Undo { parts, .. } => matches!(parts.get(&t), Some(Part::Doing(_))),
            What::Command(_) => self.torrents.contains(&t),
        };
        doing && self.phase != StepPhase::Queued
    }

    /// Its parts under way, by torrent: none while it's queued.
    fn underway(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.torrents.iter().copied().filter(|t| self.doing(*t))
    }

    /// The torrents whose lanes it's in: all it touches, but an undo's whose part there is over.
    /// Each torrent of an undo is free once its own part is (#468): what comes for it next needn't
    /// wait for another torrent's put-back.
    fn in_lanes(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.torrents.iter().copied().filter(|t| match &self.what {
            What::Undo { parts, .. } => matches!(parts.get(t), Some(Part::Doing(_))),
            What::Action(_) | What::Command(_) => true,
        })
    }

    /// Whether a ⌘Z that took it while it ran stops it: an action with a part under way that isn't
    /// waited for. A ⌘Z waits for a Move to Trash rather than stopping it after the item in flight
    /// (ADR 0015): it runs to its end, and then its undo runs in its place, as an aborted action's
    /// rollback does.
    fn stopped(&self) -> bool
    where
        R: Holds,
    {
        let waited_for = |r: &R| matches!(r.named().0, UndoAction::TrashFiles { .. });
        match &self.what {
            What::Action(parts) => parts.values().filter_map(Part::doing).any(|r| !waited_for(r)),
            What::Undo { .. } | What::Command(_) => false,
        }
    }

    /// Whether it's a command that runs alone, a Move (#270).
    pub fn alone(&self) -> bool {
        matches!(&self.what, What::Command(c) if runs_alone(c))
    }
}

/// An action on the undo stack: its step and, once committed, what undoes it on each torrent it
/// changed (until then its step is in `steps`). Its torrents are its parts' ([`State::torrents_of`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Pressed<E> {
    pub seq: u64,
    pub done: Option<BTreeMap<TorrentId, E>>,
}

/// What's kept of a [`State`] across a start, as saved and as loaded ([`State::kept`],
/// [`State::restored`]): the rest follows from it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Kept<R, E> {
    /// The actions, oldest first.
    pub stack: Vec<Pressed<E>>,
    /// Every step not over, by seq.
    pub steps: BTreeMap<u64, Step<R, E>>,
    /// Why the entries that left the stack did, oldest first.
    pub left: VecDeque<Left>,
    /// The last seq given.
    pub last: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State<R, E> {
    /// The actions, oldest first, in the order their commands came.
    pub(crate) stack: Vec<Pressed<E>>,
    /// Every step not over, by seq: an action's seq is its place on the stack.
    pub(crate) steps: BTreeMap<u64, Step<R, E>>,
    /// Each torrent's steps, in the order they came: the first runs.
    pub(crate) lanes: BTreeMap<TorrentId, VecDeque<u64>>,
    /// The last seq given: none is given twice.
    pub(crate) last: u64,
    /// Why the entries that left the stack did, oldest first, the last [`Left::KEPT`].
    pub(crate) left: VecDeque<Left>,
    /// An engine restart for new settings is under way: it waits only for what's under way, so no
    /// command that runs alone joins its lane till the engine starts again (ADR 0008).
    pub(crate) restarting: bool,
}

impl<R, E> Default for State<R, E> {
    fn default() -> Self {
        Self { stack: Vec::new(), steps: BTreeMap::new(), lanes: BTreeMap::new(), last: 0, left: VecDeque::new(), restarting: false }
    }
}

impl<R, E> State<R, E> {
    /// What's kept of it across a start.
    pub fn kept(&self) -> Kept<R, E>
    where
        R: Clone,
        E: Clone,
    {
        Kept { stack: self.stack.clone(), steps: self.steps.clone(), left: self.left.clone(), last: self.last }
    }

    /// The state `kept` across a start: the actions and the steps not over, each step in the lanes of
    /// its torrents in the order they came (an undo's only where its part isn't over), why entries
    /// left, and the last seq given, or a later one on the stack or a step. Past [`DEPTH`] and
    /// [`Left::KEPT`] the oldest are dropped.
    pub fn restored(kept: Kept<R, E>) -> Self {
        let Kept { stack, steps, left, last } = kept;
        let mut state = Self { stack, steps, lanes: BTreeMap::new(), last, left, restarting: false };
        for (seq, step) in &state.steps {
            for t in step.in_lanes() {
                state.lanes.entry(t).or_default().push_back(*seq);
            }
        }
        while state.left.len() > Left::KEPT {
            state.left.pop_front();
        }
        state.last = state.last_seq();
        let over = state.stack.len().saturating_sub(DEPTH);
        state.stack.drain(..over);
        state
    }

    /// The actions, oldest first.
    pub fn stack(&self) -> &[Pressed<E>] {
        &self.stack
    }

    /// Step `seq`, while it isn't over.
    pub fn step(&self, seq: u64) -> Option<&Step<R, E>> {
        self.steps.get(&seq)
    }

    /// Every step not over, by seq.
    pub fn steps(&self) -> impl Iterator<Item = (u64, &Step<R, E>)> {
        self.steps.iter().map(|(seq, step)| (*seq, step))
    }

    /// The steps on torrent `t`'s lane, in their turn: the first runs.
    pub fn lane(&self, t: TorrentId) -> impl Iterator<Item = (u64, &Step<R, E>)> {
        self.lanes.get(&t).into_iter().flatten().filter_map(|seq| Some((*seq, self.steps.get(seq)?)))
    }

    /// Whether no step is on torrent `t`'s lane.
    pub fn idle(&self, t: TorrentId) -> bool {
        !self.lanes.contains_key(&t)
    }

    /// The torrents with a step on their lane.
    pub fn busy(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.lanes.keys().copied()
    }

    /// Why the entries that left the stack did, oldest first.
    pub fn why_left(&self) -> impl Iterator<Item = &Left> {
        self.left.iter()
    }

    /// Whether a Remove or a Delete of torrent `t` waits behind step `seq` on its lane (a Move joins
    /// its lane at its turn, so by place, not by seq): a Move or a Rename waiting for it is
    /// cancelled. The engine's and the fake's.
    pub fn removed_behind(&self, seq: u64, t: TorrentId) -> bool
    where
        R: Holds,
    {
        let removes = |r: &R| matches!(r.named().0, UndoAction::Remove | UndoAction::Delete);
        self.lane(t).skip_while(|(s, _)| *s != seq).skip(1).any(|(_, step)| match &step.what {
            What::Action(parts) => parts.get(&t).and_then(Part::doing).is_some_and(removes),
            What::Undo { .. } | What::Command(_) => false,
        })
    }

    /// The torrents of entry `p`: once committed, those it changed; until then, its step's.
    pub fn torrents_of(&self, p: &Pressed<E>) -> BTreeSet<TorrentId> {
        match &p.done {
            Some(done) => done.keys().copied().collect(),
            None => self.steps.get(&p.seq).map(|s| s.torrents.clone()).unwrap_or_default(),
        }
    }

    /// What a ⌘Z would take now.
    pub fn top(&self) -> Option<&Pressed<E>> {
        self.stack.last()
    }

    /// The last seq given, or on it: a new step's is larger.
    pub fn last_seq(&self) -> u64 {
        self.stack.iter().map(|p| p.seq).chain(self.steps.keys().copied()).fold(self.last, u64::max)
    }

    /// Whether step `seq` is first in each of its lanes.
    fn first_everywhere(&self, seq: u64) -> bool {
        self.steps.get(&seq).is_some_and(|s| s.in_lanes().all(|t| self.lanes.get(&t).and_then(|l| l.front()) == Some(&seq)))
    }

    /// Step `seq`, in each of its lanes, in turn.
    fn enter(&mut self, seq: u64, step: Step<R, E>) {
        for t in &step.torrents {
            self.lanes.entry(*t).or_default().push_back(seq);
        }
        self.steps.insert(seq, step);
    }

    /// Step `seq` is out of the lanes of `torrents`.
    fn out_of(&mut self, seq: u64, torrents: impl IntoIterator<Item = TorrentId>) {
        for t in torrents {
            if let Some(lane) = self.lanes.get_mut(&t) {
                lane.retain(|s| *s != seq);
                if lane.is_empty() {
                    self.lanes.remove(&t);
                }
            }
        }
    }

    /// Step `seq` is over: out of its lanes.
    fn leave(&mut self, seq: u64) {
        if let Some(step) = self.steps.remove(&seq) {
            self.out_of(seq, step.torrents);
        }
    }

    /// Whether step `seq` is in its lanes: every step is, but a command that runs alone before its
    /// turn.
    pub(crate) fn on_lanes(&self, seq: u64) -> bool {
        self.lanes.values().any(|l| l.contains(&seq))
    }

    /// A command that runs alone (a Move) joins its lane at its turn: once no other is on its
    /// lane, the oldest of them; not while the engine restarts for new settings. Then every step
    /// queued and first in all its lanes runs.
    fn promote(&mut self) {
        let alone: Vec<u64> = self.steps.iter().filter(|(_, s)| s.alone()).map(|(seq, _)| *seq).collect();
        if !self.restarting
            && !alone.iter().any(|seq| self.on_lanes(*seq))
            && let Some(seq) = alone.first()
        {
            for t in self.steps[seq].torrents.clone() {
                self.lanes.entry(t).or_default().push_back(*seq);
            }
        }
        let ready: Vec<u64> = self.steps.iter().filter(|(_, s)| s.phase == StepPhase::Queued).map(|(seq, _)| *seq).collect();
        for seq in ready {
            if self.first_everywhere(seq)
                && let Some(step) = self.steps.get_mut(&seq)
            {
                step.phase = StepPhase::Running;
            }
        }
    }

    /// The step of the command that runs alone (a Move) waiting its turn on torrent `t`, if
    /// one does: it hasn't started (on no lane yet, or queued on its lane at its turn).
    pub fn waiting(&self, t: TorrentId) -> Option<u64> {
        self.steps.iter().find(|(_, s)| s.phase == StepPhase::Queued && s.torrents.contains(&t) && s.alone()).map(|(seq, _)| *seq)
    }

    /// Off the stack: action `seq`, which left for `why` (one not on it any more, aged or taken by
    /// a ⌘Z, has said why already).
    fn unstack(&mut self, seq: u64, why: Leave) {
        if self.stack.iter().any(|p| p.seq == seq) {
            self.stack.retain(|p| p.seq != seq);
            self.left(seq, why);
        }
    }

    /// Torrent `t`'s chain ends (#1032): every entry of it leaves the stack, changed, one of
    /// several torrents whole; an action still running goes on, off the stack.
    fn end_chain(&mut self, t: TorrentId) {
        let changed: Vec<u64> = self.stack.iter().filter(|p| self.torrents_of(p).contains(&t)).map(|p| p.seq).collect();
        for seq in changed {
            self.unstack(seq, Leave::Changed);
        }
    }

    /// Action `seq` left the stack for `why`.
    fn left(&mut self, seq: u64, why: Leave) {
        self.left.push_back(Left { seq, why });
        while self.left.len() > Left::KEPT {
            self.left.pop_front();
        }
    }
}

impl<R: Holds, E: Holds> State<R, E> {
    /// [`State::restored`] of a list read from disk, or the first rule it breaks. A list the machine
    /// writes keeps every one, so a list that breaks one is damaged: none of it is used.
    ///
    /// - No seq is past `last`, and no seq nor torrent id is too large to count past.
    /// - The stack's seqs increase. A committed entry has a part and no step; an unfinished one has
    ///   its action's step, which isn't aborting.
    /// - Only an action aborts. An action's or an undo's torrents are its parts', one at least under
    ///   way; a command has one torrent.
    /// - A torrent has one step running or aborting, at most.
    /// - Each part fits its torrent ([`Holds::fits`]).
    pub fn loaded(kept: Kept<R, E>) -> Result<Self, &'static str> {
        match kept.broken() {
            Some(rule) => Err(rule),
            None => Ok(Self::restored(kept)),
        }
    }
}

impl<R: Holds, E: Holds> Kept<R, E> {
    /// The first rule of [`State::loaded`] it breaks.
    fn broken(&self) -> Option<&'static str> {
        let seqs = self.stack.iter().map(|p| p.seq).chain(self.steps.keys().copied());
        if self.last > MAX_SEQ || seqs.into_iter().any(|seq| seq > self.last) {
            return Some("a seq past the last, or no room past it");
        }
        if !self.stack.windows(2).all(|w| w[0].seq < w[1].seq) {
            return Some("the stack's seqs don't increase");
        }
        for p in &self.stack {
            let step = self.steps.get(&p.seq);
            match &p.done {
                Some(done) if done.is_empty() || step.is_some() => return Some("a committed entry with no part, or with a step"),
                Some(done) if !done.iter().all(|(t, e)| *t <= MAX_ID && e.fits(*t)) => return Some("an entry's part doesn't fit"),
                None if !step.is_some_and(|s| matches!(s.what, What::Action(_)) && s.phase != StepPhase::Aborting) => {
                    return Some("an unfinished entry without its action's step");
                }
                Some(_) | None => {}
            }
        }
        let mut busy = BTreeSet::new();
        for step in self.steps.values() {
            if let Some(rule) = step.broken() {
                return Some(rule);
            }
            if step.phase != StepPhase::Queued && !step.in_lanes().all(|t| busy.insert(t)) {
                return Some("two steps under way on a torrent");
            }
        }
        None
    }
}

impl<R: Holds, E: Holds> Step<R, E> {
    /// The first rule of [`State::loaded`] it breaks by itself.
    fn broken(&self) -> Option<&'static str> {
        if self.phase == StepPhase::Aborting && !matches!(self.what, What::Action(_)) {
            return Some("aborting, and not an action");
        }
        if !self.torrents.iter().all(|t| *t <= MAX_ID) {
            return Some("a torrent id with no room past it");
        }
        let (parts_fit, under_way) = match &self.what {
            What::Action(parts) => (
                parts.keys().eq(&self.torrents)
                    && parts.iter().all(|(t, p)| match p {
                        Part::Doing(r) => r.fits(*t),
                        Part::Over(entry) => entry.as_ref().is_none_or(|e| e.fits(*t)),
                    }),
                parts.values().any(|p| p.doing().is_some()),
            ),
            What::Undo { parts, .. } => (
                parts.keys().eq(&self.torrents) && parts.iter().all(|(t, p)| p.doing().is_none_or(|e| e.fits(*t))),
                parts.values().any(|p| p.doing().is_some()),
            ),
            What::Command(_) => (self.torrents.len() == 1, true),
        };
        (!parts_fit || !under_way).then_some("its parts don't fit its torrents, or none is under way")
    }
}

impl<R: Clone, E: Holds> State<R, E> {
    /// Action `seq` once each of its parts is over: committed with what undoes them, gone if none
    /// changed anything; aborted, rolled back in its place on the lanes of the torrents it changed.
    fn conclude_action(&mut self, seq: u64) {
        let Some(step) = self.steps.get(&seq) else { return };
        let What::Action(parts) = &step.what else { return };
        let mut entries = BTreeMap::new();
        for (t, part) in parts {
            match part {
                Part::Doing(_) => return,
                Part::Over(Some(entry)) => drop(entries.insert(*t, entry.clone())),
                Part::Over(None) => {}
            }
        }
        let unchanged: Vec<TorrentId> = step.torrents.iter().copied().filter(|t| !entries.contains_key(t)).collect();
        match (step.phase, entries.is_empty()) {
            // One a ⌘Z took off the stack is undone; one that changed nothing, there was none to undo.
            (StepPhase::Aborting, true) => {
                self.leave(seq);
                self.left(seq, Leave::Undone { refused: Vec::new(), stayed: Vec::new() });
            }
            (StepPhase::Queued | StepPhase::Running, true) => {
                self.leave(seq);
                self.unstack(seq, Leave::Dropped);
            }
            (StepPhase::Aborting, false) => {
                self.out_of(seq, unchanged);
                if let Some(step) = self.steps.get_mut(&seq) {
                    step.torrents = entries.keys().copied().collect();
                    let parts = entries.into_iter().map(|(t, e)| (t, Part::Doing(e))).collect();
                    (step.what, step.phase) = (What::Undo { of: seq, parts }, StepPhase::Running);
                }
            }
            (StepPhase::Queued | StepPhase::Running, false) => {
                self.leave(seq);
                self.commit(seq, entries);
            }
        }
    }

    /// Action `seq` is committed with `entries`, in its place on the stack.
    fn commit(&mut self, seq: u64, entries: BTreeMap<TorrentId, E>) {
        if let Some(p) = self.stack.iter_mut().find(|p| p.seq == seq) {
            p.done = Some(entries);
        }
    }

    /// Action `seq`'s part on torrent `t` is over, with what undoes it (none: it changed nothing).
    fn action_part_over(&mut self, seq: u64, t: TorrentId, entry: Option<E>) {
        if let Some(Step { what: What::Action(parts), .. }) = self.steps.get_mut(&seq) {
            parts.insert(t, Part::Over(entry));
        }
        self.conclude_action(seq);
    }

    /// Undo step `seq`'s part on torrent `t` is over as `undid` says: out of `t`'s lane at once,
    /// whatever its other parts do (#468).
    fn undo_part_over(&mut self, seq: u64, t: TorrentId, undid: Undid) {
        if let Some(Step { what: What::Undo { parts, .. }, .. }) = self.steps.get_mut(&seq) {
            parts.insert(t, Part::Over(undid));
        }
        self.out_of(seq, [t]);
        self.conclude_undo(seq);
    }

    /// Undo step `seq` once each of its parts is over: its action left the stack undone if
    /// something came back, with the parts that were refused (#235); else refused, for the first one's
    /// reason.
    fn conclude_undo(&mut self, seq: u64) {
        let Some(What::Undo { of, parts }) = self.steps.get(&seq).map(|s| &s.what) else { return };
        let (mut back, mut refused, mut stayed) = (false, Vec::new(), Vec::new());
        for part in parts.values() {
            match part {
                Part::Doing(_) => return,
                Part::Over(Undid::Back { stayed: s }) => {
                    back = true;
                    stayed.extend(s.iter().cloned());
                }
                Part::Over(Undid::Refused { not }) => refused.push(not.clone()),
            }
        }
        let why = match refused.first() {
            Some(first) if !back => Leave::Refused { why: first.why.clone() },
            Some(_) | None => Leave::Undone { refused, stayed },
        };
        let of = *of;
        self.leave(seq);
        self.left(of, why);
    }
}

impl<R, E> State<R, E> {
    /// A start after a crash: every undo, queued or running, is gone, its action with it (dropped),
    /// and every committed entry loses its parts on the torrents `touched` and on those an action or
    /// an undo was under way on; an entry left with none leaves, dropped. Nothing is resumed, nor put
    /// back on the stack (rule 9).
    fn cut_short(&mut self, touched: &BTreeSet<TorrentId>) {
        let mut cut = touched.clone();
        cut.extend(self.steps.values().filter(|s| !matches!(s.what, What::Command(_))).flat_map(Step::underway));
        let undos: Vec<(u64, u64)> = self
            .steps
            .iter()
            .filter_map(|(seq, s)| match &s.what {
                What::Undo { of, .. } => Some((*seq, *of)),
                What::Action(_) | What::Command(_) => None,
            })
            .collect();
        for (seq, of) in undos {
            self.leave(seq);
            self.left(of, Leave::Dropped);
        }
        let mut dropped = Vec::new();
        for p in self.stack.iter_mut() {
            if let Some(done) = &mut p.done {
                done.retain(|t, _| !cut.contains(t));
                if done.is_empty() {
                    dropped.push(p.seq);
                }
            }
        }
        self.stack.retain(|p| !dropped.contains(&p.seq));
        for seq in dropped {
            self.left(seq, Leave::Dropped);
        }
    }
}

/// What's where an item an undo puts back went in the Trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashSpot {
    /// The item that went, as it went.
    AsItWent,
    /// Nothing, or something else: emptied from the Trash, or taken out of it by hand.
    Gone,
}

/// What's at the path an item an undo puts back had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtPath {
    /// Nothing.
    Free,
    /// The item that went: put back already (by Finder's Put Back, say).
    Same,
    /// Something else: a file of the person's, or Phantom's new download there.
    Other,
    /// A real folder that isn't the item, at a folder item's path: what's in the item merges into it.
    Folder,
    /// A folder on its way there is a symbolic link or a file.
    NotAFolder,
}

/// What an undo does with one item (ADR 0015, rule 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// Moved back from the Trash to its path.
    PutBack,
    /// Already at its path: nothing moves.
    LeftAlone,
    /// A folder whose path holds another: each of its files and folders is an item of its own,
    /// into that folder.
    Merge,
    /// Not put back, for this reason.
    Stays(proto::Stayed),
}

/// What an undo does with an item (rule 9), from what's where it went in the Trash and at its
/// path: the engine's and the fake's. Never anything over what's at its path.
pub fn item(trash: TrashSpot, path: AtPath) -> Item {
    use proto::Stayed;
    match (trash, path) {
        (TrashSpot::AsItWent, AtPath::Free) => Item::PutBack,
        (TrashSpot::AsItWent | TrashSpot::Gone, AtPath::Same) => Item::LeftAlone,
        (TrashSpot::AsItWent, AtPath::Folder) => Item::Merge,
        (TrashSpot::AsItWent, AtPath::Other) => Item::Stays(Stayed::Taken),
        (TrashSpot::AsItWent, AtPath::NotAFolder) => Item::Stays(Stayed::NotAFolder),
        (TrashSpot::Gone, AtPath::Free | AtPath::Other | AtPath::Folder | AtPath::NotAFolder) => Item::Stays(Stayed::Emptied),
    }
}

/// What arrives: an action, on the stack, or another command.
#[derive(Debug, Clone, PartialEq)]
pub enum Arrival<R> {
    /// A Remove, Delete or Move to Trash of each of these torrents, with what it holds there as it
    /// comes: one step, one entry on the stack (one press, one step: #235). Of no torrent, it's
    /// nothing.
    Action(BTreeMap<TorrentId, R>),
    Command(TorrentId, TorrentCommand),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event<R, E> {
    Command(Command),
    Observed(Observed<R, E>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// ⌘Z, Edit ▸ Undo, `phantom undo`, a notice's Undo.
    Undo,
    /// Cancel move, a Remove or a Delete: torrent `t`'s command that runs alone (a Move), if it
    /// still waits its turn, never starts (#270). One that has started isn't touched.
    Dequeue(TorrentId),
}

/// What the actor found. A part is step `seq`'s on one torrent; news of one that isn't under way
/// changes nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Observed<R, E> {
    /// A step came, numbered `seq` or, if that isn't past every step's, one past the last (the
    /// newest step says).
    Arrived { seq: u64, what: Arrival<R> },
    /// Running action `seq` moved an item of torrent `t`: that part holds `R` now, written ahead.
    Moved(u64, TorrentId, R),
    /// Action `seq`'s part on torrent `t` ended, with what undoes it there (none: it changed nothing).
    ActionOver(u64, TorrentId, Option<E>),
    /// Undo step `seq`'s part on torrent `t` was carried out, but what stayed in the Trash, each item
    /// as [`item`] said; or it was refused, for this reason. Its action is gone from the stack all the
    /// same.
    UndoOver(u64, TorrentId, Result<Vec<proto::InTrash>, CantUndo>),
    /// The command of step `seq`, for torrent `t`, is done, or refused.
    CommandOver(u64, TorrentId),
    /// The service is stopping: what waits doesn't start, but the undos, which were pressed.
    Stopping,
    /// An engine restart for new settings begins (ADR 0008): it waits only for what's under way,
    /// so no command that runs alone starts; one queued on its lane at its turn leaves it, so what
    /// waited behind it there runs. They wait, still, for the engine to start again.
    Restarting,
    /// The engine starts again, after a stop or a crash: what waited is gone (nobody waits for it
    /// any more); so is an undo, queued or cut short, and every entry's part on a torrent `touched`
    /// (the actor's: one a crash left in the middle of leaving the list) or that an action or an
    /// undo was under way on (rule 9); the actions that were running are ended from their log.
    Restarted { touched: BTreeSet<TorrentId> },
}

impl<R, E> Observed<R, E> {
    /// The part it's news of, and whether it's that part's end.
    fn part(&self) -> Option<(u64, TorrentId, bool)> {
        match self {
            Observed::Moved(seq, t, _) => Some((*seq, *t, false)),
            Observed::ActionOver(seq, t, _) | Observed::UndoOver(seq, t, _) | Observed::CommandOver(seq, t) => Some((*seq, *t, true)),
            Observed::Arrived { .. } | Observed::Stopping | Observed::Restarting | Observed::Restarted { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The stack is empty.
    Nothing,
    /// No command of the torrent waits its turn to run alone.
    NotWaiting,
}

/// What the actor carries out now: the parts it started, and the steps it told to stop.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct World {
    pub started: BTreeSet<(u64, TorrentId)>,
    pub aborted: BTreeSet<u64>,
}

impl World {
    /// What the actor carries out once `event` made `state`: not a part it reported the end of (so
    /// an aborted action's rollback, under the same seq, starts), nor the stop of a step that's no
    /// longer aborting.
    pub fn follow<R, E>(&mut self, event: &Event<R, E>, state: &State<R, E>) {
        if let Event::Observed(observed) = event
            && let Some((seq, t, true)) = observed.part()
        {
            self.started.remove(&(seq, t));
        }
        self.aborted.retain(|seq| state.steps.get(seq).is_some_and(|s| s.phase == StepPhase::Aborting));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Start step `seq`'s part on torrent `t`: the step is first in all its lanes.
    Start(u64, TorrentId),
    /// Stop action `seq`, each part once the item in flight is done.
    Abort(u64),
}

pub fn decide<R: Holds, E: Holds>(state: &State<R, E>, event: &Event<R, E>) -> Result<State<R, E>, Refusal> {
    // The step whose part under way an event is news of.
    let target = match event {
        Event::Observed(observed) => observed.part().and_then(|(seq, t, _)| state.steps.get(&seq).filter(|s| s.doing(t))).map(|s| &s.what),
        Event::Command(_) => None,
    };
    let mut next = state.clone();
    match (event, target) {
        (Event::Command(Command::Undo), _) => {
            let top = next.stack.pop().ok_or(Refusal::Nothing)?;
            match (top.done, next.steps.get(&top.seq).map(|s| s.phase)) {
                (Some(entries), _) => {
                    let seq = next.last_seq().max(top.seq) + 1;
                    next.last = seq;
                    let torrents = entries.keys().copied().collect();
                    let parts = entries.into_iter().map(|(t, e)| (t, Part::Doing(e))).collect();
                    next.enter(seq, Step { torrents, what: What::Undo { of: top.seq, parts }, phase: StepPhase::Queued });
                }
                (None, Some(StepPhase::Queued)) => {
                    next.leave(top.seq);
                    next.left(top.seq, Leave::Undone { refused: Vec::new(), stayed: Vec::new() });
                }
                (None, Some(StepPhase::Running | StepPhase::Aborting)) => {
                    if let Some(step) = next.steps.get_mut(&top.seq) {
                        step.phase = StepPhase::Aborting;
                    }
                }
                (None, None) => next.left(top.seq, Leave::Dropped),
            }
        }
        (Event::Command(Command::Dequeue(t)), _) => {
            let seq = state.waiting(*t).ok_or(Refusal::NotWaiting)?;
            next.leave(seq);
        }
        (Event::Observed(Observed::Arrived { seq, what }), _) => {
            let (torrents, what): (BTreeSet<TorrentId>, _) = match what {
                Arrival::Action(parts) if parts.is_empty() => return Ok(next),
                Arrival::Action(parts) => {
                    (parts.keys().copied().collect(), What::Action(parts.iter().map(|(t, r)| (*t, Part::Doing(r.clone()))).collect()))
                }
                Arrival::Command(t, c) => {
                    if ends_chain(c) {
                        next.end_chain(*t);
                    }
                    (BTreeSet::from([*t]), What::Command(c.clone()))
                }
            };
            let seq = (*seq).max(state.last_seq() + 1);
            next.last = seq;
            if matches!(what, What::Action(_)) {
                next.stack.push(Pressed { seq, done: None });
                let over = next.stack.len().saturating_sub(DEPTH);
                let aged: Vec<u64> = next.stack.drain(..over).map(|p| p.seq).collect();
                for seq in aged {
                    next.left(seq, Leave::Aged);
                }
            }
            let step = Step { torrents, what, phase: StepPhase::Queued };
            // One that runs alone joins its lane at its turn (`promote`).
            match step.alone() {
                true => drop(next.steps.insert(seq, step)),
                false => next.enter(seq, step),
            }
        }
        (Event::Observed(Observed::Moved(seq, t, r)), Some(What::Action(_))) => {
            if let Some(Step { what: What::Action(parts), .. }) = next.steps.get_mut(seq) {
                parts.insert(*t, Part::Doing(r.clone()));
            }
        }
        (Event::Observed(Observed::ActionOver(seq, t, entry)), Some(What::Action(_))) => next.action_part_over(*seq, *t, entry.clone()),
        (Event::Observed(Observed::UndoOver(seq, t, how)), Some(What::Undo { parts, .. })) => {
            if let Some(entry) = parts.get(t).and_then(Part::doing) {
                let undid = match how {
                    Ok(stayed) => Undid::Back { stayed: stayed.clone() },
                    Err(why) => {
                        let (action, torrent) = entry.named();
                        Undid::Refused { not: proto::NotBack { torrent, action, why: why.clone() } }
                    }
                };
                next.undo_part_over(*seq, *t, undid);
            }
        }
        (Event::Observed(Observed::CommandOver(seq, _)), Some(What::Command(_))) => next.leave(*seq),
        (Event::Observed(Observed::Moved(..)), Some(What::Undo { .. } | What::Command(_)) | None)
        | (Event::Observed(Observed::ActionOver(..)), Some(What::Undo { .. } | What::Command(_)) | None)
        | (Event::Observed(Observed::UndoOver(..)), Some(What::Action(_) | What::Command(_)) | None)
        | (Event::Observed(Observed::CommandOver(..)), Some(What::Action(_) | What::Undo { .. }) | None) => {}
        (Event::Observed(Observed::Restarting), _) => {
            next.restarting = true;
            let at_turn: Vec<(u64, BTreeSet<TorrentId>)> = state
                .steps
                .iter()
                .filter(|(_, s)| s.alone() && s.phase == StepPhase::Queued)
                .map(|(seq, s)| (*seq, s.torrents.clone()))
                .collect();
            for (seq, torrents) in at_turn {
                next.out_of(seq, torrents);
            }
        }
        (Event::Observed(observed @ (Observed::Stopping | Observed::Restarted { .. })), _) => {
            let restart = matches!(observed, Observed::Restarted { .. });
            next.restarting &= !restart;
            // What a crash cut short leaves nothing to undo (rule 9).
            if let Observed::Restarted { touched } = observed {
                next.cut_short(touched);
            }
            let gone: Vec<u64> = state
                .steps
                .iter()
                .filter(|(_, s)| match (&s.what, s.phase) {
                    (What::Action(_), StepPhase::Queued) | (What::Command(_), StepPhase::Queued) => true,
                    (What::Command(_), StepPhase::Running | StepPhase::Aborting) => restart,
                    (What::Undo { .. }, _) | (What::Action(_), StepPhase::Running | StepPhase::Aborting) => false,
                })
                .map(|(seq, _)| *seq)
                .collect();
            for seq in gone {
                next.leave(seq);
                next.unstack(seq, Leave::Dropped);
            }
        }
    }
    next.promote();
    Ok(next)
}

/// What the actor starts or aborts now, of what it doesn't carry out already: each part of a step
/// running, then the stop of one aborting, but one a ⌘Z waits for (a Move to Trash).
pub fn next<R: Holds, E>(state: &State<R, E>, world: &World) -> Option<Do> {
    let start =
        state.steps.iter().find_map(|(seq, s)| s.underway().find(|t| !world.started.contains(&(*seq, *t))).map(|t| Do::Start(*seq, t)));
    start.or_else(|| {
        state
            .steps
            .iter()
            .find_map(|(seq, s)| (s.phase == StepPhase::Aborting && s.stopped() && !world.aborted.contains(seq)).then_some(Do::Abort(*seq)))
    })
}

/// What a Rename's undo of torrent `id` says when it's refused as a Rename is, for `why` (the ladder
/// chose it): the name it goes back to is taken, say. A Place's undo (#358) too, refused as a Place
/// is. The engine's and the fake's.
pub fn rename_undo_refused(id: proto::TorrentId, why: proto::TorrentRefusal) -> CantUndo {
    use proto::{NotMoved, TorrentRefusal as R};
    match why {
        R::NameOfAnother { path, .. } | R::AnothersFiles { path } => CantUndo::PathTaken { path },
        // Something not the torrent's own at its old name (Q2 of ADR 0015's step 5): an undo asks
        // nothing, so nothing moves.
        R::Clash { files } if !files.is_empty() => CantUndo::PathTaken { path: files[0].path.clone() },
        R::NotInList => CantUndo::NotInList,
        R::Deleting | R::PartlyDeleted => CantUndo::Deleting,
        R::DestinationUnavailable { reason, .. } => CantUndo::Destination { reason },
        R::NotRenamed { why: NotMoved::NotAFolder { path }, .. } => CantUndo::NotAFolder { path },
        R::NotRenamed { why: NotMoved::Taken { path }, .. } => CantUndo::PathTaken { path },
        R::NotRenamed { why: NotMoved::Unavailable { reason }, .. } => CantUndo::Destination { reason },
        R::NotPlaced { why: proto::NotPlaced::Failed { why: NotMoved::NotAFolder { path } }, .. } => CantUndo::NotAFolder { path },
        R::NotPlaced { why: proto::NotPlaced::Failed { why: NotMoved::Taken { path } }, .. } => CantUndo::PathTaken { path },
        R::NotPlaced { why: proto::NotPlaced::Failed { why: NotMoved::Unavailable { reason } }, .. } => CantUndo::Destination { reason },
        why @ (R::NotRenamed { .. }
        | R::NotPlaced { .. }
        | R::NoInfoYet
        | R::NotChecking
        | R::NothingToReplace
        | R::AsksFirst { .. }
        | R::UsedBy { .. }
        | R::FetchFailed
        | R::NoFile { .. }
        | R::NotTrashed { .. }
        | R::FilesNotTrashed { .. }
        | R::Clash { .. }
        | R::IntoItself
        | R::AlreadyThere
        | R::NotMoved { .. }
        | R::Unchecked
        | R::Checking
        | R::OnlyCase
        | R::OnlyNormalization
        | R::ClashChanged { .. }
        | R::NameTaken { .. }
        | R::NotWaitingToMove
        // Never met: its undo runs on the lane before a Move of it, which dropped its entry as it
        // came, and no two steps of a torrent run at once.
        | R::Moving
        | R::WaitingToMove
        | R::BeingPutBack) => CantUndo::Refused { refusal: Box::new(proto::Refusal::Torrent { id, why }) },
    }
}

/// Whether the files a Move to Trash moved can be put back into a torrent that's `torrent` now
/// (its lifecycle; `None`: not in the list): the torrent must be one moving files to the Trash would do
/// something to now, and its destination reachable. Nothing is found by looking at the disk here;
/// the service's `trash::can_put_back` does that.
pub fn files_back(torrent: Option<&lifecycle::State>) -> Result<(), CantUndo> {
    use proto::{Action, Answer, TorrentRefusal as R};
    let Some(state) = torrent else { return Err(CantUndo::NotInList) };
    match lifecycle::answer(state, Action::TrashFiles) {
        Answer::Does | Answer::DoesNothing { .. } => Ok(()),
        Answer::Refused { why } => Err(match why {
            R::DestinationUnavailable { reason, .. } => CantUndo::Destination { reason },
            R::Deleting | R::PartlyDeleted => CantUndo::Deleting,
            R::NotInList
            | R::NoInfoYet
            | R::FetchFailed
            | R::NotChecking
            | R::NothingToReplace
            | R::AsksFirst { .. }
            | R::UsedBy { .. }
            | R::NoFile { .. }
            | R::NotTrashed { .. }
            | R::FilesNotTrashed { .. }
            | R::Clash { .. }
            | R::IntoItself
            | R::AlreadyThere
            | R::NotMoved { .. }
            // A Move to Trash's undo waits its turn on a lane while the torrent moves: never this.
            | R::Moving
            | R::Unchecked
            | R::Checking
            | R::NameOfAnother { .. }
            | R::OnlyCase
            | R::OnlyNormalization
            | R::NotRenamed { .. }
            | R::NotPlaced { .. }
            | R::WaitingToMove
            | R::ClashChanged { .. }
            | R::NameTaken { .. }
            | R::AnothersFiles { .. }
            | R::NotWaitingToMove
            // The lifecycle never says it: the steps do (`undo::view`).
            | R::BeingPutBack => CantUndo::NotInList,
        }),
    }
}

/// Undo's machine as a [`Machine`](machine::Machine), for the harness.
#[cfg(test)]
pub struct Steps<R, E>(std::marker::PhantomData<(R, E)>);

#[cfg(test)]
impl<R: Holds, E: Holds> machine::Machine for Steps<R, E> {
    type State = State<R, E>;
    type Event = Event<R, E>;
    type Refusal = Refusal;
    type World = World;
    type Do = Do;

    fn decide(state: &State<R, E>, event: &Event<R, E>) -> Result<State<R, E>, Refusal> {
        decide(state, event)
    }

    fn next(state: &State<R, E>, world: &World) -> Option<Do> {
        next(state, world)
    }
}

#[cfg(test)]
#[cfg_attr(test, allow(clippy::wildcard_enum_match_arm))]
mod tests;

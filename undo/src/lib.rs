//! Undo's machine (#150, #190, [ADR 0008]): one pure machine, as the lifecycle is, holding the undo
//! stack, which decides which step a ⌘Z takes, and a lane per torrent, which decides when steps run.
//!
//! A **step** is an action (a Remove, a Delete or a Move to Trash), an undo, or another command for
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
//! for ([`Runs`]: a Move to Trash), runs to its end; then what they did is rolled back in its place
//! in its lanes); one committed gets its undo, a new step, in the
//! lanes of the torrents it changed. An action rolled back, or whose undo couldn't be carried out,
//! is gone from the stack: no Undo ever waits for another action.
//!
//! The actor does the file moves and reports them, part by part: [`Observed::Moved`] (written
//! ahead), then [`Observed::Finished`] or [`Observed::Failed`]. [`next`] says which parts to start
//! now, and which steps to abort. A stop drops what waits but the undos ([`Observed::Stopping`]);
//! the next start drops it too, after a crash, and the actions that were running are ended from
//! their log ([`Observed::Restarted`]). An undo a crash cut short isn't resumed (ADR 0015): its
//! action is back on the stack, and ⌘Z runs it again, which is safe item by item ([`item`]). (A
//! crash itself is no event: the machine goes with the process.)
//!
//! | Step | Event | Becomes |
//! |---|---|---|
//! | none (the stack empty) | Undo | refused: Nothing |
//! | an action queued, on top | Undo | gone |
//! | an action running, on top | Undo | aborting, off the stack (stopped after the item in flight; one a ⌘Z waits for, a Move to Trash, runs to its end: ADR 0015) |
//! | an action committed, on top | Undo | off the stack; its undo arrives, a part per torrent it changed |
//! | an action committed, on top | Refuse(why) | off the stack (left: refused for `why`): its undo can't run now and doesn't wait |
//! | anything else | Refuse(why) | as for Undo |
//! | a command that runs alone (a Move) queued | Dequeue | gone; it never started |
//! | none of the torrent's waiting | Dequeue | refused: NotWaiting |
//! | any | Arrived | queued in each of its lanes (an action on the stack too, past [`DEPTH`] the oldest off it), running if first in all; an action of no torrent is nothing; a command that runs alone, on no lane till its turn |
//! | an action's part running or aborting | Moved(r) | that part holding `r` |
//! | an undo's part running | Rewritten(e) | that part holding `e` |
//! | an action's part running or aborting | Finished(e), Failed | that part over, with `e` (Failed: none) |
//! | an action running, every part over | | committed with what its parts hold, in its place on the stack, without the parts of older entries they absorb (an entry left with none: absorbed); none: gone (left: dropped) |
//! | an action aborting, every part over | | rolled back: its undo, of what its parts hold, running in its place, under its seq, without the parts of older entries they absorb; none: gone (left: undone) |
//! | an undo's part running | Finished, Back(stayed), Refused(why), Failed | that part over: back (but what stayed in the Trash), refused for `why`, failed; out of its torrent's lane, so what's next there runs (#468) |
//! | an undo, every part over | | over; its action left: undone if a part came back (with each part refused, and why: #235, and what stayed in the Trash), else refused for the first part's `why`, else dropped |
//! | a command running | Finished, Failed | over |
//! | a part queued, over, or not the step's; an undo's or a command's (Moved), an action's or a command's (Rewritten, Refused) | Moved, Rewritten, Finished, Failed, Refused | as it was |
//! | an action committed with a part putting files of torrent t back from the Trash | Moving(t) (a Move or a Rename of t begins) | without that part; left with none, off the stack (left: moved) |
//! | an action committed with a part for torrent t | Unremoved(seq, t) (a start finds its Remove cut short before t left the list: nothing of it took effect) | without that part; left with none, off the stack (left: dropped) |
//! | any | Stopping | the actions and commands queued gone |
//! | any | Restarting | no command that runs alone joins its lane any more; one queued there leaves it |
//! | any | Restarted | the actions and commands queued, and the commands running, gone; each undo, queued or running, gone, its action back on the stack at its seq with the parts not over (past [`DEPTH`] the oldest off it); commands that run alone join their lanes again |
//!
//! After each, a command that runs alone (a Move, #270) joins its lane at its turn: once every
//! older one has ended (the Moves of a selection go one after another, in order), and not while an
//! engine restart for new settings waits for what's under way (`Restarting`). Till then it's on no
//! lane, so what comes for its torrent meanwhile runs as it would without it: a Move waiting its
//! turn holds no lane. Then every step first in all its lanes is running.
//!
//! **Why an entry left the stack** (#200) is kept as it happens, in `left`, the last
//! [`Left::KEPT`](proto::Left::KEPT), for clients to read: undone (its undo finished, or a ⌘Z took
//! it before it ran or while it ran), refused (its undo was), aged (past [`DEPTH`]), absorbed (a
//! newer entry took its place), moved (its torrent's files moved to another destination, #24) or
//! dropped (it changed nothing, or a stop dropped it).
//!
//! [ADR 0008]: ../../docs/adr/0008-undo-is-inverse-commands-in-the-service.md

#![deny(clippy::wildcard_enum_match_arm)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use proto::{CantUndo, Leave, Left, TorrentCommand, TorrentId};
use serde::{Deserialize, Serialize};

pub mod view;

pub use proto::UNDO_DEPTH as DEPTH;

/// What the stack needs of an entry.
pub trait Undoes: Clone + PartialEq {
    /// Whether this entry, done now, takes the place of `older`: what undoing it undoes holds
    /// `older`'s too (the engine's Delete of a torrent whose partial Delete is on the stack).
    fn absorbs(&self, older: &Self) -> bool;
    /// Of this torrent's part, what it undoes and the torrent, as clients name it: what a refusal
    /// of that part says (#235).
    fn named(&self) -> (proto::UndoAction, proto::Named);
    /// Whether it puts files of a torrent still in the list back from the Trash, into the
    /// destination they went from (a Move to Trash's): a Move of that torrent drops it.
    fn files(&self) -> bool;
}

/// What the machine needs of an action's part under way.
pub trait Runs {
    /// Whether a ⌘Z waits for it to end rather than stopping it after the item in flight (a Move to
    /// Trash's, ADR 0015): it runs to its end, and then its undo runs in its place, as an aborted
    /// action's rollback does.
    fn waited_for(&self) -> bool;
}

/// What the machine needs of a command.
pub trait Serial: Clone {
    /// Whether it runs alone among those that do: a Move (#270) starts only once every one before
    /// it, of any torrent, has ended, so the Moves of a selection run one after another, in the
    /// order they came.
    fn serial(&self) -> bool;
}

impl Serial for TorrentCommand {
    fn serial(&self) -> bool {
        matches!(self, TorrentCommand::Move { .. })
    }
}

/// What a step is.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum What<R, E, C> {
    /// A Remove, Delete or Move to Trash, a part per torrent it touches: holding `R` while that
    /// part runs (what it did so far), then what undoes it there (none: it changed nothing there).
    Action(BTreeMap<TorrentId, Part<R, Option<E>>>),
    /// Putting back what action `of` did, a part per torrent it changed: `E` while that part runs,
    /// then how it went. An Undo of it once committed, or its rollback once aborted.
    Undo { of: u64, parts: BTreeMap<TorrentId, Part<E, Undid>> },
    /// Any other command, for one torrent, which waits its turn there and is on no stack.
    Command(C),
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
    /// It couldn't, for no reason of the undo's own.
    Failed,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StepPhase {
    Queued,
    Running,
    /// An action running whose ⌘Z came: it ends after the item in flight (one waited for, at its
    /// end: [`Runs`]), then is rolled back.
    Aborting,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Step<R, E, C> {
    /// The torrents it touches: it's in each one's lane. An action's or an undo's are its parts'.
    pub torrents: BTreeSet<TorrentId>,
    pub what: What<R, E, C>,
    pub phase: StepPhase,
}

impl<R, E, C> Step<R, E, C> {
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
    pub fn underway(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.torrents.iter().copied().filter(|t| self.doing(*t))
    }

    /// The torrents whose lanes it's in: all it touches, but an undo's whose part there is over.
    /// Each torrent of an undo is free once its own part is (#468): what comes for it next needn't
    /// wait for another torrent's put-back.
    pub fn in_lanes(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.torrents.iter().copied().filter(|t| match &self.what {
            What::Undo { parts, .. } => matches!(parts.get(t), Some(Part::Doing(_))),
            What::Action(_) | What::Command(_) => true,
        })
    }

    /// Whether a ⌘Z that took it while it ran stops it: an action with a part under way that isn't
    /// waited for ([`Runs`]).
    fn stopped(&self) -> bool
    where
        R: Runs,
    {
        match &self.what {
            What::Action(parts) => parts.values().filter_map(Part::doing).any(|r| !r.waited_for()),
            What::Undo { .. } | What::Command(_) => false,
        }
    }

    /// Whether it's a command that runs alone ([`Serial`]).
    pub fn alone(&self) -> bool
    where
        C: Serial,
    {
        matches!(&self.what, What::Command(c) if c.serial())
    }
}

/// An action on the undo stack: its step, the torrents it touches and, once committed, what undoes
/// it on each torrent it changed (until then its step is in `steps`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Pressed<E> {
    pub seq: u64,
    pub torrents: BTreeSet<TorrentId>,
    pub done: Option<BTreeMap<TorrentId, E>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(
    default,
    bound(
        serialize = "R: Serialize, E: Serialize, C: Serialize",
        deserialize = "R: Deserialize<'de>, E: Deserialize<'de>, C: Deserialize<'de>"
    )
)]
pub struct State<R, E, C> {
    /// The actions, oldest first, in the order their commands came.
    pub(crate) stack: Vec<Pressed<E>>,
    /// Every step not over, by seq: an action's seq is its place on the stack.
    pub(crate) steps: BTreeMap<u64, Step<R, E, C>>,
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

impl<R, E, C> Default for State<R, E, C> {
    fn default() -> Self {
        Self { stack: Vec::new(), steps: BTreeMap::new(), lanes: BTreeMap::new(), last: 0, left: VecDeque::new(), restarting: false }
    }
}

impl<R, E, C> State<R, E, C> {
    /// The state kept across a start: the actions and the steps not over, each step in the lanes of
    /// its torrents in the order they came (an undo's only where its part isn't over), why entries
    /// left, and the last seq given, or a later one on the stack or a step. Past [`DEPTH`] and
    /// [`Left::KEPT`] the oldest are dropped.
    pub fn restored(stack: Vec<Pressed<E>>, steps: BTreeMap<u64, Step<R, E, C>>, left: impl IntoIterator<Item = Left>, last: u64) -> Self {
        let left = left.into_iter().collect();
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
    pub fn step(&self, seq: u64) -> Option<&Step<R, E, C>> {
        self.steps.get(&seq)
    }

    /// Every step not over, by seq.
    pub fn steps(&self) -> impl Iterator<Item = (u64, &Step<R, E, C>)> {
        self.steps.iter().map(|(seq, step)| (*seq, step))
    }

    /// The steps on torrent `t`'s lane, in their turn: the first runs.
    pub fn lane(&self, t: TorrentId) -> impl Iterator<Item = (u64, &Step<R, E, C>)> {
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

    /// Whether an action that `removes` torrent `t` waits behind step `seq` on its lane (a Move
    /// joins its lane at its turn, so by place, not by seq): a Move or a Rename waiting for it is
    /// cancelled. The engine's and the fake's.
    pub fn removed_behind(&self, seq: u64, t: TorrentId, removes: impl Fn(&R) -> bool) -> bool {
        self.lane(t).skip_while(|(s, _)| *s != seq).skip(1).any(|(_, step)| match &step.what {
            What::Action(parts) => parts.get(&t).and_then(Part::doing).is_some_and(&removes),
            What::Undo { .. } | What::Command(_) => false,
        })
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
    fn enter(&mut self, seq: u64, step: Step<R, E, C>) {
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

    /// A command that runs alone ([`Serial`]) joins its lane at its turn: once no other is on its
    /// lane, the oldest of them; not while the engine restarts for new settings. Then every step
    /// queued and first in all its lanes runs.
    fn promote(&mut self)
    where
        C: Serial,
    {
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

    /// The step of the command that runs alone ([`Serial`]) waiting its turn on torrent `t`, if
    /// one does: it hasn't started (on no lane yet, or queued on its lane at its turn).
    pub fn waiting(&self, t: TorrentId) -> Option<u64>
    where
        C: Serial,
    {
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

    /// Action `seq` left the stack for `why`.
    fn left(&mut self, seq: u64, why: Leave) {
        self.left.push_back(Left { seq, why });
        while self.left.len() > Left::KEPT {
            self.left.pop_front();
        }
    }
}

impl<R: Clone, E: Undoes, C: Serial> State<R, E, C> {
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
            // What it did is rolled back whole, what older entries' parts it absorbs too: they leave.
            (StepPhase::Aborting, false) => {
                self.absorb(seq, &entries);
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

    /// Action `seq` is committed with `entries`, in its place on the stack, without the parts of
    /// older entries they absorb.
    fn commit(&mut self, seq: u64, entries: BTreeMap<TorrentId, E>) {
        let Some(at) = self.stack.iter().position(|p| p.seq == seq) else { return };
        self.stack[at].torrents = entries.keys().copied().collect();
        self.stack[at].done = Some(entries.clone());
        self.absorb(seq, &entries);
    }

    /// The parts of entries older than action `seq` that its `entries` absorb leave them; an entry
    /// left with none leaves the stack, absorbed by `seq`.
    fn absorb(&mut self, seq: u64, entries: &BTreeMap<TorrentId, E>) {
        let mut taken = Vec::new();
        for p in self.stack.iter_mut().filter(|p| p.seq < seq) {
            if let Some(done) = &mut p.done {
                done.retain(|_, old| !entries.values().any(|e| e.absorbs(old)));
                p.torrents = done.keys().copied().collect();
                if done.is_empty() {
                    taken.push(p.seq);
                }
            }
        }
        self.stack.retain(|p| !taken.contains(&p.seq));
        for old in taken {
            self.left(old, Leave::Absorbed { by: seq });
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
    /// something came back, with the parts that were refused (#235); else refused, if a part was
    /// (for the first one's reason), or dropped.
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
                Part::Over(Undid::Failed) => {}
            }
        }
        let why = match (back, refused.first()) {
            (true, _) => Leave::Undone { refused, stayed },
            (false, Some(first)) => Leave::Refused { why: first.why.clone() },
            (false, None) => Leave::Dropped,
        };
        let of = *of;
        self.leave(seq);
        self.left(of, why);
    }
}

impl<R, E: Clone, C> State<R, E, C> {
    /// Every undo step, queued or running, leaves its lanes, and its action is back on the stack at
    /// its seq with the parts not over, as committed; past [`DEPTH`] the oldest are aged.
    fn restack_undos(&mut self) {
        let undos: Vec<(u64, u64, BTreeMap<TorrentId, E>)> = self
            .steps
            .iter()
            .filter_map(|(seq, s)| match &s.what {
                What::Undo { of, parts } => Some((*seq, *of, parts.iter().filter_map(|(t, p)| Some((*t, p.doing()?.clone()))).collect())),
                What::Action(_) | What::Command(_) => None,
            })
            .collect();
        for (seq, of, done) in undos {
            self.leave(seq);
            if done.is_empty() || self.stack.iter().any(|p| p.seq == of) {
                continue;
            }
            let at = self.stack.partition_point(|p| p.seq < of);
            self.stack.insert(at, Pressed { seq: of, torrents: done.keys().copied().collect(), done: Some(done) });
        }
        let over = self.stack.len().saturating_sub(DEPTH);
        let aged: Vec<u64> = self.stack.drain(..over).map(|p| p.seq).collect();
        for seq in aged {
            self.left(seq, Leave::Aged);
        }
    }
}

/// What's where an item an undo puts back went in the Trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InTrash {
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
    /// The item that went: put back already (a run cut short by a crash, or Finder's Put Back).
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
pub fn item(trash: InTrash, path: AtPath) -> Item {
    use proto::Stayed;
    match (trash, path) {
        (InTrash::AsItWent, AtPath::Free) => Item::PutBack,
        (InTrash::AsItWent | InTrash::Gone, AtPath::Same) => Item::LeftAlone,
        (InTrash::AsItWent, AtPath::Folder) => Item::Merge,
        (InTrash::AsItWent, AtPath::Other) => Item::Stays(Stayed::Taken),
        (InTrash::AsItWent, AtPath::NotAFolder) => Item::Stays(Stayed::NotAFolder),
        (InTrash::Gone, AtPath::Free | AtPath::Other | AtPath::Folder | AtPath::NotAFolder) => Item::Stays(Stayed::Emptied),
    }
}

/// What arrives: an action, on the stack, or another command.
#[derive(Debug, Clone, PartialEq)]
pub enum Arrival<R, C> {
    /// A Remove, Delete or Move to Trash of each of these torrents, with what it holds there as it
    /// comes: one step, one entry on the stack (one press, one step: #235). Of no torrent, it's
    /// nothing.
    Action(BTreeMap<TorrentId, R>),
    Command(TorrentId, C),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event<R, E, C> {
    Command(Command),
    Observed(Observed<R, E, C>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// ⌘Z, Edit ▸ Undo, `phantom undo`, a notice's Undo.
    Undo,
    /// ⌘Z on a committed action whose undo the actor can't run now and won't wait for, for `why`
    /// (a Rename's torrent moving elsewhere, #331): refused, it leaves the stack. On any other top
    /// it's an Undo.
    Refuse(CantUndo),
    /// Cancel move, a Remove or a Delete: torrent `t`'s command that runs alone ([`Serial`]), if it
    /// still waits its turn, never starts (#270). One that has started isn't touched.
    Dequeue(TorrentId),
}

/// What the actor found. A part is step `seq`'s on one torrent; news of one that isn't under way
/// changes nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Observed<R, E, C> {
    /// A step came, numbered `seq` or, if that isn't past every step's, one past the last (the
    /// newest step says).
    Arrived { seq: u64, what: Arrival<R, C> },
    /// Running action `seq` moved an item of torrent `t`: that part holds `R` now, written ahead.
    Moved(u64, TorrentId, R),
    /// What undo step `seq`'s part on `torrent` puts back is `entry` now, written ahead: a partial
    /// Delete's, once its torrent is taken out of the list, puts back one gone.
    Rewritten { seq: u64, torrent: TorrentId, entry: E },
    /// Step `seq`'s part on torrent `t` ended: an action's that changed something, with what undoes
    /// it (none: it changed nothing), an undo's carried out, a command done.
    Finished(u64, TorrentId, Option<E>),
    /// Step `seq`'s part on torrent `t` couldn't: an action's that changed nothing, an undo's (its
    /// action is gone from the stack all the same), a command refused.
    Failed(u64, TorrentId),
    /// Undo step `seq`'s part on `torrent` was carried out, but what `stayed` in the Trash, each
    /// item as [`item`] said (`Finished` is one where nothing stayed).
    Back { seq: u64, torrent: TorrentId, stayed: Vec<proto::InTrash> },
    /// Undo step `seq`'s part on `torrent` was refused, for `why`.
    Refused { seq: u64, torrent: TorrentId, why: CantUndo },
    /// Torrent `t`'s files start moving (#24), to another destination or under a new name (a Rename,
    /// #331): what would put files of it back from the Trash would put them at its old paths, so it
    /// leaves the stack (ADR 0015).
    Moving(TorrentId),
    /// Committed action `seq`'s part on torrent `t` is a Remove a crash cut short before `t` left
    /// the list, found so at start: nothing of it took effect, so there's nothing to undo and the
    /// part leaves the stack (dropped).
    Unremoved(u64, TorrentId),
    /// The service is stopping: what waits doesn't start, but the undos, which were pressed.
    Stopping,
    /// An engine restart for new settings begins (ADR 0008): it waits only for what's under way,
    /// so no command that runs alone starts; one queued on its lane at its turn leaves it, so what
    /// waited behind it there runs. They wait, still, for the engine to start again.
    Restarting,
    /// The engine starts again, after a stop or a crash: what waited is gone (nobody waits for it
    /// any more); an undo, queued or cut short, is back on the stack as its action, for ⌘Z to run
    /// again; the actions that were running are ended from their log.
    Restarted,
}

impl<R, E, C> Observed<R, E, C> {
    /// The part it's news of, and whether it's that part's end.
    fn part(&self) -> Option<(u64, TorrentId, bool)> {
        match self {
            Observed::Moved(seq, t, _) | Observed::Rewritten { seq, torrent: t, .. } => Some((*seq, *t, false)),
            Observed::Finished(seq, t, _)
            | Observed::Failed(seq, t)
            | Observed::Back { seq, torrent: t, .. }
            | Observed::Refused { seq, torrent: t, .. } => Some((*seq, *t, true)),
            Observed::Arrived { .. }
            | Observed::Moving(_)
            | Observed::Unremoved(..)
            | Observed::Stopping
            | Observed::Restarting
            | Observed::Restarted => None,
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
    pub fn follow<R, E, C>(&mut self, event: &Event<R, E, C>, state: &State<R, E, C>) {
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

pub fn decide<R: Clone, E: Undoes, C: Serial>(state: &State<R, E, C>, event: &Event<R, E, C>) -> Result<State<R, E, C>, Refusal> {
    // The step whose part under way an event is news of.
    let target = match event {
        Event::Observed(observed) => observed.part().and_then(|(seq, t, _)| state.steps.get(&seq).filter(|s| s.doing(t))).map(|s| &s.what),
        Event::Command(_) => None,
    };
    let mut next = state.clone();
    match (event, target) {
        (Event::Command(Command::Refuse(why)), _) if state.top().is_some_and(|p| p.done.is_some()) => {
            let top = next.stack.pop().expect("a top, committed");
            next.left(top.seq, Leave::Refused { why: why.clone() });
        }
        (Event::Command(Command::Undo | Command::Refuse(_)), _) => {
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
                Arrival::Command(t, c) => (BTreeSet::from([*t]), What::Command(c.clone())),
            };
            let seq = (*seq).max(state.last_seq() + 1);
            next.last = seq;
            if matches!(what, What::Action(_)) {
                next.stack.push(Pressed { seq, torrents: torrents.clone(), done: None });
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
        (Event::Observed(Observed::Rewritten { seq, torrent, entry }), Some(What::Undo { .. })) => {
            if let Some(Step { what: What::Undo { parts, .. }, .. }) = next.steps.get_mut(seq) {
                parts.insert(*torrent, Part::Doing(entry.clone()));
            }
        }
        (Event::Observed(Observed::Finished(seq, t, entry)), Some(What::Action(_))) => next.action_part_over(*seq, *t, entry.clone()),
        (Event::Observed(Observed::Failed(seq, t)), Some(What::Action(_))) => next.action_part_over(*seq, *t, None),
        (Event::Observed(Observed::Finished(seq, t, _)), Some(What::Undo { .. })) => {
            next.undo_part_over(*seq, *t, Undid::Back { stayed: Vec::new() })
        }
        (Event::Observed(Observed::Back { seq, torrent, stayed }), Some(What::Undo { .. })) => {
            next.undo_part_over(*seq, *torrent, Undid::Back { stayed: stayed.clone() })
        }
        (Event::Observed(Observed::Failed(seq, t)), Some(What::Undo { .. })) => next.undo_part_over(*seq, *t, Undid::Failed),
        (Event::Observed(Observed::Refused { seq, torrent, why }), Some(What::Undo { parts, .. })) => {
            let undid = match parts.get(torrent).and_then(Part::doing) {
                Some(entry) => {
                    let (action, named) = entry.named();
                    Undid::Refused { not: proto::NotBack { torrent: named, action, why: why.clone() } }
                }
                None => Undid::Failed,
            };
            next.undo_part_over(*seq, *torrent, undid);
        }
        (Event::Observed(Observed::Finished(seq, ..) | Observed::Failed(seq, _)), Some(What::Command(_))) => next.leave(*seq),
        (Event::Observed(Observed::Moved(..)), Some(What::Undo { .. } | What::Command(_)) | None)
        | (Event::Observed(Observed::Rewritten { .. }), Some(What::Action(_) | What::Command(_)) | None)
        | (Event::Observed(Observed::Finished(..) | Observed::Failed(..) | Observed::Back { .. } | Observed::Refused { .. }), None)
        | (Event::Observed(Observed::Back { .. } | Observed::Refused { .. }), Some(What::Action(_) | What::Command(_))) => {}
        (Event::Observed(Observed::Moving(t)), _) => {
            let mut moved = Vec::new();
            for p in next.stack.iter_mut() {
                if let Some(done) = &mut p.done
                    && done.get(t).is_some_and(Undoes::files)
                {
                    done.remove(t);
                    p.torrents = done.keys().copied().collect();
                    if done.is_empty() {
                        moved.push(p.seq);
                    }
                }
            }
            next.stack.retain(|p| !moved.contains(&p.seq));
            for seq in moved {
                next.left(seq, Leave::Moved);
            }
        }
        (Event::Observed(Observed::Unremoved(seq, t)), _) => {
            if let Some(p) = next.stack.iter_mut().find(|p| p.seq == *seq)
                && let Some(done) = &mut p.done
                && done.remove(t).is_some()
            {
                p.torrents = done.keys().copied().collect();
                if done.is_empty() {
                    next.stack.retain(|p| p.seq != *seq);
                    next.left(*seq, Leave::Dropped);
                }
            }
        }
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
        (Event::Observed(observed @ (Observed::Stopping | Observed::Restarted)), _) => {
            let restart = matches!(observed, Observed::Restarted);
            next.restarting &= !restart;
            // An undo a crash cut short isn't resumed (ADR 0015): its action is back on the stack, at
            // its place, with the parts it hadn't finished, for a ⌘Z to run again.
            if restart {
                next.restack_undos();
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
/// running, then the stop of one aborting, but one a ⌘Z waits for ([`Runs`]).
pub fn next<R: Runs, E, C>(state: &State<R, E, C>, world: &World) -> Option<Do> {
    let start =
        state.steps.iter().find_map(|(seq, s)| s.underway().find(|t| !world.started.contains(&(*seq, *t))).map(|t| Do::Start(*seq, t)));
    start.or_else(|| {
        state
            .steps
            .iter()
            .find_map(|(seq, s)| (s.phase == StepPhase::Aborting && s.stopped() && !world.aborted.contains(seq)).then_some(Do::Abort(*seq)))
    })
}

/// What an Undo's client hears once each part of the undo of action `seq` is over: the torrents
/// that came back, and those that didn't, each with why; none back, it's refused, for the first
/// one's reason, with what each left out of the Trash (one press, one step: #235). The engine's and
/// the fake's.
pub fn undone(
    seq: u64,
    action: proto::UndoAction,
    back: Vec<proto::Named>,
    refused: Vec<proto::NotBack>,
    stayed: Vec<proto::InTrash>,
) -> Result<proto::Undone, proto::Refusal> {
    if !back.is_empty() {
        return Ok(proto::Undone { undo: proto::Undoable { seq, action, torrents: back }, refused, stayed });
    }
    let why = refused.first().map_or(CantUndo::Failed { detail: "nothing came back".into() }, |r| r.why.clone());
    let undo = proto::Undoable { seq, action, torrents: refused.into_iter().map(|r| r.torrent).collect() };
    Err(proto::Refusal::Undo { undo, why })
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
        R::Moving | R::WaitingToMove | R::BeingPutBack => CantUndo::Busy,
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
        | R::AsksFirst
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
        | R::NotWaitingToMove) => CantUndo::Refused { refusal: Box::new(proto::Refusal::Torrent { id, why }) },
    }
}

/// Whether the top of the stack is a committed Rename, or Place (#358), whose torrent is `moving` now,
/// or has a Move waiting its turn on its lane: its undo would wait for the move, so it's refused
/// instead (#331).
/// The engine's and the fake's.
pub fn rename_would_wait<R, E: Undoes, C: Serial>(state: &State<R, E, C>, moving: impl Fn(TorrentId) -> bool) -> bool {
    let Some(done) = state.top().and_then(|p| p.done.as_ref()) else { return false };
    done.values()
        .map(Undoes::named)
        .filter(|(action, _)| matches!(action, proto::UndoAction::Rename | proto::UndoAction::PlaceFiles { .. }))
        .any(|(_, torrent)| moving(torrent.id) || state.lane(torrent.id).any(|(_, s)| matches!(&s.what, What::Command(c) if c.serial())))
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
            | R::AsksFirst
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
            | R::AnothersFiles { .. }
            | R::NotWaitingToMove
            // The lifecycle never says it: the steps do (`undo::view`).
            | R::BeingPutBack => CantUndo::NotInList,
        }),
    }
}

/// Undo's machine as a [`Machine`](machine::Machine), for the harness.
#[cfg(test)]
pub struct Steps<R, E, C>(std::marker::PhantomData<(R, E, C)>);

#[cfg(test)]
impl<R: Clone + Runs, E: Undoes, C: Serial> machine::Machine for Steps<R, E, C> {
    type State = State<R, E, C>;
    type Event = Event<R, E, C>;
    type Refusal = Refusal;
    type World = World;
    type Do = Do;

    fn decide(state: &State<R, E, C>, event: &Event<R, E, C>) -> Result<State<R, E, C>, Refusal> {
        decide(state, event)
    }

    fn next(state: &State<R, E, C>, world: &World) -> Option<Do> {
        next(state, world)
    }
}

#[cfg(test)]
#[cfg_attr(test, allow(clippy::wildcard_enum_match_arm))]
mod tests;

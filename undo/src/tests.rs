//! Undo's machine over every state × event (the table), and over generated sequences against a
//! pretend actor that moves items and reports them: lanes, the stack, no deadlock, no torrent
//! waiting on another's unless a selection ties them, and undos bringing back the start. Steps of
//! several torrents (a selection's Remove or Delete, #235) have a part per torrent, which reports
//! on its own.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proto::{CantUndo, InTrash, Leave, Left, Named, Stayed, TorrentCommand, UndoAction, Undoable};

use super::*;
use machine::every;
use machine::{DecideRow, Every, Row, decide_table, sequences, table};

/// What an action did so far on one torrent: the items it moved, and whether it's a Move to Trash,
/// which a ⌘Z waits for (else a Delete).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run(u8, bool);

impl Holds for Run {
    fn named(&self) -> (UndoAction, proto::Named) {
        let action = match self.1 {
            true => UndoAction::TrashFiles { count: 1 },
            false => UndoAction::Delete,
        };
        (action, proto::Named { id: 0, name: "t0".into() })
    }

    /// It names no torrent of its own.
    fn fits(&self, _: TorrentId) -> bool {
        true
    }
}

/// What undoes an action on one torrent: the items it moved.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Entry {
    torrent: TorrentId,
    items: u8,
}

impl Holds for Entry {
    fn named(&self) -> (UndoAction, proto::Named) {
        (UndoAction::Delete, proto::Named { id: self.torrent, name: format!("t{}", self.torrent) })
    }
}

/// A Move, which runs alone (#270) and ends its torrent's chain (#1032).
fn move_to() -> TorrentCommand {
    TorrentCommand::Move { to: proto::AbsolutePath::new("/to").unwrap(), clash: None, name: None }
}

/// A Replace, which ends its torrent's chain and waits its turn as any command.
fn replacing() -> TorrentCommand {
    TorrentCommand::Replace { keep: BTreeSet::new(), asked: None }
}

type S = State<Run, Entry>;
type E = Event<Run, Entry>;
type M = Steps<Run, Entry>;

fn on(torrents: &[TorrentId]) -> BTreeSet<TorrentId> {
    torrents.iter().copied().collect()
}

fn action(torrents: &[TorrentId]) -> E {
    Event::Observed(Observed::Arrived { seq: 0, what: Arrival::Action(torrents.iter().map(|t| (*t, Run(0, false))).collect()) })
}

/// A Move to Trash of `torrent`'s files: an action a ⌘Z waits for.
fn to_trash(torrent: TorrentId) -> E {
    Event::Observed(Observed::Arrived { seq: 0, what: Arrival::Action(BTreeMap::from([(torrent, Run(0, true))])) })
}

fn command(torrent: TorrentId) -> E {
    Event::Observed(Observed::Arrived { seq: 0, what: Arrival::Command(torrent, TorrentCommand::Pause) })
}

/// A Move of `torrent`: a command that runs alone.
fn alone(torrent: TorrentId) -> E {
    Event::Observed(Observed::Arrived { seq: 0, what: Arrival::Command(torrent, move_to()) })
}

/// A Replace of `torrent`: it ends its chain, and waits its turn as any command.
fn replace(torrent: TorrentId) -> E {
    Event::Observed(Observed::Arrived { seq: 0, what: Arrival::Command(torrent, replacing()) })
}

fn dequeue(torrent: TorrentId) -> E {
    Event::Command(Command::Dequeue(torrent))
}

fn entry(torrent: TorrentId, items: u8) -> Entry {
    Entry { torrent, items }
}

fn finished(seq: u64, t: TorrentId, items: u8) -> E {
    Event::Observed(Observed::ActionOver(seq, t, (items > 0).then_some(entry(t, items))))
}

/// An undo's part over, all of it back.
fn back(seq: u64, t: TorrentId) -> E {
    Event::Observed(Observed::UndoOver(seq, t, Ok(Vec::new())))
}

/// An undo's part refused.
fn refused(seq: u64, t: TorrentId) -> E {
    Event::Observed(Observed::UndoOver(seq, t, Err(CantUndo::NotKept)))
}

fn command_over(seq: u64, t: TorrentId) -> E {
    Event::Observed(Observed::CommandOver(seq, t))
}

const UNDO: E = Event::Command(Command::Undo);
const RESTARTING: E = Event::Observed(Observed::Restarting);

/// The state `events` make from none.
fn after(events: &[E]) -> S {
    events.iter().fold(S::default(), |s, e| decide(&s, e).unwrap_or(s))
}

every!(State<Run, Entry> {
    State { .. } => [
        S::default(),
        // 1 committed on torrent 2; 2 running on 1, 3 queued behind it, a command (4) behind that.
        after(&[action(&[2]), finished(1, 2, 2), action(&[1]), action(&[1]), command(1)]),
        // 1 committed then undone: its undo (3) running on 2; 2 running on 1, aborted by ⌘Z.
        after(&[action(&[2]), finished(1, 2, 1), action(&[1]), UNDO, UNDO]),
        // 1 running on 1, a selection of 1 and 2 (2) waiting for it, 3 running on 3.
        after(&[action(&[1]), action(&[1, 2]), action(&[3])]),
        // 1 a Delete of torrent 1, committed; 2 a Delete of it again running.
        after(&[action(&[1]), finished(1, 1, 1), action(&[1])]),
        // 1 a selection of 1 and 2, committed; 2 a Delete of 1 again running.
        after(&[action(&[1, 2]), finished(1, 1, 1), finished(1, 2, 1), action(&[1])]),
        // A selection of 1 and 2 running, its part on 1 over (moved one), on 2 under way.
        after(&[action(&[1, 2]), finished(1, 1, 1)]),
        // The same, its part on 1 over having changed nothing.
        after(&[action(&[1, 2]), finished(1, 1, 0)]),
        // The same aborted by ⌘Z.
        after(&[action(&[1, 2]), finished(1, 1, 1), UNDO]),
        // 1 a Delete of torrent 1, committed; 2 a Delete of it again running, aborted by ⌘Z.
        after(&[action(&[1]), finished(1, 1, 1), action(&[1]), UNDO]),
        // A Move to Trash of 1 running, taken by ⌘Z: it runs to its end; a Delete of 2 aborted beside it.
        after(&[to_trash(1), action(&[2]), UNDO, UNDO]),
        // A selection of 1 and 2 committed, then ⌘Z: its undo running, back on 1, under way on 2.
        after(&[action(&[1, 2]), finished(1, 1, 1), finished(1, 2, 1), UNDO, back(2, 1)]),
        // A Move to Trash of torrent 1 committed, a Delete of 2 above it, and one of 1 running.
        after(&[to_trash(1), finished(1, 1, 1), action(&[2]), finished(2, 2, 1), action(&[1])]),
        // Moves of 1, 2 and 3 (1, 2, 3), the first running, the others waiting for it; a command (4) behind the Move of 3.
        after(&[alone(1), alone(2), alone(3), command(3)]),
        // A Move of 2 queued behind a Delete of 2 that runs, and one of 1 waiting for it.
        after(&[action(&[2]), alone(2), alone(1)]),
        // The same, an engine restart for new settings begun: neither on a lane.
        after(&[action(&[2]), alone(2), alone(1), RESTARTING]),
        // A Move of 1 running, one of 2 waiting, a command of 2 running meanwhile; a restart begun.
        after(&[alone(1), alone(2), command(2), RESTARTING]),
        // The stack full of committed ones.
        committed(DEPTH),
    ],
});

/// `n` actions committed, one after the other.
fn committed(n: usize) -> S {
    (0..n as u64).fold(S::default(), |s, n| {
        let s = decide(&s, &action(&[n % 3])).unwrap();
        let seq = s.top().unwrap().seq;
        decide(&s, &finished(seq, n % 3, 1)).unwrap()
    })
}

/// Seqs a step may have: the first ones, those about [`DEPTH`] actions in (where the stack is full
/// and the oldest goes), any other, one that never was.
fn seqs() -> impl Strategy<Value = u64> {
    let depth = DEPTH as u64;
    prop_oneof![3 => 1..=4u64, 4 => depth - 1..=depth + 2, 1 => 0..=2 * depth, 1 => Just(99)]
}

fn torrent() -> impl Strategy<Value = TorrentId> {
    1..=3 as TorrentId
}

fn entries(torrent: TorrentId) -> impl Strategy<Value = Option<Entry>> {
    prop_oneof![1 => Just(None), 4 => (1..=3u8).prop_map(move |items| Some(Entry { torrent, items }))]
}

/// The events by seq and torrent, over every seq a step can have, not only those few the samples
/// name (#275); a step's part is as likely at the stack's depth as at its first.
fn generated_events() -> impl Strategy<Value = E> {
    let reports = (seqs(), torrent()).prop_flat_map(|(seq, t)| {
        prop_oneof![
            entries(t).prop_map(move |entry| Event::Observed(Observed::ActionOver(seq, t, entry))),
            Just(Event::Observed(Observed::Moved(seq, t, Run(1, false)))),
            Just(back(seq, t)),
            Just(refused(seq, t)),
            Just(Event::Observed(Observed::UndoOver(seq, t, Ok(stayed(t))))),
            Just(command_over(seq, t)),
        ]
    });
    let arrivals = proptest::collection::btree_set(torrent(), 0..=3).prop_map(|ts| action(&ts.into_iter().collect::<Vec<_>>()));
    prop_oneof![3 => machine::samples::<E>(), 4 => reports, 1 => arrivals]
}

every!(Event<Run, Entry> {
    Event::Command(Command::Undo) => [UNDO],
    Event::Command(Command::Dequeue(_)) => [1, 2, 3].map(dequeue),
    Event::Observed(Observed::Arrived { .. }) => [action(&[1]), action(&[1, 2]), action(&[]), command(2), alone(1), alone(2), replace(1), replace(2)],
    Event::Observed(Observed::Moved(..)) => [1, 2, 3, 4, 99].into_iter().flat_map(|seq| [1, 2].map(|t| Event::Observed(Observed::Moved(seq, t, Run(1, false))))),
    Event::Observed(Observed::ActionOver(..)) => [1, 2, 3, 4, 99]
        .into_iter()
        .flat_map(|seq| [1, 2].into_iter().flat_map(move |t| [finished(seq, t, 0), finished(seq, t, 2)])),
    Event::Observed(Observed::UndoOver(..)) => [1, 2, 3, 4, 99].into_iter().flat_map(|seq| {
        [1, 2].into_iter().flat_map(move |t| [back(seq, t), refused(seq, t), Event::Observed(Observed::UndoOver(seq, t, Ok(stayed(t))))])
    }),
    Event::Observed(Observed::CommandOver(..)) => [1, 2, 3, 4, 99].into_iter().flat_map(|seq| [1, 2].map(|t| command_over(seq, t))),
    Event::Observed(Observed::Stopping) => [Event::Observed(Observed::Stopping)],
    Event::Observed(Observed::Restarting) => [RESTARTING],
    Event::Observed(Observed::Restarted { .. }) => [on(&[]), on(&[1]), on(&[2, 3])].map(|touched| Event::Observed(Observed::Restarted { touched })),
}, generated: generated_events());

/// The part an event is news of: its step's seq and torrent, and whether it ends it.
fn part_of(e: &E) -> Option<(u64, TorrentId)> {
    match e {
        Event::Observed(o) => o.part().map(|(seq, t, _)| (seq, t)),
        Event::Command(_) => None,
    }
}

/// The step whose part under way `e` is news of, as it is in `s`.
fn target<'a>(s: &'a S, e: &E) -> Option<&'a Step<Run, Entry>> {
    part_of(e).and_then(|(seq, t)| s.steps.get(&seq).filter(|st| st.doing(t)))
}

fn seq_of(e: &E) -> u64 {
    part_of(e).map_or(u64::MAX, |(seq, _)| seq)
}

/// Whether the part `e` ends is the last of its step under way.
fn last_part(s: &S, e: &E) -> bool {
    let (Some(st), Some((_, t))) = (target(s, e), part_of(e)) else { return false };
    st.underway().all(|u| u == t)
}

/// What left the stack's record in the step from `s` to `out`: the entries of `out.left` that `s.left` didn't have.
fn new_left(s: &S, out: &S) -> Vec<Left> {
    out.left.iter().filter(|l| s.left.iter().all(|old| old.seq != l.seq)).cloned().collect()
}

fn left(seq: u64, why: Leave) -> Left {
    Left { seq, why }
}

fn is_action(s: Option<&Step<Run, Entry>>) -> bool {
    s.is_some_and(|s| matches!(s.what, What::Action(_)))
}

fn is_undo(s: Option<&Step<Run, Entry>>) -> bool {
    s.is_some_and(|s| matches!(s.what, What::Undo { .. }))
}

/// `s` without step `seq`, in its lanes and on the stack, but its steps' phases as `out` has them.
fn without(s: &S, seq: u64) -> (Vec<u64>, BTreeSet<u64>) {
    (s.stack.iter().map(|p| p.seq).filter(|p| *p != seq).collect(), s.steps.keys().copied().filter(|k| *k != seq).collect())
}

fn shape(s: &S) -> (Vec<u64>, BTreeSet<u64>) {
    (s.stack.iter().map(|p| p.seq).collect(), s.steps.keys().copied().collect())
}

/// What an action's parts hold once `e`, the end of one of them, is in: what undoes each that
/// changed something.
fn entries_after(s: &S, e: &E) -> BTreeMap<TorrentId, Entry> {
    let (Some(What::Action(parts)), Some((_, t))) = (target(s, e).map(|st| &st.what), part_of(e)) else { return BTreeMap::new() };
    let ended = match e {
        Event::Observed(Observed::ActionOver(_, _, entry)) => *entry,
        _ => None,
    };
    parts
        .iter()
        .filter_map(|(u, p)| match (p, *u == t) {
            (_, true) => ended.map(|e| (*u, e)),
            (Part::Over(Some(e)), false) => Some((*u, *e)),
            (Part::Over(None) | Part::Doing(_), false) => None,
        })
        .collect()
}

/// `s`'s step for `e`'s part, with that part as `part`: what news of a part that isn't its step's
/// last does.
fn with_part(s: &S, e: &E, part: impl FnOnce(&mut What<Run, Entry>, TorrentId)) -> S {
    let mut want = s.clone();
    let (seq, t) = part_of(e).unwrap();
    part(&mut want.steps.get_mut(&seq).unwrap().what, t);
    want
}

type Stacked = Vec<(u64, BTreeSet<TorrentId>, Option<BTreeMap<TorrentId, Entry>>)>;

/// The stack once action `seq` ends with `entries`: committed in its place, if it's on the stack.
fn committing(s: &S, seq: u64, entries: &BTreeMap<TorrentId, Entry>) -> Stacked {
    let stacked = |p: &Pressed<Entry>| match p.seq == seq {
        true => (p.seq, entries.keys().copied().collect(), Some(entries.clone())),
        false => (p.seq, s.torrents_of(p), p.done.clone()),
    };
    s.stack.iter().map(stacked).collect()
}

/// How undo part `t` of `parts` is recorded to have gone: refused, with its torrent and action.
fn undid(parts: &BTreeMap<TorrentId, Part<Entry, Undid>>, t: TorrentId, how: &Result<Vec<proto::InTrash>, CantUndo>) -> Undid {
    match how {
        Ok(stayed) => Undid::Back { stayed: stayed.clone() },
        Err(why) => {
            let (action, torrent) = parts[&t].doing().expect("under way").named();
            Undid::Refused { not: proto::NotBack { torrent, action, why: why.clone() } }
        }
    }
}

/// What a stayed item says: one per torrent, so a test sees whose it is.
fn stayed(t: TorrentId) -> Vec<proto::InTrash> {
    vec![proto::InTrash { path: proto::AbsolutePath::new(format!("/d/{t}")).unwrap(), why: proto::Stayed::Taken }]
}

fn decide_rows() -> Vec<DecideRow<M>> {
    vec![
        Row {
            says: "⌘Z with nothing on the stack is refused",
            when: |s, e| *e == UNDO && s.stack.is_empty(),
            then: |_, _, out| *out == Err(Refusal::Nothing),
        },
        Row {
            says: "⌘Z on a committed action takes it off the stack, and its undo arrives in the lanes of the torrents it changed, a part each",
            when: |s, e| *e == UNDO && s.top().is_some_and(|p| p.done.is_some()),
            then: |s, _, out| {
                let (Ok(out), Some(top)) = (out, s.top()) else { return false };
                let done = top.done.clone().unwrap();
                let undo = out.steps.iter().find(|(_, st)| matches!(st.what, What::Undo { of, .. } if of == top.seq));
                out.stack[..] == s.stack[..s.stack.len() - 1]
                    && new_left(s, out).is_empty()
                    && undo.is_some_and(|(seq, st)| {
                        let parts: BTreeMap<TorrentId, Part<Entry, Undid>> = done.iter().map(|(t, e)| (*t, Part::Doing(*e))).collect();
                        st.torrents == done.keys().copied().collect()
                            && matches!(&st.what, What::Undo { parts: p, .. } if *p == parts)
                            && st.torrents.iter().all(|t| out.lanes[t].back() == Some(seq))
                    })
            },
        },
        Row {
            says: "⌘Z on an action queued drops it: off the stack and its lanes",
            when: |s, e| *e == UNDO && s.top().is_some_and(|p| s.steps.get(&p.seq).is_some_and(|st| st.phase == StepPhase::Queued)),
            then: |s, _, out| {
                let top = s.top().unwrap().seq;
                out.as_ref().is_ok_and(|out| {
                    shape(out) == without(s, top)
                        && new_left(s, out) == [left(top, Leave::Undone { refused: Vec::new(), stayed: Vec::new() })]
                })
            },
        },
        Row {
            says: "⌘Z on an action running aborts it: off the stack, still in its lanes",
            when: |s, e| *e == UNDO && s.top().is_some_and(|p| s.steps.get(&p.seq).is_some_and(|st| st.phase != StepPhase::Queued)),
            then: |s, _, out| {
                let (Ok(out), Some(top)) = (out, s.top()) else { return false };
                out.stack[..] == s.stack[..s.stack.len() - 1]
                    && out.steps[&top.seq].phase == StepPhase::Aborting
                    && new_left(s, out).is_empty()
            },
        },
        Row {
            says: "Cancel move takes the torrent's Move that waits its turn out of its lane; it never started",
            when: |s, e| matches!(e, Event::Command(Command::Dequeue(t)) if s.waiting(*t).is_some()),
            then: |s, e, out| {
                let (Event::Command(Command::Dequeue(t)), Ok(out)) = (e, out) else { return false };
                let seq = s.waiting(*t).unwrap();
                shape(out) == without(s, seq) && out.stack == s.stack && new_left(s, out).is_empty()
            },
        },
        Row {
            says: "Cancel move with none waiting is refused: one that runs is no one's to cancel",
            when: |s, e| matches!(e, Event::Command(Command::Dequeue(t)) if s.waiting(*t).is_none()),
            then: |_, _, out| *out == Err(Refusal::NotWaiting),
        },
        Row {
            says: "a step arrives at the end of each of its lanes, a part per torrent; an action on top of the stack too, one entry; \
                   a command that ends its torrent's chain (a Move, a Replace) takes every entry of that torrent off the stack, changed (#1032)",
            when: |_, e| match e {
                Event::Observed(Observed::Arrived { what: Arrival::Action(parts), .. }) => !parts.is_empty(),
                Event::Observed(Observed::Arrived { what: Arrival::Command(..), .. }) => true,
                _ => false,
            },
            then: |s, e, out| {
                let (Event::Observed(Observed::Arrived { what, .. }), Ok(out)) = (e, out) else { return false };
                let seq = s.last_seq() + 1;
                let (stacked, torrents) = match what {
                    Arrival::Action(parts) => {
                        let doing: BTreeMap<TorrentId, Part<Run, Option<Entry>>> =
                            parts.iter().map(|(t, r)| (*t, Part::Doing(*r))).collect();
                        let fresh = out
                            .top()
                            .is_some_and(|p| p.seq == seq && p.done.is_none() && out.torrents_of(p) == parts.keys().copied().collect());
                        (fresh && out.steps[&seq].what == What::Action(doing), parts.keys().copied().collect())
                    }
                    Arrival::Command(t, c) => {
                        let kept = s.stack.iter().filter(|p| !ends_chain(c) || !s.torrents_of(p).contains(t));
                        (out.stack.iter().eq(kept), on(&[*t]))
                    }
                };
                let changed: Vec<Left> = match what {
                    Arrival::Command(t, c) if ends_chain(c) => {
                        s.stack.iter().filter(|p| s.torrents_of(p).contains(t)).map(|p| left(p.seq, Leave::Changed)).collect()
                    }
                    Arrival::Command(..) | Arrival::Action(_) => Vec::new(),
                };
                // One that runs alone joins its lane only at its turn: none other before it, no restart.
                let lanes = match what {
                    Arrival::Command(_, c) if runs_alone(c) && (s.restarting || s.steps.values().any(|st| st.alone())) => {
                        !out.on_lanes(seq)
                    }
                    _ => torrents.iter().all(|t| out.lanes[t].back() == Some(&seq)),
                };
                // Past the last DEPTH the oldest are aged, and only they leave.
                let pushed = usize::from(matches!(what, Arrival::Action(_)));
                let over = (s.stack.len() + pushed).saturating_sub(DEPTH);
                let aged: Vec<Left> = s.stack.iter().take(over).map(|p| left(p.seq, Leave::Aged)).collect();
                stacked && new_left(s, out) == [aged, changed].concat() && out.steps[&seq].torrents == torrents && lanes
            },
        },
        Row {
            says: "an action of no torrent is nothing",
            when: |_, e| matches!(e, Event::Observed(Observed::Arrived { what: Arrival::Action(parts), .. }) if parts.is_empty()),
            then: |s, _, out| out.as_ref() == Ok(s),
        },
        Row {
            says: "what a running action did on a torrent is logged in that part",
            when: |s, e| matches!(e, Event::Observed(Observed::Moved(..))) && is_action(target(s, e)),
            then: |s, e, out| {
                let Event::Observed(Observed::Moved(_, _, r)) = e else { return false };
                let want = with_part(s, e, |what, t| {
                    if let What::Action(parts) = what {
                        parts.insert(t, Part::Doing(*r));
                    }
                });
                out.as_ref() == Ok(&want)
            },
        },
        Row {
            says: "an action's part that ends while others run is over, with what undoes it; nothing else changes",
            when: |s, e| matches!(e, Event::Observed(Observed::ActionOver(..))) && is_action(target(s, e)) && !last_part(s, e),
            then: |s, e, out| {
                let Event::Observed(Observed::ActionOver(_, _, entry)) = e else { return false };
                let want = with_part(s, e, |what, t| {
                    if let What::Action(parts) = what {
                        parts.insert(t, Part::Over(*entry));
                    }
                });
                out.as_ref() == Ok(&want)
            },
        },
        Row {
            says: "an undo's part that ends while others run is over, with how it went, and out of its torrent's lane at once (#468): what's next there runs, whatever the undo's other torrents do",
            when: |s, e| matches!(e, Event::Observed(Observed::UndoOver(..))) && is_undo(target(s, e)) && !last_part(s, e),
            then: |s, e, out| {
                let (seq, t) = part_of(e).unwrap();
                let mut want = s.clone();
                let Event::Observed(Observed::UndoOver(_, _, how)) = e else { return false };
                if let Some(What::Undo { parts, .. }) = want.steps.get_mut(&seq).map(|st| &mut st.what) {
                    let undid = undid(parts, t, how);
                    parts.insert(t, Part::Over(undid));
                }
                if let Some(lane) = want.lanes.get_mut(&t) {
                    lane.retain(|x| *x != seq);
                    if lane.is_empty() {
                        want.lanes.remove(&t);
                    }
                }
                // What's first everywhere now runs: the next step on that lane, if nothing else holds it.
                let first = |w: &S, x: u64| w.steps[&x].in_lanes().all(|u| w.lanes.get(&u).and_then(|l| l.front()) == Some(&x));
                let starts: Vec<u64> =
                    want.steps.iter().filter(|(x, st)| st.phase == StepPhase::Queued && first(&want, **x)).map(|(x, _)| *x).collect();
                for x in starts {
                    want.steps.get_mut(&x).unwrap().phase = StepPhase::Running;
                }
                out.as_ref() == Ok(&want)
            },
        },
        Row {
            says: "a running action whose last part ends, having changed something, is committed in its place with what each part holds",
            when: |s, e| {
                matches!(e, Event::Observed(Observed::ActionOver(..)))
                    && target(s, e).is_some_and(|st| matches!(st.what, What::Action(_)) && st.phase == StepPhase::Running)
                    && last_part(s, e)
                    && !entries_after(s, e).is_empty()
            },
            then: |s, e, out| {
                let (seq, entries) = (seq_of(e), entries_after(s, e));
                let want = committing(s, seq, &entries);
                let Ok(out) = out else { return false };
                !out.steps.contains_key(&seq)
                    && out.stack.iter().map(|p| (p.seq, out.torrents_of(p), p.done.clone())).collect::<Vec<_>>() == want
                    && new_left(s, out).is_empty()
            },
        },
        Row {
            says: "an action whose last part ends with none of them having changed anything is gone, off the stack and its lanes",
            when: |s, e| {
                matches!(e, Event::Observed(Observed::ActionOver(..)))
                    && is_action(target(s, e))
                    && last_part(s, e)
                    && entries_after(s, e).is_empty()
            },
            then: |s, e, out| {
                let seq = seq_of(e);
                // One a ⌘Z took off the stack is undone; one that changed nothing had nothing to undo.
                // (One pushed past the last 20 meanwhile has said so already.)
                let want = match (s.steps[&seq].phase, s.stack.iter().any(|p| p.seq == seq)) {
                    (StepPhase::Aborting, _) => vec![left(seq, Leave::Undone { refused: Vec::new(), stayed: Vec::new() })],
                    (_, true) => vec![left(seq, Leave::Dropped)],
                    (_, false) => Vec::new(),
                };
                out.as_ref().is_ok_and(|out| shape(out) == without(s, seq) && new_left(s, out) == want)
            },
        },
        Row {
            says: "an aborted action whose last part ends, having changed something, is rolled back in its place: its undo, running, of the torrents it changed only",
            when: |s, e| {
                matches!(e, Event::Observed(Observed::ActionOver(..)))
                    && target(s, e).is_some_and(|st| matches!(st.what, What::Action(_)) && st.phase == StepPhase::Aborting)
                    && last_part(s, e)
                    && !entries_after(s, e).is_empty()
            },
            then: |s, e, out| {
                let (seq, entries) = (seq_of(e), entries_after(s, e));
                let Ok(out) = out else { return false };
                let back = &out.steps[&seq];
                let parts = entries.iter().map(|(t, e)| (*t, Part::Doing(*e))).collect();
                let kept: BTreeSet<TorrentId> = entries.keys().copied().collect();
                let want = committing(s, seq, &entries);
                back.what == What::Undo { of: seq, parts }
                    && back.phase == StepPhase::Running
                    && back.torrents == kept
                    && s.steps[&seq].torrents.iter().all(|t| (out.lanes.get(t).and_then(|l| l.front()) == Some(&seq)) == kept.contains(t))
                    && out.stack.iter().map(|p| (p.seq, out.torrents_of(p), p.done.clone())).collect::<Vec<_>>() == want
                    && new_left(s, out).is_empty()
            },
        },
        Row {
            says: "an undo whose last part ends is over; its action left: undone if a part came back (with each part refused, and why), else refused (the first part's why)",
            when: |s, e| matches!(e, Event::Observed(Observed::UndoOver(..))) && is_undo(target(s, e)) && last_part(s, e),
            then: |s, e, out| {
                let seq = seq_of(e);
                let What::Undo { of, parts } = &s.steps[&seq].what else { return false };
                let (_, t) = part_of(e).unwrap();
                let Event::Observed(Observed::UndoOver(_, _, how)) = e else { return false };
                let ended = undid(parts, t, how);
                let all: Vec<Undid> = parts
                    .iter()
                    .map(|(u, p)| match (p, *u == t) {
                        (Part::Over(o), false) => o.clone(),
                        (Part::Over(_) | Part::Doing(_), true) | (Part::Doing(_), false) => ended.clone(),
                    })
                    .collect();
                // Each part refused, in torrent order, with its reason.
                let refused: Vec<proto::NotBack> = all
                    .iter()
                    .filter_map(|u| match u {
                        Undid::Refused { not } => Some(not.clone()),
                        Undid::Back { .. } => None,
                    })
                    .collect();
                // What stayed in the Trash, of each part back, in torrent order.
                let stayed: Vec<proto::InTrash> = all
                    .iter()
                    .flat_map(|u| match u {
                        Undid::Back { stayed } => stayed.clone(),
                        Undid::Refused { .. } => Vec::new(),
                    })
                    .collect();
                let back = all.iter().any(|u| matches!(u, Undid::Back { .. }));
                let why = match refused.first() {
                    Some(first) if !back => Leave::Refused { why: first.why.clone() },
                    Some(_) | None => Leave::Undone { refused: refused.clone(), stayed },
                };
                out.as_ref().is_ok_and(|out| shape(out) == without(s, seq) && new_left(s, out) == [left(*of, why)])
            },
        },
        Row {
            says: "a command that ends is over",
            when: |s, e| {
                matches!(e, Event::Observed(Observed::CommandOver(..))) && target(s, e).is_some_and(|t| matches!(t.what, What::Command(_)))
            },
            then: |s, e, out| out.as_ref().is_ok_and(|out| shape(out) == without(s, seq_of(e)) && new_left(s, out).is_empty()),
        },
        Row {
            says: "news of a part that isn't under way changes nothing, nor a move of an undo or a command, nor the end of another kind of step",
            when: |s, e| {
                part_of(e).is_some()
                    && target(s, e).is_none_or(|t| match e {
                        Event::Observed(Observed::Moved(..) | Observed::ActionOver(..)) => !matches!(t.what, What::Action(_)),
                        Event::Observed(Observed::UndoOver(..)) => !matches!(t.what, What::Undo { .. }),
                        Event::Observed(Observed::CommandOver(..)) => !matches!(t.what, What::Command(_)),
                        _ => false,
                    })
            },
            then: |s, _, out| out.as_ref() == Ok(s),
        },
        Row {
            says: "a restart for new settings begun: Moves that haven't started leave their lanes and wait; nothing else changes but what runs",
            when: |_, e| *e == RESTARTING,
            then: |s, _, out| {
                let Ok(out) = out else { return false };
                let waiting = |st: &Step<Run, Entry>| st.alone() && st.phase == StepPhase::Queued;
                out.restarting
                    && shape(out) == shape(s)
                    && out.steps.iter().all(|(seq, st)| !waiting(st) || !out.on_lanes(*seq))
                    && s.steps.iter().all(|(seq, st)| waiting(st) || st.in_lanes().all(|t| out.lanes[&t].contains(seq)))
                    && new_left(s, out).is_empty()
            },
        },
        Row {
            says: "a stop drops the actions and commands that wait; the undos, pressed, stay",
            when: |_, e| *e == Event::Observed(Observed::Stopping),
            then: |s, _, out| {
                let Ok(out) = out else { return false };
                s.steps.iter().all(|(seq, st)| {
                    let drops = st.phase == StepPhase::Queued && !matches!(st.what, What::Undo { .. });
                    out.steps.contains_key(seq) != drops && (!drops || out.stack.iter().all(|p| p.seq != *seq))
                }) && new_left(s, out).iter().all(|l| l.why == Leave::Dropped && s.stack.iter().any(|p| p.seq == l.seq))
            },
        },
        Row {
            says: "a start drops them too, and the commands running; an undo, queued or cut short, is gone, its action dropped; each committed entry loses its parts on the torrents touched or under way in an action or an undo, one left with none dropped (rule 9: nothing is resumed); the actions that ran stay, to be ended",
            when: |_, e| matches!(e, Event::Observed(Observed::Restarted { .. })),
            then: |s, e, out| {
                let (Event::Observed(Observed::Restarted { touched }), Ok(out)) = (e, out) else { return false };
                let kept = s.steps.iter().all(|(seq, st)| {
                    let stays = matches!(st.what, What::Action(_)) && st.phase != StepPhase::Queued;
                    out.steps.contains_key(seq) == stays
                });
                let under_way = s.steps.values().filter(|st| !matches!(st.what, What::Command(_))).flat_map(|st| st.underway());
                let cut: BTreeSet<TorrentId> = touched.iter().copied().chain(under_way).collect();
                let mut dropped: BTreeSet<u64> = s
                    .steps
                    .iter()
                    .filter_map(|(seq, st)| match st.what {
                        What::Undo { of, .. } => Some(of),
                        What::Action(_) if st.phase == StepPhase::Queued => Some(*seq),
                        What::Action(_) | What::Command(_) => None,
                    })
                    .collect();
                let want: Stacked = s
                    .stack
                    .iter()
                    .filter(|p| !dropped.contains(&p.seq))
                    .filter_map(|p| match &p.done {
                        Some(done) => {
                            let kept: BTreeMap<TorrentId, Entry> =
                                done.iter().filter(|(t, _)| !cut.contains(t)).map(|(t, e)| (*t, *e)).collect();
                            (!kept.is_empty()).then(|| (p.seq, kept.keys().copied().collect(), Some(kept)))
                        }
                        None => Some((p.seq, s.torrents_of(p), None)),
                    })
                    .collect();
                dropped.extend(s.stack.iter().map(|p| p.seq).filter(|seq| !want.iter().any(|w| w.0 == *seq)));
                // Each action that left says dropped: a queued one only if it was on the stack.
                let said: BTreeSet<u64> = new_left(s, out).iter().filter(|l| l.why == Leave::Dropped).map(|l| l.seq).collect();
                let on_stack_or_undone = |seq: &u64| {
                    s.stack.iter().any(|p| p.seq == *seq)
                        || s.steps.values().any(|st| matches!(st.what, What::Undo { of, .. } if of == *seq))
                };
                kept && out.stack.iter().map(|p| (p.seq, out.torrents_of(p), p.done.clone())).collect::<Vec<_>>() == want
                    && said == dropped.into_iter().filter(on_stack_or_undone).collect()
                    && new_left(s, out).iter().all(|l| l.why == Leave::Dropped)
                    && !out.restarting
            },
        },
    ]
}

/// What holds of every state the machine makes.
fn sound(s: &S) -> bool {
    // In the order they came, but a Move, which joins its lane at its turn.
    let lanes_ordered = s.lanes.values().all(|l| {
        let came: Vec<u64> = l.iter().copied().filter(|seq| !s.steps[seq].alone()).collect();
        came.windows(2).all(|w| w[0] < w[1])
    });
    let stack_ordered = s.stack.windows(2).all(|w| w[0].seq < w[1].seq) && s.stack.len() <= DEPTH;
    // Every step in each of its lanes once, but a Move before its turn, in none, and an undo out of
    // those whose part is over (#468).
    let in_their_lanes = s.steps.iter().all(|(seq, st)| {
        let n = usize::from(!st.alone() || s.on_lanes(*seq));
        let lanes: BTreeSet<TorrentId> = st.in_lanes().collect();
        !st.torrents.is_empty() && s.lanes.iter().all(|(t, l)| l.iter().filter(|x| *x == seq).count() == n * usize::from(lanes.contains(t)))
    });
    // One Move on the lanes at most, older than every one waiting; one waits only for it, or a restart.
    let alone: Vec<u64> = s.steps.iter().filter(|(_, st)| st.alone()).map(|(seq, _)| *seq).collect();
    let on: Vec<u64> = alone.iter().copied().filter(|seq| s.on_lanes(*seq)).collect();
    let turns = on.len() <= 1
        && match on.first() {
            Some(first) => alone.first() == Some(first),
            None => alone.is_empty() || s.restarting,
        };
    // A part per torrent of an action or an undo, one under way at least; a command of one torrent.
    let parts = s.steps.values().all(|st| match &st.what {
        What::Action(parts) => {
            parts.keys().copied().collect::<BTreeSet<_>>() == st.torrents && parts.values().any(|p| matches!(p, Part::Doing(_)))
        }
        What::Undo { parts, .. } => {
            parts.keys().copied().collect::<BTreeSet<_>>() == st.torrents && parts.values().any(|p| matches!(p, Part::Doing(_)))
        }
        What::Command(_) => st.torrents.len() == 1,
    });
    let lanes_real = s.lanes.values().all(|l| !l.is_empty() && l.iter().all(|seq| s.steps.contains_key(seq)));
    // Running exactly when first in all its lanes: at most one per lane.
    let running = s.steps.iter().all(|(seq, st)| (st.phase != StepPhase::Queued) == s.first_everywhere(*seq));
    let one_per_lane = s.lanes.values().all(|l| l.iter().filter(|seq| s.steps[seq].phase != StepPhase::Queued).count() <= 1);
    let stacked = s.stack.iter().all(|p| match &p.done {
        Some(done) => !done.is_empty(),
        None => s.steps.get(&p.seq).is_some_and(|st| matches!(st.what, What::Action(_))),
    });
    let aborted_off = s.steps.iter().all(|(seq, st)| st.phase != StepPhase::Aborting || s.stack.iter().all(|p| p.seq != *seq));
    lanes_ordered && stack_ordered && in_their_lanes && turns && parts && lanes_real && running && one_per_lane && stacked && aborted_off
}

fn decide_always() -> Vec<DecideRow<M>> {
    vec![
        Row::always("only ⌘Z and Cancel move are refused", |_, e, out| out.is_ok() || matches!(e, Event::Command(_))),
        Row::always("lanes in arrival order, one step running in each, the stack in press order", |_, _, out| {
            out.as_ref().map_or(true, sound)
        }),
        Row::always("the record of why entries left is bounded, in order, and never names an entry still on the stack", |_, _, out| {
            out.as_ref().map_or(true, |o| o.left.len() <= Left::KEPT && o.stack.iter().all(|p| o.left.iter().all(|l| l.seq != p.seq)))
        }),
        Row::always("what's on the stack stays, or leaves with a reason: no entry just goes", |s, e, out| {
            let Ok(out) = out else { return true };
            let undid = *e == UNDO;
            s.stack.iter().all(|p| {
                out.stack.iter().any(|q| q.seq == p.seq)
                    || out.left.iter().any(|l| l.seq == p.seq)
                    // ⌘Z takes it: its undo, or its abort, ends later.
                    || (undid && s.top().is_some_and(|t| t.seq == p.seq))
            })
        }),
        Row::always("an entry leaves changed only as a Move or a Replace of one of its torrents arrives (#1032)", |s, e, out| {
            let Ok(out) = out else { return true };
            let changed = new_left(s, out).iter().filter(|l| l.why == Leave::Changed).count();
            match e {
                Event::Observed(Observed::Arrived { what: Arrival::Command(t, c), .. }) if ends_chain(c) => {
                    changed == s.stack.iter().filter(|p| s.torrents_of(p).contains(t)).count()
                }
                _ => changed == 0,
            }
        }),
        Row::always("⌘Z takes the newest action left, all of it", |s, e, out| match (e, out) {
            (Event::Command(Command::Undo), Ok(out)) => {
                out.stack.iter().map(|p| p.seq).eq(s.stack[..s.stack.len() - 1].iter().map(|p| p.seq))
            }
            _ => true,
        }),
    ]
}

#[test]
fn decide_follows_the_table() {
    for s in S::every() {
        assert!(sound(&s), "{s:?}");
    }
    decide_table::<M>(&decide_rows(), &decide_always());
}

#[test]
fn every_sequence_follows_the_table() {
    // And with the stack a step short of full, full, and a step over: where the oldest goes.
    let starts = State::every().into_iter().chain([DEPTH - 1, DEPTH + 1].map(committed)).collect();
    sequences::<M>(starts, 60, &decide_rows(), &decide_always());
}

impl Every for World {
    fn every() -> Vec<Self> {
        let set = |seqs: &[u64]| seqs.iter().copied().collect::<BTreeSet<u64>>();
        let parts = |parts: &[(u64, TorrentId)]| parts.iter().copied().collect::<BTreeSet<_>>();
        vec![
            World::default(),
            World { started: parts(&[(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2), (3, 3)]), aborted: BTreeSet::new() },
            World { started: parts(&[(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2), (3, 3)]), aborted: set(&[1, 2]) },
            // A selection's part on 1 started, on 2 not yet.
            World { started: parts(&[(1, 1), (2, 1), (3, 1)]), aborted: BTreeSet::new() },
        ]
    }
}

#[test]
fn next_starts_each_part_under_way_once_and_aborts_each_aborting_step_once() {
    let rows: Vec<Row<S, World, Option<Do>>> = vec![
        Row {
            says: "a part under way that isn't started is started first",
            when: |s, w| s.steps.iter().any(|(seq, st)| st.underway().any(|t| !w.started.contains(&(*seq, t)))),
            then: |s, w, d| matches!(d, Some(Do::Start(seq, t)) if s.steps[seq].doing(*t) && !w.started.contains(&(*seq, *t))),
        },
        Row {
            says: "then one aborting is told to stop, once, but one a ⌘Z waits for (a Move to Trash)",
            when: |s, w| {
                s.steps.iter().all(|(seq, st)| st.underway().all(|t| w.started.contains(&(*seq, t))))
                    && s.steps.iter().any(|(seq, st)| st.phase == StepPhase::Aborting && st.stopped() && !w.aborted.contains(seq))
            },
            then: |s, _, d| matches!(d, Some(Do::Abort(seq)) if s.steps[seq].phase == StepPhase::Aborting && s.steps[seq].stopped()),
        },
        Row {
            says: "else nothing",
            when: |s, w| {
                s.steps.iter().all(|(seq, st)| {
                    st.underway().all(|t| w.started.contains(&(*seq, t)))
                        && (st.phase != StepPhase::Aborting || !st.stopped() || w.aborted.contains(seq))
                })
            },
            then: |_, _, d| d.is_none(),
        },
    ];
    table(next, &rows, &[]);
}

/// A pretend actor around the machine: it starts what [`next`] says, and a part it's told to runs
/// moves an item of its torrent away (`away`), or ends; an undo's part puts back what its entry
/// says. It records the order parts start in.
#[derive(Debug, Clone, Default)]
struct Sim {
    state: S,
    world: World,
    away: BTreeMap<TorrentId, i64>,
    started: Vec<(u64, TorrentId)>,
    /// The seqs of the commands that run alone, in the order they started.
    alone: Vec<u64>,
    actions: usize,
    /// The torrents a restart cut an action or an undo short on, or dropped an undo of: what they
    /// moved may stay away (rule 9).
    lost: BTreeSet<TorrentId>,
}

/// What the generated sequences do.
#[derive(Debug, Clone)]
enum Op {
    /// A Remove or Delete of a selection: one step.
    Action(BTreeSet<TorrentId>),
    /// A Move to Trash of the torrent's files: an action a ⌘Z waits for.
    Trash(TorrentId),
    Command(TorrentId),
    Undo,
    /// The `n`th part under way (of those, by seq and torrent, wrapping) moves an item, or ends,
    /// or fails (an action's that moved nothing, an undo's refused).
    Move(usize),
    End(usize),
    Fail(usize),
    /// The service stops: what waits goes but the undos.
    Stop,
    /// The engine starts again, after a stop or a crash: what waited goes but the undos, and the
    /// actor carries out again what ran (it knows of nothing under way).
    Restart,
    /// A Move of the torrent, which runs alone (#270).
    Alone(TorrentId),
    /// A Replace of the torrent: like a Move, it ends its chain (#1032).
    Replace(TorrentId),
    /// Cancel move of the torrent.
    Dequeue(TorrentId),
    /// An engine restart for new settings begins.
    Restarting,
}

fn torrents() -> impl Strategy<Value = BTreeSet<TorrentId>> {
    prop::collection::btree_set(0u64..3, 1..=3)
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => torrents().prop_map(Op::Action),
        1 => (0u64..3).prop_map(Op::Trash),
        1 => (0u64..3).prop_map(Op::Command),
        2 => Just(Op::Undo),
        3 => (0usize..6).prop_map(Op::Move),
        3 => (0usize..6).prop_map(Op::End),
        1 => (0usize..6).prop_map(Op::Fail),
        1 => Just(Op::Stop),
        1 => Just(Op::Restart),
    ]
}

impl Sim {
    fn apply(&mut self, e: &E) {
        let Ok(next) = decide(&self.state, e) else { return };
        assert!(sound(&next), "{e:?} made {next:?}");
        assert_eq!(S::loaded(next.kept()).err(), None, "{e:?} made a list that wouldn't load: {next:?}");
        self.state = next;
        self.world.follow(e, &self.state);
        while let Some(d) = super::next(&self.state, &self.world) {
            match d {
                Do::Start(seq, t) => {
                    self.world.started.insert((seq, t));
                    self.started.push((seq, t));
                    if matches!(&self.state.steps[&seq].what, What::Command(c) if runs_alone(c)) {
                        self.alone.push(seq);
                    }
                }
                Do::Abort(seq) => {
                    assert!(self.state.steps[&seq].stopped(), "a Move to Trash is waited for, not stopped: {seq}");
                    self.world.aborted.insert(seq);
                }
            }
        }
    }

    /// The parts under way, by seq and torrent.
    fn underway(&self) -> Vec<(u64, TorrentId)> {
        self.state.steps.iter().flat_map(|(seq, s)| s.underway().map(move |t| (*seq, t))).collect()
    }

    fn arrive(&mut self, what: Arrival<Run>) {
        self.actions += usize::from(matches!(what, Arrival::Action(_)));
        self.apply(&Event::Observed(Observed::Arrived { seq: 0, what }));
    }

    /// Part `t` of running step `seq` moves an item: an action's only.
    fn moves(&mut self, seq: u64, t: TorrentId) {
        let Some(Step { what: What::Action(parts), .. }) = self.state.steps.get(&seq) else { return };
        let Some(Part::Doing(Run(n, waits))) = parts.get(&t) else { return };
        let (n, waits) = (*n, *waits);
        *self.away.entry(t).or_default() += 1;
        self.apply(&Event::Observed(Observed::Moved(seq, t, Run(n + 1, waits))));
    }

    /// Part `t` of running step `seq` ends: an action's with what it moved; an undo's putting it
    /// back. `fail`: an undo's is refused, keeping it away.
    fn ends(&mut self, seq: u64, t: TorrentId, fail: bool) {
        let Some(step) = self.state.steps.get(&seq).cloned() else { return };
        let event = match (step.what, fail) {
            (What::Action(parts), _) => match parts.get(&t) {
                Some(Part::Doing(Run(n, _))) => finished(seq, t, *n),
                Some(Part::Over(_)) | None => return,
            },
            (What::Undo { parts, .. }, false) => {
                let Some(Part::Doing(entry)) = parts.get(&t) else { return };
                *self.away.entry(t).or_default() -= i64::from(entry.items);
                back(seq, t)
            }
            (What::Undo { .. }, true) => refused(seq, t),
            (What::Command(_), _) => command_over(seq, t),
        };
        self.apply(&event);
    }

    fn run(&mut self, op: &Op) {
        match op {
            Op::Action(t) => self.arrive(Arrival::Action(t.iter().map(|t| (*t, Run(0, false))).collect())),
            Op::Trash(t) => self.arrive(Arrival::Action(BTreeMap::from([(*t, Run(0, true))]))),
            Op::Command(t) => self.arrive(Arrival::Command(*t, TorrentCommand::Pause)),
            Op::Alone(t) => self.arrive(Arrival::Command(*t, move_to())),
            Op::Replace(t) => self.arrive(Arrival::Command(*t, replacing())),
            Op::Dequeue(t) => self.apply(&dequeue(*t)),
            Op::Restarting => self.apply(&RESTARTING),
            Op::Undo => self.apply(&UNDO),
            Op::Stop => self.apply(&Event::Observed(Observed::Stopping)),
            Op::Restart => {
                let undos =
                    self.state.steps.values().filter(|st| matches!(st.what, What::Undo { .. })).flat_map(|st| st.torrents.iter().copied());
                let lost: Vec<TorrentId> = undos.chain(self.underway().into_iter().map(|(_, t)| t)).collect();
                self.lost.extend(lost);
                self.world = World::default();
                self.state = S::loaded(self.state.kept()).expect("what was saved loads");
                self.apply(&Event::Observed(Observed::Restarted { touched: BTreeSet::new() }));
            }
            Op::Move(n) | Op::End(n) | Op::Fail(n) => {
                let underway = self.underway();
                if underway.is_empty() {
                    return;
                }
                let (seq, t) = underway[n % underway.len()];
                match op {
                    Op::Move(_) => self.moves(seq, t),
                    Op::End(_) => self.ends(seq, t, false),
                    _ => self.ends(seq, t, true),
                }
            }
        }
    }

    /// Every part under way ends, but those of steps touching `slow`, until none is left that can.
    fn drain(&mut self, slow: Option<TorrentId>) {
        for _ in 0..1000 {
            let can: Vec<(u64, TorrentId)> =
                self.underway().into_iter().filter(|(seq, _)| slow.is_none_or(|x| !self.state.steps[seq].torrents.contains(&x))).collect();
            let Some((seq, t)) = can.first() else { return };
            self.ends(*seq, *t, false);
        }
        panic!("never drained: {:?}", self.state);
    }
}

proptest! {
    /// Once every part under way ends as its moves report, every step ends: no lane waits forever
    /// on another (steps enter all their lanes at once, so lanes that share them agree on order).
    /// Each lane ran its steps one at a time, in the order they came, a selection's among them.
    #[test]
    fn every_step_ends_once_the_running_ones_report_in_arrival_order_per_lane(ops in prop::collection::vec(op(), 0..60)) {
        let mut sim = Sim::default();
        for op in &ops {
            sim.run(op);
        }
        sim.drain(None);
        prop_assert!(sim.state.steps.is_empty() && sim.state.lanes.is_empty(), "{:?}", sim.state);
        for t in 0..3 {
            let mut order: Vec<u64> = sim.started.iter().filter(|(_, u)| *u == t).map(|(seq, _)| *seq).collect();
            // A rollback runs under its action's seq, in its place, straight after it.
            order.dedup();
            prop_assert!(order.windows(2).all(|w| w[0] < w[1]), "lane {t} ran {order:?}");
        }
    }

    /// With one torrent's parts never ending (a stalled drive), every step ends but those that touch
    /// it or wait behind one that waits: a slow step delays another torrent's only through a
    /// selection that holds both.
    #[test]
    fn a_slow_step_delays_another_torrents_only_through_a_selection_of_both(ops in prop::collection::vec(op(), 0..60), slow in 0u64..3) {
        let mut sim = Sim::default();
        for op in &ops {
            sim.run(op);
        }
        sim.drain(Some(slow));
        // Waiting on it: a step that touches it, or one behind such a step in one of its lanes.
        let mut waits: BTreeSet<u64> = sim.state.steps.iter().filter(|(_, s)| s.torrents.contains(&slow)).map(|(seq, _)| *seq).collect();
        loop {
            let more: BTreeSet<u64> = sim
                .state
                .lanes
                .values()
                .flat_map(|lane| lane.iter().skip_while(|seq| !waits.contains(seq)).copied().collect::<Vec<_>>())
                .collect();
            if more.is_subset(&waits) {
                break;
            }
            waits.extend(more);
        }
        for (seq, step) in &sim.state.steps {
            prop_assert!(waits.contains(seq), "step {seq} on {:?} waits though nothing it waits behind touches {slow}", step.torrents);
        }
    }

    /// Any actions, selections among them, with moves and ends among them, then as many ⌘Z, with
    /// more moves and ends among those (so ⌘Z meets actions queued, running, part done and done),
    /// then every step ending, and ⌘Z again for what's still on the stack: everything is back where
    /// it was but what a restart cut short (rule 9), and nothing is left on the stack. One ⌘Z brings
    /// back a whole selection.
    #[test]
    fn as_many_undos_as_actions_bring_back_the_start(
        before in prop::collection::vec(op().prop_filter("no ⌘Z", |o| !matches!(o, Op::Undo)), 0..30),
        between in prop::collection::vec(
            prop_oneof![8 => (0usize..6).prop_map(Op::Move), 8 => (0usize..6).prop_map(Op::End), 1 => Just(Op::Stop), 1 => Just(Op::Restart)],
            0..40,
        ),
    ) {
        let mut sim = Sim::default();
        for op in &before {
            sim.run(op);
        }
        prop_assume!(sim.actions <= DEPTH);
        let mut between = between.into_iter();
        for _ in 0..sim.actions {
            sim.run(&Op::Undo);
            if let Some(op) = between.next() {
                sim.run(&op);
            }
        }
        for op in between {
            sim.run(&op);
        }
        sim.drain(None);
        // What ran again after a restart is on the stack too.
        for _ in 0..DEPTH {
            if sim.state.stack.is_empty() {
                break;
            }
            sim.run(&Op::Undo);
            sim.drain(None);
        }
        prop_assert!(sim.away.iter().all(|(t, n)| *n == 0 || sim.lost.contains(t)), "not all back: {:?} ({:?} cut short)", sim.away, sim.lost);
        prop_assert!(sim.state.stack.is_empty() && sim.state.steps.is_empty(), "{:?}", sim.state);
    }
}

/// The Moves of a selection (#270), on the machine: one runs, the others wait for it, whatever
/// their torrents, and start in the order they came as each ends.
#[test]
fn moves_of_several_torrents_run_one_after_another_in_the_order_they_came() {
    let mut sim = Sim::default();
    for t in [1, 2, 3] {
        sim.run(&Op::Alone(t));
    }
    assert_eq!(sim.started, [(1, 1)], "the first runs, the others wait though their lanes are free");
    assert_eq!(sim.state.waiting(2), Some(2));
    sim.ends(1, 1, false);
    assert_eq!(sim.started, [(1, 1), (2, 2)]);
    sim.ends(2, 2, false);
    assert_eq!(sim.started, [(1, 1), (2, 2), (3, 3)]);
}

/// Cancel move takes a waiting Move out of the queue: the one behind it goes on in its turn, and a
/// Move that runs can't be cancelled.
#[test]
fn a_cancelled_waiting_move_never_starts_and_the_queue_goes_on() {
    let mut sim = Sim::default();
    for t in [1, 2, 3] {
        sim.run(&Op::Alone(t));
    }
    assert_eq!(decide(&sim.state, &dequeue(1)), Err(Refusal::NotWaiting), "it runs");
    sim.run(&Op::Dequeue(2));
    assert_eq!(sim.state.waiting(2), None);
    sim.ends(1, 1, false);
    assert_eq!(sim.started, [(1, 1), (3, 3)], "the second never started");
}

/// A Move that waits for a step on its own lane doesn't let a later one overtake it.
#[test]
fn a_later_move_doesnt_overtake_one_waiting_on_its_lane() {
    let mut sim = Sim::default();
    sim.run(&Op::Action(on(&[1])));
    sim.run(&Op::Alone(1));
    sim.run(&Op::Alone(2));
    assert_eq!(sim.started, [(1, 1)], "the Move of 2 waits for the one of 1, which waits for its Delete");
    sim.moves(1, 1);
    sim.ends(1, 1, false);
    assert_eq!(sim.started, [(1, 1), (2, 1)]);
}

/// A Move waiting its turn holds no lane (#270's review, 3): what comes for its torrent meanwhile
/// (a Pause, a priority) runs at once, as nothing waits on another torrent.
#[test]
fn a_command_for_a_torrent_whose_move_waits_runs_at_once() {
    let mut sim = Sim::default();
    sim.run(&Op::Alone(1));
    sim.run(&Op::Alone(2));
    sim.run(&Op::Command(2));
    assert_eq!(sim.started, [(1, 1), (3, 2)], "the command of 2 runs while the Move of 1 does");
    assert_eq!(sim.state.waiting(2), Some(2), "the Move of 2 still waits");
    sim.ends(3, 2, false);
    sim.ends(1, 1, false);
    assert_eq!(sim.started, [(1, 1), (3, 2), (2, 2)]);
}

/// A Move joins its torrent's lane once it's its turn, behind what came for the torrent meanwhile
/// and still runs there: it's judged on the torrent as that leaves it.
#[test]
fn a_move_joins_its_lane_at_its_turn_behind_what_runs_there() {
    let mut sim = Sim::default();
    sim.run(&Op::Alone(1));
    sim.run(&Op::Alone(2));
    sim.run(&Op::Action(on(&[2])));
    assert_eq!(sim.started, [(1, 1), (3, 2)], "a Move to Trash of 2 runs at once");
    sim.ends(1, 1, false);
    assert_eq!(sim.started, [(1, 1), (3, 2)], "the Move of 2 waits behind it on its lane");
    assert_eq!(sim.state.lanes[&2], [3, 2]);
    sim.moves(3, 2);
    sim.ends(3, 2, false);
    assert_eq!(sim.started, [(1, 1), (3, 2), (2, 2)]);
}

/// An engine restart for new settings waits only for the Move under way (ADR 0008): from the
/// moment it begins no other starts, one at its turn behind a step of its lane included, which
/// leaves that lane, so what's behind it there runs. They still wait, and Cancel move takes one out.
#[test]
fn a_restart_for_new_settings_starts_no_waiting_move() {
    let mut sim = Sim::default();
    sim.run(&Op::Alone(1));
    sim.run(&Op::Action(on(&[4])));
    sim.run(&Op::Alone(4));
    sim.run(&Op::Alone(2));
    sim.ends(1, 1, false);
    sim.run(&Op::Command(4));
    assert_eq!(sim.state.lanes[&4], [2, 3, 5], "the Move of 4 at its turn, behind the Move to Trash of 4");
    sim.apply(&Event::Observed(Observed::Restarting));
    assert_eq!(sim.state.lanes[&4], [2, 5], "it left its lane");
    sim.ends(2, 4, false);
    assert_eq!(sim.started, [(1, 1), (2, 4), (5, 4)], "what was behind it runs, no Move");
    sim.ends(5, 4, false);
    assert_eq!((sim.state.waiting(4), sim.state.waiting(2)), (Some(3), Some(4)), "they still wait");
    sim.run(&Op::Dequeue(4));
    assert_eq!(sim.state.steps.keys().copied().collect::<Vec<_>>(), [4]);
    assert!(sim.state.lanes.is_empty(), "on no lane");
}

proptest! {
    /// Any Moves, cancels, ends, stops and restarts: Moves start in the order they came, one at a
    /// time (`sound` holds after every step), and once the running ones end, none is left waiting.
    #[test]
    fn moves_start_in_arrival_order_one_at_a_time(
        ops in prop::collection::vec(
            prop_oneof![
                4 => (0u64..3).prop_map(Op::Alone),
                2 => (0u64..3).prop_map(Op::Dequeue),
                3 => (0usize..6).prop_map(Op::End),
                1 => (0u64..3).prop_map(Op::Command),
                1 => torrents().prop_map(Op::Action),
                1 => Just(Op::Stop),
                1 => Just(Op::Restarting),
            ],
            0..60,
        ),
    ) {
        let mut sim = Sim::default();
        for op in &ops {
            sim.run(op);
        }
        prop_assert!(sim.alone.windows(2).all(|w| w[0] < w[1]), "Moves started out of order: {:?}", sim.alone);
        sim.drain(None);
        // A restart for new settings begun: only the Moves that hadn't started wait, on no lane.
        let left_waiting = sim.state.steps.iter().all(|(seq, st)| sim.state.restarting && st.alone() && !sim.state.on_lanes(*seq));
        prop_assert!(left_waiting && sim.state.lanes.is_empty(), "{:?}", sim.state);
    }
}

/// Moves among everything else: where Cancel move has something to decide, and chains end.
fn around_moves() -> impl Strategy<Value = Vec<Op>> {
    prop::collection::vec(
        prop_oneof![
            4 => (0u64..3).prop_map(Op::Alone),
            1 => (0u64..3).prop_map(Op::Replace),
            1 => (0u64..3).prop_map(Op::Dequeue),
            4 => (0usize..6).prop_map(Op::End),
            2 => torrents().prop_map(Op::Action),
            1 => (0u64..3).prop_map(Op::Trash),
            1 => (0usize..6).prop_map(Op::Move),
            1 => (0u64..3).prop_map(Op::Command),
            1 => Just(Op::Undo),
            1 => Just(Op::Restarting),
        ],
        0..30,
    )
}

fn made_by(ops: &[Op]) -> S {
    let mut sim = Sim::default();
    for op in ops {
        sim.run(op);
    }
    sim.state
}

proptest! {
    /// Cancel move is refused for a torrent not listed or being put back; otherwise it's refused
    /// just when the machine has no Move of it to dequeue.
    #[test]
    fn cancel_move_is_refused_unless_a_move_can_be_dequeued(ops in around_moves(), torrent in 0u64..3, listed in any::<bool>()) {
        use proto::TorrentRefusal as R;
        let s = made_by(&ops);
        let put_back = view::put_back_why(&s, torrent) == Some(R::BeingPutBack);
        let want = match (listed, put_back, decide(&s, &dequeue(torrent))) {
            (false, ..) => Some(R::NotInList),
            (true, true, _) => Some(R::BeingPutBack),
            (true, false, Ok(_)) => None,
            (true, false, Err(_)) => Some(R::NotWaitingToMove),
        };
        prop_assert_eq!(view::cancel_move_refusal(&s, listed, torrent), want, "{:?}", s);
    }
}

proptest! {
    /// A torrent's entries are a chain (#1032): after any sequence, no entry on the stack has a
    /// Move or a Replace of one of its torrents arriving after it, the Move cancelled or not.
    #[test]
    fn no_entry_stays_behind_a_move_or_a_replace_of_its_torrents(ops in around_moves()) {
        let mut sim = Sim::default();
        let mut ends: Vec<(u64, TorrentId)> = Vec::new();
        for op in &ops {
            sim.run(op);
            if let Op::Alone(t) | Op::Replace(t) = op {
                ends.push((sim.state.last_seq(), *t));
            }
        }
        for p in &sim.state.stack {
            let after = ends.iter().find(|(seq, t)| *seq > p.seq && sim.state.torrents_of(p).contains(t));
            prop_assert!(after.is_none(), "entry {} on {:?} behind {:?}: {:?}", p.seq, sim.state.torrents_of(p), after, sim.state);
        }
    }
}

proptest! {
    /// A state restored from what's kept is the one it was: the same lanes, but a Move before its
    /// turn is on its lane too, until the start drops it.
    #[test]
    fn a_state_restores_as_it_was(ops in around_moves()) {
        let s = made_by(&ops);
        let restored = S::restored(s.kept());
        prop_assert_eq!((&restored.stack, &restored.steps, &restored.left, restored.last), (&s.stack, &s.steps, &s.left, s.last_seq()));
        for t in 0..3 {
            let came = |s: &S| s.lane(t).filter(|(_, st)| !st.alone()).map(|(seq, _)| seq).collect::<Vec<_>>();
            prop_assert_eq!(came(&restored), came(&s), "{:?}", s);
        }
        let restarted = |s| decide(&s, &Event::Observed(Observed::Restarted { touched: BTreeSet::new() })).unwrap();
        let (restored, s) = (restarted(restored), restarted(S { restarting: false, ..s }));
        prop_assert_eq!(restored, s);
    }
}

/// A crash mid-action and mid-undo (rule 9): at the next start the entries of the torrents they
/// were under way on go, each part on its own, and so do those of a torrent the actor says it
/// touched; the other torrents' stay, and nothing is put back on the stack.
#[test]
fn a_crash_drops_the_entries_of_the_torrents_it_touched_and_keeps_the_others() {
    let mut sim = Sim::default();
    // 1: a selection of 1 and 4, committed; 2: of 2, committed; 3: of 3, committed; 4: of 5, committed.
    for t in [vec![1, 4], vec![2], vec![3], vec![5]] {
        sim.run(&Op::Action(on(&t)));
        let seq = sim.state.top().unwrap().seq;
        for t in t {
            sim.moves(seq, t);
            sim.ends(seq, t, false);
        }
    }
    // ⌘Z on 4: its undo runs on 5. Then a Delete of 1 runs, and a crash cuts both short.
    sim.run(&Op::Undo);
    sim.run(&Op::Action(on(&[1])));
    sim.moves(6, 1);
    assert_eq!(sim.underway(), [(5, 5), (6, 1)]);
    let s = decide(&sim.state, &Event::Observed(Observed::Restarted { touched: on(&[3]) })).unwrap();
    let stack: Vec<(u64, BTreeSet<TorrentId>)> = s.stack.iter().map(|p| (p.seq, s.torrents_of(p))).collect();
    assert_eq!(
        stack,
        [(1, on(&[4])), (2, on(&[2])), (6, on(&[1]))],
        "1 loses its part on 1, 3 and 4 go; the Delete running stays, to be ended"
    );
    assert_eq!(new_left(&sim.state, &s), [left(4, Leave::Dropped), left(3, Leave::Dropped)]);
    assert!(s.steps.values().all(|st| matches!(st.what, What::Action(_))), "the undo is gone: {:?}", s.steps);
}

/// Past 20 actions the oldest is off the stack, and those left come off newest first.
#[test]
fn past_twenty_the_oldest_is_gone() {
    let mut s = S::default();
    for _ in 0..DEPTH + 5 {
        s = decide(&s, &action(&[1])).unwrap();
        let seq = s.top().unwrap().seq;
        s = decide(&s, &finished(seq, 1, 1)).unwrap();
    }
    let mut taken = Vec::new();
    while let Ok(next) = decide(&s, &UNDO) {
        taken.push(next.steps.values().find_map(|st| match st.what {
            What::Undo { of, .. } if !s.steps.values().any(|o| matches!(o.what, What::Undo { of: was, .. } if was == of)) => Some(of),
            _ => None,
        }));
        s = next;
    }
    assert_eq!(taken, (6..=DEPTH as u64 + 5).rev().map(Some).collect::<Vec<_>>());
}

/// The user's sequence (#190), on the machine: Delete A, Delete B, ⌘Z, ⌘Z while both still run.
/// Each ⌘Z takes the next one down at once, and both roll back side by side.
#[test]
fn delete_a_delete_b_undo_undo_aborts_b_then_a_and_both_roll_back_at_once() {
    let mut sim = Sim::default();
    sim.run(&Op::Action(on(&[1])));
    sim.run(&Op::Action(on(&[2])));
    sim.moves(1, 1);
    sim.moves(2, 2);
    sim.run(&Op::Undo);
    assert_eq!(sim.state.steps[&2].phase, StepPhase::Aborting, "B first");
    sim.run(&Op::Undo);
    assert_eq!(sim.state.steps[&1].phase, StepPhase::Aborting, "then A");
    assert!(sim.state.stack.is_empty());
    sim.ends(1, 1, false);
    sim.ends(2, 2, false);
    let rollbacks: Vec<(u64, StepPhase)> = sim
        .state
        .steps
        .values()
        .map(|st| match st.what {
            What::Undo { of, .. } => (of, st.phase),
            What::Action(_) | What::Command(_) => (0, st.phase),
        })
        .collect();
    assert_eq!(rollbacks, [(1, StepPhase::Running), (2, StepPhase::Running)], "side by side");
    sim.drain(None);
    assert!(sim.away.values().all(|n| *n == 0));
}

/// ⌘Z on a Move to Trash still running waits for it (ADR 0015): it isn't stopped, it moves every
/// item it was asked to, and then its undo puts them all back, in its place on the lanes.
#[test]
fn undo_of_a_running_move_to_trash_waits_for_it_then_puts_back_all_it_moved() {
    let mut sim = Sim::default();
    sim.run(&Op::Trash(1));
    sim.moves(1, 1);
    sim.run(&Op::Undo);
    assert_eq!(sim.state.steps[&1].phase, StepPhase::Aborting);
    assert!(sim.state.stack.is_empty(), "off the stack at once");
    assert!(sim.world.aborted.is_empty(), "not told to stop");
    sim.moves(1, 1);
    sim.moves(1, 1);
    assert_eq!(sim.away[&1], 3, "it went on moving");
    sim.ends(1, 1, false);
    assert!(matches!(&sim.state.steps[&1].what, What::Undo { of: 1, parts } if parts[&1] == Part::Doing(entry(1, 3))), "{:?}", sim.state);
    sim.drain(None);
    assert_eq!(sim.away[&1], 0);
    assert_eq!(sim.state.left.back(), Some(&left(1, Leave::Undone { refused: Vec::new(), stayed: Vec::new() })));
}

/// The user's sequence (#190), on the machine: Move to Trash file 1 of A, file 2 of A, Delete A,
/// ⌘Z ×3, while the first move runs. The Delete and the second move, queued behind it, are dropped;
/// the first is aborted, then rolled back.
#[test]
fn two_moves_and_a_delete_of_one_torrent_then_three_undos_unwind_it_in_order() {
    let mut sim = Sim::default();
    for _ in 0..3 {
        sim.run(&Op::Action(on(&[1])));
    }
    sim.moves(1, 1);
    for _ in 0..3 {
        sim.run(&Op::Undo);
    }
    assert_eq!(sim.state.steps.keys().copied().collect::<Vec<_>>(), [1], "the Delete and the second move never started");
    assert_eq!(sim.state.steps[&1].phase, StepPhase::Aborting);
    sim.drain(None);
    assert!(sim.away.values().all(|n| *n == 0) && sim.started.len() == 2, "the first and its rollback: {:?}", sim.started);
}

/// The same, once all three are done: their undos queue on A's lane in press order, newest first.
#[test]
fn undos_of_one_torrents_steps_run_on_its_lane_in_press_order() {
    let mut sim = Sim::default();
    for seq in 1..=3 {
        sim.run(&Op::Action(on(&[1])));
        sim.moves(seq, 1);
        sim.ends(seq, 1, false);
    }
    for _ in 0..3 {
        sim.run(&Op::Undo);
    }
    let lane: Vec<u64> = sim.state.lanes[&1]
        .iter()
        .map(|seq| match sim.state.steps[seq].what {
            What::Undo { of, .. } => of,
            What::Action(_) | What::Command(_) => 0,
        })
        .collect();
    assert_eq!(lane, [3, 2, 1]);
    sim.drain(None);
    assert!(sim.away.values().all(|n| *n == 0));
}

/// #468's review: an undo of a selection, one torrent's part held (a stalled drive). The other,
/// back, is free at once: a command for it runs while the undo still runs on the first.
#[test]
fn a_torrent_back_is_free_while_another_part_of_its_undo_runs() {
    let s = after(&[action(&[1, 2]), finished(1, 1, 1), finished(1, 2, 1), UNDO, back(2, 1), command(1)]);
    assert_eq!(s.steps[&2].phase, StepPhase::Running, "the undo still runs on 2");
    assert_eq!(s.lanes.get(&1).map(|l| l.iter().copied().collect::<Vec<_>>()), Some(vec![3]), "1's lane holds only the command");
    assert_eq!(s.steps[&3].phase, StepPhase::Running, "which runs at once");
    assert!(view::put_back_why(&s, 2).is_some() && !view::put_back_why(&s, 1).is_some());
}

/// #468's review, #1032: a Move to Trash that came while a Move of its torrent waited its turn behind
/// another's ran first, and stays: the Move came before it. ⌘Z on it once that Move runs: its undo
/// waits behind the Move on the lane, and the torrent's commands are refused as the Move's (Moving),
/// not as being put back. Once the Move is over, the undo runs (the actor refuses it, its files' paths
/// changed), and they're refused as being put back.
#[test]
fn an_undo_behind_a_move_of_its_torrent_refuses_as_the_move() {
    let before = [alone(2), alone(1), to_trash(1), finished(3, 1, 1), command_over(1, 2), UNDO];
    let s = after(&before);
    assert_eq!(s.steps[&2].phase, StepPhase::Running, "the Move of 1 runs");
    assert_eq!(s.lanes.get(&1).map(|l| l.iter().copied().collect::<Vec<_>>()), Some(vec![2, 4]), "the undo behind it");
    assert_eq!(view::put_back_why(&s, 1), Some(proto::TorrentRefusal::Moving));
    let s = after(&[&before[..], &[command_over(2, 1)]].concat());
    assert_eq!(view::put_back_why(&s, 1), Some(proto::TorrentRefusal::BeingPutBack), "the Move over, the undo runs");
}

/// A selection whose part on one torrent changed nothing (it was refused) is one entry holding what
/// did happen; its undo is of the others only.
#[test]
fn a_selection_failed_in_part_holds_what_did_happen() {
    let mut sim = Sim::default();
    sim.run(&Op::Action(on(&[0, 1, 2])));
    sim.moves(1, 0);
    sim.moves(1, 2);
    sim.ends(1, 1, true);
    sim.ends(1, 0, false);
    sim.ends(1, 2, false);
    assert_eq!(sim.state.stack.iter().map(|p| sim.state.torrents_of(p)).collect::<Vec<_>>(), [on(&[0, 2])]);
    sim.run(&Op::Undo);
    assert_eq!(sim.state.steps.values().next().map(|s| s.torrents.clone()), Some(on(&[0, 2])));
    sim.drain(None);
    assert!(sim.away.values().all(|n| *n == 0));
}

/// The record of why entries left holds the last [`Left::KEPT`], the newest.
#[test]
fn the_record_of_why_entries_left_is_bounded_to_the_newest() {
    let mut s = S::default();
    for _ in 0..DEPTH + Left::KEPT + 10 {
        s = decide(&s, &action(&[1])).unwrap();
    }
    assert_eq!(s.left.len(), Left::KEPT);
    assert!(s.left.iter().all(|l| l.why == Leave::Aged));
    assert!(s.left.iter().map(|l| l.seq).collect::<Vec<_>>().windows(2).all(|w| w[0] < w[1]), "oldest first");
    assert_eq!(s.left.back().map(|l| l.seq), Some(s.stack[0].seq - 1), "the newest to leave is the one just under the stack");
}

/// An action behind a step on a torrent's lane is found by what it does there: one that removes
/// the torrent cancels what it waits behind; one that doesn't, or nothing behind, cancels nothing.
#[test]
fn an_action_that_removes_a_torrent_is_found_behind_the_step_it_waits_for() {
    let waiting_for = |behind: E| decide(&decide(&S::default(), &command(1)).unwrap(), &behind).unwrap();
    let s = waiting_for(action(&[1]));
    let lane: Vec<u64> = s.lane(1).map(|(seq, _)| seq).collect();
    let [first, behind] = lane[..] else { panic!("a command, then an action behind it: {lane:?}") };
    assert!(s.removed_behind(first, 1), "the action waits behind the command, and removes it");
    assert!(!s.removed_behind(behind, 1), "nothing waits behind the action itself");
    assert!(!waiting_for(to_trash(1)).removed_behind(first, 1), "one that doesn't remove it");
}

/// The actor is told to stop an aborting action once: news of its part while it stops doesn't
/// tell it again.
#[test]
fn an_aborting_action_is_told_to_stop_once() {
    let s = decide(&S::default(), &action(&[1])).unwrap();
    let seq = s.lane(1).next().map(|(seq, _)| seq).expect("on its lane");
    let mut world = World::default();
    assert_eq!(super::next(&s, &world), Some(Do::Start(seq, 1)));
    world.started.insert((seq, 1));
    let s = decide(&s, &UNDO).unwrap();
    world.follow(&UNDO, &s);
    assert_eq!(super::next(&s, &world), Some(Do::Abort(seq)), "a ⌘Z while it runs stops it");
    world.aborted.insert(seq);
    let moved = Event::Observed(Observed::Moved(seq, 1, Run(1, false)));
    let s = decide(&s, &moved).unwrap();
    world.follow(&moved, &s);
    assert_eq!(super::next(&s, &world), None, "still stopping: told once");
}

/// A torrent an undo puts back behind a command of it that doesn't run alone is refused as being
/// put back: only a Move before the undo makes it the Move's refusal.
#[test]
fn a_put_back_behind_a_command_that_doesnt_run_alone_is_refused_as_being_put_back() {
    let s = decide(&S::default(), &action(&[1])).unwrap();
    let seq = s.lane(1).next().map(|(seq, _)| seq).expect("on its lane");
    let s = decide(&s, &finished(seq, 1, 1)).unwrap();
    let s = decide(&decide(&s, &command(1)).unwrap(), &UNDO).unwrap();
    let lane: Vec<bool> = s.lane(1).map(|(_, step)| matches!(step.what, What::Undo { .. })).collect();
    assert_eq!(lane, [false, true], "the command, then the undo behind it");
    assert_eq!(view::put_back_why(&s, 1), Some(proto::TorrentRefusal::BeingPutBack));
}

/// Being put back, a torrent's actions are refused for why, but Cancel move behind a Move
/// waiting there: it still takes the Move out.
#[test]
fn being_put_back_refuses_all_but_cancel_move_behind_a_move() {
    let info = proto::TorrentInfo {
        id: 1,
        info_hash: "hash1".into(),
        name: None,
        status: proto::Status::Paused,
        content: None,
        uploaded_bytes: 0,
        download_bytes_per_sec: 0,
        upload_bytes_per_sec: 0,
        live_peers: 0,
        original_name: None,
        trackers: Vec::new(),
        location: None,
        actions: proto::Actions::new(|_| proto::Answer::Does),
    };
    let refused = |why| proto::Answer::Refused { why };
    let behind_move = view::put_back(info.clone(), proto::TorrentRefusal::WaitingToMove);
    assert_eq!(behind_move.actions.cancel_move, proto::Answer::Does, "Cancel move takes the Move out");
    assert_eq!(behind_move.actions.move_to, refused(proto::TorrentRefusal::WaitingToMove));
    let put_back = view::put_back(info, proto::TorrentRefusal::BeingPutBack);
    assert_eq!(put_back.actions.cancel_move, refused(proto::TorrentRefusal::BeingPutBack), "no Move to take out");
}

/// A Move queued on its lane at its turn, behind an action that runs there, isn't shown done: it's
/// judged at its turn. Not even as a command run shows a check due: under way.
#[test]
fn a_move_queued_at_its_turn_is_not_shown_done() {
    use view::{Acting, Torrents, Undoing};
    struct One(lifecycle::State);
    impl Torrents<Run, Entry> for One {
        fn ids(&self) -> BTreeSet<TorrentId> {
            BTreeSet::from([1])
        }
        fn now(&self, id: TorrentId) -> Option<lifecycle::State> {
            (id == 1).then(|| self.0.clone())
        }
        fn row(&self, _: TorrentId, _: &BTreeMap<usize, proto::Priority>, _: Option<&lifecycle::State>) -> Option<proto::TorrentInfo> {
            None
        }
        // The action before the Move leaves the row as it is.
        fn acting<'a>(&'a self, _: &'a Run) -> Acting<'a> {
            Acting::Renames
        }
        fn undoing<'a>(&'a self, _: &'a Entry) -> Undoing<'a> {
            Undoing::Renames
        }
    }
    let run = Event::Observed(Observed::Arrived { seq: 0, what: Arrival::Action(BTreeMap::from([(1, Run(0, false))])) });
    let m: S = decide(&decide(&S::default(), &run).unwrap(), &alone(1)).unwrap();
    let lane: Vec<(bool, StepPhase)> = m.lane(1).map(|(_, step)| (step.alone(), step.phase)).collect();
    assert_eq!(lane, [(false, StepPhase::Running), (true, StepPhase::Queued)], "the action runs, the Move queued behind it");
    let due = lifecycle::State::new(lifecycle::Wants::Run, lifecycle::Phase::CheckDue { was: Box::new(lifecycle::Phase::Ready) });
    let torrents = One(due.clone());
    let shown = view::shown(&torrents, &m, 1).expect("listed");
    assert_eq!(shown.state, Some(due), "its check still due");
}

/// A record restored from what's kept holds the last [`Left::KEPT`] too, the newest: one of exactly
/// that many is kept whole, a longer one loses its oldest.
#[test]
fn a_restored_record_of_why_entries_left_is_bounded_to_the_newest() {
    let record = |n: u64| (1..=n).map(|seq| left(seq, Leave::Aged)).collect::<Vec<_>>();
    let seqs = |s: &S| s.why_left().map(|l| l.seq).collect::<Vec<_>>();
    let kept = Left::KEPT as u64;
    let whole = S::restored(Kept { stack: Vec::new(), steps: BTreeMap::new(), left: record(kept).into(), last: kept });
    assert_eq!(seqs(&whole), (1..=kept).collect::<Vec<_>>(), "as many as kept: all of them");
    let over = S::restored(Kept { stack: Vec::new(), steps: BTreeMap::new(), left: record(kept + 1).into(), last: kept + 1 });
    assert_eq!(seqs(&over), (2..=kept + 1).collect::<Vec<_>>(), "one over: the oldest goes");
}

/// The undo of a selection with one part refused: the entry left undone, saying which part didn't
/// come back and why, for every client to read (#235).
#[test]
fn an_undo_of_a_selection_refused_in_part_says_which_part_in_why_it_left() {
    let mut sim = Sim::default();
    sim.run(&Op::Action(on(&[0, 1])));
    for t in 0..2 {
        sim.moves(1, t);
        sim.ends(1, t, false);
    }
    sim.run(&Op::Undo);
    let undo = *sim.state.steps.keys().next().expect("its undo");
    sim.ends(undo, 0, false);
    sim.ends(undo, 1, true);
    let not = proto::NotBack { torrent: proto::Named { id: 1, name: "t1".into() }, action: UndoAction::Delete, why: CantUndo::NotKept };
    assert_eq!(sim.state.left.back(), Some(&left(1, Leave::Undone { refused: vec![not], stayed: Vec::new() })));
}

/// A Move to Trash's undo is carried out only for a torrent that's in the list, the same one, and
/// that moving files to the Trash would do something to now (every phase and what's wanted; each phase's
/// reason by its own arm, no `_`): the lifecycle's own answer, in the words of Undo.
#[test]
fn a_file_trash_is_undone_only_where_trashing_files_would_do_something() {
    use ::machine::Every;
    use lifecycle::Phase as P;
    use proto::{Action, Answer};
    assert_eq!(files_back(None), Err(CantUndo::NotInList), "not in the list");
    for state in lifecycle::State::every() {
        let got = files_back(Some(&state));
        let does = lifecycle::answer(&state, Action::TrashFiles) == Answer::Does;
        let want = match &state.phase {
            P::DestinationUnavailable { reason, .. } => Err(CantUndo::Destination { reason: reason.clone() }),
            P::Deleting { .. } | P::DeleteFailed { .. } => Err(CantUndo::Deleting),
            P::FetchingInfo | P::FetchFailed { .. } | P::Deleted => Err(CantUndo::NotInList),
            // Moving, it waits its turn on its lane, then is carried out where the files are.
            P::CheckDue { .. }
            | P::Checking { .. }
            | P::Ready
            | P::Unchecked
            | P::FilesDontMatch { .. }
            | P::Error { .. }
            | P::Moving { .. } => Ok(()),
        };
        assert_eq!(got, want, "{state:?}");
        assert_eq!(got.is_ok(), does, "it agrees with what moving files to the Trash does: {state:?}");
    }
}

/// A Rename's undo refused as a Rename is says why in Undo's words, one row per refusal (and per
/// reason a Rename isn't done): a name or a path taken (the person's file at one of its paths: an
/// undo asks nothing, Q2 of ADR 0015's step 5), its destination away; the rest as the refusal
/// itself.
#[test]
fn a_renames_undo_refused_says_why_in_undos_words() {
    use proto::{Action, Kept, KeptWhy, Named, NotMoved, TorrentRefusal as R, Unavailable};
    let path = |p: &str| proto::AbsolutePath::new(p).unwrap();
    let reason = Unavailable::FolderMissing { path: path("/to") };
    let not_renamed = |why| R::NotRenamed { name: "t".into(), why };
    let found = proto::Found { index: 0, path: path("/to/t"), dev: 1, ino: 2, len: 3, secs: 0, nanos: 0 };
    let kept = vec![Kept { path: path("/to/t"), why: KeptWhy::NoTrash }];
    let taken = CantUndo::PathTaken { path: path("/to/t") };
    let rows: Vec<(R, Option<CantUndo>)> = vec![
        (R::NameOfAnother { path: path("/to/t"), other: "o".into() }, Some(taken.clone())),
        (R::AnothersFiles { path: path("/to/t") }, Some(taken.clone())),
        (not_renamed(NotMoved::Taken { path: path("/to/t") }), Some(taken.clone())),
        (R::Clash { files: vec![found] }, Some(taken)),
        // A clash that names no path has none to say is taken: refused as it is.
        (R::Clash { files: vec![] }, None),
        (R::NotInList, Some(CantUndo::NotInList)),
        (R::Deleting, Some(CantUndo::Deleting)),
        (R::PartlyDeleted, Some(CantUndo::Deleting)),
        (
            R::DestinationUnavailable { action: Action::Rename, reason: reason.clone() },
            Some(CantUndo::Destination { reason: reason.clone() }),
        ),
        (not_renamed(NotMoved::Unavailable { reason: reason.clone() }), Some(CantUndo::Destination { reason })),
        (not_renamed(NotMoved::NotAFolder { path: path("/to/t") }), Some(CantUndo::NotAFolder { path: path("/to/t") })),
        // As the refusal itself.
        (not_renamed(NotMoved::Cancelled), None),
        (R::NoInfoYet, None),
        (R::NotChecking, None),
        (R::NothingToReplace, None),
        (R::AsksFirst { yours: Vec::new() }, None),
        (R::UsedBy { other: Named { id: 2, name: "o".into() }, path: path("/to/t") }, None),
        (R::FetchFailed, None),
        (R::NoFile { index: 0 }, None),
        (R::NotTrashed { name: "t".into(), kept: kept.clone() }, None),
        (R::FilesNotTrashed { name: "t".into(), kept }, None),
        (R::IntoItself, None),
        (R::AlreadyThere, None),
        (R::NotMoved { name: "t".into(), why: NotMoved::DiskFull }, None),
        (R::Unchecked, None),
        (R::Checking, None),
        (R::OnlyCase, None),
        (R::OnlyNormalization, None),
        (R::ClashChanged { path: path("/to/t") }, None),
        (R::NameTaken { path: path("/to/t") }, None),
        (R::NotWaitingToMove, None),
        // Never met: its undo runs on the lane before a Move of it, which dropped its entry as it
        // came (#1032), and no two steps of a torrent run at once.
        (R::Moving, None),
        (R::WaitingToMove, None),
        (R::BeingPutBack, None),
        (
            R::NotPlaced { files: vec!["a".into()], why: proto::NotPlaced::Failed { why: NotMoved::Taken { path: path("/to/t/a") } } },
            Some(CantUndo::PathTaken { path: path("/to/t/a") }),
        ),
        (R::NotPlaced { files: vec!["a".into()], why: proto::NotPlaced::SamePath { path: proto::FilePath::new("a").unwrap() } }, None),
    ];
    // Every refusal has a row: a new one is a new arm here, then a new row.
    fn kind(why: &R) -> u8 {
        match why {
            R::NotInList => 0,
            R::NoInfoYet => 1,
            R::NotChecking => 2,
            R::NothingToReplace => 3,
            R::UsedBy { .. } => 4,
            R::FetchFailed => 5,
            R::Deleting => 6,
            R::PartlyDeleted => 7,
            R::DestinationUnavailable { .. } => 8,
            R::NoFile { .. } => 9,
            R::NotTrashed { .. } => 10,
            R::FilesNotTrashed { .. } => 11,
            R::Moving => 12,
            R::WaitingToMove => 13,
            R::NotWaitingToMove => 14,
            R::BeingPutBack => 15,
            R::Clash { .. } => 16,
            R::ClashChanged { .. } => 17,
            R::AnothersFiles { .. } => 18,
            R::IntoItself => 19,
            R::AlreadyThere => 20,
            R::NotMoved { .. } => 21,
            R::Unchecked => 22,
            R::NameOfAnother { .. } => 23,
            R::OnlyCase => 24,
            R::OnlyNormalization => 25,
            R::NotRenamed { .. } => 26,
            R::AsksFirst { .. } => 27,
            R::Checking => 28,
            R::NotPlaced { .. } => 29,
            R::NameTaken { .. } => 30,
        }
    }
    let kinds: BTreeSet<u8> = rows.iter().map(|(why, _)| kind(why)).collect();
    assert_eq!(kinds, (0..=30).collect(), "a row for every refusal");
    for (why, want) in rows {
        let want = want.unwrap_or_else(|| CantUndo::Refused { refusal: Box::new(proto::Refusal::Torrent { id: 7, why: why.clone() }) });
        assert_eq!(rename_undo_refused(7, why.clone()), want, "{why:?}");
    }
}

/// Rule 9, item by item: nothing goes back over what's at its path, an item already back is left
/// alone wherever the Trash is, and one gone from the Trash never comes from nothing.
#[test]
fn an_item_never_goes_over_what_is_at_its_path() {
    use super::{AtPath, Item, TrashSpot, item};
    let paths = [AtPath::Free, AtPath::Same, AtPath::Other, AtPath::Folder, AtPath::NotAFolder];
    for trash in [TrashSpot::AsItWent, TrashSpot::Gone] {
        for path in paths {
            let moves = matches!(item(trash, path), Item::PutBack | Item::Merge);
            assert_eq!(moves, trash == TrashSpot::AsItWent && matches!(path, AtPath::Free | AtPath::Folder), "{trash:?} {path:?}");
            assert_eq!(item(trash, path) == Item::LeftAlone, path == AtPath::Same, "{trash:?} {path:?}");
        }
    }
}

/// An undo's client hears the same whichever torrent's part ended first (#1462): the torrents by id, as the
/// entry lists them, a Delete if any part is one, and none back, the first one's reason.
#[test]
fn an_undos_answer_doesnt_depend_on_which_part_ended_first() {
    let named = |id| Named { id, name: format!("t{id}") };
    let path = |id| proto::AbsolutePath::new(format!("/t{id}")).unwrap();
    // The first a torrent without info, removed by the Delete.
    let action = |id| if id == 0 { UndoAction::Remove } else { UndoAction::Delete };
    let answer = |order: [TorrentId; 4], comes_back: fn(TorrentId) -> bool| {
        let mut tally = Tally::default();
        for id in order {
            let part = match comes_back(id) {
                true => {
                    let undo = Undoable { seq: 1, action: action(id), torrents: vec![named(id)] };
                    Ok((undo, vec![InTrash { path: path(id), why: Stayed::Taken }]))
                }
                false => Err((CantUndo::PathTaken { path: path(id) }, proto::Refusal::Undone)),
            };
            tally.add(action(id), named(id), part);
        }
        tally.answer(1, |refusal| refusal)
    };
    let orders = (0..256u64).map(|n| [n % 4, n / 4 % 4, n / 16 % 4, n / 64]).filter(|order| BTreeSet::from(*order).len() == 4);
    for order in orders {
        let undone = answer(order, |id| id != 1 && id != 2).unwrap();
        assert_eq!(undone.undo, Undoable { seq: 1, action: UndoAction::Delete, torrents: vec![named(0), named(3)] }, "{order:?}");
        assert_eq!(undone.refused.iter().map(|r| r.torrent.id).collect::<Vec<_>>(), [1, 2], "{order:?}");
        assert_eq!(undone.stayed.iter().map(|s| s.path.clone()).collect::<Vec<_>>(), [path(0), path(3)], "{order:?}");
        let undo = Undoable { seq: 1, action: UndoAction::Delete, torrents: (0..4).map(named).collect() };
        let refused = proto::Refusal::Undo { undo, why: CantUndo::PathTaken { path: path(0) } };
        assert_eq!(answer(order, |_| false).unwrap_err(), refused, "{order:?}");
    }
}

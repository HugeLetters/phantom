//! Move to… as a machine (#788): which Move has the floor, the folder picker, the service's clash
//! check or the clash dialogs, and which wait their turn. Moves are asked about one at a time,
//! first in, first out, as adds are ([`picker`](super::super::picker)): a Move started while
//! another is asked about waits, and none is lost.
//!
//! | State \ Event  | Pick(p)              | Start(m)           | Chosen(m)        | Clashing(a)      | Renamed(m)       | Over                      |
//! |----------------|----------------------|--------------------|------------------|------------------|------------------|---------------------------|
//! | Idle           | Picking(p)           | Checking(m)        | refused: unasked | refused: unasked | refused: unasked | refused: unasked          |
//! | Picking(p), q  | refused: picker open | Picking(p), q + m  | Checking(m), q   | refused: unasked | refused: unasked | the first of q, else Idle |
//! | Checking(m), q | Checking(m), q + p   | Checking(m), q + m | refused: unasked | Asking(a), q     | refused: unasked | the first of q, else Idle |
//! | Asking(a), q   | Asking(a), q + p     | Asking(a), q + m   | refused: unasked | refused: unasked | Checking(m), q   | the first of q, else Idle |
//!
//! "The first of q": a Pick waiting opens the picker (Picking), a Move waiting is checked
//! (Checking). Pure; the model carries out [`next`]: it opens the picker and sends the check, and
//! keeps each dialog's progress in the `Asking` it has the floor with.
//!
//! A Move whose dialogs ended with a new name given to some torrent (Rename…, #1019) isn't over: the
//! service is asked again whether those names clash (Asking → Checking, `Renamed`), and the dialogs
//! ask only about those that still do, the answers already given kept.
//!
//! What ends a Move is one event, `Over`, whatever it was: the picker cancelled or failing, no
//! clash found (the Moves sent at once), the check failing, or the last dialog answered (Cancel and
//! Escape included). What each does is the model's, not the queue's.
//!
//! Overlays are no events here ([`overlay`](crate::overlay) says which closes which): another one
//! opening over the clash dialog hides it, its Move and its answers so far as they were, till
//! nothing else is up; a dialog whose answer comes closes what's open to look at (the popover, a
//! menu, the palette) and waits only behind the open dialog, another question.

use std::collections::VecDeque;

use super::{Asking, Move, Pick};

#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    /// No Move is asked about, and none waits.
    #[default]
    Idle,
    /// The folder picker asks where Move to… goes.
    Picking { now: Pick, waiting: VecDeque<Turn> },
    /// The service is asked which torrents of this Move clash with files in its folder.
    Checking { now: Move, waiting: VecDeque<Turn> },
    /// The clash dialog asks about this Move's torrents, one after another.
    Asking { now: Asking, waiting: VecDeque<Turn> },
}

/// A Move waiting its turn: what it starts with when the floor is its.
#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    /// Move to…: the folder picker first.
    Pick(Pick),
    /// A Move to a folder: the clash check first.
    Move(Move),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Command(Command),
    Observed(Observed),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Move to… (Other…): ask for a folder, then move there.
    Pick(Pick),
    /// A Move to a folder known already (Move to ▸ a folder, Try again).
    Start(Move),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Observed {
    /// The picker gave a folder: the Move it makes.
    Chosen(Move),
    /// The service found torrents of the Move that clash: the dialogs ask about them.
    Clashing(Asking),
    /// The dialogs ended with names given for some torrents (#1019): the Move, with them, is checked again.
    Renamed(Move),
    /// The Move on the floor ended: sent, cancelled, or failed.
    Over,
}

/// What the model carries out for the Move on the floor.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Open the folder picker.
    Pick(Pick),
    /// Ask the service which torrents clash.
    Check(Move),
}

/// What the model has under way for the Move on the floor: [`next`]'s world.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Begun {
    #[default]
    Nothing,
    /// The folder picker is open.
    Picker,
    /// The clash check is sent, its answer not in.
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A Pick while the picker is open: no second opens.
    PickerOpen,
    /// An answer to something not asked now.
    Unasked,
}

pub fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
    use Event::{Command as C, Observed as O};
    let behind = |waiting: &VecDeque<Turn>, turn: Turn| {
        let mut waiting = waiting.clone();
        waiting.push_back(turn);
        waiting
    };
    match (state, event) {
        (State::Idle, C(Command::Pick(p))) => Ok(State::Picking { now: p.clone(), waiting: VecDeque::new() }),
        (State::Idle, C(Command::Start(m))) => Ok(State::Checking { now: m.clone(), waiting: VecDeque::new() }),
        (State::Idle, O(Observed::Chosen(_) | Observed::Clashing(_) | Observed::Renamed(_) | Observed::Over)) => Err(Refusal::Unasked),

        (State::Picking { .. }, C(Command::Pick(_))) => Err(Refusal::PickerOpen),
        (State::Picking { now, waiting }, C(Command::Start(m))) => {
            Ok(State::Picking { now: now.clone(), waiting: behind(waiting, Turn::Move(m.clone())) })
        }
        (State::Picking { waiting, .. }, O(Observed::Chosen(m))) => Ok(State::Checking { now: m.clone(), waiting: waiting.clone() }),
        (State::Picking { .. }, O(Observed::Clashing(_) | Observed::Renamed(_))) => Err(Refusal::Unasked),
        (State::Picking { waiting, .. }, O(Observed::Over)) => Ok(after(waiting)),

        (State::Checking { now, waiting }, C(Command::Pick(p))) => {
            Ok(State::Checking { now: now.clone(), waiting: behind(waiting, Turn::Pick(p.clone())) })
        }
        (State::Checking { now, waiting }, C(Command::Start(m))) => {
            Ok(State::Checking { now: now.clone(), waiting: behind(waiting, Turn::Move(m.clone())) })
        }
        (State::Checking { .. }, O(Observed::Chosen(_) | Observed::Renamed(_))) => Err(Refusal::Unasked),
        (State::Checking { waiting, .. }, O(Observed::Clashing(a))) => Ok(State::Asking { now: a.clone(), waiting: waiting.clone() }),
        (State::Checking { waiting, .. }, O(Observed::Over)) => Ok(after(waiting)),

        (State::Asking { now, waiting }, C(Command::Pick(p))) => {
            Ok(State::Asking { now: now.clone(), waiting: behind(waiting, Turn::Pick(p.clone())) })
        }
        (State::Asking { now, waiting }, C(Command::Start(m))) => {
            Ok(State::Asking { now: now.clone(), waiting: behind(waiting, Turn::Move(m.clone())) })
        }
        (State::Asking { .. }, O(Observed::Chosen(_) | Observed::Clashing(_))) => Err(Refusal::Unasked),
        (State::Asking { waiting, .. }, O(Observed::Renamed(m))) => Ok(State::Checking { now: m.clone(), waiting: waiting.clone() }),
        (State::Asking { waiting, .. }, O(Observed::Over)) => Ok(after(waiting)),
    }
}

/// The floor after a Move ends: the one that waited longest, else none.
fn after(waiting: &VecDeque<Turn>) -> State {
    let mut waiting = waiting.clone();
    match waiting.pop_front() {
        None => State::Idle,
        Some(Turn::Pick(now)) => State::Picking { now, waiting },
        Some(Turn::Move(now)) => State::Checking { now, waiting },
    }
}

/// What the Move on the floor needs, while it isn't under way (`begun`). Level-triggered: asking
/// again is safe.
pub fn next(state: &State, begun: &Begun) -> Option<Do> {
    match (state, begun) {
        (State::Picking { now, .. }, Begun::Nothing | Begun::Check) => Some(Do::Pick(now.clone())),
        (State::Checking { now, .. }, Begun::Nothing | Begun::Picker) => Some(Do::Check(now.clone())),
        (State::Picking { .. }, Begun::Picker) | (State::Checking { .. }, Begun::Check) => None,
        (State::Idle | State::Asking { .. }, Begun::Nothing | Begun::Picker | Begun::Check) => None,
    }
}

/// The machine as a [`Machine`](machine::Machine), given what's under way. Only ever named, as a
/// type.
#[allow(dead_code)]
pub struct Moves;

impl machine::Machine for Moves {
    type State = State;
    type Event = Event;
    type Refusal = Refusal;
    type World = Begun;
    type Do = Do;

    fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
        decide(state, event)
    }

    fn next(state: &State, begun: &Begun) -> Option<Do> {
        next(state, begun)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use machine::every;
    use machine::{DecideRow, Row, decide_table, sequences};
    use proto::{AbsolutePath, TorrentId};

    use super::super::Clash;
    use super::*;

    fn pick(id: TorrentId) -> Pick {
        Pick { ids: vec![id], leaves: None }
    }

    fn mv(id: TorrentId) -> Move {
        Move {
            to: AbsolutePath::new("/Films").unwrap(),
            order: vec![id],
            skipped: Vec::new(),
            selected: 1,
            leaves: None,
            rename: None,
            place: None,
            named: BTreeMap::new(),
            answered: BTreeMap::new(),
        }
    }

    fn ask(id: TorrentId) -> Asking {
        let dialog = Clash {
            id,
            name: format!("torrent {id}"),
            to: AbsolutePath::new("/Films").unwrap(),
            files: Vec::new(),
            remaining: 0,
            at: 1,
            of: 1,
            apply_to_rest: false,
            renames: None,
            places: false,
            names: None,
            other: None,
            renaming: None,
            explained: None,
        };
        Asking { move_: mv(id), clashing: [(id, Vec::new(), None)].into(), chosen: BTreeMap::new(), of: 1, dialog }
    }

    /// The torrent a Move stands for in these samples: each is of one.
    fn of_turn(t: &Turn) -> TorrentId {
        match t {
            Turn::Pick(p) => p.ids[0],
            Turn::Move(m) => m.order[0],
        }
    }

    impl State {
        fn queue(&self) -> Vec<TorrentId> {
            match self {
                State::Idle => Vec::new(),
                State::Picking { waiting, .. } | State::Checking { waiting, .. } | State::Asking { waiting, .. } => {
                    waiting.iter().map(of_turn).collect()
                }
            }
        }

        /// Every Move in the machine: the one on the floor, then those waiting, in order.
        fn moves(&self) -> Vec<TorrentId> {
            let floor = match self {
                State::Idle => None,
                State::Picking { now, .. } => Some(now.ids[0]),
                State::Checking { now, .. } => Some(now.order[0]),
                State::Asking { now, .. } => Some(now.move_.order[0]),
            };
            floor.into_iter().chain(self.queue()).collect()
        }
    }

    fn waiting(turns: Vec<Turn>) -> VecDeque<Turn> {
        turns.into()
    }

    // Torrents 1 to 3 are in the machine in some states; 4 is never in one.
    every!(State {
        State::Idle => [State::Idle],
        State::Picking { .. } => [
            State::Picking { now: pick(1), waiting: waiting(vec![]) },
            State::Picking { now: pick(1), waiting: waiting(vec![Turn::Move(mv(2)), Turn::Pick(pick(3))]) },
        ],
        State::Checking { .. } => [
            State::Checking { now: mv(1), waiting: waiting(vec![]) },
            State::Checking { now: mv(1), waiting: waiting(vec![Turn::Pick(pick(2)), Turn::Move(mv(3))]) },
        ],
        State::Asking { .. } => [
            State::Asking { now: ask(1), waiting: waiting(vec![]) },
            State::Asking { now: ask(1), waiting: waiting(vec![Turn::Move(mv(2))]) },
            State::Asking { now: ask(1), waiting: waiting(vec![Turn::Pick(pick(2)), Turn::Move(mv(3))]) },
        ],
    });

    every!(Command {
        Command::Pick(_) => [Command::Pick(pick(4))],
        Command::Start(_) => [Command::Start(mv(4))],
    });

    every!(Observed {
        Observed::Chosen(_) => [Observed::Chosen(mv(1))],
        Observed::Clashing(_) => [Observed::Clashing(ask(1))],
        Observed::Renamed(_) => [Observed::Renamed(mv(1))],
        Observed::Over => [Observed::Over],
    });

    every!(Event {
        Event::Command(_) => <Command as machine::Every>::every().into_iter().map(Event::Command),
        Event::Observed(_) => <Observed as machine::Every>::every().into_iter().map(Event::Observed),
    });

    type R = DecideRow<Moves>;

    fn command(e: &Event) -> Option<&Command> {
        match e {
            Event::Command(c) => Some(c),
            Event::Observed(_) => None,
        }
    }

    fn picking(s: &State) -> bool {
        matches!(s, State::Picking { .. })
    }

    fn checking(s: &State) -> bool {
        matches!(s, State::Checking { .. })
    }

    fn queue_of(s: &State) -> VecDeque<Turn> {
        match s {
            State::Idle => VecDeque::new(),
            State::Picking { waiting, .. } | State::Checking { waiting, .. } | State::Asking { waiting, .. } => waiting.clone(),
        }
    }

    fn rows() -> Vec<R> {
        vec![
            Row {
                says: "Move to… with no Move asked about opens the picker, with nothing waiting",
                when: |s, e| *s == State::Idle && matches!(command(e), Some(Command::Pick(_))),
                then: |_, e, r| matches!((e, r), (Event::Command(Command::Pick(p)), Ok(State::Picking { now, waiting })) if now == p && waiting.is_empty()),
            },
            Row {
                says: "a Move to a folder with no Move asked about is checked at once, with nothing waiting",
                when: |s, e| *s == State::Idle && matches!(command(e), Some(Command::Start(_))),
                then: |_, e, r| matches!((e, r), (Event::Command(Command::Start(m)), Ok(State::Checking { now, waiting })) if now == m && waiting.is_empty()),
            },
            Row {
                says: "Move to… while the picker is open is refused: no second opens",
                when: |s, e| picking(s) && matches!(command(e), Some(Command::Pick(_))),
                then: |_, _, r| *r == Err(Refusal::PickerOpen),
            },
            Row {
                says: "a Move started while another is asked about waits last, and the one asked about stays",
                when: |s, e| *s != State::Idle && command(e).is_some() && !(picking(s) && matches!(command(e), Some(Command::Pick(_)))),
                then: |s, e, r| {
                    let turn = match command(e) {
                        Some(Command::Pick(p)) => Turn::Pick(p.clone()),
                        Some(Command::Start(m)) => Turn::Move(m.clone()),
                        None => return false,
                    };
                    let mut want = s.clone();
                    match &mut want {
                        State::Idle => return false,
                        State::Picking { waiting, .. } | State::Checking { waiting, .. } | State::Asking { waiting, .. } => {
                            waiting.push_back(turn)
                        }
                    }
                    *r == Ok(want)
                },
            },
            Row {
                says: "a folder chosen in the picker makes its Move, which is checked next; the others still wait",
                when: |s, e| picking(s) && matches!(e, Event::Observed(Observed::Chosen(_))),
                then: |s, e, r| {
                    let Event::Observed(Observed::Chosen(m)) = e else { return false };
                    *r == Ok(State::Checking { now: m.clone(), waiting: queue_of(s) })
                },
            },
            Row {
                says: "clashes found ask about the Move checked; the others still wait",
                when: |s, e| checking(s) && matches!(e, Event::Observed(Observed::Clashing(_))),
                then: |s, e, r| {
                    let Event::Observed(Observed::Clashing(a)) = e else { return false };
                    *r == Ok(State::Asking { now: a.clone(), waiting: queue_of(s) })
                },
            },
            Row {
                says: "names given in the dialogs make the Move checked again, the others still waiting",
                when: |s, e| matches!(s, State::Asking { .. }) && matches!(e, Event::Observed(Observed::Renamed(_))),
                then: |s, e, r| {
                    let Event::Observed(Observed::Renamed(m)) = e else { return false };
                    *r == Ok(State::Checking { now: m.clone(), waiting: queue_of(s) })
                },
            },
            Row {
                says: "a Move that ends gives the floor to the one that waited longest (a picker opens or a check is sent), else none",
                when: |s, e| *s != State::Idle && *e == Event::Observed(Observed::Over),
                then: |s, _, r| {
                    let mut waiting = queue_of(s);
                    *r == Ok(match waiting.pop_front() {
                        None => State::Idle,
                        Some(Turn::Pick(now)) => State::Picking { now, waiting },
                        Some(Turn::Move(now)) => State::Checking { now, waiting },
                    })
                },
            },
            Row {
                says: "an answer to what isn't asked now is refused: a folder with no picker open, clashes with no check sent, an end with no Move",
                when: |s, e| match e {
                    Event::Command(_) => false,
                    Event::Observed(Observed::Chosen(_)) => !picking(s),
                    Event::Observed(Observed::Clashing(_)) => !checking(s),
                    Event::Observed(Observed::Renamed(_)) => !matches!(s, State::Asking { .. }),
                    Event::Observed(Observed::Over) => *s == State::Idle,
                },
                then: |_, _, r| *r == Err(Refusal::Unasked),
            },
        ]
    }

    fn always() -> Vec<R> {
        vec![Row::always(
            "first in, first out: a Move comes in last and leaves only from the floor, as it ends; none is lost or made up",
            |s, e, r| {
                let Ok(n) = r else { return true };
                let (before, after) = (s.moves(), n.moves());
                match e {
                    Event::Command(Command::Pick(p)) => {
                        after.len() == before.len() + 1 && after.last() == p.ids.first() && after[..before.len()] == before[..]
                    }
                    Event::Command(Command::Start(m)) => {
                        after.len() == before.len() + 1 && after.last() == m.order.first() && after[..before.len()] == before[..]
                    }
                    // The floor's Move goes on as another shape of itself; those waiting stay.
                    Event::Observed(Observed::Chosen(_) | Observed::Clashing(_) | Observed::Renamed(_)) => {
                        after.len() == before.len() && s.queue() == n.queue()
                    }
                    Event::Observed(Observed::Over) => before.split_first().is_some_and(|(_, rest)| after == rest),
                }
            },
        )]
    }

    #[test]
    fn every_state_and_event_is_decided_as_its_row_says() {
        decide_table::<Moves>(&rows(), &always());
    }

    #[test]
    fn every_state_reached_is_decided_as_its_row_says() {
        sequences::<Moves>(<State as machine::Every>::every(), 16, &rows(), &always());
    }

    #[test]
    fn it_opens_the_picker_or_sends_the_check_for_the_move_on_the_floor_until_it_is_under_way() {
        for s in <State as machine::Every>::every() {
            for begun in [Begun::Nothing, Begun::Picker, Begun::Check] {
                let want = match &s {
                    State::Picking { now, .. } if begun != Begun::Picker => Some(Do::Pick(now.clone())),
                    State::Checking { now, .. } if begun != Begun::Check => Some(Do::Check(now.clone())),
                    State::Idle | State::Picking { .. } | State::Checking { .. } | State::Asking { .. } => None,
                };
                assert_eq!(next(&s, &begun), want, "{s:?} with {begun:?} begun");
            }
        }
    }
}

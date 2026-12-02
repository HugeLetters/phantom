//! The fake's refusal of a Move to Trash's undo is the engine's (`lifecycle::undo::files_back`), for
//! every state the torrent can be in: the fake adds no word of its own.

use ::machine::Every;
use lifecycle::{Phase, State};
use proto::{CantUndo, Refusal, UndoAction};

use super::{Failure, FilesTrashed, MemoryService};
use crate::tests::torrent;

/// What the fake's undo of a Move to Trash says of a torrent in `phase` (`None`: it goes ahead).
fn refused_in(state: &State) -> Option<CantUndo> {
    let mut fake = MemoryService::new().with_torrents(vec![torrent(0, "Zero")]);
    let mut left = fake.keep(0, UndoAction::TrashFiles { count: 1 });
    let trashed = FilesTrashed { previous: Vec::new(), moved: Vec::new() };
    left.trashed = Some(trashed.clone());
    fake.machines.get_mut(&0).expect("listed").state = state.clone();
    match fake.files_back(&left, &trashed, 1) {
        Ok(_) => None,
        Err(Failure::Refused(Refusal::Undo { why, .. })) => Some(why),
        Err(other) => panic!("not an undo's refusal: {other:?}"),
    }
}

#[test]
fn the_fake_refuses_a_move_to_trashs_undo_as_the_engine_does() {
    for state in State::every() {
        assert_eq!(refused_in(&state), lifecycle::undo::files_back(Some(&state)).err(), "{state:?}");
    }
    let fetch = |phase| State::new(lifecycle::Wants::Run, phase);
    assert_eq!(refused_in(&fetch(Phase::FetchFailed { detail: "no".into() })), Some(CantUndo::NotInList), "no info yet is not in the list");
    assert_eq!(refused_in(&fetch(Phase::FetchingInfo)), Some(CantUndo::NotInList));
}

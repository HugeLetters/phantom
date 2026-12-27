//! What clients hear of the stack and of an Undo, worked out once, the engine's and the GUI's fake's.

use std::collections::BTreeMap;

use proto::{CantUndo, InTrash, Named, NotBack, Refusal, TorrentId, UndoAction, Undoable, Undone};

use super::{Holds, Part, State, What};

impl<R: Holds, E: Holds> State<R, E> {
    /// What clients see of the undo stack, oldest first: each action, running or done.
    pub fn stacked(&self) -> Vec<Undoable> {
        self.stack.iter().filter_map(|p| self.undoable(p.seq)).collect()
    }

    /// What clients see of action `seq` on the stack, running or done: its torrents, but those whose
    /// part changed nothing; a Delete if any part is one (a Delete of a torrent without info is a
    /// Remove).
    pub fn undoable(&self, seq: u64) -> Option<Undoable> {
        let done = self.stack.iter().find(|p| p.seq == seq).and_then(|p| p.done.as_ref());
        let parts: Vec<(UndoAction, Named)> = match (done, self.steps.get(&seq).map(|s| &s.what)) {
            (Some(done), _) => done.values().map(Holds::named).collect(),
            (None, Some(What::Action(parts))) => parts
                .values()
                .filter_map(|p| match p {
                    Part::Doing(r) => Some(r.named()),
                    Part::Over(Some(e)) => Some(e.named()),
                    Part::Over(None) => None,
                })
                .collect(),
            (None, Some(What::Undo { .. } | What::Command(_)) | None) => Vec::new(),
        };
        let action = whole(parts.iter().map(|(action, _)| *action))?;
        Some(Undoable { seq, action, torrents: parts.into_iter().map(|(_, torrent)| torrent).collect() })
    }
}

/// What a step did as one, of what its `parts` did: a Delete if any is one.
fn whole(parts: impl Iterator<Item = UndoAction>) -> Option<UndoAction> {
    parts.reduce(|all, part| if part == UndoAction::Delete { part } else { all })
}

/// How the parts of an undo went so far, by torrent, as a step's parts are: they end in any order, and
/// what the client hears doesn't depend on it. Once every one has, its client hears the
/// [answer](Tally::answer). A part's failure is an `F`, the shell's own.
#[derive(Debug)]
pub struct Tally<F> {
    parts: BTreeMap<TorrentId, Tallied<F>>,
}

/// A part of an undo over: what it undid, of which torrent, and how it went ([`Tally::add`]).
type Tallied<F> = (UndoAction, Named, Result<(Undoable, Vec<InTrash>), (CantUndo, F)>);

impl<F> Default for Tally<F> {
    fn default() -> Self {
        Self { parts: BTreeMap::new() }
    }
}

impl<F> Tally<F> {
    /// A part is over, one that undid `action` of `torrent`: what came back, with what stayed in the
    /// Trash, or why it didn't, and the failure that said so.
    pub fn add(&mut self, action: UndoAction, torrent: Named, part: Result<(Undoable, Vec<InTrash>), (CantUndo, F)>) {
        self.parts.insert(torrent.id, (action, torrent, part));
    }

    /// What the client of the undo of action `seq` hears once each part is over: the torrents that
    /// came back, by id, and those that didn't, each with why; none back, it's refused (`refusal`), for the
    /// first one's reason, with what each left out of the Trash (one press, one step: #235). Of one
    /// torrent that didn't come back, its failure as it was.
    pub fn answer(self, seq: u64, refusal: impl FnOnce(Refusal) -> F) -> Result<Undone, F> {
        let action = whole(self.parts.values().map(|(action, ..)| *action)).unwrap_or(UndoAction::Remove);
        let (mut back, mut refused, mut stayed, mut failed) = (Vec::new(), Vec::new(), Vec::new(), None);
        for (undid, torrent, part) in self.parts.into_values() {
            match part {
                Ok((undo, left)) => {
                    back.extend(undo.torrents);
                    stayed.extend(left);
                }
                Err((why, failure)) => {
                    refused.push(NotBack { torrent, action: undid, why });
                    failed = Some(failure);
                }
            }
        }
        match (back.is_empty(), failed, &refused[..]) {
            (true, Some(failed), [_]) => Err(failed),
            (false, _, _) | (true, None, _) | (true, Some(_), [] | [_, _, ..]) => {
                undone(seq, action, back, refused, stayed).map_err(refusal)
            }
        }
    }
}

/// The answer of an undo whose parts `back` came back and `refused` didn't.
fn undone(seq: u64, action: UndoAction, back: Vec<Named>, refused: Vec<NotBack>, stayed: Vec<InTrash>) -> Result<Undone, Refusal> {
    if !back.is_empty() {
        return Ok(Undone { undo: Undoable { seq, action, torrents: back }, refused, stayed });
    }
    let why = refused.first().map_or(CantUndo::Failed { detail: "nothing came back".into() }, |r| r.why.clone());
    let undo = Undoable { seq, action, torrents: refused.into_iter().map(|r| r.torrent).collect() };
    Err(Refusal::Undo { undo, why })
}

//! What clients hear of the stack and of an Undo, worked out once, the engine's and the GUI's fake's.

use proto::{CantUndo, InTrash, Named, NotBack, Refusal, UndoAction, Undoable, Undone};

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
        let mut parts = parts.into_iter();
        let (mut action, first) = parts.next()?;
        let mut torrents = vec![first];
        for (part, torrent) in parts {
            if part == UndoAction::Delete {
                action = UndoAction::Delete;
            }
            torrents.push(torrent);
        }
        Some(Undoable { seq, action, torrents })
    }
}

/// How the parts of an undo went so far: each is added as it ends, and once every one has, its
/// client hears the [answer](Tally::answer). A part's failure is an `F`, the shell's own.
#[derive(Debug)]
pub struct Tally<F> {
    action: Option<UndoAction>,
    back: Vec<Named>,
    refused: Vec<NotBack>,
    stayed: Vec<InTrash>,
    /// A part's failure, as it was: an undo of one torrent is answered with it.
    failed: Option<F>,
}

impl<F> Default for Tally<F> {
    fn default() -> Self {
        Self { action: None, back: Vec::new(), refused: Vec::new(), stayed: Vec::new(), failed: None }
    }
}

impl<F> Tally<F> {
    /// A part is over, one that undid `action` of `torrent`: what came back, with what stayed in the
    /// Trash, or why it didn't, and the failure that said so.
    pub fn add(&mut self, action: UndoAction, torrent: Named, part: Result<(Undoable, Vec<InTrash>), (CantUndo, F)>) {
        self.action.get_or_insert(action);
        match part {
            Ok((undo, stayed)) => {
                self.back.extend(undo.torrents);
                self.stayed.extend(stayed);
            }
            Err((why, failure)) => {
                self.refused.push(NotBack { torrent, action, why });
                self.failed = Some(failure);
            }
        }
    }

    /// What the client of the undo of action `seq` hears once each part is over: the torrents that
    /// came back, and those that didn't, each with why; none back, it's refused (`refusal`), for the
    /// first one's reason, with what each left out of the Trash (one press, one step: #235). Of one
    /// torrent that didn't come back, its failure as it was.
    pub fn answer(self, seq: u64, refusal: impl FnOnce(Refusal) -> F) -> Result<Undone, F> {
        match (self.back.is_empty(), self.failed, &self.refused[..]) {
            (true, Some(failed), [_]) => Err(failed),
            (false, _, _) | (true, None, _) | (true, Some(_), [] | [_, _, ..]) => {
                let action = self.action.unwrap_or(UndoAction::Remove);
                undone(seq, action, self.back, self.refused, self.stayed).map_err(refusal)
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

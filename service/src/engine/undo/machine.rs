//! The undo stack's machine is the shared one ([`::undo`], #150, #190), which the GUI's fake
//! service runs too, over the engine's own [`Running`] steps and [`Entry`]s.

use proto::TorrentCommand;

use super::{Entry, Running};

/// ⌘Z waits for a Move to Trash still running (ADR 0015): it moves all it was asked to, then its
/// undo puts them back.
impl ::undo::Runs for Running {
    fn waited_for(&self) -> bool {
        matches!(self.action, proto::UndoAction::TrashFiles { .. })
    }
}

impl ::undo::Undoes for Entry {
    fn absorbs(&self, older: &Entry) -> bool {
        Entry::absorbs(self, older)
    }

    fn named(&self) -> (proto::UndoAction, proto::Named) {
        (self.action, proto::Named { id: self.id, name: self.name.clone() })
    }
}

/// The torrents `stack` names, by info hash: each entry's, each part of a step under way's (an
/// action's, an undo's), so what's kept aside of them stays while an undo may bring them back.
pub fn info_hashes(stack: &::undo::State<Running, Entry, TorrentCommand>) -> std::collections::BTreeSet<String> {
    use ::undo::Part;
    let entries = stack.stack().iter().filter_map(|p| p.done.as_ref()).flat_map(|d| d.values()).map(|e| e.info_hash.clone());
    let steps = stack.steps().flat_map(|(_, step)| match &step.what {
        ::undo::What::Action(parts) => parts
            .values()
            .filter_map(|p| match p {
                Part::Over(Some(e)) => Some(e.info_hash.clone()),
                Part::Doing(r) => Some(r.info_hash.clone()),
                Part::Over(None) => None,
            })
            .collect(),
        ::undo::What::Undo { parts, .. } => parts.values().filter_map(Part::doing).map(|e| e.info_hash.clone()).collect(),
        ::undo::What::Command(_) => Vec::new(),
    });
    entries.chain(steps).collect()
}

/// `n` entries, each of its own torrent, Removes and Deletes alternating, a partial Delete among
/// them.
#[cfg(test)]
pub fn samples(n: usize) -> Vec<Entry> {
    use super::{Back, Source, Stash};
    (0..n)
        .map(|i| {
            let stash = Stash { dir: format!("/stash/{i}").into(), files: Vec::new() };
            let back = match i % 3 {
                _ if i % 7 == 4 => Back::Files {
                    previous: vec![(0, proto::Priority::Normal, "/d/0".into()), (1, proto::Priority::Off, "/d/1".into())],
                    notes: Default::default(),
                },
                2 => Back::InList { stash },
                _ => Back::Gone { saved: super::Saved::sample(), source: Source::Stash(stash) },
            };
            let action = match i {
                _ if i % 7 == 4 => proto::UndoAction::TrashFiles { count: 2 },
                _ if i % 3 == 0 => proto::UndoAction::Remove,
                _ => proto::UndoAction::Delete,
            };
            Entry { action, name: format!("t{i}"), info_hash: format!("{i:040x}"), id: i as u64, back, put_back: Vec::new(), listed: None }
        })
        .collect()
}

/// A state with some of each: [`samples`] done on the stack, one running, an undo under way.
#[cfg(test)]
pub fn sample_state() -> ::undo::State<Running, Entry, TorrentCommand> {
    let (mut stack, mut steps) = (Vec::new(), std::collections::BTreeMap::new());
    let one = |id: u64| std::iter::once(id).collect();
    for (i, e) in samples(3).into_iter().enumerate() {
        let seq = i as u64 + 1;
        stack.push(::undo::Pressed { seq, torrents: one(e.id), done: Some(std::collections::BTreeMap::from([(e.id, e)])) });
    }
    let running = Running {
        action: proto::UndoAction::Delete,
        name: "t9".into(),
        info_hash: format!("{:040x}", 9),
        id: 9,
        listed: None,
        previous: Vec::new(),
        asked: Vec::new(),
        renaming: None,
        placing: None,
        setting: None,
    };
    stack.push(::undo::Pressed { seq: 4, torrents: one(9), done: None });
    steps.insert(
        4,
        ::undo::Step {
            torrents: one(9),
            what: ::undo::What::Action([(9, ::undo::Part::Doing(running))].into()),
            phase: ::undo::StepPhase::Running,
        },
    );
    // A priority change (#1032), done.
    let priorities = Entry {
        action: proto::UndoAction::SetPriority { count: 2 },
        name: "t8".into(),
        info_hash: format!("{:040x}", 8),
        id: 8,
        back: super::Back::Priorities { previous: vec![(0, proto::Priority::Off), (2, proto::Priority::Normal)] },
        put_back: Vec::new(),
        listed: None,
    };
    stack.push(::undo::Pressed { seq: 6, torrents: one(8), done: Some(std::collections::BTreeMap::from([(8, priorities)])) });
    let undoing = samples(6).pop().unwrap();
    let parts = [(undoing.id, ::undo::Part::Doing(undoing.clone()))].into();
    steps.insert(
        5,
        ::undo::Step { torrents: one(undoing.id), what: ::undo::What::Undo { of: 0, parts }, phase: ::undo::StepPhase::Running },
    );
    // Why entries left: one of each (#200).
    let refused = proto::Leave::Refused { why: proto::CantUndo::NotKept };
    let why = [
        proto::Leave::Undone { refused: Vec::new(), stayed: Vec::new() },
        refused,
        proto::Leave::Aged,
        proto::Leave::Absorbed { by: 3 },
        proto::Leave::Dropped,
    ];
    let left = why.into_iter().enumerate().map(|(i, why)| proto::Left { seq: 10 + i as u64, why });
    ::undo::State::restored(stack, steps, left, 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Delete takes the place of its torrent's Delete before it, and of nothing else.
    #[test]
    fn a_delete_absorbs_only_its_own_torrents_delete() {
        let entries = samples(6);
        let partial = &entries[2];
        let mut whole = partial.clone();
        whole.back = super::super::Back::Gone { saved: super::super::Saved::sample(), source: super::super::Source::Magnet(String::new()) };
        assert!(whole.absorbs(partial));
        assert!(entries.iter().filter(|e| *e != partial).all(|e| !whole.absorbs(e)));
        let mut again = whole.clone();
        again.id += 100;
        assert!(!again.absorbs(partial), "the same info hash, added again since: another torrent");
    }
}

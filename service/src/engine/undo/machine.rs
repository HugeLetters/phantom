//! The undo stack's machine is the shared one ([`::undo`], #150, #190), which the GUI's fake
//! service runs too, over the engine's own [`Running`] steps and [`Entry`]s.

use super::{Entry, Running};

impl ::undo::Holds for Running {
    fn named(&self) -> (proto::UndoAction, proto::Named) {
        (self.doing.action(), proto::Named { id: self.id, name: self.name.clone() })
    }
}

impl ::undo::Holds for Entry {
    fn named(&self) -> (proto::UndoAction, proto::Named) {
        (self.action, proto::Named { id: self.id, name: self.name.clone() })
    }

    /// Its own torrent's, the record it adds back too; and what's in the Trash at paths from the root,
    /// a Rename's old name a path inside the destination (its info's own, which needn't be a
    /// [`proto::FileName`]: a folder called `AC/DC` is one in another, #1426).
    fn fits(&self, t: proto::TorrentId) -> bool {
        use super::Back;
        use crate::engine::store::RecordPhase;
        let absolute = |items: &[super::Trashed]| items.iter().all(|i| i.from.is_absolute());
        let back = match &self.back {
            Back::Gone { saved, .. } => {
                // A start takes these for paths from the root (`Actor`'s, of a Delete cut short).
                let deleting = match &saved.phase {
                    RecordPhase::Deleting { files, .. } => files.as_slice(),
                    RecordPhase::Whole { .. } | RecordPhase::DeleteFailed { .. } => &[],
                };
                saved.id == t && absolute(saved.phase.trashed()) && deleting.iter().all(|p| p.is_absolute())
            }
            Back::Renamed { name, .. } => {
                !name.is_empty() && std::path::Path::new(name).components().all(|c| matches!(c, std::path::Component::Normal(_)))
            }
            Back::InList { .. } | Back::Files { .. } | Back::Placed { .. } | Back::Priorities { .. } => true,
        };
        self.id == t && absolute(&self.put_back) && back
    }
}

/// The torrents `stack` names, by info hash: each entry's, each part of a step under way's (an
/// action's, an undo's), so what's kept aside of them stays while an undo may bring them back.
pub fn info_hashes(stack: &::undo::State<Running, Entry>) -> std::collections::BTreeSet<String> {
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
                2 => Back::InList { kept: Vec::new() },
                _ => Back::Gone { saved: super::Saved { id: i as u64, ..super::Saved::sample() }, source: Source::Stash(stash) },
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
pub fn sample_state() -> ::undo::State<Running, Entry> {
    let (mut stack, mut steps) = (Vec::new(), std::collections::BTreeMap::new());
    let one = |id: u64| std::iter::once(id).collect();
    for (i, e) in samples(3).into_iter().enumerate() {
        let seq = i as u64 + 1;
        stack.push(::undo::Pressed { seq, done: Some(std::collections::BTreeMap::from([(e.id, e)])) });
    }
    let running = Running { name: "t9".into(), info_hash: format!("{:040x}", 9), id: 9, listed: None, doing: super::Doing::Delete };
    stack.push(::undo::Pressed { seq: 4, done: None });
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
    stack.push(::undo::Pressed { seq: 6, done: Some(std::collections::BTreeMap::from([(8, priorities)])) });
    let undoing = samples(6).pop().unwrap();
    let parts = [(undoing.id, ::undo::Part::Doing(undoing.clone()))].into();
    steps.insert(
        5,
        ::undo::Step { torrents: one(undoing.id), what: ::undo::What::Undo { of: 0, parts }, phase: ::undo::StepPhase::Running },
    );
    // Why entries left: one of each (#200).
    let refused = proto::Leave::Refused { why: proto::CantUndo::NotKept };
    let why = [proto::Leave::Undone { refused: Vec::new(), stayed: Vec::new() }, refused, proto::Leave::Aged, proto::Leave::Dropped];
    let left = why.into_iter().enumerate().map(|(i, why)| proto::Left { seq: 10 + i as u64, why });
    ::undo::State::restored(::undo::Kept { stack, steps, left: left.collect(), last: 6 })
}

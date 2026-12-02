//! Moving a torrent's files to a new destination (#24): the stages of [`Phase::Moving`](crate::Phase::Moving),
//! as a machine of their own. librqbit fixes a torrent's folder when it's added, so a move takes it
//! out of librqbit (keeping what it saved of its pieces aside), moves the files, and adds it again
//! there with those pieces, without a full check.
//!
//! ```text
//! TakingOut --Copied--> Copying --Placed--> RemovingOld --Ended--> (out of Moving, at the new destination)
//! TakingOut, Copying --Failed, or Cancel--> Restoring --Ended--> (out of Moving, where it was)
//! RemovingOld --Blocked--> Restoring
//! ```
//!
//! The files go first into a folder of the move's own in the new destination (staged), renamed on
//! the same drive, copied in chunks to another. Once all are there the record names the new
//! destination (written ahead), and only then do they take their places (`RemovingOld`); once all
//! have, the record says so (written ahead), and only then does what's left in the old one go: from
//! that point a crash finishes the move, and before it every original is still there. Before it, a failure, a
//! Remove or a Delete, or a crash puts back what was renamed and removes what was copied
//! (`Restoring`), so the files are always in exactly one destination. Each file is checked again
//! just before it takes its place: one blocked there (something put at its path meanwhile, a link
//! on the way) sends back those that had, the record names the old destination again, and it's
//! restored (`Blocked`), always: a file deleted by hand meanwhile stays deleted.
//!
//! [`next`] says what the actor runs: the copy (once librqbit let go), its stop, the end of the move
//! or its undoing, each a task of its own that reports back.
//!
//! Whether a Move or a Rename starts at all is [`ladder`]'s to say, from facts the engine reads on
//! disk and the GUI's fake on its pretend one (#526): one copy of its refusals and their order.

use std::collections::{BTreeMap, BTreeSet};

use machine::Machine;
use proto::{AbsolutePath, Answered, Found, NotMoved, Unavailable};

use crate::Refusal;
use crate::disk::Gone;

/// Where a move is.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// Kept aside, and taken out of librqbit, before its files move.
    TakingOut,
    /// Its files go into the move's own folder in the new destination: `done` of `total` bytes
    /// copied (none for a rename).
    Copying { done: u64, total: u64 },
    /// All of them are there and the record names the new destination: they take their places, and
    /// what's left of them in the old one goes. `adopted`: the files, by index, it took that were
    /// there already (Use existing): checked before anything of them counts. `left`: the files, by
    /// index, it left where they were, the person's (#374): missing at the new place.
    RemovingOld { adopted: BTreeSet<usize>, left: BTreeMap<usize, Gone> },
    /// It didn't move, for `why`: what was renamed goes back, what was copied goes.
    Restoring { why: NotMoved },
}

/// How the move's tasks went.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The copy copied `done` of `total` bytes so far.
    Copied { done: u64, total: u64 },
    /// Every file it takes is in the new destination, and the record says so; it left `left` where
    /// they were.
    Placed { adopted: BTreeSet<usize>, left: BTreeMap<usize, Gone> },
    /// It can't go on, for this reason.
    Failed(NotMoved),
    /// A file couldn't take its place, for this reason: those that had are staged again, and the
    /// record names the old destination again.
    Blocked(NotMoved),
    /// Moved and the old removed, or what was copied removed.
    Ended,
}

/// What the actor runs of it now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// The copy, and whether it was told to stop.
    Copy { stopping: bool },
    /// Putting the files in place and removing the old.
    Finish,
    /// Putting back what was renamed, removing what was copied.
    Restore,
}

/// What [`next`] looks at: the task under way, if any, and whether librqbit let go of the torrent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct World {
    pub task: Option<Task>,
    pub out: bool,
}

/// What the actor carries out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Stage the files in the new destination, reporting what's copied.
    Copy,
    /// Stop the copy after the chunk in flight.
    Stop,
    /// Put the files in place, then remove the old ones.
    Finish,
    /// Put back what was renamed, remove what was copied.
    Restore,
}

/// Where the move is once `event` happened, or `None` once it's over. Never refused: each is a
/// fact. A stage's news that comes late is stale: it changes nothing.
pub fn decide(stage: &Stage, event: &Event) -> Option<Stage> {
    use Event as E;
    use Stage as S;
    let stays = || Some(stage.clone());
    match (stage, event) {
        (S::TakingOut | S::Copying { .. }, E::Copied { done, total }) => Some(S::Copying { done: *done, total: *total }),
        (S::TakingOut | S::Copying { .. }, E::Placed { adopted, left }) => {
            Some(S::RemovingOld { adopted: adopted.clone(), left: left.clone() })
        }
        (S::TakingOut | S::Copying { .. }, E::Failed(why)) => Some(S::Restoring { why: why.clone() }),
        // Not moved yet, nor stopped: nothing ends but by being placed or failing.
        (S::TakingOut | S::Copying { .. }, E::Ended | E::Blocked(_)) => stays(),
        (S::RemovingOld { .. }, E::Blocked(why)) => Some(S::Restoring { why: why.clone() }),
        // Past the point of no return, or going back already: only the end ends it.
        (S::RemovingOld { .. }, E::Copied { .. } | E::Placed { .. } | E::Failed(_)) => stays(),
        (S::Restoring { .. }, E::Copied { .. } | E::Placed { .. } | E::Failed(_) | E::Blocked(_)) => stays(),
        (S::RemovingOld { .. } | S::Restoring { .. }, E::Ended) => None,
    }
}

/// What makes the move go on, in `world`.
pub fn next(stage: &Stage, world: World) -> Option<Do> {
    use Stage as S;
    match (stage, world.task) {
        // Its files move once librqbit has let go of them.
        (S::TakingOut | S::Copying { .. }, None) => world.out.then_some(Do::Copy),
        (S::TakingOut | S::Copying { .. }, Some(Task::Copy { .. } | Task::Finish | Task::Restore)) => None,
        (S::RemovingOld { .. }, None) => Some(Do::Finish),
        (S::RemovingOld { .. }, Some(Task::Copy { .. } | Task::Finish | Task::Restore)) => None,
        // A copy under way stops after its chunk in flight, then what it did is undone.
        (S::Restoring { .. }, Some(Task::Copy { stopping: false })) => Some(Do::Stop),
        (S::Restoring { .. }, None) => Some(Do::Restore),
        (S::Restoring { .. }, Some(Task::Copy { stopping: true } | Task::Finish | Task::Restore)) => None,
    }
}

/// The move as a [`Machine`]: its state is the stage, `None` once it's over.
pub struct Move;

impl Machine for Move {
    type State = Option<Stage>;
    type Event = Event;
    type Refusal = std::convert::Infallible;
    type World = World;
    type Do = Do;

    fn decide(state: &Option<Stage>, event: &Event) -> Result<Option<Stage>, Self::Refusal> {
        Ok(state.as_ref().and_then(|s| decide(s, event)))
    }

    fn next(state: &Option<Stage>, world: &World) -> Option<Do> {
        state.as_ref().and_then(|s| next(s, *world))
    }
}

/// Where a Move or a Rename takes a torrent's files.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// Its own destination, under a new name: a Rename (#331), or its undo.
    Own,
    /// Another folder: a Move (#24).
    Folder {
        /// Why the folder can't be reached, if it can't.
        unreachable: Option<Unavailable>,
        /// It's the folder its files are in already, however it's spelled.
        there_already: bool,
        /// It's the torrent's own folder, or one inside it.
        into_itself: bool,
    },
}

/// What's at the name a Move or a Rename gives the torrent in the folder it goes to (#270, #331).
#[derive(Debug, Clone, PartialEq)]
pub enum AtName {
    /// Its own name, where it is: nothing to do.
    Own,
    /// Nothing, and no other listed torrent keeps its files there.
    Free,
    /// The torrent itself, on a drive that doesn't tell the two names apart: they differ only in
    /// case, or (`alike`, the same once normalized) only in Unicode form.
    Itself { alike: bool },
    /// Something else is at it, `path`, on disk.
    Taken(AbsolutePath),
    /// It's `path`, where another listed torrent, `other`, keeps its files.
    Anothers { path: AbsolutePath, other: String },
}

/// The facts a Move or a Rename of a torrent is decided on, read just before it starts, once
/// [`decide`](crate::decide) took the command.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked<'a> {
    /// The torrent's name, as a refusal names it.
    pub shown: &'a str,
    /// A check of it is due or under way ([`Phase::being_checked`](crate::Phase::being_checked)).
    pub checking: bool,
    /// A file it gets isn't on disk as it must be, by the size check made just before (ADR 0014),
    /// whatever its phase says.
    pub missing: bool,
    /// Where it goes.
    pub to: To,
    /// What's at the name it's given there; `None` for a Move under the name it has.
    pub name: Option<AtName>,
    /// A path one of its files would take where another listed torrent has a file (#270).
    pub anothers: Option<AbsolutePath>,
    /// The files at the paths its files would take already, or the path where something other than
    /// a folder is on the way to one of them (or other than a file is at one).
    pub found: Result<Vec<Found>, AbsolutePath>,
    /// What the person answered about a clash, with the files they were shown.
    pub answer: Option<&'a Answered>,
}

/// A Move or a Rename that isn't refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    /// Its files move.
    Moves,
    /// Renamed to the name it has: nothing to do.
    Nothing,
}

/// Why a Move or a Rename doesn't start.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    /// Refused for the torrent, or for what's in the new folder.
    Torrent(Refusal),
    /// The new folder can't be reached.
    Destination(Unavailable),
}

/// Whether a Move or a Rename `asked` starts: the first of its refusals that holds, in this order,
/// else whether its files move. Not while a file it gets is missing (ADR 0014): during a check its
/// end says what's there, else Check first. A Move into a folder that can't be reached, the one
/// it's in, or one inside its own; then what's at its new name (a Rename to its own does nothing);
/// another torrent's files at its new paths (#270); something not a folder on the way; and last,
/// files at its new paths that no answer covers ([`clash`]).
pub fn ladder(asked: &Asked) -> Result<Go, Refused> {
    let no = |why| Err(Refused::Torrent(why));
    if asked.missing {
        return no(if asked.checking { Refusal::BeingChecked } else { Refusal::FilesMissing });
    }
    match &asked.to {
        To::Folder { unreachable: Some(reason), .. } => return Err(Refused::Destination(reason.clone())),
        To::Folder { there_already: true, .. } => return no(Refusal::AlreadyThere),
        To::Folder { into_itself: true, .. } => return no(Refusal::IntoItself),
        To::Folder { unreachable: None, there_already: false, into_itself: false } | To::Own => {}
    }
    match &asked.name {
        Some(AtName::Own) => return Ok(Go::Nothing),
        Some(AtName::Itself { alike: true }) => return no(Refusal::OnlyNormalization),
        Some(AtName::Itself { alike: false }) => return no(Refusal::OnlyCase),
        Some(AtName::Taken(path)) => return no(Refusal::NameTaken { path: path.clone() }),
        Some(AtName::Anothers { path, other }) => return no(Refusal::NameOfAnother { path: path.clone(), other: other.clone() }),
        Some(AtName::Free) | None => {}
    }
    if let Some(path) = &asked.anothers {
        return no(Refusal::AnothersFiles { path: path.clone() });
    }
    let found = match &asked.found {
        Ok(found) => found,
        Err(path) => {
            let (name, why) = (asked.shown.to_owned(), NotMoved::NotAFolder { path: path.clone() });
            return no(match asked.to {
                To::Own => Refusal::NotRenamed { name, why },
                To::Folder { .. } => Refusal::NotMoved { name, why },
            });
        }
    };
    clash(found, asked.answer).map_err(Refused::Torrent)?;
    Ok(Go::Moves)
}

/// Whether the files `found` at a move's new paths let it go, with `answer` about them: none, or
/// all of them answered for as they were then (#270). Anything else there, or one of them changed,
/// refuses it, whatever the choice: nothing goes to the Trash, or is taken as the torrent's, that the
/// person wasn't asked about. One of them gone since is no clash any more.
pub fn clash(found: &[Found], answer: Option<&Answered>) -> Result<(), Refusal> {
    match answer {
        None if found.is_empty() => Ok(()),
        None => Err(Refusal::Clash { files: found.to_vec() }),
        Some(answer) => match found.iter().find(|f| !answer.found.contains(f)) {
            Some(changed) => Err(Refusal::ClashChanged { path: changed.path.clone() }),
            None => Ok(()),
        },
    }
}
#[cfg(test)]
mod tests {
    use machine::{Row, every, table};

    use super::*;

    every!(Stage {
        Stage::TakingOut => [Stage::TakingOut],
        Stage::Copying { .. } => [Stage::Copying { done: 0, total: 0 }, Stage::Copying { done: 3, total: 10 }],
        Stage::RemovingOld { .. } => [[].into(), [0].into()].map(|adopted| Stage::RemovingOld { adopted, left: BTreeMap::new() }),
        Stage::Restoring { .. } => [Stage::Restoring { why: NotMoved::DiskFull }, Stage::Restoring { why: NotMoved::Cancelled }],
    });

    every!(Event {
        Event::Copied { .. } => [Event::Copied { done: 5, total: 10 }],
        Event::Placed { .. } => [[].into(), [0].into()].map(|adopted| Event::Placed { adopted, left: BTreeMap::new() }),
        Event::Failed(_) => [Event::Failed(NotMoved::Interrupted)],
        Event::Blocked(_) => [Event::Blocked(NotMoved::Cancelled)],
        Event::Ended => [Event::Ended],
    });

    every!(Task {
        Task::Copy { .. } => [Task::Copy { stopping: false }, Task::Copy { stopping: true }],
        Task::Finish => [Task::Finish],
        Task::Restore => [Task::Restore],
    });

    every!(World {
        World { .. } => [None].into_iter().chain(Task::every().into_iter().map(Some))
            .flat_map(|task| [true, false].map(|out| World { task, out })),
    });

    fn copying(s: &Stage) -> bool {
        matches!(s, Stage::TakingOut | Stage::Copying { .. })
    }

    #[test]
    fn every_stage_and_event_is_decided_as_its_row_says() {
        let rows: [Row<Stage, Event, Option<Stage>>; 5] = [
            Row {
                says: "before its files are placed, what's copied is counted, all placed removes the old, a failure restores",
                when: |s, e| copying(s) && matches!(e, Event::Copied { .. } | Event::Placed { .. } | Event::Failed(_)),
                then: |_, e, n| {
                    *n == Some(match e {
                        Event::Copied { done, total } => Stage::Copying { done: *done, total: *total },
                        Event::Placed { adopted, left } => Stage::RemovingOld { adopted: adopted.clone(), left: left.clone() },
                        Event::Failed(why) => Stage::Restoring { why: why.clone() },
                        Event::Ended | Event::Blocked(_) => unreachable!(),
                    })
                },
            },
            Row {
                says: "before its files are placed, nothing ends it but being placed or failing",
                when: |s, e| copying(s) && matches!(e, Event::Ended | Event::Blocked(_)),
                then: |s, _, n| n.as_ref() == Some(s),
            },
            Row {
                says: "removing the old, a file blocked from its place restores it",
                when: |s, e| matches!(s, Stage::RemovingOld { .. }) && matches!(e, Event::Blocked(_)),
                then: |_, e, n| matches!((e, n), (Event::Blocked(why), Some(Stage::Restoring { why: w })) if w == why),
            },
            Row {
                says: "removing the old or restoring, news of the copy is stale, and so is the other way's",
                when: |s, e| !copying(s) && !matches!(e, Event::Ended) && !matches!((s, e), (Stage::RemovingOld { .. }, Event::Blocked(_))),
                then: |s, _, n| n.as_ref() == Some(s),
            },
            Row {
                says: "removing the old or restoring, its end ends the move",
                when: |s, e| !copying(s) && matches!(e, Event::Ended),
                then: |_, _, n| n.is_none(),
            },
        ];
        table(decide, &rows, &[]);
    }

    /// Each of a Move's and a Rename's refusals, in the ladder's order: every row has the rungs
    /// after its own holding too, so the first that holds is the one that answers.
    #[test]
    fn a_move_or_a_rename_is_refused_by_the_first_rung_that_holds() {
        let path = |p: &str| AbsolutePath::new(p).unwrap();
        let found = Found { path: path("/to/t/a"), dev: 1, ino: 2, len: 3, secs: 0, nanos: 0 };
        let answered = Answered { choice: proto::Clash::Replace, found: vec![found.clone()] };
        let other = Answered { choice: proto::Clash::Replace, found: Vec::new() };
        let reason = Unavailable::FolderMissing { path: path("/to") };
        let not_a_folder = NotMoved::NotAFolder { path: path("/to/t") };
        let no = |why| Err(Refused::Torrent(why));
        let mut a = Asked {
            shown: "t",
            checking: true,
            missing: true,
            to: To::Folder { unreachable: Some(reason.clone()), there_already: true, into_itself: true },
            name: Some(AtName::Itself { alike: true }),
            anothers: Some(path("/to/t/a")),
            found: Err(path("/to/t")),
            answer: None,
        };
        let mut rows: Vec<(&str, Asked, Result<Go, Refused>)> = Vec::new();
        rows.push(("a file missing during a check: wait for it", a.clone(), no(Refusal::BeingChecked)));
        a.checking = false;
        rows.push(("a file missing: Check first", a.clone(), no(Refusal::FilesMissing)));
        rows.push(("a Rename with a file missing too", Asked { to: To::Own, ..a.clone() }, no(Refusal::FilesMissing)));
        a.missing = false;
        rows.push(("into a folder that can't be reached", a.clone(), Err(Refused::Destination(reason))));
        a.to = To::Folder { unreachable: None, there_already: true, into_itself: true };
        rows.push(("into the folder it's in", a.clone(), no(Refusal::AlreadyThere)));
        a.to = To::Folder { unreachable: None, there_already: false, into_itself: true };
        rows.push(("into its own folder", a.clone(), no(Refusal::IntoItself)));
        a.to = To::Folder { unreachable: None, there_already: false, into_itself: false };
        rows.push(("its own name in another Unicode form", a.clone(), no(Refusal::OnlyNormalization)));
        a.name = Some(AtName::Itself { alike: false });
        rows.push(("its own name in another case", a.clone(), no(Refusal::OnlyCase)));
        a.name = Some(AtName::Taken(path("/to/t")));
        rows.push(("something at the name", a.clone(), no(Refusal::NameTaken { path: path("/to/t") })));
        a.name = Some(AtName::Anothers { path: path("/to/t"), other: "o".into() });
        rows.push(("another torrent's place", a.clone(), no(Refusal::NameOfAnother { path: path("/to/t"), other: "o".into() })));
        rows.push((
            "a Rename to its own name: nothing to do",
            Asked { to: To::Own, name: Some(AtName::Own), ..a.clone() },
            Ok(Go::Nothing),
        ));
        a.name = Some(AtName::Free);
        rows.push(("another torrent's file at a new path", a.clone(), no(Refusal::AnothersFiles { path: path("/to/t/a") })));
        a.anothers = None;
        let named = |why: NotMoved| ("t".to_owned(), why);
        let (name, why) = named(not_a_folder.clone());
        rows.push(("a Move, not a folder on the way", a.clone(), no(Refusal::NotMoved { name, why })));
        let (name, why) = named(not_a_folder);
        rows.push(("a Rename, not a folder on the way", Asked { to: To::Own, ..a.clone() }, no(Refusal::NotRenamed { name, why })));
        a.found = Ok(vec![found.clone()]);
        rows.push(("files at its new paths, unanswered", a.clone(), no(Refusal::Clash { files: vec![found.clone()] })));
        rows.push((
            "answered for other files",
            Asked { answer: Some(&other), ..a.clone() },
            no(Refusal::ClashChanged { path: found.path.clone() }),
        ));
        rows.push(("answered for those files", Asked { answer: Some(&answered), ..a.clone() }, Ok(Go::Moves)));
        a.found = Ok(Vec::new());
        rows.push(("nothing there", a.clone(), Ok(Go::Moves)));
        rows.push(("one answered for gone since", Asked { answer: Some(&answered), ..a.clone() }, Ok(Go::Moves)));
        rows.push(("a Move under the name it has", Asked { name: None, ..a.clone() }, Ok(Go::Moves)));
        for (says, asked, then) in rows {
            assert_eq!(ladder(&asked), then, "{says}");
        }
    }

    #[test]
    fn the_move_goes_on_as_its_row_says() {
        let rows: [Row<Stage, World, Option<Do>>; 3] = [
            Row {
                says: "before its files are placed, they're copied once librqbit let go and nothing runs of it",
                when: |s, _| copying(s),
                then: |_, w, d| *d == (w.task.is_none() && w.out).then_some(Do::Copy),
            },
            Row {
                says: "placed, they're finished once nothing runs of it, librqbit having it or not",
                when: |s, _| matches!(s, Stage::RemovingOld { .. }),
                then: |_, w, d| *d == w.task.is_none().then_some(Do::Finish),
            },
            Row {
                says: "restoring, a copy under way is stopped, then what it did is undone",
                when: |s, _| matches!(s, Stage::Restoring { .. }),
                then: |_, w, d| {
                    *d == match w.task {
                        None => Some(Do::Restore),
                        Some(Task::Copy { stopping: false }) => Some(Do::Stop),
                        Some(Task::Copy { stopping: true } | Task::Finish | Task::Restore) => None,
                    }
                },
            },
        ];
        table(|s, w| next(s, *w), &rows, &[]);
    }
}

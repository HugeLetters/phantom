//! A torrent's librqbit side (#45). Phantom's record is the torrent (its .torrent, destination,
//! priorities and what's wanted); librqbit only runs it, and the engine adds it there itself, at
//! a start too. [`Lib`] says whether librqbit is adding it, has it, or doesn't; [`reconcile`]
//! says what makes librqbit match the torrent's lifecycle and record: add it, start or stop it,
//! take it out, or push its priorities or its files' order; or hold, as the gate (`gate::may_start`)
//! doesn't allow a start, or a file handed to a running torrent, yet ([`Do::Hold`]). The gate's answers are [`Facts`], asked
//! when the decision comes to them.
//!
//! ```text
//! Adding --its add ends--> In            Adding --fetching info fails--> Out
//! Out --Resume--> Resuming --read--> In  Out --Check--> In          In, Resuming, Rechecking, Opening --TakeOut--> Out
//! Out --Resume, a file edited--> Rechecking --its pieces checked again--> Resuming
//! Out --Resume or Check, many files or slow ones--> Opening --every file opened--> Resuming or In
//! ```
//!
//! A torrent that's away or not checked is out of librqbit: it gets a full check when it comes
//! back, as its files may have changed. One missing files is stopped in librqbit, which still holds
//! the files that went open and has their pieces, until a check (or its missing files set Off);
//! one missing files at a start isn't added until then, so nothing makes them again. One a check found
//! files not its own in is out too, if it had a piece of one (`Actor::forget_had`, #1070). One Ready comes
//! back (at a start, brought back by an undo, or letting go of a file) with the
//! pieces librqbit saved of it (its `.bitv`), resuming: librqbit samples a few, its row as its
//! record says meanwhile, and what's asked of it waits its turn on its lane until that's over.
//!
//! Generic over librqbit's torrent `H` and the add's task `T`, so it's tested on plain values; the
//! actor's are an `Arc<ManagedTorrent>` and a `JoinHandle`.

use std::collections::BTreeSet;

use lifecycle::gate;
use lifecycle::{Phase, State};

use super::super::job::Job;

/// Where the torrent is in librqbit.
#[derive(Debug, Clone)]
pub enum Lib<H, T> {
    /// librqbit is fetching its info and adding it: the add's task, which a Remove stops.
    Adding(T),
    /// librqbit has it.
    In(H),
    /// Added with the pieces it had (at a start, by an undo, or letting go of a file gone from the
    /// Trash, #234): librqbit is reading a few of them to trust the rest. Nothing is done to it, and
    /// its lifecycle hears nothing, until that's over: its row stays as it was, and its steps wait
    /// on its lane, as behind one running there. One librqbit checks in full is a check like any.
    Resuming(H),
    /// To be added with the pieces it had, once those of its files edited since they were noted are
    /// checked again, off the actor (rules 5 and 10): librqbit doesn't have it yet, so nothing is had,
    /// written or offered of it. As while it's resuming, its lifecycle hears nothing and its steps wait on
    /// its lane; clients see it Checking.
    Rechecking(Job),
    /// To be added, once its files are all opened, a slice at a time (`opening.rs`): librqbit doesn't have it
    /// yet. As while it's resuming, its lifecycle hears nothing and its steps wait on its lane.
    Opening(Job),
    /// librqbit doesn't have it: it never had it, it's been taken out, or it isn't added yet since
    /// it was listed (at a start, or brought back by an undo). What clients see of it is what its
    /// record, or librqbit, last said.
    Out,
}

impl<H, T> Lib<H, T> {
    /// librqbit's torrent, if it has it.
    pub fn torrent(&self) -> Option<&H> {
        match self {
            Lib::In(h) | Lib::Resuming(h) => Some(h),
            Lib::Adding(_) | Lib::Rechecking(_) | Lib::Opening(_) | Lib::Out => None,
        }
    }
}

/// What librqbit says of a torrent it has.
pub trait Librqbit {
    /// What it's doing with it.
    fn doing(&self) -> lifecycle::Librqbit;
    /// The files it gets, by index.
    fn gets(&self) -> BTreeSet<usize>;
}

/// What the actor carries out on librqbit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Add it from its record, stopped, with the pieces librqbit saved, resuming
    /// ([`Lib::Resuming`]).
    Resume,
    /// Add it from its record, stopped, with none of the pieces librqbit saved, so it checks them
    /// all: its lifecycle hears it's added again.
    Check,
    Start,
    Stop,
    /// Take it out of librqbit, keeping its files.
    TakeOut,
    /// Have librqbit get the files the record says (every one not Off).
    Priorities,
    /// Have librqbit download the files it gets in the record's order (#10). The gate isn't asked: it
    /// changes none of the files it gets, and opens none.
    Order,
    /// What's to be done waits: the gate says why. Asked again at the next event.
    Hold(Why),
}

/// What a step that isn't to be done now waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A start, not till the gate lets it as a whole (`gate::may_start`): once what keeps it from
    /// starting is over (a let-go, a size check, the noting of its check).
    Start(gate::Status),
    /// Priorities of a running torrent: a file that can't be its own isn't handed to it as it runs,
    /// as it would be downloaded into until the next size check, which makes its files not match,
    /// or, put right by then, carries this out.
    Priorities(gate::Status),
}

/// Everything [`reconcile`] decides on.
pub struct Facts<'a, H, T> {
    /// The torrent's lifecycle.
    pub state: &'a State,
    /// Where it is in librqbit.
    pub lib: &'a Lib<H, T>,
    /// The files the record says it gets (every one not Off).
    pub normal: &'a BTreeSet<usize>,
    /// Whether librqbit, if it has it, downloads them in the record's order.
    pub in_order: bool,
    /// Whether librqbit runs it (not paused, not checking), which hands it a file as it goes.
    pub live: bool,
    /// The gate's answer to a start, as a whole. Asked only when a start is next: its facts are read
    /// off the files.
    pub may_start: &'a dyn Fn() -> gate::May,
    /// The gate's answer to a file handed to a running torrent. Asked only when its priorities are next.
    pub may_run: &'a dyn Fn() -> gate::May,
}

/// What makes librqbit, as `lib` says, match the lifecycle `s` and the files it gets, `normal`.
/// One step at a time: asked again once it's done, it says the next, until librqbit matches. A step
/// the gate doesn't allow now is [`Do::Hold`].
pub fn reconcile<H: Librqbit, T>(facts: &Facts<H, T>) -> Option<Do> {
    use Phase as P;
    let Facts { state: s, lib, normal, in_order, live, may_start, may_run } = *facts;
    match lib {
        // Nothing until the add ends, its edited files are checked again, its files are opened, or librqbit trusts the pieces it
        // had; but away, neither can go on: out, as any away.
        Lib::Adding(_) => None,
        Lib::Resuming(_) | Lib::Rechecking(_) | Lib::Opening(_) => {
            matches!(s.phase, P::DestinationUnavailable { .. } | P::Moving { .. }).then_some(Do::TakeOut)
        }
        Lib::Out => match &s.phase {
            // A check is entered by adding it, with nothing saved.
            P::CheckDue { .. } | P::Checking { .. } => Some(Do::Check),
            // Back with what it had.
            P::Ready => Some(Do::Resume),
            // Out until it's checked, or for good: never added, an error until Resume or Check, its
            // files away, missing, unchecked, or on their way to the Trash.
            P::FetchingInfo
            | P::FetchFailed { .. }
            | P::Unchecked
            | P::FilesDontMatch { .. }
            | P::DestinationUnavailable { .. }
            | P::Error { .. }
            | P::DeleteFailed { .. }
            | P::Deleting { .. }
            | P::Deleted
            // Its files move: it's added back once they're where they go, or back where they were.
            | P::Moving { .. } => None,
        },
        Lib::In(h) => {
            let doing = h.doing();
            match (&s.phase, doing) {
                // Away or not checked: out, so librqbit writes nothing there and offers nothing of
                // it, until a check brings it back.
                (P::Unchecked | P::DestinationUnavailable { .. }, _) => Some(Do::TakeOut),
                // librqbit can't follow its files to a new folder: it lets go of them while they move.
                (P::Moving { .. }, _) => Some(Do::TakeOut),
                // A check reads files on their way to the Trash: it's taken out, which ends it, as a
                // Delete's undo checks it again in full.
                (P::Deleting { .. }, lifecycle::Librqbit::Checking) => Some(Do::TakeOut),
                // Whatever librqbit does with it, and before a start, so that asks for nothing out of order.
                _ if !in_order => Some(Do::Order),
                (
                    P::FetchingInfo
                    | P::FetchFailed { .. }
                    | P::CheckDue { .. }
                    | P::Checking { .. }
                    | P::Ready
                    | P::FilesDontMatch { .. }
                    | P::Error { .. }
                    | P::DeleteFailed { .. }
                    | P::Deleting { .. }
                    | P::Deleted,
                    _,
                ) => match lifecycle::next(s, doing) {
                    Some(lifecycle::Do::Start) => Some(match may_start() {
                        gate::May::Allow => Do::Start,
                        gate::May::Deny(status) => Do::Hold(Why::Start(status)),
                    }),
                    Some(lifecycle::Do::Stop) => Some(Do::Stop),
                    // librqbit can't check a torrent it has: out, then in again for a check.
                    Some(lifecycle::Do::AddAgain) => Some(Do::TakeOut),
                    // librqbit takes a change of files only between checks; one not checked gets its
                    // priorities as it's checked, added again with them.
                    None => (doing != lifecycle::Librqbit::Checking && !s.phase.unchecked() && h.gets() != *normal).then(|| {
                        match live.then(may_run) {
                            Some(gate::May::Deny(status)) => Do::Hold(Why::Priorities(status)),
                            Some(gate::May::Allow) | None => Do::Priorities,
                        }
                    }),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ::machine::every;
    use ::machine::{Every, Row, table};

    use super::*;
    use lifecycle::Librqbit as Doing;

    /// librqbit's torrent, as what it does and which files it gets.
    #[derive(Debug, Clone, PartialEq)]
    struct Fake {
        doing: Doing,
        gets: BTreeSet<usize>,
    }

    impl Librqbit for Fake {
        fn doing(&self) -> Doing {
            self.doing
        }

        fn gets(&self) -> BTreeSet<usize> {
            self.gets.clone()
        }
    }

    /// What the record says it gets: files 0 and 1.
    fn normal() -> BTreeSet<usize> {
        [0, 1].into()
    }

    fn fakes() -> Vec<Fake> {
        let gets = [normal(), [0].into()];
        Doing::every().into_iter().flat_map(|doing| gets.clone().map(|gets| Fake { doing, gets })).collect()
    }

    type L = Lib<Fake, ()>;

    every!(L {
        Lib::Adding(_) => [Lib::Adding(())],
        Lib::In(_) => fakes().into_iter().map(Lib::In),
        Lib::Resuming(_) => fakes().into_iter().map(Lib::Resuming),
        Lib::Rechecking(_) => [Lib::Rechecking(Job::new().0)],
        Lib::Opening(_) => [Lib::Opening(Job::new().0)],
        Lib::Out => [Lib::Out],
    });

    fn doing(lib: &L) -> Option<Doing> {
        lib.torrent().map(|h| h.doing)
    }

    /// Where the lifecycle wants it: out of librqbit until it's checked.
    fn out(phase: &Phase) -> bool {
        matches!(phase, Phase::Unchecked | Phase::DestinationUnavailable { .. } | Phase::Moving { .. })
    }

    #[test]
    fn librqbit_is_made_to_match_the_lifecycle_and_the_record_one_step_at_a_time() {
        let rows: [Row<State, L, Option<Do>>; 6] = [
            Row {
                says: "nothing is done while it's being added, while its edited files are checked again or its files opened, or while librqbit reads \
                       the pieces it was added back with, but take out one whose destination went meanwhile, or that moves",
                when: |_, lib| matches!(lib, Lib::Adding(_) | Lib::Resuming(_) | Lib::Rechecking(_) | Lib::Opening(_)),
                then: |s, lib, todo| {
                    *todo
                        == (matches!(lib, Lib::Resuming(_) | Lib::Rechecking(_) | Lib::Opening(_))
                            && matches!(s.phase, Phase::DestinationUnavailable { .. } | Phase::Moving { .. }))
                        .then_some(Do::TakeOut)
                },
            },
            Row {
                says: "out of librqbit, one due a check or checked is added with nothing saved, one ready resumes with what it had, \
                       and no other",
                when: |_, lib| matches!(lib, Lib::Out),
                then: |s, _, todo| {
                    *todo
                        == match &s.phase {
                            Phase::CheckDue { .. } | Phase::Checking { .. } => Some(Do::Check),
                            Phase::Ready => Some(Do::Resume),
                            _ => None,
                        }
                },
            },
            Row {
                says: "away, not checked or moving, it's taken out, whatever librqbit does",
                when: |s, lib| matches!(lib, Lib::In(_)) && out(&s.phase),
                then: |_, _, todo| *todo == Some(Do::TakeOut),
            },
            Row {
                says: "being deleted, a check is taken out, which ends it",
                when: |s, lib| {
                    matches!(lib, Lib::In(_)) && matches!(s.phase, Phase::Deleting { .. }) && doing(lib) == Some(Doing::Checking)
                },
                then: |_, _, todo| *todo == Some(Do::TakeOut),
            },
            Row {
                says: "in librqbit, it's started, stopped or taken out to be checked as the lifecycle says",
                when: |s, lib| {
                    matches!(lib, Lib::In(_))
                        && !out(&s.phase)
                        && !(matches!(s.phase, Phase::Deleting { .. }) && doing(lib) == Some(Doing::Checking))
                        && lifecycle::next(s, doing(lib).unwrap()).is_some()
                },
                then: |s, lib, todo| {
                    *todo
                        == Some(match lifecycle::next(s, doing(lib).unwrap()).unwrap() {
                            lifecycle::Do::Start => Do::Start,
                            lifecycle::Do::Stop => Do::Stop,
                            lifecycle::Do::AddAgain => Do::TakeOut,
                        })
                },
            },
            Row {
                says: "else its priorities are pushed when librqbit gets other files, isn't checking and it isn't unchecked",
                when: |s, lib| {
                    matches!(lib, Lib::In(_))
                        && !out(&s.phase)
                        && !(matches!(s.phase, Phase::Deleting { .. }) && doing(lib) == Some(Doing::Checking))
                        && lifecycle::next(s, doing(lib).unwrap()).is_none()
                },
                then: |s, lib, todo| {
                    let Lib::In(h) = lib else { unreachable!() };
                    *todo == (h.doing != Doing::Checking && !s.phase.unchecked() && h.gets != normal()).then_some(Do::Priorities)
                },
            },
        ];
        table(|s, lib| reconcile(&facts(s, lib, &|| gate::May::Allow)), &rows, &[]);
    }

    /// The facts of a torrent librqbit runs when it's in, the gate's answer being `may`.
    fn facts<'a>(state: &'a State, lib: &'a L, may: &'a dyn Fn() -> gate::May) -> Facts<'a, Fake, ()> {
        static NORMAL: std::sync::LazyLock<BTreeSet<usize>> = std::sync::LazyLock::new(normal);
        Facts {
            state,
            lib,
            normal: &NORMAL,
            in_order: true,
            live: doing(lib).is_some_and(|d| d != Doing::Checking),
            may_start: may,
            may_run: may,
        }
    }

    #[test]
    fn its_files_order_is_set_first_whatever_the_gate_says() {
        fn leaves(s: &State, lib: &L) -> bool {
            !matches!(lib, Lib::In(_))
                || out(&s.phase)
                || (matches!(s.phase, Phase::Deleting { .. }) && doing(lib) == Some(Doing::Checking))
        }
        let denied = || gate::May::Deny(gate::Status::Waits);
        let rows: [Row<State, L, Option<Do>>; 2] = [
            Row {
                says: "in librqbit, in another order, that's set before all else",
                when: |s, lib| !leaves(s, lib),
                then: |_, _, todo| *todo == Some(Do::Order),
            },
            Row {
                says: "out of it, being added or read, or leaving it, it waits",
                when: leaves,
                then: |s, lib, todo| *todo == reconcile(&facts(s, lib, &|| gate::May::Allow)),
            },
        ];
        table(|s, lib| reconcile(&Facts { in_order: false, ..facts(s, lib, &denied) }), &rows, &[]);
    }

    #[test]
    fn a_step_the_gate_denies_is_held_with_its_reason() {
        let denied = gate::May::Deny(gate::Status::Waits);
        let rows: [Row<State, L, Option<Do>>; 1] = [Row {
            says: "a start or priorities of a running torrent that the gate denies is held, the rest is as it is allowed",
            when: |_, _| true,
            then: |s, lib, todo| {
                let allowed = reconcile(&facts(s, lib, &|| gate::May::Allow));
                let running = doing(lib).is_some_and(|d| d != Doing::Checking);
                *todo
                    == match allowed {
                        Some(Do::Start) => Some(Do::Hold(Why::Start(gate::Status::Waits))),
                        Some(Do::Priorities) if running => Some(Do::Hold(Why::Priorities(gate::Status::Waits))),
                        other => other,
                    }
            },
        }];
        table(|s, lib| reconcile(&facts(s, lib, &|| denied)), &rows, &[]);
    }
}

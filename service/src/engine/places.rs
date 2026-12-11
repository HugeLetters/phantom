//! The places undos under way are putting a torrent's files back to (#371), kept for them, as a
//! Move's new paths are for it: nothing else of Phantom's writes there till the undo is over. A
//! torrent's first add is the one writer whose paths the actor doesn't know as it begins (its info
//! comes later), so the add itself [`Claims::claim`]s them, before librqbit makes any file: it waits
//! while an undo has the place, and an undo that comes after it sees it. Whatever else could go there
//! asks the actor ([`Rules::others`], part of `Actor::others_files`): a Move there is refused, and
//! so is another undo.
//!
//! [`Rules`] is the decision, a plain value the actor owns: no lock, no waiting, the disk's answer
//! passed in. An add sends its claim to the actor, which says the files first ([`Rules::claim`]), so
//! an undo that comes meanwhile sees them, then has the disk probed off the actor ([`Probe::taken`],
//! blocking) and parks the add's reply while an undo has the place; the end of an undo
//! ([`Rules::release`]) asks again for each add parked.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use proto::TorrentId;
use tokio::sync::{mpsc, oneshot};

use super::actor::Message;
use super::moving::{self, Place};

/// What the actor knows of the places: which undos hold which, and where each add under way has its
/// files. Owned by the actor.
#[derive(Default)]
pub struct Rules {
    /// By the torrent each brings back.
    undoing: BTreeMap<TorrentId, Kept>,
    /// Where each torrent being added for the first time has its files, until its record says it.
    adding: BTreeMap<TorrentId, Adding>,
    /// The next undo's order, and the next claim's ticket.
    next: u64,
    tickets: u64,
    /// How many undos have ended: a probe taken before one ended may know a place that's free now.
    freed: u64,
}

struct Adding {
    files: Vec<PathBuf>,
    /// Which claim of the torrent this is: an answer to an earlier one is nothing to it.
    ticket: u64,
    wait: Wait,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wait {
    /// The disk is being probed.
    Probing,
    /// An undo has the place: the add waits for one to end.
    Parked,
    /// Nothing is put back there: the add goes on.
    Granted,
}

#[derive(Clone)]
struct Kept {
    /// Which came first: of two undos into one place, the first has it.
    order: u64,
    name: String,
    files: Vec<PathBuf>,
    /// What goes back: the torrent's whole folder, say, with nothing else let into it meanwhile.
    items: Vec<PathBuf>,
}

/// A look at the disk to make, off the actor: whether an add's files are where the undos under way
/// put files back.
pub struct Probe {
    id: TorrentId,
    ticket: u64,
    /// How many undos had ended when it was asked for.
    freed: u64,
    files: Vec<PathBuf>,
    kept: Vec<Kept>,
}

impl Probe {
    /// Whether any of the add's files is in a place an undo has. Blocks: it stats the disk.
    pub fn taken(&self) -> bool {
        self.kept.iter().any(|kept| overlap(&self.files, kept))
    }
}

/// What an add is to do next.
pub enum Next {
    /// Its reply goes out: the files are free.
    Grant(TorrentId),
    /// Probe the disk, then say what it found ([`Rules::probed`]).
    Probe(Probe),
    /// An undo has the place: its reply waits for one to end.
    Park,
    /// Nobody waits for this answer any more: its add ended, or another claim of the torrent came.
    Stale,
}

impl Rules {
    /// Keeps the place of torrent `id`, which an undo brings back: its `files`, and the `items` that
    /// go back.
    pub fn reserve(&mut self, id: TorrentId, name: String, files: Vec<PathBuf>, items: Vec<PathBuf>) {
        let order = self.next;
        self.next += 1;
        self.undoing.insert(id, Kept { order, name, files, items });
    }

    /// The undo bringing torrent `id` back is over: each add that waited for a place asks again.
    pub fn release(&mut self, id: TorrentId) -> Vec<Next> {
        if self.undoing.remove(&id).is_none() {
            return Vec::new();
        }
        self.freed += 1;
        let parked: Vec<TorrentId> = self.adding.iter().filter(|(_, add)| add.wait == Wait::Parked).map(|(id, _)| *id).collect();
        parked.into_iter().map(|id| self.ask(id)).collect()
    }

    /// Torrent `id`'s first add ended: its record says where its files are, or it has none. One that
    /// waits is let go of.
    pub fn added(&mut self, id: TorrentId) {
        self.adding.remove(&id);
    }

    /// Says where torrent `id`, being added, has its `files`. Said before anything is probed, so an
    /// undo that comes meanwhile sees them.
    pub fn claim(&mut self, id: TorrentId, files: Vec<PathBuf>) -> Next {
        let ticket = self.tickets;
        self.tickets += 1;
        self.adding.insert(id, Adding { files, ticket, wait: Wait::Granted });
        self.ask(id)
    }

    /// What a [`Probe`] found: whether an undo has the place. A probe that failed counts as taken:
    /// it is no reason to write there.
    pub fn probed(&mut self, probe: &Probe, taken: bool) -> Next {
        let freed = self.freed;
        let Some(add) = self.adding.get_mut(&probe.id) else { return Next::Stale };
        if add.ticket != probe.ticket || add.wait != Wait::Probing {
            return Next::Stale;
        }
        if !taken {
            add.wait = Wait::Granted;
            return Next::Grant(probe.id);
        }
        if probe.freed != freed {
            // An undo ended while the disk was probed, perhaps the one that had the place: look again.
            return self.ask(probe.id);
        }
        add.wait = Wait::Parked;
        Next::Park
    }

    /// Asks the disk about torrent `id`'s add, or grants it where no undo is.
    fn ask(&mut self, id: TorrentId) -> Next {
        let kept: Vec<Kept> = self.undoing.iter().filter(|(other, _)| **other != id).map(|(_, kept)| kept.clone()).collect();
        let freed = self.freed;
        let Some(add) = self.adding.get_mut(&id) else { return Next::Stale };
        if kept.is_empty() {
            add.wait = Wait::Granted;
            return Next::Grant(id);
        }
        add.wait = Wait::Probing;
        Next::Probe(Probe { id, ticket: add.ticket, freed, files: add.files.clone(), kept })
    }

    /// The files of the torrents but `id` being added for the first time, or brought back by an undo:
    /// one that came before `id`'s own, if an undo brings `id` back.
    pub fn others(&self, id: TorrentId) -> Vec<(TorrentId, PathBuf)> {
        let own = self.undoing.get(&id).map_or(u64::MAX, |kept| kept.order);
        let undoing = self.undoing.iter().filter(|(other, kept)| **other != id && kept.order < own).map(|(id, kept)| (id, &kept.files));
        let adding = self.adding.iter().filter(|(other, _)| **other != id).map(|(id, add)| (id, &add.files));
        undoing.chain(adding).flat_map(|(id, files)| files.iter().map(|f| (*id, f.clone()))).collect()
    }

    /// Whether an undo is bringing torrent `id` back, and its name.
    pub fn name(&self, id: TorrentId) -> Option<String> {
        self.undoing.get(&id).map(|kept| kept.name.clone())
    }

    /// Whether the add of torrent `id` waits for an undo to be over.
    #[cfg(test)]
    pub fn waits(&self, id: TorrentId) -> bool {
        self.adding.get(&id).is_some_and(|add| add.wait == Wait::Parked)
    }

    /// Whether the add of torrent `id` said where its files go.
    #[cfg(test)]
    pub fn says(&self, id: TorrentId) -> bool {
        self.adding.contains_key(&id)
    }
}

/// An add task's way to the actor's [`Rules`].
#[derive(Clone)]
pub struct Claims {
    inbox: mpsc::WeakSender<Message>,
}

impl Claims {
    pub(super) fn new(inbox: mpsc::WeakSender<Message>) -> Self {
        Self { inbox }
    }

    /// Says where torrent `id`, being added by the task running this, has its `files`, and returns
    /// once no undo is putting anything back there. Nothing of them is made before. The actor says
    /// them first, then has the disk probed off itself: an undo that comes meanwhile sees them.
    /// Fails if the actor won't answer: the engine is stopping, or the add is no longer the torrent's.
    pub async fn claim(&self, id: TorrentId, files: Vec<PathBuf>) -> Result<()> {
        let Some(inbox) = self.inbox.upgrade() else { bail!("the engine stopped") };
        let (reply, answered) = oneshot::channel();
        let task = tokio::task::try_id();
        if inbox.send(Message::Claim { id, task, files, reply }).await.is_err() || answered.await.is_err() {
            bail!("the place of the files wasn't free before the engine stopped");
        }
        Ok(())
    }
}

/// Whether any of `files` is one of `kept`'s, or inside or around what goes back, however either is
/// spelled or reached.
fn overlap(files: &[PathBuf], kept: &Kept) -> bool {
    let relative: Vec<(usize, PathBuf)> = files.iter().cloned().enumerate().collect();
    if moving::anothers(Path::new("/"), &relative, kept.files.iter().map(|f| ((), f.clone()))).is_some() {
        return true;
    }
    let mut seen = BTreeMap::new();
    let ours: Vec<&PathBuf> = files.iter().collect();
    let theirs: Vec<&PathBuf> = kept.files.iter().chain(&kept.items).collect();
    inside(&ours, &theirs, &mut seen) || inside(&theirs, &ours, &mut seen)
}

/// Whether any of `paths` is one of `others`, or inside one.
fn inside(paths: &[&PathBuf], others: &[&PathBuf], seen: &mut BTreeMap<PathBuf, Place>) -> bool {
    let mut place = |path: &Path| seen.entry(path.to_owned()).or_insert_with(|| moving::folder_place(path)).clone();
    let mut by_key: BTreeMap<_, Vec<Place>> = BTreeMap::new();
    for other in others.iter().map(|p| place(p)) {
        by_key.entry(other.key.clone()).or_default().push(other);
    }
    paths.iter().any(|path| path.ancestors().map(&mut place).any(|a| by_key.get(&a.key).is_some_and(|o| o.iter().any(|o| o.is(&a)))))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn at(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    fn probe(next: Next) -> Probe {
        match next {
            Next::Probe(probe) => probe,
            Next::Grant(_) => panic!("granted"),
            Next::Park => panic!("parked"),
            Next::Stale => panic!("stale"),
        }
    }

    fn granted(next: &Next, id: TorrentId) -> bool {
        matches!(next, Next::Grant(granted) if *granted == id)
    }

    fn rules_with_undo() -> Rules {
        let mut rules = Rules::default();
        rules.reserve(1, "one".into(), at(&["/d/a"]), at(&["/d"]));
        rules
    }

    #[test]
    fn an_add_with_no_undo_is_granted_at_once_and_says_its_files() {
        let mut rules = Rules::default();
        assert!(granted(&rules.claim(2, at(&["/d/b"])), 2));
        assert!(rules.says(2));
        assert!(!rules.waits(2));
    }

    #[test]
    fn an_add_says_its_files_before_the_disk_is_probed() {
        let mut rules = rules_with_undo();
        let first = probe(rules.claim(2, at(&["/d/b"])));
        // An undo that comes while the probe is out sees the add's files.
        assert_eq!(rules.others(3), vec![(1, PathBuf::from("/d/a")), (2, PathBuf::from("/d/b"))]);
        assert!(granted(&rules.probed(&first, false), 2));
        assert!(rules.says(2));
    }

    #[test]
    fn an_add_whose_place_an_undo_has_waits_for_it_to_end() {
        let mut rules = rules_with_undo();
        let first = probe(rules.claim(2, at(&["/d/a"])));
        assert!(matches!(rules.probed(&first, true), Next::Park));
        assert!(rules.waits(2));
        // Another undo's end changes nothing.
        assert!(rules.release(9).is_empty());
        assert!(rules.waits(2));
        // Its end is granted at once: no undo is left to have the place.
        let released = rules.release(1);
        assert!(matches!(&released[..], [next] if granted(next, 2)));
        assert!(!rules.waits(2));
    }

    #[test]
    fn a_parked_add_asks_the_disk_again_while_another_undo_remains() {
        let mut rules = rules_with_undo();
        rules.reserve(5, "five".into(), at(&["/d/a"]), at(&["/d"]));
        let first = probe(rules.claim(2, at(&["/d/a"])));
        assert!(matches!(rules.probed(&first, true), Next::Park));
        let mut released = rules.release(1);
        let again = probe(released.remove(0));
        assert!(matches!(rules.probed(&again, true), Next::Park));
        assert!(rules.waits(2));
        // Once the last one ends, nobody has the place.
        let mut released = rules.release(5);
        assert!(matches!(released.remove(0), Next::Grant(2)));
    }

    #[test]
    fn a_probe_that_found_the_place_taken_asks_again_if_an_undo_ended_meanwhile() {
        let mut rules = rules_with_undo();
        rules.reserve(5, "five".into(), at(&["/e/x"]), at(&["/e"]));
        let first = probe(rules.claim(2, at(&["/d/a"])));
        // The undo ends while the probe is out: nobody is parked to be asked.
        assert!(rules.release(1).is_empty());
        // What the probe found is out of date: it isn't parked for an undo that's gone.
        let again = probe(rules.probed(&first, true));
        assert!(!rules.waits(2));
        assert!(matches!(rules.probed(&again, false), Next::Grant(2)));
    }

    #[test]
    fn a_probe_that_found_the_place_taken_is_granted_once_the_last_undo_ended_meanwhile() {
        let mut rules = rules_with_undo();
        let first = probe(rules.claim(2, at(&["/d/a"])));
        assert!(rules.release(1).is_empty());
        assert!(granted(&rules.probed(&first, true), 2));
    }

    #[test]
    fn an_add_let_go_of_is_answered_by_nothing() {
        let mut rules = rules_with_undo();
        let first = probe(rules.claim(2, at(&["/d/a"])));
        rules.added(2);
        assert!(!rules.says(2));
        assert!(matches!(rules.probed(&first, true), Next::Stale));
        assert!(rules.release(1).is_empty());
        // Parked, then let go of: the end of the undo has nobody to ask.
        let mut rules = rules_with_undo();
        let first = probe(rules.claim(2, at(&["/d/a"])));
        assert!(matches!(rules.probed(&first, true), Next::Park));
        rules.added(2);
        assert!(rules.release(1).is_empty());
    }

    #[test]
    fn an_answer_to_an_earlier_claim_of_the_torrent_is_nothing_to_the_next() {
        let mut rules = rules_with_undo();
        let old = probe(rules.claim(2, at(&["/d/a"])));
        rules.added(2);
        let new = probe(rules.claim(2, at(&["/d/a"])));
        assert!(matches!(rules.probed(&old, true), Next::Stale));
        assert!(matches!(rules.probed(&new, true), Next::Park));
    }

    #[test]
    fn an_answer_to_a_claim_already_answered_is_nothing() {
        let mut rules = rules_with_undo();
        let first = probe(rules.claim(2, at(&["/d/b"])));
        assert!(granted(&rules.probed(&first, false), 2));
        assert!(matches!(rules.probed(&first, true), Next::Stale));
    }

    #[test]
    fn an_undo_never_waits_for_its_own_torrents_add() {
        let mut rules = rules_with_undo();
        assert!(granted(&rules.claim(1, at(&["/d/a"])), 1));
    }

    #[test]
    fn the_first_of_two_undos_has_the_place() {
        let mut rules = Rules::default();
        rules.reserve(1, "one".into(), at(&["/d/a"]), vec![]);
        rules.reserve(2, "two".into(), at(&["/d/b"]), vec![]);
        assert_eq!(rules.others(1), vec![]);
        assert_eq!(rules.others(2), vec![(1, PathBuf::from("/d/a"))]);
        assert_eq!(rules.name(2).as_deref(), Some("two"));
        rules.release(1);
        assert_eq!(rules.name(1), None);
        assert_eq!(rules.others(2), vec![]);
    }
}

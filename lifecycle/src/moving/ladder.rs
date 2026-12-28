//! Whether a Move or a Rename starts at all (#526): its refusals in their order, over facts the engine
//! reads on disk and the GUI's fake on its pretend one ([`Asked`]), one copy of them both call.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use proto::layout::Spelling;
use proto::{AbsolutePath, Answered, Choice, FileName, FilePath, Found, NotMoved, Unavailable};

use crate::Refusal;

/// What's at a file's path in the old place, as a Move or a Rename finds it (rule 7): what its note
/// says of it (rule 1, which file: its identity alone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The file its note names: carried.
    Own,
    /// Noted, and nothing is at its path: nothing to carry. It stays missing at the new place.
    Missing,
    /// No note names what's there (the person's), or nothing is there and it never had it: left
    /// where it is, and downloaded at the new place.
    Persons,
}

/// One of the torrent's files as a Move or a Rename finds it: at the old place, and at its path in
/// the new one.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub kind: Kind,
    /// The file at its new path, if one is there.
    pub at_target: Option<Found>,
    /// That file is the one its note names (moved there in Finder, #517): used as it is.
    pub own_at_target: bool,
}

impl File {
    /// What's at its new path that isn't the torrent's own: the clash dialog's to ask about.
    pub fn clashing(&self) -> Option<&Found> {
        self.at_target.as_ref().filter(|_| !self.own_at_target)
    }

    /// Whether `answer` takes what clashes with the torrent's file `index`, this one, as its own.
    pub fn uses_existing(&self, index: usize, answer: Option<&Answered>) -> bool {
        self.clashing().is_some() && answer.is_some_and(|a| a.choice(index) == Some(Choice::UseExisting))
    }
}

/// Where a Move or a Rename takes a torrent's files.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// Its own destination, under a new name: a Rename (#331), or its undo.
    Own,
    /// Another folder: a Move (#24).
    Folder(Folder),
}

/// The folder a Move takes a torrent's files to, told by what it is on disk, not by its spelling.
#[derive(Debug, Clone, PartialEq)]
pub enum Folder {
    /// It can't be reached, for this reason.
    Unreachable(Unavailable),
    /// The torrent's destination already.
    Same,
    /// The torrent's own folder, or one inside it.
    Inside,
    /// Any other.
    Elsewhere,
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
    /// Something else is at it, `path`, on disk: what's at each of its files' paths there is
    /// decided file by file, as for a Move into a folder (Q2 of ADR 0015's step 5): its own used as
    /// they are (#517), anything else the clash dialog's.
    Taken(AbsolutePath),
    /// It's `path`, where another listed torrent, `other`, keeps its files.
    Anothers { path: AbsolutePath, other: String },
}

/// What's at the paths a Move or a Rename would give the torrent's files.
#[derive(Debug, Clone, PartialEq)]
pub struct AtDestination<'a> {
    /// A path one of its files would take where another listed torrent has a file (#270).
    pub anothers: Option<AbsolutePath>,
    /// Every one of its files, as found at the old place and at its new path; or the path where
    /// something other than a folder is on the way to one of them (or other than a file is at one).
    pub found: Result<Vec<File>, AbsolutePath>,
    /// What the person answered about a clash, with the files they were shown.
    pub answer: Option<&'a Answered>,
}

/// The facts a Move or a Rename of a torrent is decided on, read just before it starts, once
/// [`decide`](crate::decide) took the command. Every one is required: a new one is a change to
/// every caller.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked<'a> {
    /// Where it goes.
    pub to: To,
    /// What's at the name it's given there; `None` for a Move under the name it has.
    pub name: Option<AtName>,
    /// What's at its files' new paths.
    pub at_destination: AtDestination<'a>,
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
    /// Something other than a folder is on the way to one of its new paths, at this one, or other
    /// than a file is at one: `NotMoved` or `NotRenamed` once the caller names the torrent
    /// ([`Refused::named`]).
    NotAFolder(AbsolutePath),
    /// The new folder can't be reached.
    Destination(Unavailable),
}

impl Refused {
    /// The torrent's refusal of a Move or a Rename `to`, `name` naming it where the refusal
    /// carries its name; the reason for a folder that can't be reached as `Err`.
    pub fn named(self, to: &To, name: impl FnOnce() -> String) -> Result<Refusal, Unavailable> {
        match self {
            Refused::Torrent(why) => Ok(why),
            Refused::NotAFolder(path) => {
                let (name, why) = (name(), NotMoved::NotAFolder { path });
                Ok(match to {
                    To::Own => Refusal::NotRenamed { name, why },
                    To::Folder(_) => Refusal::NotMoved { name, why },
                })
            }
            Refused::Destination(reason) => Err(reason),
        }
    }
}

/// Whether a Move or a Rename `asked` starts: the first of its refusals that holds, in this order,
/// else whether its files move, file by file (rule 7: a missing one, or the person's, never refuses
/// it). A Move into a folder that can't be reached, the one it's in, or one inside its own; then what's at its new name (a Rename to its own does nothing);
/// another torrent's files at its new paths (#270); something not a folder on the way; and last,
/// files at its new paths that aren't its own and that no answer covers ([`clash`]).
pub fn ladder(asked: &Asked) -> Result<Go, Refused> {
    let no = |why| Err(Refused::Torrent(why));
    match &asked.to {
        To::Folder(Folder::Unreachable(reason)) => return Err(Refused::Destination(reason.clone())),
        To::Folder(Folder::Same) => return no(Refusal::AlreadyThere),
        To::Folder(Folder::Inside) => return no(Refusal::IntoItself),
        To::Folder(Folder::Elsewhere) | To::Own => {}
    }
    match &asked.name {
        Some(AtName::Own) => return Ok(Go::Nothing),
        Some(AtName::Itself { alike: true }) => return no(Refusal::OnlyNormalization),
        Some(AtName::Itself { alike: false }) => return no(Refusal::OnlyCase),
        Some(AtName::Anothers { path, other }) => return no(Refusal::NameOfAnother { path: path.clone(), other: other.clone() }),
        Some(AtName::Free | AtName::Taken(_)) | None => {}
    }
    let at = &asked.at_destination;
    if let Some(path) = &at.anothers {
        return no(Refusal::AnothersFiles { path: path.clone() });
    }
    let found = at.found.as_ref().map_err(|path| Refused::NotAFolder(path.clone()))?;
    clash(found, at.answer).map_err(Refused::Torrent)?;
    Ok(Go::Moves)
}
/// Whether the files at a move's new paths let it go, with `answer` about them: the torrent's own
/// there are used as they are (#517); of the rest, none, or all of them answered for as they were
/// then (#270), each at the same file's new path. Anything else there, or one of them changed, refuses
/// it, whatever the choices: nothing goes to the Trash, or is taken as the torrent's, that the person
/// wasn't asked about. One of them gone since is no clash any more. What each answered for becomes is
/// its own choice, else the rest's ([`Answered::choice`]): a file renamed goes under its new name,
/// where nothing may be (the caller asks again there).
pub fn clash(files: &[File], answer: Option<&Answered>) -> Result<(), Refusal> {
    let found: Vec<Found> = files.iter().filter_map(File::clashing).cloned().collect();
    match answer {
        None if found.is_empty() => Ok(()),
        None => Err(Refusal::Clash { files: found.to_vec() }),
        Some(answer) => match found.iter().find(|f| !answer.found.contains(f)) {
            Some(changed) => Err(Refusal::ClashChanged { path: changed.path.clone() }),
            None => Ok(()),
        },
    }
}

/// Where a clashing file at `at` goes under its answer's Rename (#1332): `name` in the same folder,
/// else `at` numbered (` (2)`, ` (3)`…), the first that `held` doesn't hold (what's on disk, another
/// torrent's path, another of its files' or a folder on their way: the caller's facts). A name given
/// that's held is `Err` with its path, which refuses the command ([`crate::Refusal::NameTaken`]);
/// `Err(None)`: no number is free.
fn renamed(at: &FilePath, name: Option<&FileName>, mut held: impl FnMut(&FilePath) -> bool) -> Result<FilePath, Option<FilePath>> {
    match name {
        Some(name) => Some(at.beside(name)).filter(|path| !held(path)).ok_or_else(|| Some(at.beside(name))),
        None => (2..=FileName::MAX_NUMBER).filter_map(|n| at.numbered(n)).find(|path| !held(path)).ok_or(None),
    }
}

/// The clashing files of `found` (the files `indices`, in that order) that `answer` renames (#1332),
/// each with the name it gives, if it gives one.
pub fn to_rename(indices: &[usize], found: &[File], answer: &Answered) -> Vec<(usize, Option<FileName>)> {
    indices
        .iter()
        .zip(found)
        .filter(|(_, f)| f.clashing().is_some())
        .filter_map(|(&i, _)| match answer.choice(i) {
            None => Some((i, None)),
            Some(Choice::Rename { name }) => Some((i, Some(name))),
            Some(Choice::UseExisting | Choice::Replace) => None,
        })
        .collect()
}

/// A clashing file to rename: its index, its path in the torrent's folder as the move would place
/// it, and the name its answer gives, if it gives one.
#[derive(Debug, Clone)]
pub struct Renaming {
    pub index: usize,
    pub at: FilePath,
    pub name: Option<FileName>,
}

/// Where each file of `renaming` goes, by index: under the name it's given, else its own numbered,
/// where nothing is held. Held: where another of the torrent's files goes or a folder on their way, a
/// new name given before it, and what `held` says (something on disk, another torrent's path). `goes` is every file's path once moved (and its
/// own, for one that isn't there now), and `own` the torrent's folder among them (empty for a
/// torrent of one file): `held` and `Err` speak of paths as `goes` has them.
pub fn renames(
    renaming: Vec<Renaming>,
    goes: impl IntoIterator<Item = (usize, PathBuf)>,
    own: &Path,
    spelling: &impl Spelling,
    mut held: impl FnMut(usize, &Path) -> bool,
) -> Result<BTreeMap<usize, FilePath>, Option<PathBuf>> {
    let indices: BTreeSet<usize> = renaming.iter().map(|r| r.index).collect();
    let mut taken: BTreeSet<Vec<String>> = BTreeSet::new();
    for (i, path) in goes {
        taken.extend(path.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()).map(|a| spelling.parts(a)));
        if !indices.contains(&i) {
            taken.insert(spelling.parts(&path));
        }
    }
    let inside = |p: &FilePath| own.join(p.to_path_buf());
    let mut new = BTreeMap::new();
    for Renaming { index, at, name } in renaming {
        let path = renamed(&at, name.as_ref(), |p| {
            let p = inside(p);
            taken.contains(&spelling.parts(&p)) || held(index, &p)
        })
        .map_err(|path| path.map(|p| inside(&p)))?;
        taken.insert(spelling.parts(&inside(&path)));
        new.insert(index, path);
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use proto::layout::Folding;

    use super::*;

    /// A renamed file takes no other file's new path, no folder on the way to one, no name already
    /// given to another and nothing the caller holds, in any case; its own old path doesn't hold it.
    /// A name given that's held refuses, with its path.
    #[test]
    fn a_renamed_file_takes_nothing_held() {
        let goes = [(0, "t/a"), (1, "t/A (2)"), (2, "t/a (3)/x"), (3, "t/b")].map(|(i, p)| (i, PathBuf::from(p)));
        let file = |index, at: &str, name: Option<&str>| Renaming {
            index,
            at: FilePath::new(at).unwrap(),
            name: name.map(|n| FileName::new(n).unwrap()),
        };
        let renames = |renaming| {
            let held = |_, p: &Path| p == Path::new("t/a (4)");
            super::renames(renaming, goes.clone(), Path::new("t"), &Folding { tells_cases: false }, held)
        };
        let went = |of: &[(usize, &str)]| Ok(of.iter().map(|&(i, p)| (i, FilePath::new(p).unwrap())).collect());
        assert_eq!(renames(vec![file(0, "a", None), file(3, "a", None)]), went(&[(0, "a (5)"), (3, "a (6)")]));
        assert_eq!(renames(vec![file(0, "a", Some("a"))]), went(&[(0, "a")]));
        for held in ["a (2)", "A (3)", "a (4)", "B"] {
            let refused = renames(vec![file(0, "a", Some(held))]);
            assert_eq!(refused, Err(Some(Path::new("t").join(held))), "{held}");
        }
        assert_eq!(renames(vec![file(0, "a", Some("z")), file(3, "a", Some("Z"))]), Err(Some("t/Z".into())));
    }

    /// "Use existing" takes a file only where one that isn't the torrent's own is at its new path,
    /// and only by that file's own choice, else the rest's.
    #[test]
    fn use_existing_takes_only_a_clashing_file_so_answered() {
        let found = Found { index: 1, path: AbsolutePath::new("/to/a").unwrap(), dev: 1, ino: 2, len: 3, secs: 0, nanos: 0 };
        let file = |at: bool, own_at_target| File { kind: Kind::Own, at_target: at.then(|| found.clone()), own_at_target };
        let all = |rest| Answered::all(rest, Vec::new());
        let (uses, replaces) = (all(proto::Clash::UseExisting), all(proto::Clash::Replace));
        let mut but_one = uses.clone();
        but_one.files.insert(1, Choice::Replace);
        let mut only_one = replaces.clone();
        only_one.files.insert(1, Choice::UseExisting);
        let rows = [
            ("clashing, every file's to use", file(true, false), Some(&uses), true),
            ("nothing there", file(false, false), Some(&uses), false),
            ("its own there", file(true, true), Some(&uses), false),
            ("unanswered", file(true, false), None, false),
            ("to replace", file(true, false), Some(&replaces), false),
            ("this one not, the rest are", file(true, false), Some(&but_one), false),
            ("this one, the rest aren't", file(true, false), Some(&only_one), true),
        ];
        for (says, file, answer, takes) in rows {
            assert_eq!(file.uses_existing(1, answer), takes, "{says}");
        }
    }

    /// Each of a Move's and a Rename's refusals, in the ladder's order: every row has the rungs
    /// after its own holding too, so the first that holds is the one that answers.
    #[test]
    fn a_move_or_a_rename_is_refused_by_the_first_rung_that_holds() {
        let path = |p: &str| AbsolutePath::new(p).unwrap();
        let found = Found { index: 0, path: path("/to/t/a"), dev: 1, ino: 2, len: 3, secs: 0, nanos: 0 };
        let answered = Answered::all(proto::Clash::Replace, vec![found.clone()]);
        let other = Answered::all(proto::Clash::Replace, Vec::new());
        let reason = Unavailable::FolderMissing { path: path("/to") };
        let no = |why| Err(Refused::Torrent(why));
        let mut a = Asked {
            to: To::Folder(Folder::Unreachable(reason.clone())),
            name: Some(AtName::Itself { alike: true }),
            at_destination: AtDestination { anothers: Some(path("/to/t/a")), found: Err(path("/to/t")), answer: None },
        };
        let mut rows: Vec<(&str, Asked, Result<Go, Refused>)> = Vec::new();
        rows.push(("into a folder that can't be reached", a.clone(), Err(Refused::Destination(reason))));
        a.to = To::Folder(Folder::Same);
        rows.push(("into the folder it's in", a.clone(), no(Refusal::AlreadyThere)));
        a.to = To::Folder(Folder::Inside);
        rows.push(("into its own folder", a.clone(), no(Refusal::IntoItself)));
        a.to = To::Folder(Folder::Elsewhere);
        rows.push(("its own name in another Unicode form", a.clone(), no(Refusal::OnlyNormalization)));
        a.name = Some(AtName::Itself { alike: false });
        rows.push(("its own name in another case", a.clone(), no(Refusal::OnlyCase)));
        a.name = Some(AtName::Anothers { path: path("/to/t"), other: "o".into() });
        rows.push(("another torrent's place", a.clone(), no(Refusal::NameOfAnother { path: path("/to/t"), other: "o".into() })));
        rows.push((
            "a Rename to its own name: nothing to do",
            Asked { to: To::Own, name: Some(AtName::Own), ..a.clone() },
            Ok(Go::Nothing),
        ));
        a.name = Some(AtName::Taken(path("/to/t")));
        rows.push((
            "another torrent's file at a new path, something at the name",
            a.clone(),
            no(Refusal::AnothersFiles { path: path("/to/t/a") }),
        ));
        a.name = Some(AtName::Free);
        rows.push(("another torrent's file at a new path", a.clone(), no(Refusal::AnothersFiles { path: path("/to/t/a") })));
        a.at_destination.anothers = None;
        rows.push(("not a folder on the way", a.clone(), Err(Refused::NotAFolder(path("/to/t")))));
        let at = |kind, own| File { kind, at_target: Some(found.clone()), own_at_target: own };
        a.at_destination.found = Ok(vec![at(Kind::Own, false), File { kind: Kind::Missing, at_target: None, own_at_target: false }]);
        rows.push(("files at its new paths, unanswered", a.clone(), no(Refusal::Clash { files: vec![found.clone()] })));
        a.at_destination.found = Ok(vec![at(Kind::Persons, false)]);
        rows.push((
            "the person's at the old place, something at the new path",
            a.clone(),
            no(Refusal::Clash { files: vec![found.clone()] }),
        ));
        fn answering<'a>(a: &Asked<'a>, answer: &'a Answered) -> Asked<'a> {
            Asked { at_destination: AtDestination { answer: Some(answer), ..a.at_destination.clone() }, ..a.clone() }
        }
        rows.push(("answered for other files", answering(&a, &other), no(Refusal::ClashChanged { path: found.path.clone() })));
        rows.push(("answered for those files", answering(&a, &answered), Ok(Go::Moves)));
        a.at_destination.found = Ok(vec![at(Kind::Missing, true), at(Kind::Persons, true)]);
        rows.push(("its own at its new paths (#517): used as they are", a.clone(), Ok(Go::Moves)));
        a.at_destination.found = Ok(vec![File { kind: Kind::Missing, at_target: None, own_at_target: false }]);
        rows.push(("a file missing: nothing to carry, no refusal (rule 7)", a.clone(), Ok(Go::Moves)));
        a.at_destination.found = Ok(Vec::new());
        rows.push(("nothing there", a.clone(), Ok(Go::Moves)));
        rows.push(("one answered for gone since", answering(&a, &answered), Ok(Go::Moves)));
        rows.push(("a Move under the name it has", Asked { name: None, ..a.clone() }, Ok(Go::Moves)));
        for (says, asked, then) in rows {
            assert_eq!(ladder(&asked), then, "{says}");
        }
    }

    /// A Rename's file goes under the name given, or its own numbered past what's held; a name given
    /// that's held refuses it.
    #[test]
    fn a_renamed_file_takes_its_name_or_the_first_free_number() {
        let path = |p: &str| FilePath::new(p).unwrap();
        let at = path("S1/e01.mkv");
        let free = |_: &FilePath| false;
        assert_eq!(renamed(&at, Some(&FileName::new("x.mkv").unwrap()), free), Ok(path("S1/x.mkv")));
        assert_eq!(renamed(&at, Some(&FileName::new("x.mkv").unwrap()), |_| true), Err(Some(path("S1/x.mkv"))));
        assert_eq!(renamed(&at, None, |p| p == &path("S1/e01 (2).mkv")), Ok(path("S1/e01 (3).mkv")));
        assert_eq!(renamed(&path("Show"), None, free), Ok(path("Show (2)")));
        assert_eq!(renamed(&at, None, |_| true), Err(None));
    }

    /// Something not a folder on the way refuses a Move as not moved and a Rename as not renamed,
    /// each naming the torrent as its caller does.
    #[test]
    fn not_a_folder_on_the_way_names_the_torrent() {
        let path = AbsolutePath::new("/to/t").unwrap();
        let why = NotMoved::NotAFolder { path: path.clone() };
        let named = |to| Refused::NotAFolder(path.clone()).named(&to, || "t".into());
        assert_eq!(named(To::Folder(Folder::Elsewhere)), Ok(Refusal::NotMoved { name: "t".into(), why: why.clone() }));
        assert_eq!(named(To::Own), Ok(Refusal::NotRenamed { name: "t".into(), why }));
    }
}

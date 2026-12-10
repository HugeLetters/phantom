//! Move to Folder… and Rename… of files (#358), in the details pane's Files list. Both place files
//! inside their torrent's own folder (`PlaceFiles`), one undo step each.
//!
//! Rename… (one file) turns the file's name in its row into a field, its folder before it, the
//! part before the extension selected, as the header's does for a torrent (`renaming`): Return or
//! a click away renames it in its folder, Escape doesn't. The file of a torrent of one file is the
//! torrent, so its Rename… is the torrent's (Q5). Move to Folder… (files of a torrent of several)
//! opens Phantom's own list of the torrent's folders (Q7): its own folder first, then those in it,
//! by their paths; New Folder… names one inside the chosen folder, made as the files go there.
//! Files can't leave the torrent's folder this way.
//!
//! What the app knows can't be done before anything is sent stays where it was asked: a name a
//! file can't have, a file's own path in another case, or a path another of its files has or is
//! on the way to (a swap or a chain, Q8), by `lifecycle::layout`'s rule, keeps the field or the
//! list open, and a tooltip says why until the next keystroke. Something of the person's at a new
//! path asks in Move's clash dialog, with no Rename… (Q2, Q6: `moving`); what the service refuses
//! is told in the status bar, as any command's failure.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use client::display;
use proto::{File, FileName, FilePath, NameProblem, NotPlaced, TorrentId, TorrentRefusal};
use rune::TextEdit;

use super::Phantom;
use crate::overlay::Overlay;

/// Move to Folder…'s list and a file's Rename… field, while either is open.
#[derive(Default)]
pub struct Placing {
    pub rename: Option<FileRename>,
    pub folders: Option<Folders>,
}

/// Why a name or a place isn't taken, known before anything is sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    Name(NameProblem),
    /// As the service would refuse it.
    Placed(TorrentRefusal),
}

impl Refused {
    pub fn words(&self) -> String {
        match self {
            Refused::Name(problem) => display::name_problem(*problem),
            Refused::Placed(why) => display::moving::place_refused(why),
        }
    }
}

/// The field in a file's row, while its name is edited.
pub struct FileRename {
    pub id: TorrentId,
    pub index: usize,
    /// The folder it's in, inside the torrent's own, with its `/` (empty at the top): shown before the field.
    pub folder: String,
    pub field: TextEdit,
    /// Why the text sent with Return isn't taken, with that text: shown until the text changes.
    pub refused: Option<(String, Refused)>,
    /// The torrent has this file alone: the name is the torrent's (Q5).
    pub one_file: bool,
    /// The field had the focus at the last frame: losing it renames.
    had_focus: bool,
}

impl FileRename {
    /// Why the text in the field isn't taken, while it's the text Return was refused for.
    pub fn note(&self) -> Option<String> {
        self.refused.as_ref().filter(|(text, _)| *text == self.field.text).map(|(_, why)| why.words())
    }
}

/// Move to Folder…'s list: the files it moves, the torrent's folders, the one chosen.
pub struct Folders {
    pub id: TorrentId,
    pub files: Vec<usize>,
    /// "Move front.jpg to", "Move 3 files to".
    pub title: String,
    /// The torrent's own folder first, then each folder in it, each after the one it's in.
    pub folders: Vec<Folder>,
    pub chosen: usize,
    /// New Folder…'s field, while it's open.
    pub naming: Option<(TextEdit, Option<(String, NameProblem)>)>,
    /// Why Move isn't taken, as last pressed: under it until another folder is chosen.
    pub refused: Option<Refused>,
}

impl Folders {
    /// A list of one folder, for a test that only needs one open.
    #[cfg(test)]
    pub fn showing() -> Folders {
        let folders = vec![Folder { path: String::new(), name: "Album".into(), depth: 0 }];
        Folders { id: 1, files: vec![0], title: "Move a to".into(), folders, chosen: 0, naming: None, refused: None }
    }

    /// Why the name in New Folder…'s field isn't one, while it's the text Return was refused for.
    pub fn note(&self) -> Option<NameProblem> {
        let (field, refused) = self.naming.as_ref()?;
        refused.as_ref().filter(|(text, _)| *text == field.text).map(|(_, p)| *p)
    }
}

/// A folder of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// Inside the torrent's own folder, its parts between `/`; empty for that folder itself.
    pub path: String,
    /// What the list shows: its last part, the torrent's name for its own.
    pub name: String,
    /// How deep it is: 0 for the torrent's own.
    pub depth: usize,
}

/// A path as the record writes it: its parts between `/`.
fn written(path: &Path) -> String {
    path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| written(path), |n| n.to_string_lossy().into_owned())
}

/// The files of the torrent the pane shows, and it, with the files selected.
fn pane_files(s: &Phantom) -> Option<(TorrentId, &[File], Vec<usize>)> {
    let (torrent, selected) = super::selected_in_pane(&s.table, &s.torrents, &s.pane)?;
    let details = s.pane.details.as_ref()?;
    Some((torrent.id, &details.files, selected.iter().map(|f| f.index).collect()))
}

/// Whether `files` may go to `to`, as the service would judge it before anything moves: a file's
/// own path in another case (the drive may not tell them apart), or two files at one path, or one
/// on another's way, now or once placed (`lifecycle::layout`). Names are compared as a drive that
/// tells no case apart does.
pub fn check(files: &[File], to: &BTreeMap<usize, FilePath>) -> Result<(), Refused> {
    let folded = |p: &Path| -> Vec<String> { p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect() };
    let now: BTreeMap<usize, Vec<String>> = files.iter().map(|f| (f.index, folded(&f.path))).collect();
    let mut after = now.clone();
    let mut placed = BTreeSet::new();
    for f in files {
        let Some(new) = to.get(&f.index) else { continue };
        let target = new.to_path_buf();
        if target == f.path {
            continue;
        }
        if folded(&target) == folded(&f.path) {
            return Err(Refused::Placed(TorrentRefusal::OnlyCase));
        }
        after.insert(f.index, folded(&target));
        placed.insert(f.index);
    }
    match meet(&now, &after, &placed) {
        None => Ok(()),
        Some((i, same)) => {
            let path = to[&i].clone();
            let why = if same { NotPlaced::SamePath { path } } else { NotPlaced::OnTheWay { path } };
            Err(Refused::Placed(TorrentRefusal::NotPlaced { files: Vec::new(), why }))
        }
    }
}

/// `lifecycle::layout::check`'s rule, which the app built for people doesn't link (`lifecycle` is
/// the fake's): the first placed file, in index order, that meets another, now or once placed, and
/// whether at its path (`true`) or on its way (`false`). `the_check_is_lifecycles` keeps the two alike.
fn meet(now: &BTreeMap<usize, Vec<String>>, after: &BTreeMap<usize, Vec<String>>, placed: &BTreeSet<usize>) -> Option<(usize, bool)> {
    for &i in placed {
        let Some(target) = after.get(&i) else { continue };
        for other in now.iter().chain(after).filter(|(j, _)| **j != i).map(|(_, p)| p) {
            if other == target {
                return Some((i, true));
            }
            if other.starts_with(target) || target.starts_with(other) {
                return Some((i, false));
            }
        }
    }
    None
}

/// Rename…: the selected file's name becomes a field in its row, focused, the part before its
/// extension selected.
pub fn open_rename(s: &mut Phantom) {
    let Some((id, files, selected)) = pane_files(s) else { return };
    let ([index], Some(f)) = (selected.as_slice(), files.iter().find(|f| Some(&f.index) == selected.first())) else { return };
    let name = file_name(&f.path);
    let folder = f.path.parent().map(written).filter(|p| !p.is_empty()).map(|p| format!("{p}/")).unwrap_or_default();
    let mut field = TextEdit::new(name.clone());
    field.anchor = 0;
    field.focus = super::renaming::stem(&name);
    field.focused = true;
    let one_file = files.len() == 1;
    s.placing.rename = Some(FileRename { id, index: *index, folder, field, refused: None, one_file, had_focus: false });
}

/// Return in the field, or a click away: the file takes the name typed in its folder, and the
/// field closes; the same name closes it; a name not taken keeps it open, focused, saying why.
pub fn submit_rename(s: &mut Phantom) {
    let Some(r) = s.placing.rename.as_ref() else { return };
    let (id, index, text) = (r.id, r.index, r.field.text.clone());
    let refuse = |s: &mut Phantom, why| {
        if let Some(r) = s.placing.rename.as_mut() {
            r.refused = Some((r.field.text.clone(), why));
            r.field.focused = true;
        }
    };
    let name = match FileName::new(text) {
        Ok(name) => name,
        Err(problem) => return refuse(s, Refused::Name(problem)),
    };
    if r.one_file {
        let same = s.torrents.iter().find(|t| t.id == id).is_some_and(|t| t.display_name() == name.as_str());
        close_rename(s);
        if !same {
            super::rename(s, id, name);
        }
        return;
    }
    let Ok(path) = FilePath::new(format!("{}{name}", r.folder)) else { return close_rename(s) };
    let Some(files) = s.pane.details.as_ref().filter(|d| d.id == id).map(|d| d.files.clone()) else { return close_rename(s) };
    if files.iter().any(|f| f.index == index && f.path == path.to_path_buf()) {
        return close_rename(s);
    }
    let to = BTreeMap::from([(index, path)]);
    match check(&files, &to) {
        Ok(()) => {
            close_rename(s);
            super::moving::place_files(s, id, to);
        }
        Err(why) => refuse(s, why),
    }
}

/// Escape in the field: nothing is renamed.
pub fn close_rename(s: &mut Phantom) {
    s.placing.rename = None;
}

/// Called before every frame: the field that had the focus and hasn't now renames, as Return
/// does; the pane no longer showing its torrent, or the file, closes it.
pub fn follow_focus(s: &mut Phantom) {
    let Some(r) = s.placing.rename.as_ref() else { return };
    let (id, index) = (r.id, r.index);
    let shown = super::shown_torrent(&s.table, &s.torrents, &s.pane).is_some_and(|t| t.id == id)
        && s.pane.details.as_ref().is_some_and(|d| d.id == id && d.files.iter().any(|f| f.index == index));
    if !shown {
        return close_rename(s);
    }
    if r.had_focus && !r.field.focused {
        return submit_rename(s);
    }
    if let Some(r) = s.placing.rename.as_mut() {
        r.had_focus = r.field.focused;
    }
}

/// The torrent's own folder and every folder in it that holds one of `files`, each after the one
/// it's in, by name.
fn folders_of(torrent: &str, files: &[File]) -> Vec<Folder> {
    let mut paths: BTreeSet<Vec<String>> = BTreeSet::new();
    for f in files {
        let parts: Vec<String> = f.path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        for n in 1..parts.len() {
            paths.insert(parts[..n].to_vec());
        }
    }
    let top = Folder { path: String::new(), name: torrent.to_owned(), depth: 0 };
    let inside = paths.into_iter().map(|parts| Folder {
        path: parts.join("/"),
        name: parts.last().cloned().unwrap_or_default(),
        depth: parts.len(),
    });
    std::iter::once(top).chain(inside).collect()
}

/// Move to Folder…: the list of the torrent's folders, for the selected files, its own folder chosen.
pub fn open_folders(s: &mut Phantom) {
    let Some((id, files, selected)) = pane_files(s) else { return };
    let Some(torrent) = s.torrents.iter().find(|t| t.id == id) else { return };
    let names: Vec<String> = files.iter().filter(|f| selected.contains(&f.index)).map(|f| file_name(&f.path)).collect();
    let title = display::moving::place_picker(&names);
    let folders = folders_of(torrent.display_name(), files);
    crate::overlay::opening(s, Overlay::Folders);
    s.placing.folders = Some(Folders { id, files: selected, title, folders, chosen: 0, naming: None, refused: None });
}

/// A click on folder `i`: it's chosen.
pub fn choose(s: &mut Phantom, i: usize) {
    if let Some(f) = s.placing.folders.as_mut().filter(|f| i < f.folders.len()) {
        f.chosen = i;
        f.refused = None;
    }
}

/// The arrows move the choice up or down the list.
pub fn step(s: &mut Phantom, by: isize) {
    if let Some(f) = s.placing.folders.as_mut() {
        f.chosen = f.chosen.saturating_add_signed(by).min(f.folders.len().saturating_sub(1));
        f.refused = None;
    }
}

/// New Folder…: a name field, focused, for a folder inside the chosen one.
pub fn new_folder(s: &mut Phantom) {
    if let Some(f) = s.placing.folders.as_mut() {
        let mut field = TextEdit::new("");
        field.focused = true;
        f.naming = Some((field, None));
    }
}

/// Escape in New Folder…'s field: back to the list.
pub fn close_new_folder(s: &mut Phantom) {
    if let Some(f) = s.placing.folders.as_mut() {
        f.naming = None;
    }
}

/// Return in New Folder…'s field: the folder is in the list, inside the chosen one, and chosen; one
/// there already is chosen. A name a file can't have keeps the field open, saying why. Whether
/// the field closed.
pub fn submit_new_folder(s: &mut Phantom) -> bool {
    let Some(f) = s.placing.folders.as_mut() else { return false };
    let Some((field, refused)) = f.naming.as_mut() else { return true };
    let name = match FileName::new(field.text.clone()) {
        Ok(name) => name,
        Err(problem) => {
            *refused = Some((field.text.clone(), problem));
            field.focused = true;
            return false;
        }
    };
    let parent = f.folders[f.chosen].clone();
    let path = if parent.path.is_empty() { name.to_string() } else { format!("{}/{name}", parent.path) };
    let at = match f.folders.iter().position(|folder| folder.path.to_lowercase() == path.to_lowercase()) {
        Some(at) => at,
        None => {
            // After the chosen folder and those in it, so it's among them.
            let after = f.folders[f.chosen + 1..].iter().take_while(|folder| folder.depth > parent.depth).count();
            let at = f.chosen + 1 + after;
            f.folders.insert(at, Folder { path, name: name.to_string(), depth: parent.depth + 1 });
            at
        }
    };
    f.chosen = at;
    f.naming = None;
    f.refused = None;
    true
}

/// Move: the files go into the chosen folder, each under its name; with New Folder…'s field open,
/// into the folder it names. What can't be done keeps the list open, saying why under Move.
pub fn move_files(s: &mut Phantom) {
    if !submit_new_folder(s) {
        return;
    }
    let Some(f) = s.placing.folders.as_ref() else { return };
    let (id, folder) = (f.id, f.folders[f.chosen].path.clone());
    let Some(files) = s.pane.details.as_ref().filter(|d| d.id == id).map(|d| d.files.clone()) else { return close_folders(s) };
    let to: BTreeMap<usize, FilePath> = files
        .iter()
        .filter(|file| f.files.contains(&file.index))
        .filter_map(|file| {
            let name = file_name(&file.path);
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            Some((file.index, FilePath::new(path).ok()?))
        })
        .collect();
    if let Err(why) = check(&files, &to) {
        if let Some(f) = s.placing.folders.as_mut() {
            f.refused = Some(why);
        }
        return;
    }
    close_folders(s);
    // Those there already don't move.
    let to: BTreeMap<usize, FilePath> =
        to.into_iter().filter(|(i, p)| files.iter().any(|f| f.index == *i && f.path != p.to_path_buf())).collect();
    if !to.is_empty() {
        super::moving::place_files(s, id, to);
    }
}

/// Cancel, Escape or ×: nothing moves.
pub fn close_folders(s: &mut Phantom) {
    s.placing.folders = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> Vec<File> {
        let file = |(index, path): (usize, &&str)| File {
            original: None,
            index,
            path: path.into(),
            size_bytes: 1,
            progress_bytes: Some(0),
            priority: proto::Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
        };
        paths.iter().enumerate().map(file).collect()
    }

    /// The app's own copy of the layout rule answers as `lifecycle`'s, for every placing of three
    /// files among a few paths.
    #[test]
    fn the_check_is_lifecycles() {
        let paths = ["a", "b", "s", "s/a", "s/b", "b/a"];
        let parts = |p: &str| p.split('/').map(String::from).collect::<Vec<_>>();
        let now: BTreeMap<usize, Vec<String>> = ["a", "b", "s/c"].iter().enumerate().map(|(i, p)| (i, parts(p))).collect();
        for x in 0..paths.len() {
            for y in 0..paths.len() {
                for set in 0..4usize {
                    let placed: BTreeSet<usize> = [0, 1].into_iter().filter(|i| set & (1 << i) != 0).collect();
                    let mut after = now.clone();
                    for (i, p) in [(0, paths[x]), (1, paths[y])] {
                        if placed.contains(&i) {
                            after.insert(i, parts(p));
                        }
                    }
                    let theirs = lifecycle::layout::check(&now, &after, &placed).err().map(|p| match p {
                        lifecycle::layout::Problem::SamePath(i) => (i, true),
                        lifecycle::layout::Problem::OnTheWay(i) => (i, false),
                    });
                    assert_eq!(meet(&now, &after, &placed), theirs, "{after:?} {placed:?}");
                }
            }
        }
    }

    /// The torrent's own folder first, then each folder holding a file, each after the one it's in.
    #[test]
    fn the_list_has_every_folder_after_the_one_its_in() {
        let list = folders_of("Show", &files(&["e00.mkv", "S2/e01.mkv", "S1/extras/a.mkv", "S1/e01.mkv"]));
        let shown: Vec<(&str, usize)> = list.iter().map(|f| (f.path.as_str(), f.depth)).collect();
        assert_eq!(shown, [("", 0), ("S1", 1), ("S1/extras", 2), ("S2", 1)]);
        assert_eq!(list[0].name, "Show");
    }

    /// As the service would refuse it: another file's path (a swap too), under a file, its own path
    /// in another case. Elsewhere, and its own path, it goes.
    #[test]
    fn check_refuses_what_the_service_would() {
        let fs = files(&["a.mkv", "b.mkv"]);
        let to = |of: &[(usize, &str)]| of.iter().map(|(i, p)| (*i, FilePath::new(*p).unwrap())).collect::<BTreeMap<_, _>>();
        let same = |p: &str| {
            Err(Refused::Placed(TorrentRefusal::NotPlaced {
                files: Vec::new(),
                why: NotPlaced::SamePath { path: FilePath::new(p).unwrap() },
            }))
        };
        assert_eq!(check(&fs, &to(&[(0, "B.mkv")])), same("B.mkv"));
        assert_eq!(check(&fs, &to(&[(0, "b.mkv"), (1, "a.mkv")])), same("b.mkv"));
        assert!(matches!(
            check(&fs, &to(&[(0, "b.mkv/a.mkv")])),
            Err(Refused::Placed(TorrentRefusal::NotPlaced { why: NotPlaced::OnTheWay { .. }, .. }))
        ));
        assert_eq!(check(&fs, &to(&[(0, "A.mkv")])), Err(Refused::Placed(TorrentRefusal::OnlyCase)));
        assert_eq!(check(&fs, &to(&[(0, "S/a.mkv"), (1, "b.mkv")])), Ok(()));
    }
}

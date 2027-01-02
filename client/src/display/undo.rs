//! Undo of a Remove, a Delete or a Move to Trash: what was done, what came back, and why something couldn't.

use super::*;

/// What a Remove, Delete or Move to Trash that was done tells, as the bar's line: "Deleted",
/// "Removed 3 torrents", "Moved a file to the Trash", "Moved 3 files to the Trash". `torrents`
/// is how many torrents it was of; their names (or the file's) are the list's.
pub fn happened(action: UndoAction, torrents: usize) -> String {
    let done = match action {
        UndoAction::Remove => "Removed",
        UndoAction::Delete => "Deleted",
        UndoAction::TrashFiles { count: 1 } => return concat!("Moved a file to the ", crate::trash!()).into(),
        UndoAction::TrashFiles { count } => return format!("Moved {count} files to the {TRASH}"),
        UndoAction::Rename => "Renamed",
        UndoAction::PlaceFiles { count: 1 } => return "Moved a file".into(),
        UndoAction::PlaceFiles { count } => return format!("Moved {count} files"),
        UndoAction::SetPriority { count: 1 } => return "Changed the priority of a file".into(),
        UndoAction::SetPriority { count } => return format!("Changed the priority of {count} files"),
    };
    match torrents {
        1 => done.into(),
        many => format!("{done} {many} torrents"),
    }
}

/// What a Remove, Delete, Move to Trash or Rename that was done lists: the `names` of the
/// torrents (or the torrent and the files, or "old → new"), then what it did that the line leaves
/// out: a Delete's files are in the Trash, a moved file is Off.
pub fn happened_listing(action: UndoAction, count: usize, names: &[String]) -> Listing {
    let note = match (action, count) {
        (UndoAction::Delete, 1) => concat!("Its files are in the ", crate::trash!()),
        (UndoAction::Delete, _) => concat!("Their files are in the ", crate::trash!()),
        (UndoAction::TrashFiles { count: 1 }, _) => "Its priority is now Off",
        (UndoAction::TrashFiles { .. }, _) => "Their priority is now Off",
        (UndoAction::Remove | UndoAction::Rename | UndoAction::PlaceFiles { .. } | UndoAction::SetPriority { .. }, _) => "",
    };
    Listing::new(&names_listed(names), note)
}

/// Why a notice's Undo is off (#200): each reason has its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoOff {
    /// Another action came after, which an undo takes back first; or a newer Delete of the torrent
    /// took its place.
    Newer,
    /// It was pushed off the stack by [`DEPTH`](proto::UNDO_DEPTH) newer ones.
    PastLimit,
    /// Its undo was refused, for this reason.
    Refused(CantUndo),
    /// A Move or a Replace of its torrent came since (#1032), or its undo was refused as its files'
    /// paths changed: what's in the Trash stays there.
    Changed,
}

/// `torrents` are the ones the app knows by name, for a refusal about one.
pub fn undo_off(why: &UndoOff, torrents: &[proto::Named]) -> Sentence {
    match why {
        UndoOff::Newer => "Undo the newer change first".into(),
        UndoOff::PastLimit => format!("Only the last {} changes can be undone", proto::UNDO_DEPTH).into(),
        UndoOff::Refused(why) => couldnt_undo(cant_undo_why(why, torrents)),
        UndoOff::Changed => "Something changed since".into(),
    }
}

/// An undo of a torrent that's in the list again (added since): nothing is touched.
pub fn already_in_list() -> &'static str {
    "Already in the list"
}

/// An undo of a selection that brought back only some of it: "Couldn't undo 1 of 3".
pub fn partly_undone(not_back: usize, total: usize) -> String {
    format!("Couldn't undo {not_back} of {total}")
}

/// What came back of an undo of several: "3 torrents are back".
pub fn several_undone(count: usize) -> String {
    format!("{count} torrents are back")
}

pub(super) fn undo_action(action: UndoAction) -> &'static str {
    match action {
        UndoAction::Remove => "Remove",
        UndoAction::Delete => "Delete",
        UndoAction::TrashFiles { .. } => concat!("Move to ", crate::trash!()),
        UndoAction::Rename => "Rename",
        UndoAction::PlaceFiles { .. } => "Move of Files",
        UndoAction::SetPriority { .. } => "Priority Change",
    }
}

/// How many of the `count` files of a Move to Trash its undo brought back. Each item of what
/// `stayed` is one file: it moves files one by one, unlike a Delete, whose item may be a whole
/// folder, so a Delete's line says no number.
fn files_back(count: usize, stayed: &[proto::InTrash]) -> usize {
    count.saturating_sub(stayed.len())
}

/// What an undo did, as the CLI prints it: "Album is back in the list", "Album is back, with its
/// files", "3 torrents are back". `stayed` is what of its files didn't come back: "Album is back,
/// but not all its files".
pub fn undone(undo: &Undoable, stayed: &[proto::InTrash]) -> String {
    let name = undo_names(undo);
    match (undo.action, &undo.torrents[..]) {
        (UndoAction::Remove | UndoAction::Delete, [_, _, ..]) => several_undone(undo.torrents.len()),
        (UndoAction::Remove, _) => format!("{name} is back in the list"),
        (UndoAction::Delete, _) if !stayed.is_empty() => format!("{name} is back, but not all its files"),
        (UndoAction::Delete, _) => format!("{name} is back, with its files"),
        (UndoAction::TrashFiles { count }, _) => match (count, files_back(count, stayed)) {
            (1, 0) => format!("A file of {name} couldn't come back from the {TRASH}"),
            (_, 0) => format!("{count} files of {name} couldn't come back from the {TRASH}"),
            (1, _) => format!("A file of {name} is back from the {TRASH}"),
            (_, back) if back == count => format!("{count} files of {name} are back from the {TRASH}"),
            (_, 1) => format!("1 of {count} files of {name} is back from the {TRASH}"),
            (_, back) => format!("{back} of {count} files of {name} are back from the {TRASH}"),
        },
        (UndoAction::Rename, _) => format!("{name} has its old name back"),
        (UndoAction::PlaceFiles { count: 1 }, _) => format!("A file of {name} is back where it was"),
        (UndoAction::PlaceFiles { count }, _) => format!("{count} files of {name} are back where they were"),
        (UndoAction::SetPriority { count: 1 }, _) => format!("The priority of a file of {name} is back"),
        (UndoAction::SetPriority { count }, _) => format!("The priorities of {count} files of {name} are back"),
    }
}

/// An undo that couldn't be done, as the CLI prints it: "Couldn't undo the Delete of Album", and why.
pub(crate) fn cant_undo(undo: &Undoable, why: &CantUndo) -> (String, Sentence) {
    let more = cant_undo_why(why, &undo.torrents).capital();
    (format!("Couldn't undo the {} of {}", undo_action(undo.action), undo_names(undo)), with_magnet(more, why))
}

/// `said`, a refusal in words, with the link to add the torrent again when another torrent has its
/// files (#371): the entry is dropped, and the CLI has no button to copy it.
pub(super) fn with_magnet(said: Sentence, why: &CantUndo) -> Sentence {
    match why {
        CantUndo::AnotherHasFiles { magnet: Some(link), .. } => said![said, ". Its magnet link: ", link],
        _ => said,
    }
}

/// A torrent of an undo of several that didn't come back, as the CLI prints it; one added again
/// since: "Album is already in the list", and nothing more (nothing was touched).
pub fn not_back(not: &proto::NotBack) -> (String, Sentence) {
    match &not.why {
        CantUndo::InList => (format!("{} is already in the list", not.torrent.name), Sentence::default()),
        why => cant_undo(&Undoable { seq: 0, action: not.action, torrents: vec![not.torrent.clone()] }, why),
    }
}

/// A file or folder an undo didn't put back, as the CLI prints it (ADR 0015, rule 9): "/d/Album/a.flac
/// stayed in the Trash: something is already at its path". One emptied from the Trash stays gone.
pub fn stayed(item: &proto::InTrash) -> Sentence {
    let path = &item.path;
    match &item.why {
        proto::Stayed::Emptied => said![path, concat!(" isn't in the ", crate::trash!(), " any more")],
        why => said![path, concat!(" stayed in the ", crate::trash!(), ": "), stayed_why(why)],
    }
}

/// Why an item stayed, where Phantom's own new files, one or several, are in the way and too large for the Recycle Bin. It
/// says nothing of raising the limit: the undo is over, and a larger bin brings nothing back.
const OVER_LIMIT: &str = concat!("what's in the way is larger than the ", crate::trash!(), "'s limit");

/// Why an item stayed in the Trash, as a sentence goes on after a colon.
fn stayed_why(why: &proto::Stayed) -> String {
    match why {
        proto::Stayed::Taken | proto::Stayed::NotAFolder => "something is already at its path".into(),
        proto::Stayed::OverLimit => OVER_LIMIT.into(),
        proto::Stayed::Emptied => "it isn't there any more".into(),
        proto::Stayed::Failed { detail } => format!("it couldn't go back ({})", without_os_code(detail)),
    }
}

/// What an undo's list shows after the torrents that came back: each file or folder that stayed in
/// the Trash, under why, a path a line.
pub fn stayed_lines(stayed: &[proto::InTrash]) -> Vec<Line> {
    let mut lines = Vec::new();
    type Group<'a> = (&'a str, fn(&proto::Stayed) -> bool);
    let over = format!("Stayed in the {TRASH}: {OVER_LIMIT}");
    let groups: [Group; 4] = [
        (concat!("Stayed in the ", crate::trash!(), ": something is already at its path"), |w| {
            matches!(w, proto::Stayed::Taken | proto::Stayed::NotAFolder)
        }),
        (&over, |w| matches!(w, proto::Stayed::OverLimit)),
        (concat!("Not in the ", crate::trash!(), " any more"), |w| matches!(w, proto::Stayed::Emptied)),
        (concat!("Stayed in the ", crate::trash!(), ": it couldn't go back"), |w| matches!(w, proto::Stayed::Failed { .. })),
    ];
    for (lead, of) in groups {
        let paths: Vec<Line> = stayed.iter().filter(|s| of(&s.why)).map(|s| Line::Path(s.path.display().to_string())).collect();
        if !paths.is_empty() {
            lines.push(Line::Muted(format!("{lead}:").into()));
            lines.extend(paths);
        }
    }
    lines
}

/// What an undo did, as the bar's line: "Back in the list", "Back in the list, with its files", "3 torrents
/// are back", "A file is back from the Trash". `stayed` is what of its files didn't come back:
/// "2 of 3 files are back from the Trash". The torrents' names are the list's ([`undone_listing`]).
/// The CLI prints [`undone`].
pub fn undone_line(undo: &Undoable, stayed: &[proto::InTrash]) -> String {
    match (undo.action, &undo.torrents[..]) {
        (UndoAction::Remove | UndoAction::Delete, [_, _, ..]) => several_undone(undo.torrents.len()),
        (UndoAction::Remove, _) => "Back in the list".into(),
        (UndoAction::Delete, _) if !stayed.is_empty() => "Back in the list, but not all its files".into(),
        (UndoAction::Delete, _) => "Back in the list, with its files".into(),
        (UndoAction::TrashFiles { count }, _) => match (count, files_back(count, stayed)) {
            (1, 0) => concat!("A file couldn't come back from the ", crate::trash!()).into(),
            (_, 0) => format!("{count} files couldn't come back from the {TRASH}"),
            (1, _) => concat!("A file is back from the ", crate::trash!()).into(),
            (_, back) if back == count => format!("{count} files are back from the {TRASH}"),
            (_, 1) => format!("1 of {count} files is back from the {TRASH}"),
            (_, back) => format!("{back} of {count} files are back from the {TRASH}"),
        },
        (UndoAction::Rename, _) => "Renamed back".into(),
        (UndoAction::PlaceFiles { count: 1 }, _) => "A file is back where it was".into(),
        (UndoAction::PlaceFiles { count }, _) => format!("{count} files are back where they were"),
        (UndoAction::SetPriority { count: 1 }, _) => "A file's priority is back".into(),
        (UndoAction::SetPriority { count }, _) => format!("The priorities of {count} files are back"),
    }
}

/// What an undo's list shows: the names of the torrents it brought back. `did` is what the action's
/// own notice listed, if this app told it: the files a Move to Trash moved are named, and a Rename's
/// names go back as "renamed → original".
pub fn undone_listing(undo: &Undoable, did: Option<&[String]>) -> Listing {
    let torrents = || undo.torrents.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let names = match (undo.action, did) {
        (UndoAction::Rename, Some([was, now])) => vec![changed(now, was)],
        (UndoAction::TrashFiles { .. }, Some(did)) => did.to_vec(),
        _ => torrents(),
    };
    Listing::new(&names_listed(&names), "")
}

/// The torrents of an undo entry: its one torrent's name, or "3 torrents".
pub(super) fn undo_names(undo: &Undoable) -> String {
    match &undo.torrents[..] {
        [one] => one.name.clone(),
        many => format!("{} torrents", many.len()),
    }
}

/// An undo that couldn't be done, as a notice: "Couldn't undo the Delete" for the bar's line; the
/// list has the torrents' names, then why.
pub fn cant_undo_line(undo: &Undoable, why: &CantUndo) -> (String, Listing) {
    let names: Vec<String> = undo.torrents.iter().map(|t| t.name.clone()).collect();
    let reason = match why {
        // The other torrent's name is a line of its own, so the two names read apart (#371).
        CantUndo::AnotherHasFiles { other, path, .. } => {
            vec![Line::Muted(files_would_clash().into()), Line::Name((&other.name).into()), Line::Path(path.display().to_string())]
        }
        why => cant_undo_reason(why, &undo.torrents).lines(),
    };
    (format!("Couldn't undo the {}", undo_action(undo.action)), Listing::new(&names_listed(&names), "").then(reason))
}

/// What leads into the name of the torrent whose files clash with those of one an Undo would bring
/// back, and the path where they do.
pub(super) fn files_would_clash() -> &'static str {
    "Its files would clash with another torrent's:"
}

/// A torrent of an undo of several that didn't come back, as [`cant_undo_line`] words it; one added
/// again since: "Already in the list", its name in the list (nothing was touched).
pub fn not_back_line(not: &proto::NotBack) -> (String, Listing) {
    match &not.why {
        CantUndo::InList => (already_in_list().into(), Listing::new(&not.torrent.name, "")),
        why => cant_undo_line(&Undoable { seq: 0, action: not.action, torrents: vec![not.torrent.clone()] }, why),
    }
}

/// Why an undo couldn't be done, as a list says it: short words, the path of what's in the way on
/// a line of its own.
pub fn cant_undo_reason(why: &CantUndo, torrents: &[proto::Named]) -> Reason {
    match why {
        CantUndo::NotInTrash { path } => Reason::at(concat!("Not in the ", crate::trash!(), " any more"), path),
        CantUndo::PathTaken { path } => Reason::at("Something is already at", path),
        CantUndo::NotAFolder { path } => Reason::at("A link or a file is where a folder should be", path),
        CantUndo::Destination { reason } => unavailable_reason(reason),
        other => cant_undo_why(other, torrents).capital().into(),
    }
}

/// `torrents` are the undo's own: a refusal about one is worded with its name, as the app words it.
pub(super) fn cant_undo_why(why: &CantUndo, torrents: &[proto::Named]) -> Sentence {
    match why {
        // As the app says it ("Already in the list"): added again since, nothing touched.
        CantUndo::InList => already_in_list().to_lowercase().into(),
        CantUndo::AnotherHasFiles { other, path, .. } => {
            said!["its files would clash with another torrent's, ", &other.name, ", at ", path]
        }
        CantUndo::NotInList => "it isn't in the list any more".into(),
        CantUndo::Deleting => "it's being deleted".into(),
        CantUndo::NotInTrash { path } => said![path, concat!(" isn't in the ", crate::trash!(), " any more")],
        CantUndo::PathTaken { path } => said!["something else is at ", path, " now"],
        CantUndo::NotAFolder { path } => said![path, " isn't a folder: a link or a file is there now"],
        CantUndo::Changed => "something changed since".into(),
        CantUndo::NoDestination => "Phantom doesn't know where its files go".into(),
        CantUndo::NotKept => "what Phantom kept of it can't be read".into(),
        CantUndo::AddFailed { detail } => format!("adding it again failed ({detail})").into(),
        CantUndo::PriorityFailed { detail } => format!("setting the priorities of its files again failed ({detail})").into(),
        CantUndo::Destination { reason } => said!["its destination is unavailable. ", unavailable(reason)],
        CantUndo::Failed { detail } => format!("it failed ({detail})").into(),
        CantUndo::Error { error } => format!("it failed: {}", service_error(error).to_lowercase()).into(),
        CantUndo::Refused { refusal: why } => said!["it was refused: ", refused_of_undo(why, torrents)],
    }
}

/// A refusal of an undo's part, as the CLI words it, its torrent by name when the undo knows it.
pub(super) fn refused_of_undo(why: &Refusal, torrents: &[proto::Named]) -> Sentence {
    match why {
        Refusal::Torrent { id, why } => match torrents.iter().find(|t| t.id == *id) {
            Some(named) => torrent(&named.name, why),
            None => refusal(&Refusal::Torrent { id: *id, why: why.clone() }),
        },
        other => refusal(other),
    }
}

/// Edit ▸ Undo naming the torrent action it takes back, never its torrents (a title is one line
/// in the menu, and the native bar can't show a tooltip): "Undo Remove", "Undo Delete", "Undo Move
/// to Trash", "Undo Priority Change". The notice of the action names them.
pub fn undo_entry(undo: &Undoable) -> String {
    format!("Undo {}", undo_action(undo.action))
}

/// Edit ▸ Undo naming the change it takes back: "Undo Port Change".
pub fn undo_change(short: &str) -> String {
    let title: Vec<String> = short
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
        })
        .collect();
    format!("Undo {} Change", title.join(" "))
}

/// What a refused undo says in the list: "Couldn't be undone: the service is stopping" (#200's words).
pub(crate) fn couldnt_undo(why: Sentence) -> Sentence {
    said!["Couldn't be undone: ", why]
}

/// What the bar says of an undo that failed, whatever the reason and whatever it was of (torrents
/// or a setting): one failure, one wording. The list has what it was of, and why.
pub fn undo_failed() -> &'static str {
    "Couldn't undo the change"
}

/// Edit ▸ Undo naming a change by `what` ([`theme_change`], [`of_theme`]): "Undo Apply Evening".
pub fn undo_named(what: &str) -> String {
    format!("Undo {what}")
}

//! Undo of a Remove, a Delete or a Move to Trash: what was done, what came back, and why something couldn't.

use super::*;

/// What a Remove, Delete or Move to Trash that was done tells, as the bar's line: "Deleted",
/// "Removed 3 torrents", "Moved a file to the Trash", "Moved 3 files to the Trash". `torrents`
/// is how many torrents it was of; their names (or the file's) are the list's.
pub fn happened(action: UndoAction, torrents: usize) -> String {
    let done = match action {
        UndoAction::Remove => "Removed",
        UndoAction::Delete => "Deleted",
        UndoAction::TrashFiles { count: 1 } => return "Moved a file to the Trash".into(),
        UndoAction::TrashFiles { count } => return format!("Moved {count} files to the Trash"),
        UndoAction::Rename => "Renamed",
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
        (UndoAction::Delete, 1) => "Its files are in the Trash.",
        (UndoAction::Delete, _) => "Their files are in the Trash.",
        (UndoAction::TrashFiles { .. }, _) => "Set to Off",
        (UndoAction::Remove | UndoAction::Rename, _) => "",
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
    Refused(CantUndo, Vec<AbsolutePath>),
    /// A Move to Trash whose torrent moved to another folder since (#24): its files stay in the
    /// Trash.
    Moved,
}

/// `torrents` are the ones the app knows by name, for a refusal about one.
pub fn undo_off(why: &UndoOff, torrents: &[proto::Named]) -> String {
    match why {
        UndoOff::Newer => "A newer Remove, Delete, Move to Trash or Rename comes first: undo that one before this".into(),
        UndoOff::PastLimit => {
            format!("Only the last {} Removes, Deletes, Moves to Trash and Renames can be undone", proto::UNDO_DEPTH)
        }
        UndoOff::Refused(why, stranded) => couldnt_undo(&cant_undo_whole(why, stranded, torrents)),
        UndoOff::Moved => "Moved to another folder since".into(),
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
        UndoAction::TrashFiles { .. } => "Move to Trash",
        UndoAction::Rename => "Rename",
    }
}

/// What an undo did, as the CLI prints it: "Album is back in the list", "Album is back, with its
/// files", "3 torrents are back".
pub fn undone(undo: &Undoable) -> String {
    let name = undo_names(undo);
    match (undo.action, &undo.torrents[..]) {
        (UndoAction::Remove | UndoAction::Delete, [_, _, ..]) => several_undone(undo.torrents.len()),
        (UndoAction::Remove, _) => format!("{name} is back in the list"),
        (UndoAction::Delete, _) => format!("{name} is back, with its files"),
        (UndoAction::TrashFiles { count: 1 }, _) => format!("A file of {name} is back from the Trash"),
        (UndoAction::TrashFiles { count }, _) => format!("{count} files of {name} are back from the Trash"),
        (UndoAction::Rename, _) => format!("{name} has its old name back"),
    }
}

/// An undo that couldn't be done, as the CLI prints it: "Couldn't undo Delete of Album", and why,
/// with what stayed out of the Trash, if anything did.
pub(crate) fn cant_undo(undo: &Undoable, why: &CantUndo, stranded: &[AbsolutePath]) -> (String, String) {
    let more = sentence(&cant_undo_whole(why, stranded, &undo.torrents));
    (format!("Couldn't undo {} of {}", undo_action(undo.action), undo_names(undo)), with_magnet(more, why))
}

/// `said`, a refusal in words, with the link to add the torrent again when another torrent has its
/// files (#371): the entry is dropped, and the CLI has no button to copy it.
pub(super) fn with_magnet(said: String, why: &CantUndo) -> String {
    match why {
        CantUndo::AnotherHasFiles { magnet: Some(link), .. } => format!("{said}. Its magnet link: {link}"),
        _ => said,
    }
}

/// A torrent of an undo of several that didn't come back, as the CLI prints it; one added again
/// since: "Album is already in the list", and nothing more (nothing was touched).
pub fn not_back(not: &proto::NotBack) -> (String, String) {
    match &not.why {
        CantUndo::InList => (format!("{} is already in the list", not.torrent.name), String::new()),
        why => cant_undo(&Undoable { seq: 0, action: not.action, torrents: vec![not.torrent.clone()] }, why, &not.stranded),
    }
}

/// What an undo did, as the bar's line: "Back in the list", "Back, with its files", "3 torrents
/// are back", "A file is back from the Trash". The torrents' names are the list's ([`undone_more`]).
/// The CLI prints [`undone`].
pub fn undone_line(undo: &Undoable) -> String {
    match (undo.action, &undo.torrents[..]) {
        (UndoAction::Remove | UndoAction::Delete, [_, _, ..]) => several_undone(undo.torrents.len()),
        (UndoAction::Remove, _) => "Back in the list".into(),
        (UndoAction::Delete, _) => "Back, with its files".into(),
        (UndoAction::TrashFiles { count: 1 }, _) => "A file is back from the Trash".into(),
        (UndoAction::TrashFiles { count }, _) => format!("{count} files are back from the Trash"),
        (UndoAction::Rename, _) => "Renamed back".into(),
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
/// list has the torrents' names, then why, and what stayed out of the Trash, if anything did.
pub fn cant_undo_line(undo: &Undoable, why: &CantUndo, stranded: &[AbsolutePath]) -> (String, Listing) {
    let names: Vec<String> = undo.torrents.iter().map(|t| t.name.clone()).collect();
    let reason = match why {
        // The other torrent's name is a line of its own, so the two names read apart (#371).
        CantUndo::AnotherHasFiles { other, path, .. } => {
            vec![Line::Muted(files_would_clash().into()), Line::Name(other.name.clone()), Line::Path(path.display().to_string())]
        }
        why => cant_undo_reason(why, &undo.torrents).lines(),
    };
    let listing = Listing::new(&names_listed(&names), "").then(reason);
    // A crash cut it short with its drive away (#400): all it was putting back, a path a line.
    let maybe = match why {
        CantUndo::DestinationMaybeBack { reason, items } => std::iter::once(Line::Muted(maybe_back(reason, false)))
            .chain(items.iter().map(|p| Line::Path(p.display().to_string())))
            .collect(),
        _ => Vec::new(),
    };
    let listing = listing.then(maybe);
    let stranded = (!stranded.is_empty()).then(|| {
        std::iter::once(Line::Muted("Still in place:".into())).chain(stranded.iter().map(|p| Line::Path(p.display().to_string()))).collect()
    });
    (format!("Couldn't undo the {}", undo_action(undo.action)), listing.then(stranded.unwrap_or_default()))
}

/// What leads into the items an undo a crash cut short may have put back on a destination now out
/// of reach (#400): "Some of these may already be back on MyDisk:". A folder is named by its path in
/// a sentence (`path`, the CLI's), else by its name, as a list holds no path inside a sentence: its
/// path is the line above.
pub(super) fn maybe_back(reason: &proto::Unavailable, path: bool) -> String {
    use proto::Unavailable as U;
    let place = match reason {
        U::DriveNotConnected { name } => name.clone(),
        U::FolderMissing { path: at } | U::NoPermission { path: at } | U::NotAFolder { path: at } | U::CantOpen { path: at } => {
            match (path, at.file_name()) {
                (false, Some(name)) => name.to_string_lossy().into_owned(),
                _ => at.display().to_string(),
            }
        }
    };
    format!("Some of these may already be back on {place}:")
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
        why => cant_undo_line(&Undoable { seq: 0, action: not.action, torrents: vec![not.torrent.clone()] }, why, &not.stranded),
    }
}

/// Why an undo couldn't be done, as a list says it: short words, the path of what's in the way on
/// a line of its own.
pub fn cant_undo_reason(why: &CantUndo, torrents: &[proto::Named]) -> Reason {
    match why {
        CantUndo::NotInTrash { path } => Reason::at("Not in the Trash any more", path),
        CantUndo::PathTaken { path } => Reason::at("Something is already at", path),
        CantUndo::NotAFolder { path } => Reason::at("A link or a file is where a folder should be", path),
        CantUndo::PutBackFailed { path, detail } => {
            Reason::at(format!("Couldn't go back ({}), so everything stays in the Trash", without_os_code(detail)), path)
        }
        CantUndo::Destination { reason } | CantUndo::DestinationMaybeBack { reason, .. } => unavailable_reason(reason),
        other => Reason::new(sentence(&cant_undo_why(other, torrents))),
    }
}

pub(super) fn cant_undo_whole(why: &CantUndo, stranded: &[AbsolutePath], torrents: &[proto::Named]) -> String {
    match stranded {
        [] => cant_undo_why(why, torrents),
        paths => {
            let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
            format!("{}. {} couldn't go back to the Trash: it's where it was", cant_undo_why(why, torrents), paths.join(", "))
        }
    }
}

/// `torrents` are the undo's own: a refusal about one is worded with its name, as the app words it.
pub(super) fn cant_undo_why(why: &CantUndo, torrents: &[proto::Named]) -> String {
    match why {
        // As the app says it ("Already in the list"): added again since, nothing touched.
        CantUndo::InList => already_in_list().to_lowercase(),
        CantUndo::AnotherHasFiles { other, path, .. } => {
            format!("its files would clash with another torrent's, {}, at {}", other.name, path.display())
        }
        CantUndo::NotInList => "it isn't in the list any more".into(),
        CantUndo::Deleting => "it's being deleted".into(),
        CantUndo::NotInTrash { path } => format!("{} isn't in the Trash any more", path.display()),
        CantUndo::PathTaken { path } => format!("something else is at {} now", path.display()),
        CantUndo::NotAFolder { path } => format!("{} isn't a folder: a link or a file is there now", path.display()),
        CantUndo::Moved => "it moved to another folder since".into(),
        CantUndo::Busy => "it's being moved to another folder now".into(),
        CantUndo::NoDestination => "Phantom doesn't know where its files go".into(),
        CantUndo::NotKept => "what Phantom kept of it can't be read".into(),
        CantUndo::AddFailed { detail } => format!("adding it again failed ({detail}), so its files went back to the Trash"),
        CantUndo::PriorityFailed { detail } => {
            format!("setting the priorities of its files again failed ({detail}), so they went back to the Trash")
        }
        CantUndo::Destination { reason } => format!("its destination is unavailable. {}", unavailable(reason)),
        CantUndo::DestinationMaybeBack { reason, items } => {
            let items: Vec<String> = items.iter().map(|p| p.display().to_string()).collect();
            format!("its destination is unavailable. {}. {} {}", unavailable(reason), maybe_back(reason, true), items.join(", "))
        }
        CantUndo::Failed { detail } => format!("it failed ({detail})"),
        CantUndo::Error { error } => format!("it failed: {}", service_error(error).to_lowercase()),
        CantUndo::Refused { refusal: why } => format!("it was refused: {}", refused_of_undo(why, torrents)),
        CantUndo::PutBackFailed { path, detail } => {
            format!("{} couldn't go back ({detail}), so everything stays in the Trash", path.display())
        }
    }
}

/// A refusal of an undo's part, as the CLI words it, its torrent by name when the undo knows it.
pub(super) fn refused_of_undo(why: &Refusal, torrents: &[proto::Named]) -> String {
    match why {
        Refusal::Torrent { id, why } => match torrents.iter().find(|t| t.id == *id) {
            Some(named) => torrent(&named.name, why),
            None => refusal(&Refusal::Torrent { id: *id, why: why.clone() }),
        },
        other => refusal(other),
    }
}

/// Edit ▸ Undo naming the torrent action it takes back: "Undo Remove of Album", "Undo Delete of 3
/// torrents", "Undo Move to Trash of Album".
pub fn undo_entry(undo: &Undoable) -> String {
    format!("Undo {} of {}", undo_action(undo.action), undo_names(undo))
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
pub(crate) fn couldnt_undo(why: &str) -> String {
    format!("Couldn't be undone: {why}")
}

/// What the bar says of an undo that failed, whatever the reason and whatever it was of (torrents
/// or a setting): one failure, one wording. The list has what it was of, and why.
pub fn undo_failed() -> &'static str {
    "Couldn't undo the change"
}

/// Edit ▸ Undo naming a change by `what` ([`preset_change`], [`of_preset`]): "Undo Apply Evening".
pub fn undo_named(what: &str) -> String {
    format!("Undo {what}")
}

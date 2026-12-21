//! Move to… and Rename…: the folder picker, the clash dialog, and why a move didn't happen.

use super::*;

/// The row menu's item that moves a torrent's files: "Move to…".
pub fn move_to() -> &'static str {
    "Move to…"
}

/// The row menu's item that takes a Move out of the queue: "Cancel move".
pub fn cancel_move() -> &'static str {
    "Cancel move"
}

/// The title of the folder picker of a Move: "Move Album to".
pub fn move_picker(name: &str) -> String {
    format!("Move {name} to")
}

/// The title of the folder picker of a Move of `n` torrents: "Move 3 torrents to".
pub fn move_picker_several(n: usize) -> String {
    format!("Move {n} torrents to")
}

/// What a Move of a selection tells, as the bar's line, once it ended with some not moved: "Moved
/// 2 of 3". The torrents that didn't, and why, are its list.
pub fn moved_of(moved: usize, selected: usize) -> String {
    format!("Moved {moved} of {selected}")
}

pub(super) fn folder_name(to: &AbsolutePath) -> String {
    to.file_name().map_or_else(|| to.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The row menu's Move to, which opens a submenu of folders (#87): no "…", as it asks nothing.
pub fn move_to_submenu() -> &'static str {
    "Move to"
}

/// Beside the default folder in Move to ▸.
pub fn default_folder() -> &'static str {
    "Default"
}

/// Move to ▸'s last item, which asks for a folder.
pub fn other_folder() -> &'static str {
    "Other…"
}

/// The clash dialog's title, the question it asks, with where it is among several: "Album is
/// already in Films · 2 of 3". One alone has no counter. The counter never breaks across lines
/// (no-break spaces), so a long question wraps before it, not inside it.
pub fn clash_title(question: &str, at: usize, of: usize) -> String {
    match of {
        0 | 1 => question.to_owned(),
        _ => format!("{question}\u{a0}·\u{a0}{at}\u{a0}of\u{a0}{of}"),
    }
}

/// What a clash asks, before a Move: "3 files of Album are already in Films".
pub fn clash_question(name: &str, files: &[AbsolutePath], to: &AbsolutePath) -> String {
    let folder = folder_name(to);
    match files {
        [one] => match one.file_name().map(|n| n.to_string_lossy().into_owned()) {
            // A torrent of one file is named after it.
            Some(file) if file == name => format!("{name} is already in {folder}"),
            Some(file) => format!("{file} of {name} is already in {folder}"),
            None => format!("{} of {name} is already in {folder}", one.display()),
        },
        _ => format!("{} files of {name} are already in {folder}", files.len()),
    }
}

/// What a clash asks, before a Rename of torrent `name` to `new` in its folder `to` (rule 7: Rename
/// follows Move): "Album (2024).mkv is already in Downloads" when the new name is the one file
/// there; else as for a Move, in the folder of the new name: "3 files of Album are already in
/// Album (2024)".
pub fn clash_question_rename(name: &str, new: &str, files: &[AbsolutePath], to: &AbsolutePath) -> String {
    match files {
        [one] if one.file_name().is_some_and(|n| n.to_string_lossy() == new) => format!("{new} is already in {}", folder_name(to)),
        _ => clash_question(name, files, &AbsolutePath::new(to.join(new)).unwrap_or_else(|_| to.clone())),
    }
}

/// What a clash with another listed torrent's files says (#270), as its title: "Album can't go
/// into Films".
pub fn clash_question_another(name: &str, to: &AbsolutePath) -> String {
    format!("{name} can't go into {}", folder_name(to))
}

/// Over the other torrent's path, in a clash with its files.
pub fn clash_another_keeps() -> &'static str {
    "Another torrent in the list keeps its files there:"
}

/// The clash dialog's button that shows the other torrent, in a clash with its files.
pub fn clash_show_in_list() -> &'static str {
    "Show in list"
}

/// The three choices of a clash's rows and of its top row, in order: use what's there, put the
/// torrent's over it, put the torrent's file beside it under another name.
pub fn clash_picks() -> [&'static str; 3] {
    ["Use existing", "Replace", "Rename"]
}

/// What each of those does, as its tooltip.
pub fn clash_pick_help() -> [&'static str; 3] {
    [
        "Keep the file there; the torrent's own copy goes to the Trash",
        "The file there goes to the Trash, and the torrent's own takes its place",
        "Keep the file there, and put the torrent's beside it under another name",
    ]
}

/// The clash dialog's top row, which sets every file at once: "All 18 files".
pub fn clash_all_files(n: usize) -> String {
    format!("All {n} files")
}

/// The clash dialog's buttons: Cancel, then the verb of a Move and of a Rename.
pub fn clash_buttons() -> [&'static str; 3] {
    ["Cancel", "Move", "Rename"]
}

/// A name field's label in a clash's row, and the hint under it when the name isn't one.
pub fn clash_name_label() -> &'static str {
    "New name"
}

/// The clash dialog's checkbox when `remaining` more torrents of the selection clash: "Apply to
/// the remaining 2".
pub fn clash_apply_to_remaining(remaining: usize) -> String {
    format!("Apply to the remaining {remaining}")
}

/// The numbered name a clashing file's Rename suggests, beside the one that's there: `a.bin` →
/// `a (2).bin`, before the extension.
pub fn clash_numbered(name: &str, n: usize) -> String {
    let at = match name.rfind('.') {
        Some(0) | None => name.len(),
        Some(dot) => dot,
    };
    format!("{} ({n}){}", &name[..at], &name[at..])
}

/// The Replace dialog's two choices for each of the person's files, in order: keep it, or put the
/// torrent's over it; and what each does, as its tooltip.
pub fn replace_picks() -> [&'static str; 2] {
    ["Keep yours", "Replace"]
}

pub fn replace_pick_help() -> [&'static str; 2] {
    ["Your file stays where it is, and the torrent doesn't download it", "Your file goes to the Trash, and the torrent's takes its place"]
}

/// Why a Move didn't happen, as a sentence's tail: "the new destination's disk is full".
pub fn not_moved(why: &NotMoved) -> String {
    match why {
        NotMoved::Unavailable { reason } => unavailable(reason),
        NotMoved::DiskFull => "The new destination's disk is full".into(),
        NotMoved::CopyGone { path } => format!("{} went from the new destination while it was copied", path.display()),
        NotMoved::NotAFolder { path } => format!("Something at {} is in the way", path.display()),
        NotMoved::Taken { path } => format!("Something was put at {} while it moved", path.display()),
        NotMoved::Cancelled => "Cancelled".into(),
        NotMoved::Interrupted => "Phantom stopped while it moved".into(),
        NotMoved::TooBig { path, largest } => {
            format!("{}: the new destination's drive can't hold files over {}", path.display(), super::app::size_limit(*largest))
        }
        NotMoved::Failed { detail } => detail.clone(),
    }
}

/// [`not_moved`] for a list: no word that repeats the line, a path on a line of its own.
pub(crate) fn not_moved_reason(why: &NotMoved) -> Reason {
    match why {
        NotMoved::Unavailable { reason } => unavailable_reason(reason),
        NotMoved::CopyGone { path } => Reason::at("Gone from the new destination while it was copied", path),
        NotMoved::NotAFolder { path } => Reason::at("Something is in the way at", path),
        NotMoved::TooBig { path, largest } => {
            Reason::at(format!("This drive can't hold files over {}", super::app::size_limit(*largest)), path)
        }
        NotMoved::Taken { path } => Reason::at("Something was put there while it moved", path),
        other => Reason::new(not_moved(other)),
    }
}

/// The row menu's item that turns the torrent's name into a field (#331): it needs the new name.
pub fn rename() -> &'static str {
    "Rename…"
}

/// The file menu's item that places the selected files in a folder of their torrent's (#358): it
/// asks which first.
pub fn move_to_folder_files() -> &'static str {
    "Move to Folder…"
}

/// The title of Move to Folder…'s list of folders: "Move front.jpg to", "Move 3 files to".
pub fn place_picker(names: &[String]) -> String {
    match names {
        [one] => format!("Move {one} to"),
        _ => format!("Move {} files to", names.len()),
    }
}

/// Move to Folder…'s button that names a folder to make inside the one chosen.
pub fn new_folder() -> &'static str {
    "New Folder…"
}

/// Move to Folder…'s button that moves the files, and New Folder…'s field's label.
pub fn place_choices() -> [&'static str; 3] {
    ["Cancel", "Move", "Folder name"]
}

/// A placed file's hover in the Files list (Q8): "Original: Season 1/e01.mkv", its path as the
/// torrent names it.
pub fn original_path(path: &str) -> String {
    format!("Original: {path}")
}

/// Why files can't go where they were asked to, known before anything is sent: under the field or
/// the button that asked, as the service would refuse it ("Another of its files is at b.mkv").
pub fn place_refused(why: &TorrentRefusal) -> String {
    super::torrents::torrent_reason(why)
}

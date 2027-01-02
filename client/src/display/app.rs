//! The app's own words: command names, menus, the status bar's notices, Open and Reveal, the details pane, disk space.

use super::*;

/// The band's ☰ button off the Mac, as a screen reader names it: GNOME's word for it.
pub fn main_menu() -> &'static str {
    "Main menu"
}

pub fn dismiss() -> &'static str {
    "Dismiss"
}

/// The file row menu's title over the priorities.
pub fn priority_title() -> &'static str {
    "Priority"
}

/// The item, in the file row menu, that sets files Off and moves them to the Trash.
pub fn move_to_trash() -> &'static str {
    concat!("Move to ", crate::trash!())
}

/// The popover's button that dismisses every notice at once, shown while there are several.
pub fn dismiss_all() -> &'static str {
    "Dismiss all"
}

/// The same in the command palette, where nothing beside it says what goes.
pub fn dismiss_all_notices() -> &'static str {
    "Dismiss all notices"
}

/// The action that shows a file in the file manager, as this platform names it ([`reveal_on`]).
pub const fn reveal() -> &'static str {
    reveal_on(System::HERE)
}

/// The action that shows a file in the file manager: Reveal in Finder on macOS, Show in Explorer on Windows, and
/// elsewhere Show in Files, GNOME's file manager's name.
pub(crate) const fn reveal_on(system: System) -> &'static str {
    match system {
        System::Mac => "Reveal in Finder",
        System::Linux => "Show in Files",
        System::Windows => "Show in Explorer",
    }
}

/// What the [`reveal`] icon button beside `name` is called to assistive technology.
pub fn reveal_file(name: &str) -> String {
    reveal_file_on(name, System::HERE)
}

/// [`reveal_file`] on `system`.
pub(crate) fn reveal_file_on(name: &str, system: System) -> String {
    match system {
        System::Mac => format!("Reveal {name} in Finder"),
        System::Linux => format!("Show {name} in Files"),
        System::Windows => format!("Show {name} in Explorer"),
    }
}

/// The status bar's pill after the newest notice's line: how many notices there are, a count, not
/// a place among them.
pub fn notices_count(total: usize) -> String {
    total.to_string()
}

/// The popover's place among the notices, newest first: "2 of 3" (`at` counts from 0).
pub fn notice_place(at: usize, total: usize) -> String {
    format!("{} of {total}", at + 1)
}

pub fn newer() -> &'static str {
    "Newer notice"
}

pub fn older() -> &'static str {
    "Older notice"
}

/// What a disk is called: the name Finder shows ("Macintosh HD", "MyDisk"), or its mount when the
/// service gave none.
pub(crate) fn disk(volume: &Volume) -> String {
    if volume.name.is_empty() { volume.mount.display().to_string() } else { volume.name.clone() }
}

/// Why torrent `id`'s row is warned, on the hover over its ⚠ (#209): the disk's whole picture,
/// the same for every torrent that still needs space on it: "MyDisk is short on space: 3.0 GiB
/// free; this and 2 other torrents still need 12.0 GiB." A torrent that alone needs more than is
/// free says so of itself, whatever the others need: "…: 5.0 GiB free; this torrent still needs
/// 6.0 GiB."; so does one alone on its disk. A disk that isn't short, or whose free space isn't
/// known, has nothing to say (`None`). Two sizes that would read the same are said more exactly:
/// "1,001 MiB free; this torrent still needs 1,020 MiB."
pub fn short_on_space(volume: &Volume, id: proto::TorrentId) -> Option<String> {
    let free = volume.free_bytes.filter(|_| volume.short())?;
    let (who, needs) = match (volume.too_big(id), volume.needs.len()) {
        (Some(own), _) => ("this torrent still needs".to_owned(), own),
        (None, 0 | 1) => ("this torrent still needs".to_owned(), volume.needs_bytes()),
        (None, 2) => ("this and 1 other torrent still need".to_owned(), volume.needs_bytes()),
        (None, n) => (format!("this and {} other torrents still need", n - 1), volume.needs_bytes()),
    };
    let say = |n: u64| if bytes(free) == bytes(needs) { bytes_finer(n).unwrap_or_else(|| bytes(n)) } else { bytes(n) };
    Some(format!("{} is short on space: {} free; {who} {}.", disk(volume), say(free), say(needs)))
}

/// The button of a setting's failure that opens Settings at it.
pub fn open_settings() -> &'static str {
    "Open settings"
}

/// The button of a failure's notice that does again what failed; also the one after "Another
/// Phantom is still running", which connects anew.
pub fn try_again() -> &'static str {
    "Try again"
}

/// The button of a Delete the drive's missing Trash refused: Remove the torrent, keeping its files.
pub fn remove_keeping_files() -> &'static str {
    "Remove"
}

/// The button of what was larger than the Recycle Bin's limit (Windows): opens the window that sets it.
pub fn bin_properties() -> &'static str {
    concat!(crate::trash!(), " Properties")
}

/// The command that checks a torrent's files on disk: "Check". Also the button of a failed Open.
pub fn check_files() -> &'static str {
    "Check"
}

/// The command that starts a torrent again: "Resume".
pub fn resume() -> &'static str {
    "Resume"
}

/// The command that stops a torrent for now: "Pause".
pub fn pause() -> &'static str {
    "Pause"
}

/// The command that opens a torrent's files, or a file: "Open".
pub fn open() -> &'static str {
    "Open"
}

/// The command that takes a torrent out of the list, keeping its files: "Remove". The menus say
/// how many ([`remove_choice`]).
pub fn remove() -> &'static str {
    "Remove"
}

/// The command that takes a torrent out of the list and its files to the Trash: "Delete". The
/// menus say how many ([`delete_choice`]).
pub fn delete() -> &'static str {
    "Delete"
}

/// The command that adds a .torrent file picked from disk: "Add file…".
pub fn add_file() -> &'static str {
    "Add file…"
}

/// The command that opens the command palette: "Command palette…".
pub fn command_palette() -> &'static str {
    "Command palette…"
}

/// The theme editor's command that keeps the edits: "Done".
pub fn done() -> &'static str {
    "Done"
}

/// The theme editor's command that drops the edits: "Cancel".
pub fn cancel() -> &'static str {
    "Cancel"
}

/// The theme editor's command that sets both halves back to the defaults: "Restore Defaults".
pub fn restore_defaults() -> &'static str {
    "Restore Defaults"
}

/// The theme editor's command that sets the Light half back to its defaults.
pub fn restore_light_defaults() -> &'static str {
    "Restore Defaults ☀"
}

/// The theme editor's command that sets the Dark half back to its defaults.
pub fn restore_dark_defaults() -> &'static str {
    "Restore Defaults ☾"
}

/// The theme editor's command that gives a joined row a value per half: "Split".
pub fn split() -> &'static str {
    "Split"
}

/// The theme editor's command that gives a split row one value for both halves: "Join".
pub fn join() -> &'static str {
    "Join"
}

/// A file at its path that isn't the torrent's, in the details' Files list (#374).
pub fn doesnt_match() -> &'static str {
    "Doesn't match"
}

/// A file's error in the Files list when its drive holds no file as large (#1157): "Too big for this drive (over
/// 4 GiB)".
pub fn too_big(largest: u64) -> String {
    format!("Too big for this drive (over {})", size_limit(largest))
}

/// A drive's largest file, as its limit is said: "4 GiB" for FAT32's 4 GiB less a byte.
pub fn size_limit(largest: u64) -> String {
    match largest.checked_add(1) {
        Some(limit) if limit % (1 << 30) == 0 => format!("{} GiB", limit >> 30),
        _ => super::bytes(largest),
    }
}

/// The row menu's item that stops a check under way: "Cancel check".
pub fn cancel_check() -> &'static str {
    "Cancel check"
}

/// A priority item in the command palette, which has no title over them: "Priority: Normal".
pub fn priority_command(priority: Priority) -> String {
    format!("{}: {}", priority_title(), self::priority(priority))
}

/// The menus' Remove: "Remove" for one torrent, "Remove 3 torrents" for several, then
/// " (keep files)" where it says so (beside Delete, so everywhere but where Delete can't be).
pub fn remove_choice(n: usize, keeps_files: bool) -> String {
    let keep = if keeps_files { " (keep files)" } else { "" };
    format!("Remove{}{keep}", several(n))
}

/// The menus' Delete: "Delete (files to the Trash)", "Delete 3 torrents (files to the Trash)".
pub fn delete_choice(n: usize) -> String {
    format!("Delete{} (files to the {TRASH})", several(n))
}

/// What Add file… does, as its tooltip says.
pub const ADD_FILE: &str = "Add a .torrent file";

/// Add file…'s tooltip, with its shortcut: "Add a .torrent file (⇧⌘A)".
pub fn add_file_help(shortcut: &str) -> String {
    format!("{ADD_FILE} ({shortcut})")
}

/// That Copy magnet link worked, as the bar's line: "Copied the magnet link". The torrent's name
/// is the list's.
pub fn copied_magnet() -> &'static str {
    "Copied the magnet link"
}

/// The button that copies a magnet link, as the list's command words it: it acts at once, so no "…".
pub fn copy_magnet_link() -> &'static str {
    "Copy magnet link"
}

/// The command that copies the selected torrents' magnet links, worded for `n` of them: "Copy magnet
/// link", "Copy magnet links" with several.
pub fn copy_magnet_choice(n: usize) -> &'static str {
    if n > 1 { "Copy magnet links" } else { copy_magnet_link() }
}

/// That Copy magnet link worked for `n` torrents: "Copied 3 magnet links".
pub fn copied_magnets(n: usize) -> String {
    if n == 1 { copied_magnet().to_owned() } else { format!("Copied {n} magnet links") }
}

/// What Copy ▸ copies besides the magnet link (#87): a value of a torrent or of its selected files.
/// Each is worded for the menu's submenu, the palette and the status bar by the functions below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Name,
    /// Where it is on disk: a torrent's folder (or its file), a file's own path.
    Path,
    InfoHash,
    /// The name it was renamed from; only a renamed torrent or file has one.
    OriginalName,
    /// A file's path inside the torrent as published; only a placed file has one.
    OriginalPath,
}

/// The row menu's and the file menu's item that opens Copy's submenu.
pub fn copy_submenu() -> &'static str {
    "Copy"
}

/// What an item of Copy ▸ says: "Name", "Path", "Info hash", "Original name", "Original path".
pub fn copy_item(what: Copied) -> &'static str {
    match what {
        Copied::Name => "Name",
        Copied::Path => "Path",
        Copied::InfoHash => "Info hash",
        Copied::OriginalName => "Original name",
        Copied::OriginalPath => "Original path",
    }
}

/// Copy ▸'s magnet item, worded for `n` torrents: "Magnet link", "Magnet links".
pub fn copy_magnet_item(n: usize) -> &'static str {
    if n > 1 { "Magnet links" } else { "Magnet link" }
}

/// What the palette (and the Edit menu) calls a copy of a torrent's value: "Copy info hash"; of a
/// selected file's, "Copy file path", so that the two kinds read apart when the palette is filtered
/// to "copy".
pub fn copy_command(what: Copied, of_file: bool) -> &'static str {
    match (what, of_file) {
        (Copied::Name, false) => "Copy name",
        (Copied::Path, false) => "Copy path",
        (Copied::InfoHash, false) => "Copy info hash",
        (Copied::OriginalName, false) => "Copy original name",
        (Copied::OriginalPath, false) => "Copy original path",
        (Copied::Name, true) => "Copy file name",
        (Copied::Path, true) => "Copy file path",
        (Copied::InfoHash, true) => "Copy file info hash",
        (Copied::OriginalName, true) => "Copy original file name",
        (Copied::OriginalPath, true) => "Copy original file path",
    }
}

/// That a copy of `n` values worked, as the bar's line: "Copied the info hash", "Copied 3 paths".
pub fn copied(what: Copied, n: usize) -> String {
    let (one, many) = match what {
        Copied::Name => ("the name", "names"),
        Copied::Path => ("the path", "paths"),
        Copied::InfoHash => ("the info hash", "info hashes"),
        Copied::OriginalName => ("the original name", "original names"),
        Copied::OriginalPath => ("the original path", "original paths"),
    };
    if n == 1 { format!("Copied {one}") } else { format!("Copied {n} {many}") }
}

/// What a link or a file named in a failed add's list is: a magnet link with a name says the name;
/// a link without one is the link, on a line of its own, shortened in the middle; a file is its name.
pub fn add_what(what: &str) -> Line {
    if let Ok(crate::Link::Magnet { name: Some(name), .. }) = crate::parse_link(what) {
        return Line::Name(name.into());
    }
    let link = ["magnet:", "http://", "https://"].iter().any(|scheme| what.starts_with(scheme));
    if link { Line::Path(what.to_owned()) } else { Line::Name(what.into()) }
}

/// What the status bar says when opening or revealing a file in Finder failed: "Can't open the
/// file". The path and the reason are the list's ([`show_failed_more`]).
pub fn cant_show(action: Action) -> &'static str {
    cant_show_on(action, System::HERE)
}

/// [`cant_show`] on `system`.
pub(crate) fn cant_show_on(action: Action, system: System) -> &'static str {
    match (action, system) {
        (Action::Reveal, System::Mac) => "Can't reveal the file",
        (Action::Reveal, System::Linux | System::Windows) => "Can't show the file",
        _ => "Can't open the file",
    }
}

/// What the status bar says when a folder Reveal opens in place of what isn't there (a destination)
/// is gone by the time it's asked: "Can't open the folder".
pub fn cant_open_folder() -> &'static str {
    "Can't open the folder"
}

/// The dialog that asks before many are opened at once: "Open 12 torrents?", "Open 300 files?".
pub fn open_many_question(n: usize, torrents: bool) -> String {
    format!("Open {n} {}?", if torrents { "torrents" } else { "files" })
}

/// The hover on the details pane's header while the window is too short for the pane: a click opens it.
pub fn show_details() -> &'static str {
    "Show details"
}

/// Its buttons, Cancel then "Open 12", the default (rightmost).
pub fn open_many_choices(n: usize) -> [String; 2] {
    ["Cancel".to_owned(), format!("Open {n}")]
}

/// The line after the first names the open dialog lists, for the `rest` it doesn't: "+7 more".
pub fn open_many_more(rest: usize) -> String {
    format!("+{rest} more")
}

/// What the status bar says when opening or revealing `n` files failed, merged into one notice:
/// "Can't open 3 files". Each file and its reason are the list's.
pub fn cant_show_many(action: Action, n: usize) -> String {
    cant_show_many_on(action, n, System::HERE)
}

/// [`cant_show_many`] on `system`.
pub(crate) fn cant_show_many_on(action: Action, n: usize, system: System) -> String {
    let verb = match (action, system) {
        (Action::Reveal, System::Mac) => "reveal",
        (Action::Reveal, System::Linux | System::Windows) => "show",
        _ => "open",
    };
    format!("Can't {verb} {n} files")
}

/// What the status bar says when Finder itself can't be started: "Can't open Finder" (Linux:
/// "Can't open Files", Windows: "Can't open Explorer"). The reason is the list's.
pub fn cant_start_finder() -> &'static str {
    match System::HERE {
        System::Mac => "Can't open Finder",
        System::Linux => "Can't open Files",
        System::Windows => "Can't open Explorer",
    }
}

/// The list of a failed Open or Reveal: the path on a line of its own, then why.
pub fn show_failed_listing(path: &std::path::Path, reason: &str) -> Listing {
    Listing { groups: vec![vec![Line::Path(path.display().to_string()), Line::Muted(sentence(reason).into())]] }
}

/// The list of several failed Opens or Reveals in one notice: each path with its reason, a group each.
pub fn show_failed_listings<'a>(failed: impl IntoIterator<Item = (&'a std::path::Path, &'a str)>) -> Listing {
    Listing { groups: failed.into_iter().flat_map(|(path, reason)| show_failed_listing(path, reason).groups).collect() }
}

/// The button of a failed Open or Reveal that opens the file's folder, when that is on disk.
pub fn show_folder() -> &'static str {
    "Show folder"
}

/// Why Open or Reveal found nothing to show; also why a file opened from Finder isn't added.
pub fn not_on_disk() -> &'static str {
    "It isn't on disk"
}

/// Why a file opened from Finder that isn't a .torrent file isn't added.
pub fn only_torrent_files() -> &'static str {
    "Phantom only opens .torrent files"
}

/// Why a link clicked in a browser that isn't a magnet link isn't added.
pub fn only_magnet_links() -> &'static str {
    "Phantom only opens magnet links"
}

/// What the command palette says as it lists a setting's choices: "Corners, 3 choices".
pub fn choices_of(setting: &str, n: usize) -> String {
    format!("{setting}, {n} choice{}", if n == 1 { "" } else { "s" })
}

/// What the command palette says under its list where it holds only the first of the torrents that match:
/// "4 of 312 torrents".
pub fn torrents_listed(shown: usize, of: usize) -> String {
    format!("{shown} of {of} torrents")
}

/// The command that sorts the list by a column.
pub fn sort_by() -> &'static str {
    "Sort by…"
}

/// The command that opens the list header's menu of columns.
pub const fn columns() -> &'static str {
    "Torrent list columns…"
}

/// The command that brings a tab of the details pane into sight: "Show Info".
pub fn show_tab(tab: &str) -> &'static str {
    if tab == pane_tabs()[0] { "Show Files" } else { "Show Info" }
}

/// The command that opens a saved theme's sheet: "Edit Night…".
pub fn edit_theme(name: &str) -> String {
    format!("Edit {name}…")
}

/// The command that saves the current theme under a name.
pub fn save_as() -> &'static str {
    "Save as…"
}

/// The command that opens the App icon's settings.
pub fn edit_app_icon() -> &'static str {
    "Edit App icon…"
}

/// The command that adds an image as an App icon.
pub fn add_image() -> &'static str {
    "Add image…"
}

/// The action that undoes it.
pub fn undo() -> &'static str {
    "Undo"
}

/// View ▸ Zoom In (#1018).
pub fn zoom_in() -> &'static str {
    "Zoom In"
}

/// View ▸ Zoom Out.
pub fn zoom_out() -> &'static str {
    "Zoom Out"
}

/// View ▸ Actual Size: the zoom back at 100%.
pub fn actual_size() -> &'static str {
    "Actual Size"
}

/// The details pane's size beside the name (#33): the Size, and how much is Off when some files are:
/// "1.7 GiB · 4.2 GiB Off". Nothing until the info arrives.
pub fn size_and_off(content: Option<&proto::Content>) -> String {
    match content {
        None => String::new(),
        Some(c) => [Some(bytes(c.size_bytes)), off(c)].into_iter().flatten().collect::<Vec<_>>().join(" · "),
    }
}

/// How much of the torrent is Off, when some files are: "4.2 GiB Off".
pub(crate) fn off(c: &proto::Content) -> Option<String> {
    (c.size_bytes < c.full_size_bytes).then(|| format!("{} Off", bytes(c.full_size_bytes - c.size_bytes)))
}

/// The problem a torrent has, as the details header's second line says it (#33): short, the path
/// being on its left. `missing` is how many of its files are gone, `mismatched` how many aren't its own
/// (#374). The longer wording, where
/// there's one, is its hover: `(line, hover)`. `None` when there's nothing to say.
pub fn pane_reason(status: &Status, missing: usize, mismatched: usize) -> Option<(String, Option<Sentence>)> {
    match status {
        Status::MissingFiles => Some((files_gone(missing), None)),
        Status::FilesDontMatch => Some((files_dont_match(mismatched, missing), None)),
        Status::DestinationUnavailable { reason } => Some((short_unavailable(reason), Some(unavailable(reason)))),
        Status::Error { failure } => Some(short_failure(failure)),
        _ => None,
    }
}

/// The seeding limit it stopped at, on the details' Info tab: "Stopped seeding at ratio 2.0", still
/// while a Rename or a Move of it runs. Not a problem, so the header never says it.
pub fn seeding_limit(status: &Status) -> Option<String> {
    status.reached().map(|reached| stopped_seeding(&reached))
}

/// "2 files are gone from disk", "1 file is gone from disk"; "Files are gone from disk" before the
/// files are known.
pub(super) fn files_gone(n: usize) -> String {
    match n {
        0 => "Files are gone from disk".into(),
        1 => "1 file is gone from disk".into(),
        n => format!("{n} files are gone from disk"),
    }
}

/// "2 files don't match", "1 file doesn't match", and how many are gone beside them: "1 file doesn't match, 2
/// are gone"; "Files don't match" before the files are known.
pub(super) fn files_dont_match(n: usize, gone: usize) -> String {
    let line = match n {
        0 => "Files don't match".into(),
        1 => "1 file doesn't match".into(),
        n => format!("{n} files don't match"),
    };
    match gone {
        0 => line,
        1 => format!("{line}, 1 is gone"),
        n => format!("{line}, {n} are gone"),
    }
}

/// Why a destination can't be reached, without its path, which the pane shows on the line above.
pub(super) fn short_unavailable(reason: &Unavailable) -> String {
    match reason {
        Unavailable::DriveNotConnected { name } => format!("Drive {name} isn't connected"),
        Unavailable::FolderMissing { .. } => "Its folder doesn't exist".into(),
        Unavailable::NoPermission { .. } => "No permission to open its folder".into(),
        Unavailable::NotAFolder { .. } => "Its folder isn't a folder".into(),
        Unavailable::CantOpen { .. } => "Can't open its folder".into(),
        Unavailable::UnsupportedDrive { file_system, .. } => format!("{file_system} drives aren't supported"),
        Unavailable::WaitingForDrive => "Its drive hasn't answered yet".into(),
    }
}

/// An error, short: Phantom's words, what librqbit or the OS said on hover.
pub(super) fn short_failure(failure: &TorrentFailure) -> (String, Option<Sentence>) {
    match failure {
        TorrentFailure::FetchFailed { detail } => ("Couldn't fetch its info".into(), Some(sentence(detail).into())),
        TorrentFailure::AddAgainFailed { detail } => ("Couldn't check it".into(), Some(sentence(detail).into())),
        TorrentFailure::Librqbit { detail } => ("Stopped with an error".into(), Some(sentence(detail).into())),
        TorrentFailure::DiskFull => ("The disk is full".into(), None),
        TorrentFailure::NotTrashed { kept } => {
            let n = kept.len();
            (
                if n == 1 {
                    concat!("1 file didn't go to the ", crate::trash!()).into()
                } else {
                    format!("{n} files didn't go to the {TRASH}")
                },
                None,
            )
        }
    }
}

/// What it's uploaded ÷ its Size, on the details' Info tab (#33): "0.54"; "–" for no size (all Off).
pub fn uploaded_ratio(uploaded: u64, size: u64) -> String {
    if size == 0 { "–".into() } else { format!("{:.2}", uploaded as f64 / size as f64) }
}

/// What each line of the details' Info tab is (#33).
pub struct InfoLabels {
    pub uploaded: &'static str,
    pub ratio: &'static str,
    pub limit: &'static str,
    pub hash: &'static str,
    pub magnet: &'static str,
    pub original: &'static str,
}

pub fn info_labels() -> InfoLabels {
    InfoLabels {
        uploaded: "Uploaded",
        ratio: "Ratio",
        limit: "Seeding limit",
        hash: "Info hash",
        magnet: "Magnet link",
        original: "Original name",
    }
}

/// Copies the magnet link, on the details pane's Info tab: it acts at once, so no "…".
pub fn copy() -> &'static str {
    "Copy"
}

/// Beside a column in the list header's menu that's wanted but doesn't fit the window (#33).
pub fn no_room() -> &'static str {
    "No room"
}

/// What the folder picker for adds asks: "Choose where to download Sintel" for a .torrent file
/// (`name`, its file's name), "Choose where to download the torrent", "Choose where to download 3
/// torrents".
pub fn download_folder_title(count: usize, name: Option<&str>) -> String {
    match (count, name) {
        (1, Some(name)) => format!("Choose where to download {name}"),
        (1, None) => "Choose where to download the torrent".into(),
        (n, _) => format!("Choose where to download {n} torrents"),
    }
}

/// The folder picker for adds couldn't be shown.
pub fn cant_ask_where_to_download(error: impl std::fmt::Display) -> String {
    format!("can't ask where to download: {error}")
}

/// A folder picker couldn't be shown.
pub fn cant_ask_for_folder(error: impl std::fmt::Display) -> String {
    format!("can't ask for a folder: {error}")
}

/// A torrent the app no longer lists, by its id: "torrent 3".
pub fn unnamed_torrent(id: proto::TorrentId) -> String {
    format!("torrent {id}")
}

/// The list's column titles.
pub struct ColumnTitles {
    pub name: &'static str,
    pub progress: &'static str,
    pub status: &'static str,
    pub size: &'static str,
    pub down: &'static str,
    pub up: &'static str,
    pub peers: &'static str,
    pub eta: &'static str,
}

pub fn column_titles() -> ColumnTitles {
    ColumnTitles { name: "Name", progress: "Progress", status: "Status", size: "Size", down: "Down", up: "Up", peers: "Peers", eta: "ETA" }
}

/// The details pane's tabs: "Files", "Info".
pub fn pane_tabs() -> [&'static str; 2] {
    ["Files", "Info"]
}

/// The command palette's place that opens the App icon's sheet.
pub fn app_icon_place() -> &'static str {
    "App icon…"
}

/// The command palette's entry under a setting's choices that opens Settings at it.
pub fn show_in_settings() -> &'static str {
    "Show in Settings"
}

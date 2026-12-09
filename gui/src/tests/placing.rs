//! Move to Folder… and Rename… of files (#358), driven as a person would against the fake: the
//! file menu offers Rename… for one file and Move to Folder… for files of a torrent of several;
//! Rename… turns the file's name in the Files list into a field, Move to Folder… opens Phantom's own
//! list of the torrent's folders, with New Folder…. What the GUI knows can't be done before anything
//! is sent (a name a file can't have, another of its files at the path) keeps the field or the list
//! open, saying why; something of the person's at a new path asks in the clash dialog, without
//! Rename…; the row says Moving while the files move; a placed file's original path is its hover;
//! ⌘Z places them back.

use proto::{File, Priority, TorrentCommand, TorrentId};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::files::selected;
use super::*;

const RENAME: &str = "Rename…";
const MOVE_TO_FOLDER: &str = "Move to Folder…";

/// The album (torrent 1: `01 Intro.flac`, `02 Song.flac`, `Cover/front.jpg`) and torrent 2, one
/// file, `Movie.mkv`.
fn album_and_movie() -> MemoryService {
    let file = |index, path: &str| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: 100 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
    };
    MemoryService::new()
        .with_torrents(vec![torrent(1, "Album"), torrent(2, "Movie.mkv")])
        .with_files(1, vec![file(0, "01 Intro.flac"), file(1, "02 Song.flac"), file(2, "Cover/front.jpg")])
        .with_files(2, vec![file(0, "Movie.mkv")])
}

fn key(rt: &mut Runtime<Phantom>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// What the file menu offers on file row `row`, opened by a right-click on it.
fn file_menu(rt: &mut Runtime<Phantom>, row: usize) -> Vec<String> {
    right_click_file(rt, row);
    let menu = drawn_menu(rt, "file-menu").expect("a file menu").into_iter().flatten().collect();
    key(rt, Key::Escape);
    menu
}

fn right_click_file(rt: &mut Runtime<Phantom>, row: usize) {
    let (x, y) = rt.find(&format!("files/viewport/rows/{row}/path")).unwrap_or_else(|| panic!("no file row {row}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

/// Picks `label` in the file menu of file row `row`.
fn file_pick(rt: &mut Runtime<Phantom>, row: usize, label: &str) {
    right_click_file(rt, row);
    pick_choice(rt, "file-menu", label);
    settle(rt);
}

fn places_sent(probe: &crate::service::Probe) -> Vec<(Vec<TorrentId>, TorrentCommand)> {
    probe.commands().into_iter().filter(|(_, c)| matches!(c, TorrentCommand::PlaceFiles { .. })).collect()
}

/// A `PlaceFiles` of these files to these paths, unanswered.
fn place(to: &[(usize, &str)]) -> TorrentCommand {
    TorrentCommand::PlaceFiles { to: to.iter().map(|(i, p)| (*i, proto::FilePath::new(*p).unwrap())).collect(), clash: None }
}

/// The paths the Files list shows, in its order.
fn paths(rt: &Runtime<Phantom>) -> Vec<String> {
    rt.state.pane.details.as_ref().map(|d| d.files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

/// What file row `row`'s path says on hover.
fn path_hover(rt: &Runtime<Phantom>, row: usize) -> Option<String> {
    let key = format!("files/viewport/rows/{row}/path");
    let (x, y) = rt.find(&key)?;
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&key) && e.help.is_some())
        .find(|e| {
            let [ex, ey, w, h] = e.rect;
            (ex..ex + w).contains(&x) && (ey..ey + h).contains(&y)
        })?
        .help
}

/// The torrent's own file menu has Rename… with one file selected, and Move to Folder… for any
/// selection of a torrent of several files; a torrent of one file has only Rename…, which is the
/// torrent's (Q5).
#[test]
fn rename_is_offered_for_one_file_and_move_to_folder_for_files_of_a_torrent_of_several() {
    let mut rt = selected(album_and_movie(), 2, 1);
    let menu = file_menu(&mut rt, 2);
    assert!(menu.iter().any(|l| l == RENAME) && menu.iter().any(|l| l == MOVE_TO_FOLDER), "one file: {menu:?}");
    let mut rt = selected(album_and_movie(), 0, 2);
    let menu = file_menu(&mut rt, 0);
    assert!(!menu.iter().any(|l| l == RENAME) && menu.iter().any(|l| l == MOVE_TO_FOLDER), "two files: {menu:?}");
    tap(&mut rt, "rows/2");
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0");
    let menu = file_menu(&mut rt, 0);
    assert!(menu.iter().any(|l| l == RENAME) && !menu.iter().any(|l| l == MOVE_TO_FOLDER), "a torrent of one file: {menu:?}");
}

/// Rename… turns the file's name in the list into a field, its folder before it, the part before
/// the extension selected, focused. Return places the file under the new name in its folder: the
/// list shows it there, its original path on hover, and the status bar says it's renamed, with an
/// Undo. ⌘Z places it back, and the hover goes.
#[test]
fn return_renames_a_file_in_its_folder_and_undo_puts_it_back() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, RENAME);
    let r = rt.state.placing.rename.as_ref().expect("the field is open");
    assert_eq!((r.id, r.index, r.field.text.as_str()), (1, 2, "front.jpg"));
    assert_eq!(&r.field.text[r.field.anchor.min(r.field.focus)..r.field.anchor.max(r.field.focus)], "front");
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("file-rename-field")), "focused, in the list");
    assert!(texts(&rt, "files/viewport/rows/2/path").contains(&"Cover/".to_owned()), "its folder before it");
    rt.paste("back");
    key(&mut rt, Key::Enter);
    assert!(rt.state.placing.rename.is_none() && rt.find("file-rename-field").is_none(), "the field closes");
    assert_eq!(places_sent(&probe), [(vec![1], place(&[(2, "Cover/back.jpg")]))]);
    assert_eq!(paths(&rt), ["01 Intro.flac", "02 Song.flac", "Cover/back.jpg"]);
    assert!(path_hover(&rt, 2).is_some_and(|h| h.ends_with("Original: Cover/front.jpg")), "{:?}", path_hover(&rt, 2));
    assert_eq!(notice(&rt), Some("Renamed"));

    shortcut(&mut rt, InApp::Undo);
    settle(&mut rt);
    assert_eq!(paths(&rt), ["01 Intro.flac", "02 Song.flac", "Cover/front.jpg"]);
    assert!(!path_hover(&rt, 2).is_some_and(|h| h.contains("Original")), "where its info puts it: no original");
}

/// Escape cancels: the name stays, nothing is sent.
#[test]
fn escape_cancels_a_files_rename() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = selected(service, 0, 1);
    file_pick(&mut rt, 0, RENAME);
    rt.paste("Prelude");
    key(&mut rt, Key::Escape);
    assert!(rt.state.placing.rename.is_none() && rt.find("file-rename-field").is_none());
    assert!(places_sent(&probe).is_empty());
    assert_eq!(paths(&rt)[0], "01 Intro.flac");
}

/// What's known before anything is sent stays on the field: a name a file can't have, or the path
/// of another of the torrent's files (a swap is refused, Q8), keeps it open, focused, and a tooltip
/// under it says why until the next keystroke. Nothing is sent.
#[test]
fn a_name_another_file_has_or_none_can_have_keeps_the_field_open_saying_why() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = selected(service, 0, 1);
    file_pick(&mut rt, 0, RENAME);
    for (typed, why) in [("02 Song.flac", "Another of its files is at 02 Song.flac"), ("AC/DC.flac", "A name can't contain “/”")] {
        rt.update(|s, _| s.placing.rename.as_mut().expect("open").field = rune::TextEdit::new(typed));
        key(&mut rt, Key::Enter);
        let r = rt.state.placing.rename.as_ref().expect("still open");
        assert!(r.field.focused && r.field.text == typed, "{typed}: open, focused, as typed");
        assert_eq!(texts(&rt, "file-rename-note-content"), [why], "{typed}");
    }
    rt.paste("x");
    settle(&mut rt);
    assert!(texts(&rt, "file-rename-note-content").is_empty(), "gone on the next keystroke");
    assert!(places_sent(&probe).is_empty());
}

/// The file of a torrent of one file is the torrent: its Rename… renames the torrent (Q5).
#[test]
fn renaming_the_file_of_a_torrent_of_one_file_renames_the_torrent() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/2");
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0");
    file_pick(&mut rt, 0, RENAME);
    rt.paste("Film");
    key(&mut rt, Key::Enter);
    let renamed = probe
        .commands()
        .into_iter()
        .any(|(ids, c)| ids == [2] && matches!(&c, TorrentCommand::Rename { name, .. } if name.as_str() == "Film.mkv"));
    assert!(renamed, "{:?}", probe.commands());
    assert_eq!(find_torrent(&rt, 2).display_name(), "Film.mkv");
}

/// Move to Folder… lists the torrent's own folder and those in it, the first chosen; a click
/// chooses another, and Move places every selected file there under its name.
#[test]
fn move_to_folder_lists_the_torrents_folders_and_moves_the_files_into_one() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = selected(service, 0, 2);
    file_pick(&mut rt, 0, MOVE_TO_FOLDER);
    let folders = rt.state.placing.folders.as_ref().expect("the list is open");
    let names: Vec<&str> = folders.folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!((names, folders.chosen), (vec!["Album", "Cover"], 0));
    assert!(texts(&rt, "folders").iter().any(|t| t == "Move 2 files to"), "its title: {:?}", texts(&rt, "folders"));
    tap(&mut rt, "folders-row-1");
    tap(&mut rt, "folders-move");
    assert!(rt.state.placing.folders.is_none(), "closed");
    assert_eq!(places_sent(&probe), [(vec![1], place(&[(0, "Cover/01 Intro.flac"), (1, "Cover/02 Song.flac")]))]);
    assert_eq!(paths(&rt), ["Cover/01 Intro.flac", "Cover/02 Song.flac", "Cover/front.jpg"]);
    assert_eq!(notice(&rt), Some("Moved 2 files"));
}

/// New Folder… opens a name field in the list, inside the folder chosen; Return adds it there,
/// chosen, and Move places the files in it. Escape in the field goes back to the list.
#[test]
fn new_folder_adds_one_inside_the_chosen_and_the_files_go_there() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, MOVE_TO_FOLDER);
    tap(&mut rt, "folders-row-1");
    tap(&mut rt, "folders-new");
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("folders-new-field")), "the name field, focused");
    key(&mut rt, Key::Escape);
    assert!(rt.find("folders-new-field").is_none() && rt.state.placing.folders.is_some(), "back to the list");
    tap(&mut rt, "folders-new");
    rt.paste("Scans");
    key(&mut rt, Key::Enter);
    let folders = rt.state.placing.folders.as_ref().expect("still open");
    assert_eq!(folders.folders[folders.chosen].path, "Cover/Scans", "added inside Cover, chosen");
    tap(&mut rt, "folders-move");
    assert_eq!(places_sent(&probe), [(vec![1], place(&[(2, "Cover/Scans/front.jpg")]))]);
    assert_eq!(paths(&rt)[2], "Cover/Scans/front.jpg");
}

/// Something of the person's at a new path asks in the clash dialog, as a Rename's does, but with
/// no Rename… (Q6): Use existing, Replace or Cancel. Replace sends the Place again, answered, and
/// the file goes.
#[test]
fn something_at_a_new_path_asks_in_the_clash_dialog_without_rename() {
    let service = album_and_movie().taken_on_disk("/Users/me/Downloads/Album/Cover/back.jpg");
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, RENAME);
    rt.paste("back");
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(rt.find("clash-replace").is_some() && rt.find("clash-use-existing").is_some(), "the clash dialog");
    assert!(rt.find("clash-rename").is_none(), "no Rename… (Q6)");
    assert!(texts(&rt, "clash").iter().any(|t| t.contains("back.jpg") && t.contains("Cover")), "{:?}", texts(&rt, "clash"));
    assert_eq!(paths(&rt)[2], "Cover/front.jpg", "nothing moved yet");
    tap(&mut rt, "clash-replace");
    settle(&mut rt);
    let sent = places_sent(&probe);
    assert!(
        matches!(sent.last(), Some((_, TorrentCommand::PlaceFiles { clash: Some(a), .. })) if a.choice == proto::Clash::Replace),
        "{sent:?}"
    );
    assert_eq!(paths(&rt)[2], "Cover/back.jpg");
}

/// While its files move the torrent's row says Moving, as during its own Rename (Q8); then it's
/// back as it was.
#[test]
fn the_row_says_moving_while_the_files_move() {
    let mut rt = selected(album_and_movie().moves_take(2.0), 0, 1);
    file_pick(&mut rt, 0, RENAME);
    rt.paste("Prelude");
    key(&mut rt, Key::Enter);
    wait(&mut rt, 0.5);
    assert!(texts(&rt, "rows/1/status").iter().any(|t| t.starts_with("Moving")), "{:?}", texts(&rt, "rows/1/status"));
    wait(&mut rt, 2.5);
    assert!(!texts(&rt, "rows/1/status").iter().any(|t| t.starts_with("Moving")), "{:?}", texts(&rt, "rows/1/status"));
    assert_eq!(paths(&rt)[0], "Prelude.flac");
}

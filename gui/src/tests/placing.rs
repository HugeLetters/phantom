//! Move to Folder… and Rename… of files (#358), driven as a person would against the fake: the
//! file menu offers Rename… for one file and Move to Folder… for files of a torrent of several;
//! Rename… turns the file's name in the Files list into a field, Move to Folder… opens Phantom's own
//! list of the torrent's folders, with New Folder…. What the GUI knows can't be done before anything
//! is sent (a name a file can't have, another of its files at the path) keeps the field or the list
//! open, saying why; something of the person's at a new path asks in the clash dialog, whose
//! Rename… gives each clashing file a new name (#1019); the row says Moving while the files move; a placed file's original path is its hover;
//! ⌘Z places them back.

use proto::{File, Priority, TorrentCommand, TorrentId};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::files::selected;
use super::moving::{buttons, press};
use super::*;

const RENAME: &str = "Rename…";
const MOVE_TO_FOLDER: &str = "Move to Folder…";
const PHANTOMS: &str = "“.phantom” and names starting with “.phantom-” are Phantom's own";

/// The album (torrent 1: `01 Intro.flac`, `02 Song.flac`, `Cover/front.jpg`) and torrent 2, one
/// file, `Movie.mkv`.
pub(super) fn album_and_movie() -> MemoryService {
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
        too_big: None,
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
pub(super) fn file_pick(rt: &mut Runtime<Phantom>, row: usize, label: &str) {
    right_click_file(rt, row);
    pick_choice(rt, "file-menu", label);
    settle(rt);
}

pub(super) fn places_sent(probe: &crate::service::Probe) -> Vec<(Vec<TorrentId>, TorrentCommand)> {
    probe.commands().into_iter().filter(|(_, c)| matches!(c, TorrentCommand::PlaceFiles { .. })).collect()
}

/// A `PlaceFiles` of these files to these paths, unanswered.
pub(super) fn place(to: &[(usize, &str)]) -> TorrentCommand {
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
    for (typed, why) in
        [("02 Song.flac", "Another of its files is at 02 Song.flac"), ("AC/DC.flac", "A name can't contain “/”"), (".phantom", PHANTOMS)]
    {
        rt.update(|s, _| s.placing.rename.as_mut().expect("open").field = rune::TextEdit::new(typed));
        key(&mut rt, Key::Enter);
        let r = rt.state.placing.rename.as_ref().expect("still open");
        assert!(r.field.focused && r.field.text == typed, "{typed}: open, focused, as typed");
        assert_eq!(texts(&rt, "file-rename-note-content"), [why], "{typed}");
        assert!(rt.find("file-rename-note-icon").is_some(), "{typed}: the error icon before the text");
    }
    rt.paste("x");
    settle(&mut rt);
    assert!(texts(&rt, "file-rename-note-content").is_empty(), "gone on the next keystroke");
    assert!(places_sent(&probe).is_empty());
}

/// The Place dialog: Cancel and Move together at the right, New Folder… apart at the far left (it
/// doesn't answer the dialog), at the minimum size too.
#[test]
fn the_place_buttons_are_cancel_and_move_together_new_folder_apart() {
    let mut rt = selected(album_and_movie(), 2, 1);
    file_pick(&mut rt, 2, MOVE_TO_FOLDER);
    for size in [None, Some((640.0, 320.0))] {
        if let Some(size) = size {
            rt.set_viewport(size, 2.0);
            settle(&mut rt);
        }
        let at = |key| super::generated::rect_of(&rt, key).unwrap_or_else(|| panic!("{key}"));
        let dialog = at("folders-dialog");
        let [new, cancel, go] = ["folders-new", "folders-cancel", "folders-move"].map(at);
        assert!(
            cancel[0] + cancel[2] <= go[0] && go[0] - (cancel[0] + cancel[2]) <= 20.0,
            "{size:?}: Cancel and Move together: {cancel:?} {go:?}"
        );
        assert!(dialog[0] + dialog[2] - (go[0] + go[2]) <= 20.0, "{size:?}: Move at the right: {go:?} in {dialog:?}");
        assert!(new[0] - dialog[0] <= 40.0, "{size:?}: New Folder… at the left: {new:?} in {dialog:?}");
        assert!(new[0] + new[2] + 20.0 <= cancel[0], "{size:?}: apart from Cancel: {new:?} {cancel:?}");
    }
}

/// Phantom's own folder isn't a name a person gives: New Folder… refuses it in its field too, saying
/// why, as Rename… does, rather than closing and moving nothing.
#[test]
fn new_folder_refuses_phantoms_own_name_saying_why() {
    let service = album_and_movie();
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, MOVE_TO_FOLDER);
    tap(&mut rt, "folders-new");
    rt.paste(".phantom");
    key(&mut rt, Key::Enter);
    let folders = rt.state.placing.folders.as_ref().expect("still open");
    assert!(folders.naming.is_some(), "the field stays open");
    assert_eq!(folders.note(), Some(proto::NameProblem::Phantoms));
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

/// Move to Folder… opens in the torrent's own folder, listing those in it; a click goes into one, and
/// Move places every selected file there under its name.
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

/// ↑ and ↓ in Move to Folder… scroll the picked folder into view, as they do in the palette: a list
/// that scrolls (a short window, many folders) never leaves the picked row out of sight.
#[test]
fn the_arrows_scroll_the_chosen_folder_into_view() {
    let file = |index, path: String| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    let files = (0..12).map(|i| file(i, format!("d{i:02}/song.flac"))).collect();
    let mut rt = selected(MemoryService::new().with_torrents(vec![torrent(1, "Album")]).with_files(1, files), 0, 1);
    rt.set_viewport((640.0, 320.0), 2.0);
    settle(&mut rt);
    // The pane is its header line there: a click opens it.
    tap(&mut rt, "details-header");
    file_pick(&mut rt, 0, MOVE_TO_FOLDER);
    let rect = |rt: &Runtime<Phantom>, key: &str| super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
    let inside = |inner: [f32; 4], outer: [f32; 4]| inner[1] >= outer[1] - 0.5 && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5;
    assert!(!inside(rect(&rt, "folders-row-12"), rect(&rt, "folders-body")), "the last folder starts out of sight");
    for _ in 0..12 {
        key(&mut rt, Key::Down);
    }
    assert_eq!(rt.state.placing.folders.as_ref().and_then(|f| f.cursor), Some(12));
    assert!(inside(rect(&rt, "folders-row-12"), rect(&rt, "folders-body")), "scrolled to the picked folder");
    for _ in 0..12 {
        key(&mut rt, Key::Up);
    }
    assert!(inside(rect(&rt, "folders-row-1"), rect(&rt, "folders-body")), "and back up to the first");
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

/// A folder the person made inside the torrent's folder, which holds none of its files, is in the
/// list as the torrent's own are (#1331), with what's in it; Move places the files in it. New
/// Folder… with its name takes it rather than adding another.
#[test]
fn a_folder_made_by_hand_is_listed_and_the_files_go_there() {
    let service = album_and_movie()
        .folder_on_disk("/Users/me/Downloads/Album/haha")
        .taken_on_disk("/Users/me/Downloads/Album/haha/mine.nfo")
        .folder_on_disk("/Users/me/Downloads/Elsewhere");
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, MOVE_TO_FOLDER);
    let folders = rt.state.placing.folders.as_ref().expect("the list");
    let shown: Vec<(&str, usize)> = folders.folders.iter().map(|f| (f.path.as_str(), f.items)).collect();
    assert_eq!(shown, [("", 3), ("Cover", 1), ("haha", 1)], "haha after Cover, with mine.nfo in it; nothing outside");
    let row = placing_row(&rt, "haha");
    assert!(texts(&rt, &format!("folders-row-{row}")).iter().any(|t| t == "1 item"), "a row as the torrent's own");
    tap(&mut rt, "folders-new");
    rt.paste("haha");
    key(&mut rt, Key::Enter);
    let folders = rt.state.placing.folders.as_ref().expect("still open");
    assert_eq!(folders.folders.len(), 3, "no second haha");
    assert_eq!(folders.folders[folders.chosen].path, "haha");
    tap(&mut rt, "folders-move");
    assert_eq!(places_sent(&probe), [(vec![1], place(&[(2, "haha/front.jpg")]))]);
}

fn placing_row(rt: &Runtime<Phantom>, path: &str) -> usize {
    rt.state.placing.folders.as_ref().and_then(|f| f.folders.iter().position(|x| x.path == path)).expect("listed")
}

/// Something of the person's at a new path asks in the clash dialog, as a Rename's does: Use existing,
/// Replace, Rename… (#1019) or Cancel. Replace sends the Place again, answered, and
/// the file goes.
#[test]
fn something_at_a_new_path_asks_in_the_clash_dialog() {
    let service = album_and_movie().taken_on_disk("/Users/me/Downloads/Album/Cover/back.jpg");
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, RENAME);
    rt.paste("back");
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(rt.find("clash-replace").is_some() && rt.find("clash-use-existing").is_some(), "the clash dialog");
    assert!(rt.find("clash-rename").is_some(), "Rename… is offered (#1019)");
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

// Rename… in a Place's clash dialog (#1019): the paths become one name field per clashing file, each
// filled with a free name (the fake's `FreePlaces`), its stem selected. Return sends them all as a new
// Place, with no clash answered, so nothing is replaced or taken.

/// The album's first two files go into `Cover/`, where the person has files of those names, one
/// of them also under its first free name: asks about both.
fn two_clashes() -> (MemoryService, crate::service::Probe) {
    let service = album_and_movie()
        .taken_on_disk("/Users/me/Downloads/Album/Cover/01 Intro.flac")
        .taken_on_disk("/Users/me/Downloads/Album/Cover/02 Song.flac")
        .taken_on_disk("/Users/me/Downloads/Album/Cover/02 Song (2).flac");
    let probe = service.probe();
    (service, probe)
}

fn to_cover(rt: &mut Runtime<Phantom>) {
    let to = [(0, "Cover/01 Intro.flac"), (1, "Cover/02 Song.flac")].map(|(i, p)| (i, proto::FilePath::new(p).unwrap()));
    rt.update(move |s, _| crate::model::moving::place_files(s, 1, to.into()));
    settle(rt);
}

/// The name fields of the open dialog: their texts.
fn fields(rt: &Runtime<Phantom>) -> Vec<String> {
    rt.state
        .moving
        .dialog()
        .and_then(|c| c.names.as_ref())
        .map(|n| n.fields.iter().map(|f| f.field.text.clone()).collect())
        .unwrap_or_default()
}

/// Types `text` into name field `i`.
fn type_in(rt: &mut Runtime<Phantom>, i: usize, text: &str) {
    rt.update(move |s, _| {
        let f = &mut s.moving.dialog_mut().and_then(|c| c.names.as_mut()).expect("the name fields are open").fields[i];
        f.field = rune::TextEdit::new(text);
        f.field.focused = true;
    });
    settle(rt);
}

/// Two files clash in a Move to Folder…: Rename… turns the paths into two fields, each with a free
/// name (the one taken is passed), the first with its stem selected and the focus. Return sends the
/// Place again with the new paths and no answer; both files go, and no dialog is left.
#[test]
fn rename_in_a_places_clash_asks_a_new_name_for_each_file_and_sends_them_unanswered() {
    let (service, probe) = two_clashes();
    let mut rt = selected(service, 0, 2);
    to_cover(&mut rt);
    assert!(rt.find("clash-rename").is_some(), "Rename… is offered for a Place");
    press(&mut rt, "clash-rename");
    assert_eq!(fields(&rt), ["01 Intro (2).flac", "02 Song (3).flac"], "free names");
    let first = &rt.state.moving.dialog().unwrap().names.as_ref().unwrap().fields[0].field;
    assert_eq!((first.anchor, first.focus, first.focused), (0, "01 Intro (2)".len(), true), "the stem selected, focused");
    assert!(texts(&rt, "clash").iter().any(|t| t == "New names for 2 files in Cover"), "{:?}", texts(&rt, "clash"));
    assert_eq!(buttons(&rt), ["clash-cancel", "clash-move"]);
    // Tab goes to the next field.
    key(&mut rt, Key::Tab);
    let focused: Vec<bool> = rt.state.moving.dialog().unwrap().names.as_ref().unwrap().fields.iter().map(|f| f.field.focused).collect();
    assert_eq!(focused, [false, true], "the second field has the focus");
    assert!(places_sent(&probe).iter().all(|(_, c)| matches!(c, TorrentCommand::PlaceFiles { clash: None, .. })));

    key(&mut rt, Key::Enter);
    let sent = places_sent(&probe);
    assert_eq!(
        sent.last().map(|(_, c)| c.clone()),
        Some(place(&[(0, "Cover/01 Intro (2).flac"), (1, "Cover/02 Song (3).flac")])),
        "sent again with the new paths, no answer"
    );
    assert!(rt.state.moving.dialog().is_none(), "nothing left to ask");
    assert_eq!(paths(&rt)[..2], ["Cover/01 Intro (2).flac", "Cover/02 Song (3).flac"]);
}

/// A file's Rename… that clashes: one field titled with the file's name, its button says Rename.
#[test]
fn a_file_renames_clash_has_one_field_and_a_rename_button() {
    let service = album_and_movie().taken_on_disk("/Users/me/Downloads/Album/Cover/back.jpg");
    let probe = service.probe();
    let mut rt = selected(service, 2, 1);
    file_pick(&mut rt, 2, RENAME);
    rt.paste("back");
    key(&mut rt, Key::Enter);
    press(&mut rt, "clash-rename");
    assert_eq!(fields(&rt), ["back (2).jpg"]);
    assert!(texts(&rt, "clash").iter().any(|t| t == "A new name for back.jpg in Cover"), "{:?}", texts(&rt, "clash"));
    assert!(texts(&rt, "clash-move").iter().any(|t| t == "Rename"), "{:?}", texts(&rt, "clash-move"));
    key(&mut rt, Key::Enter);
    assert_eq!(places_sent(&probe).last().map(|(_, c)| c.clone()), Some(place(&[(2, "Cover/back (2).jpg")])));
    assert_eq!(paths(&rt)[2], "Cover/back (2).jpg");
}

/// Escape goes back to the choices, the dialog's default as it was; Cancel moves nothing, not even
/// a file that didn't clash.
#[test]
fn escape_goes_back_to_the_choices_and_cancel_moves_nothing() {
    let (service, probe) = two_clashes();
    let mut rt = selected(service, 0, 3);
    let to = [(0, "Cover/01 Intro.flac"), (1, "Cover/02 Song.flac"), (2, "Cover/Scans/front.jpg")]
        .map(|(i, p)| (i, proto::FilePath::new(p).unwrap()));
    rt.update(move |s, _| crate::model::moving::place_files(s, 1, to.into()));
    settle(&mut rt);
    press(&mut rt, "clash-rename");
    assert_eq!(fields(&rt).len(), 2, "one field per clashing file, not for the third");
    key(&mut rt, Key::Escape);
    assert!(fields(&rt).is_empty() && rt.find("clash-use-existing").is_some(), "back to the choices");
    press(&mut rt, "clash-rename");
    tap(&mut rt, "clash-cancel");
    assert!(rt.state.moving.dialog().is_none());
    let sent = places_sent(&probe);
    assert!(sent.iter().all(|(_, c)| matches!(c, TorrentCommand::PlaceFiles { clash: None, .. })), "{sent:?}");
    assert_eq!(sent.len(), 1, "only the first, unanswered, check");
    assert_eq!(paths(&rt)[2], "Cover/front.jpg", "the file that didn't clash stayed too");
}

/// A name not allowed sends nothing and says why under its field: empty, a `/`, another of the
/// torrent's files, two fields alike, or only the case differing.
#[test]
fn a_name_not_allowed_sends_nothing_and_says_why_under_its_field() {
    let (service, probe) = two_clashes();
    let mut rt = selected(service, 0, 2);
    to_cover(&mut rt);
    press(&mut rt, "clash-rename");
    let before = places_sent(&probe).len();
    for (first, second, bad) in [
        ("", "x.flac", 0),
        ("a/b.flac", "x.flac", 0),
        ("front.jpg", "x.flac", 0),
        ("same.flac", "same.flac", 0),
        ("same.flac", "SAME.flac", 0),
        ("x.flac", "X.FLAC", 0),
    ] {
        type_in(&mut rt, 0, first);
        type_in(&mut rt, 1, second);
        key(&mut rt, Key::Enter);
        assert_eq!(places_sent(&probe).len(), before, "{first:?} {second:?}: nothing sent");
        assert!(!texts(&rt, &format!("clash-name-note-{bad}")).is_empty(), "{first:?} {second:?}: a tooltip under field {bad}");
        assert!(texts(&rt, &format!("clash-name-note-{}", 1 - bad)).is_empty(), "{first:?} {second:?}: none under the other");
        assert!(rt.state.moving.dialog().is_some_and(|c| c.names.is_some()), "still open");
    }
}

/// A name taken before it's sent: the service refuses the whole Place, nothing moves, and the dialog
/// asks again only about the file still clashing, the other new name kept.
#[test]
fn a_name_taken_meanwhile_asks_again_only_about_the_files_still_clashing() {
    let (service, probe) = two_clashes();
    let mut rt = selected(service, 0, 2);
    to_cover(&mut rt);
    press(&mut rt, "clash-rename");
    type_in(&mut rt, 1, "02 Song (2).flac");
    key(&mut rt, Key::Enter);
    assert!(rt.state.moving.dialog().is_some_and(|c| c.names.is_none() && c.files.len() == 1), "asks about one file");
    assert!(texts(&rt, "clash").iter().any(|t| t.contains("02 Song (2).flac")), "{:?}", texts(&rt, "clash"));
    assert_eq!(paths(&rt)[..2], ["01 Intro.flac", "02 Song.flac"], "nothing moved");
    // Its other new name is kept: Rename… again numbers the name that clashes now, and the first goes too.
    press(&mut rt, "clash-rename");
    assert_eq!(fields(&rt), ["02 Song (2) (2).flac"]);
    key(&mut rt, Key::Enter);
    let last = places_sent(&probe).last().map(|(_, c)| c.clone());
    assert_eq!(last, Some(place(&[(0, "Cover/01 Intro (2).flac"), (1, "Cover/02 Song (2) (2).flac")])));
    assert_eq!(paths(&rt)[..2], ["Cover/01 Intro (2).flac", "Cover/02 Song (2) (2).flac"]);
}

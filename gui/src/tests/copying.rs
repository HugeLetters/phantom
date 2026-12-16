//! Copy ▸ (#87): the torrent row menu's and the file menu's copies of a name, a path, an info hash,
//! a magnet link and what a rename or a placement changed, the palette's command for each, and ⌘C in
//! the Files list. Driven as a person would, against the fake. What's copied is the whole value,
//! never what the list or the pane's header cut with "…", a line for each selected item that has it.

use proto::{File, Priority, TorrentInfo};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::files::{right_click_file, selected};
use super::palette::labels;
use super::*;
use crate::commands::{InApp, OnFiles, OnTorrents};

/// A name no cell, header or menu shows whole.
const LONG: &str =
    "The Complete Collected Works of a Band With a Very Long Name, Remastered, Deluxe Edition, Disc 1 to 12 (2008–2026) [FLAC]";
const ORIGINAL: &str = "Big Buck Bunny (2008)";

/// Torrent 0 with a long name, and torrent 1, "Bunny", renamed from `ORIGINAL`.
fn renamed_and_not() -> MemoryService {
    let renamed = TorrentInfo { original_name: Some(ORIGINAL.into()), ..torrent(1, "Bunny") };
    MemoryService::new().with_torrents(vec![torrent(0, LONG), renamed])
}

/// Right-clicks torrent `id`'s row and opens Copy ▸.
fn open_copy(rt: &mut Runtime<Phantom>, id: TorrentId) {
    right_click_row(rt, id);
    pick_choice(rt, "row-menu", "Copy");
}

/// Copy ▸'s items as drawn: empty while it's closed.
pub(super) fn sub_labels(rt: &Runtime<Phantom>) -> Vec<String> {
    let elements = rt.elements();
    let Some(surface) = elements.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sub-menu"))) else {
        return Vec::new();
    };
    let inside = format!("{}/", surface.path);
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.role.starts_with("menuitem"))
        .filter_map(|e| e.label.clone())
        .collect()
}

fn copied(rt: &mut Runtime<Phantom>) -> String {
    rt.copy_request.take().expect("something was copied").to_string()
}

/// What each item of the row menu's Copy ▸ copies of torrent `t`, with the line the status bar says.
fn wanted(t: &TorrentInfo) -> Vec<(&'static str, String, &'static str)> {
    vec![
        ("Name", t.display_name().to_owned(), "Copied the name"),
        ("Path", t.location.as_ref().unwrap().to_string_lossy().into_owned(), "Copied the path"),
        ("Info hash", t.info_hash.clone(), "Copied the info hash"),
        ("Magnet link", client::magnet_link(t), "Copied the magnet link"),
    ]
}

/// Each item copies its whole value, though the list cuts the name: the long name is copied whole.
#[test]
fn each_item_of_the_row_menus_copy_copies_the_whole_value_and_says_so() {
    let mut rt = app(renamed_and_not());
    for id in [0, 1] {
        let t = find_torrent(&rt, id).clone();
        let mut every = wanted(&t);
        if id == 1 {
            every.push(("Original name", ORIGINAL.to_owned(), "Copied the original name"));
        }
        for (item, value, told) in every {
            open_copy(&mut rt, id);
            pick_choice(&mut rt, "row-menu", item);
            assert_eq!(copied(&mut rt), value, "{item} of torrent {id}");
            assert_eq!(notice(&rt), Some(told), "{item} of torrent {id}");
            assert!(!rt.state.menu.is_open(), "a pick closes the menu");
        }
    }
    assert_eq!(find_torrent(&rt, 0).display_name(), LONG);
}

/// Original name is there only once the torrent was renamed; Copy ▸ holds the magnet link, so the
/// row menu has no "Copy magnet link" of its own.
#[test]
fn the_row_menu_has_one_copy_item_and_original_name_only_for_a_renamed_torrent() {
    let mut rt = app(renamed_and_not());
    for (id, want) in
        [(0, vec!["Name", "Path", "Info hash", "Magnet link"]), (1, vec!["Name", "Path", "Info hash", "Magnet link", "Original name"])]
    {
        open_copy(&mut rt, id);
        assert_eq!(sub_labels(&rt), want, "torrent {id}");
        let top: Vec<String> = drawn_menu(&rt, "row-menu").unwrap().into_iter().flatten().collect();
        assert_eq!(top.iter().filter(|l| l.starts_with("Copy")).count(), 1, "one item: {top:?}");
        assert!(!top.iter().any(|l| l == "Copy magnet link"), "{top:?}");
        press_escape(&mut rt);
        press_escape(&mut rt);
    }
}

fn press_escape(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(rt);
}

/// With several selected a copy is a line for each torrent that has the value, in the list's order.
#[test]
fn several_torrents_copy_a_line_each_and_original_name_only_the_renamed_ones() {
    let mut rt = app(renamed_and_not());
    tap(&mut rt, "rows/0");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    let selected: Vec<TorrentInfo> = rt.state.torrents.clone();
    assert_eq!(selected.len(), 2);
    for (item, told, of) in [
        ("Name", "Copied 2 names", (|t: &TorrentInfo| Some(t.display_name().to_owned())) as fn(&TorrentInfo) -> Option<String>),
        ("Info hash", "Copied 2 info hashes", |t| Some(t.info_hash.clone())),
        ("Original name", "Copied the original name", |t| t.original_name.clone()),
    ] {
        open_copy(&mut rt, 1);
        pick_choice(&mut rt, "row-menu", item);
        let want: Vec<String> = selected.iter().filter_map(of).collect();
        assert_eq!(copied(&mut rt).lines().map(str::to_owned).collect::<Vec<_>>(), want, "{item}");
        assert_eq!(notice(&rt), Some(told), "{item}");
    }
}

const SONG: &str = "Bonus/02 Song.flac";

/// The album, whose second file was placed in Bonus/ and so has an original.
fn album_with_a_placed_file() -> MemoryService {
    let file = |index: usize, path: &str, original: Option<&str>| File {
        original: original.map(Into::into),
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
        .with_torrents(vec![torrent(1, "Album")])
        .with_files(1, vec![file(0, "01 Intro.flac", None), file(1, SONG, Some("Disc 2/Song 2.flac")), file(2, "Cover/front.jpg", None)])
}

fn open_file_copy(rt: &mut Runtime<Phantom>, row: usize) {
    right_click_file(rt, row);
    pick_choice(rt, "file-menu", "Copy");
}

/// The file menu's Copy ▸ copies each selected file's name and its path on disk, a line each; the
/// original name and path of those that were placed, and offers those two only then.
#[test]
fn the_file_menus_copy_gives_a_line_per_file_and_the_originals_only_of_a_placed_one() {
    let mut rt = selected(album_with_a_placed_file(), 0, 3);
    let folder = find_torrent(&rt, 1).location.clone().expect("a location");
    let paths: Vec<String> =
        ["01 Intro.flac", SONG, "Cover/front.jpg"].iter().map(|p| folder.join(p).to_string_lossy().into_owned()).collect();
    let lines = |s: String| s.lines().map(str::to_owned).collect::<Vec<_>>();

    open_file_copy(&mut rt, 0);
    assert_eq!(sub_labels(&rt), ["Name", "Path", "Original name", "Original path"]);
    pick_choice(&mut rt, "file-menu", "Path");
    assert_eq!(lines(copied(&mut rt)), paths);
    assert_eq!(notice(&rt), Some("Copied 3 paths"));

    for (item, want, told) in [
        ("Name", vec!["01 Intro.flac", "02 Song.flac", "front.jpg"], "Copied 3 names"),
        ("Original name", vec!["Song 2.flac"], "Copied the original name"),
        ("Original path", vec!["Disc 2/Song 2.flac"], "Copied the original path"),
    ] {
        open_file_copy(&mut rt, 0);
        pick_choice(&mut rt, "file-menu", item);
        assert_eq!(lines(copied(&mut rt)), want, "{item}");
        assert_eq!(notice(&rt), Some(told), "{item}");
    }

    // A file that wasn't placed has no original.
    let mut rt = selected(album_with_a_placed_file(), 0, 1);
    open_file_copy(&mut rt, 0);
    assert_eq!(sub_labels(&rt), ["Name", "Path"]);
}

/// ⌘C with the Files list focused copies the selected files' paths; with the torrent list focused it
/// is still Copy Magnet Link.
#[test]
fn cmd_c_in_the_files_list_copies_the_selected_paths_and_in_the_torrent_list_the_magnet_link() {
    let mut rt = selected(album_with_a_placed_file(), 1, 2);
    let folder = find_torrent(&rt, 1).location.clone().expect("a location");
    rt.key(shortcuts::keys(OnFiles::CopyPath)[0].event());
    settle(&mut rt);
    let paths = [SONG, "Cover/front.jpg"].map(|p| folder.join(p).to_string_lossy().into_owned());
    assert_eq!(copied(&mut rt).lines().collect::<Vec<_>>(), paths);
    assert_eq!(notice(&rt), Some("Copied 2 paths"));

    tap(&mut rt, "rows/1");
    rt.key(shortcuts::keys(OnTorrents::CopyMagnet)[0].event());
    settle(&mut rt);
    assert_eq!(copied(&mut rt), client::magnet_link(find_torrent(&rt, 1)));
}

fn cmd_p(rt: &mut Runtime<Phantom>) {
    rt.key(shortcuts::keys(InApp::Palette)[0].event());
    settle(rt);
}

fn type_text(rt: &mut Runtime<Phantom>, text: &str) {
    for c in text.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    settle(rt);
}

/// The palette's copy commands for what's typed: those it lists, in order.
fn palette_copies(rt: &mut Runtime<Phantom>) -> Vec<String> {
    cmd_p(rt);
    type_text(rt, "copy");
    let found: Vec<String> = labels(rt).into_iter().filter(|l| l.starts_with("Copy")).collect();
    press_escape(rt);
    found
}

/// Each copy has its own command in the palette, listed only where it applies: none with nothing
/// selected, a torrent's for a selected torrent (Original name only once renamed), a file's for
/// selected files (the originals only for a placed one).
#[test]
fn the_palette_lists_each_copy_only_where_it_applies() {
    let mut rt = app(renamed_and_not());
    assert_eq!(palette_copies(&mut rt), Vec::<String>::new(), "nothing selected");
    tap(&mut rt, "rows/0");
    assert_eq!(palette_copies(&mut rt), ["Copy name", "Copy path", "Copy info hash", "Copy magnet link"]);
    tap(&mut rt, "rows/1");
    assert_eq!(palette_copies(&mut rt), ["Copy name", "Copy path", "Copy info hash", "Copy magnet link", "Copy original name"]);

    let mut rt = selected(album_with_a_placed_file(), 0, 1);
    let found = palette_copies(&mut rt);
    assert_eq!(&found[found.len() - 2..], ["Copy file name", "Copy file path"], "{found:?}");
    assert!(!found.iter().any(|l| l.contains("original")), "an unplaced file has no original: {found:?}");
    let mut rt = selected(album_with_a_placed_file(), 0, 3);
    let found = palette_copies(&mut rt);
    assert_eq!(
        &found[found.len() - 4..],
        ["Copy file name", "Copy file path", "Copy original file name", "Copy original file path"],
        "{found:?}"
    );
}

/// A palette command copies the whole value and says so, as the menu's does.
#[test]
fn a_palette_command_copies_what_the_menu_item_does() {
    let mut rt = app(renamed_and_not());
    tap(&mut rt, "rows/1");
    for (typed, value, told) in [
        ("copy info hash", find_torrent(&rt, 1).info_hash.clone(), "Copied the info hash"),
        ("copy original name", ORIGINAL.to_owned(), "Copied the original name"),
        ("copy name", "Bunny".to_owned(), "Copied the name"),
    ] {
        cmd_p(&mut rt);
        type_text(&mut rt, typed);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(copied(&mut rt), value, "{typed}");
        assert_eq!(notice(&rt), Some(told), "{typed}");
    }
}

/// The key of the open submenu, without its `-menu`.
fn sub_key(rt: &Runtime<Phantom>) -> String {
    let elements = rt.elements();
    let sub =
        elements.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sub-menu"))).expect("a submenu is open");
    sub.key.as_deref().unwrap().trim_end_matches("-menu").to_owned()
}

/// Copy ▸'s items have no icon, so it has no gutter, while the menu around it has its icons'.
#[test]
fn copy_has_no_gutter() {
    let mut rt = app(renamed_and_not());
    open_copy(&mut rt, 1);
    assert!(menu_lines(&rt, "row-menu").1, "the row menu has its icons");
    let sub = sub_key(&rt);
    assert!(!menu_lines(&rt, &sub).1, "Copy ▸ has no gutter");
    press_escape(&mut rt);
    press_escape(&mut rt);

    let mut rt = selected(album_with_a_placed_file(), 0, 1);
    open_file_copy(&mut rt, 0);
    assert!(menu_lines(&rt, "file-menu").1, "the file menu has its icons");
    let sub = sub_key(&rt);
    assert!(!menu_lines(&rt, &sub).1, "Copy ▸ has no gutter in the file menu either");
}

/// Resting the pointer on Copy ▸ opens it, and on Move to ▸ (in the row menu) opens that one instead.
#[test]
fn resting_on_copy_opens_it_and_moving_to_another_item_closes_it() {
    let mut rt = app(renamed_and_not());
    right_click_row(&mut rt, 1);
    let at = |rt: &Runtime<Phantom>, label: &str| {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref().is_some_and(|l| l.starts_with(label)))
            .unwrap_or_else(|| panic!("no {label:?}"));
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    };
    let (x, y) = at(&rt, "Copy");
    rt.pointer_move(x, y);
    wait(&mut rt, 0.1);
    assert!(sub_labels(&rt).is_empty(), "not at once");
    wait(&mut rt, 0.3);
    assert_eq!(sub_labels(&rt)[0], "Name", "after the pause");
    let (mx, my) = at(&rt, "Move to");
    rt.pointer_move(mx, my);
    wait(&mut rt, 0.4);
    assert!(!sub_labels(&rt).iter().any(|l| l == "Name"), "Move to ▸ took its place: {:?}", sub_labels(&rt));
    let (rx, ry) = at(&rt, "Rename…");
    rt.pointer_move(rx, ry);
    wait(&mut rt, 0.4);
    assert!(sub_labels(&rt).is_empty(), "another item closes it");
}

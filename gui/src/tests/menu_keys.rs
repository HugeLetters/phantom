//! The keys while a menu is open (#612): a key the open menu shows beside an item runs that item on
//! the menu's selection and closes the menu, as AppKit's menus do; any other shortcut does nothing
//! and leaves it open. A dialog (the clash dialog) takes none. The main menu (☰): `band`.

use proto::AbsolutePath;

use super::files::{album, selected};
use super::*;
use crate::commands::OnFiles;
use crate::platform::{Show, Shown};

fn menu_closed(rt: &Runtime<Phantom>, menu: &str) -> bool {
    drawn_menu(rt, menu).is_none() && !rt.state.menu.is_open()
}

/// ⌘C with the row menu open copies the magnet link of the menu's selection, the key it shows
/// beside Copy magnet link, and closes the menu.
#[test]
fn a_key_the_row_menu_shows_runs_its_item_and_closes_the_menu() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]));
    tap(&mut rt, "rows/0");
    right_click_row(&mut rt, 1);
    assert!(drawn_menu(&rt, "row-menu").is_some(), "the row menu is open");
    shortcut(&mut rt, OnTorrents::CopyMagnet);
    assert_eq!(rt.copy_request.take().as_deref(), Some(format!("magnet:?xt=urn:btih:{:040x}&dn=B", 1).as_str()), "the menu's torrent, B");
    assert!(menu_closed(&rt, "row-menu"), "the menu closes");
}

/// A shortcut the open menu doesn't show does nothing, and the menu stays open: ⌘P in the row menu,
/// ⌘C in the columns menu.
#[test]
fn a_key_the_open_menu_does_not_show_does_nothing() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]));
    tap(&mut rt, "rows/0");
    right_click_row(&mut rt, 0);
    shortcut(&mut rt, InApp::Palette);
    assert!(!rt.state.palette.is_open(), "no palette");
    assert!(drawn_menu(&rt, "row-menu").is_some(), "the row menu stays open");

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    let (x, y) = rt.find("grips/name/grip").expect("the header");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(drawn_menu(&rt, "columns-menu").is_some(), "the columns menu is open");
    shortcut(&mut rt, OnTorrents::CopyMagnet);
    assert!(rt.copy_request.take().is_none(), "nothing copied");
    assert!(drawn_menu(&rt, "columns-menu").is_some(), "the columns menu stays open");
}

/// ⌘O with the file menu open opens the menu's file, not the torrent, and closes the menu.
#[test]
fn a_key_the_file_menu_shows_runs_its_item_on_its_file() {
    let mut rt = selected(album([false; 3], [false; 3], None), 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    let (x, y) = rt.find("files/viewport/rows/1/path").expect("file row 1");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(drawn_menu(&rt, "file-menu").is_some(), "the file menu is open");
    shortcut(&mut rt, OnFiles::Open);
    assert_eq!(shown.all(), [(folder.join("02 Song.flac"), Show::Open)]);
    assert!(menu_closed(&rt, "file-menu"), "the menu closes");
}

/// A torrent another client removed while it was selected: the selection still names it, but no
/// command is offered for it (`Command::offer`), so ⌫, ⌘⌫ and ⌘C send and copy nothing, as the row
/// menu and the palette offer nothing.
#[test]
fn the_keys_offer_nothing_for_a_selected_torrent_gone_from_the_list() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]);
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    rt.update(|s, _| crate::model::command(&mut *s.service, &[1], proto::TorrentCommand::Remove));
    settle(&mut rt);
    assert!(rt.state.torrents.iter().all(|t| t.id != 1), "gone from the list");
    assert_eq!(crate::model::selected_torrents(&rt.state.table), [1], "and still selected");
    let sent = probe.commands().len();
    for command in [OnTorrents::Remove, OnTorrents::Delete, OnTorrents::CopyMagnet] {
        shortcut(&mut rt, command);
    }
    assert_eq!(probe.commands()[sent..], [], "no key sent a command");
    assert!(rt.copy_request.take().is_none(), "nothing copied");
}

/// With the clash dialog up, no shortcut runs: ⌘C copies nothing.
#[test]
fn with_the_clash_dialog_open_no_shortcut_runs() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).holding_all("/Films");
    let mut rt = app(service);
    tap(&mut rt, "rows/0");
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], AbsolutePath::new("/Films").unwrap()));
    settle(&mut rt);
    assert!(rt.state.moving.dialog().is_some(), "the clash dialog is up");
    shortcut(&mut rt, OnTorrents::CopyMagnet);
    assert!(rt.copy_request.take().is_none(), "nothing copied");
    assert!(rt.state.moving.dialog().is_some(), "the dialog stays");
}

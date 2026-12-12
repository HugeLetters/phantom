//! Reveal in Finder (Show in Files off macOS) for what isn't on disk yet: any torrent with nothing on
//! disk has no file or folder, so Open is gone, but Reveal still shows where its files will go, the
//! torrent's folder highlighted if it's there, else the destination folder opened. With the
//! destination itself gone (an unmounted drive) nothing is offered. The Files list's Reveal follows
//! the same rule for a file that isn't on disk: its folder if that is there, else what a torrent's
//! Reveal shows. A torrent at Missing files is offered Reveal by the same rule, never Open (#611).

use std::path::{Path, PathBuf};

use rune::Runtime;

use super::{REVEAL, app, finder, row_menu, row_pick, settle, shortcut, with_an_album};
use crate::commands::OnTorrents;
use crate::model::{Phantom, reveal_target};
use crate::platform::{Show, Shown};
use crate::service::MemoryService;

/// Torrent 1 ("Album") with nothing of it on disk: where it is, and where it goes.
fn nothing_on_disk() -> (Runtime<Phantom>, Shown, PathBuf, PathBuf) {
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    super::tap(&mut rt, "rows/1");
    settle(&mut rt);
    // The disk is `Shown`'s: nothing of it is there, as for a torrent that's made no file yet.
    let t = rt.state.torrents.iter().find(|t| t.id == 1).expect("the album");
    let location = reveal_target(t).map(Path::to_owned).expect("a location");
    let destination = location.parent().expect("a destination").to_owned();
    shown.lose(&location);
    (rt, shown, location, destination)
}

fn has(menu: &[String]) -> (bool, bool) {
    (menu.contains(&"Open".to_owned()), menu.contains(&REVEAL.to_owned()))
}

/// Nothing of the torrent is on disk: the row menu has Reveal, not Open.
#[test]
fn a_torrent_with_nothing_on_disk_offers_reveal_and_not_open() {
    let (mut rt, _, _, _) = nothing_on_disk();
    let menu = row_menu(&mut rt, 1);
    assert_eq!(has(&menu), (false, true), "{menu:?}");
}

/// Reveal highlights nothing that isn't there: the destination folder opens, from the menu and from
/// the key; Open's key and Return do nothing.
#[test]
fn reveal_of_a_torrent_not_on_disk_shows_its_destination() {
    let (mut rt, shown, _, destination) = nothing_on_disk();
    row_pick(&mut rt, 1, REVEAL);
    settle(&mut rt);
    assert_eq!(shown.all(), [(destination.clone(), Show::Open)], "the menu's");
    shortcut(&mut rt, OnTorrents::Reveal);
    shortcut(&mut rt, OnTorrents::Open);
    settle(&mut rt);
    assert_eq!(shown.all(), [(destination.clone(), Show::Open), (destination, Show::Open)], "the key's; Open's does nothing");
}

/// A torrent whose files are on disk is as before: Open and Reveal for its location, the folder
/// highlighted in its parent.
#[test]
fn reveal_of_a_torrent_on_disk_is_unchanged() {
    let mut rt = app(with_an_album());
    let shown = finder(&mut rt);
    let location = rt.state.torrents.iter().find(|t| t.id == 1).and_then(reveal_target).map(Path::to_owned).expect("a location");
    assert_eq!(has(&row_menu(&mut rt, 1)), (true, true));
    row_pick(&mut rt, 1, REVEAL);
    settle(&mut rt);
    assert_eq!(shown.all(), [(location, Show::Reveal)]);
}

/// With the destination gone as well (an unmounted drive), Reveal isn't offered, by menu or key.
#[test]
fn an_unreachable_destination_offers_no_reveal() {
    let (mut rt, shown, _, destination) = nothing_on_disk();
    shown.lose(&destination);
    let menu = row_menu(&mut rt, 1);
    assert_eq!(has(&menu), (false, false), "{menu:?}");
    assert!(menu.contains(&"Copy magnet link".to_owned()), "the rest stays");
    shortcut(&mut rt, OnTorrents::Reveal);
    settle(&mut rt);
    assert_eq!(shown.all(), [], "the key does nothing");
}

/// The destination vanishes between the look and the click: the notice names a folder, and offers
/// neither Show folder (on the destination's parent) nor Check.
#[test]
fn a_destination_gone_before_the_click_says_so_and_offers_nothing() {
    use crate::platform::{Desktop, ShowError};
    struct Vanishes(PathBuf);
    impl Desktop for Vanishes {
        fn show(&mut self, _: &Path, _: Show) -> Result<(), ShowError> {
            Err(ShowError::NotOnDisk)
        }
        fn exists(&self, path: &Path) -> bool {
            path == self.0
        }
    }
    let (mut rt, _, _, destination) = nothing_on_disk();
    rt.state.desktop = Box::new(Vanishes(destination));
    shortcut(&mut rt, OnTorrents::Reveal);
    assert_eq!(super::notice(&rt), Some("Can't open the folder"));
    let lines = super::listed(&mut rt);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].first().map(String::as_str), Some("Can't open the folder"), "{lines:?}");
    assert!(lines[0].iter().all(|l| l != "Show folder" && l != "Check"), "no actions: {lines:?}");
}

/// The Files list, a file that's Off (never made): Reveal opens its folder if that's there, else
/// reveals the torrent's folder, else opens the destination; none if the destination is gone.
#[test]
fn the_files_lists_reveal_of_a_file_not_on_disk_shows_its_folder_else_the_torrent_s_place() {
    // "Cover/front.jpg" is the third file: set Off and deleted by hand, nothing of it is on disk.
    let service: MemoryService = super::files::album([false, false, true], [false; 3], None);
    let disk = service.disk();
    let mut rt = super::files::selected(service, 2, 1);
    let shown = finder(&mut rt);
    disk.change(crate::service::DiskChange::FilesDeleted { id: 1, files: vec![2] });
    for _ in 0..10 {
        settle(&mut rt);
    }
    let gone = rt.state.pane.details.as_ref().expect("the pane").files[2].clone();
    assert!(!gone.on_disk && !gone.missing, "{gone:?}");
    let location = rt.state.pane.details.as_ref().expect("the pane").location.to_path_buf();
    let destination = location.parent().expect("a destination").to_owned();
    let folder = location.join("Cover");
    shown.lose(&folder.join("front.jpg"));
    let reveal = |rt: &mut Runtime<Phantom>| {
        rt.update(|s, _| s.bar.dismiss_all());
        let (x, y) = rt.find("files/viewport/rows/2/path").expect("file row 2");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
        let offered = super::files::drawn(rt).into_iter().flatten().any(|(l, ..)| l == REVEAL);
        if offered {
            super::pick_choice(rt, "file-menu", REVEAL);
        } else {
            rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        }
        settle(rt);
        offered
    };

    assert!(reveal(&mut rt), "its folder is there");
    assert_eq!(shown.all(), [(folder.clone(), Show::Open)]);
    shown.lose(&folder);
    assert!(reveal(&mut rt), "the torrent's folder is there");
    assert_eq!(shown.all()[1..], [(location.clone(), Show::Reveal)]);
    shown.lose(&location);
    assert!(reveal(&mut rt), "the destination is there");
    assert_eq!(shown.all()[2..], [(destination.clone(), Show::Open)]);
    shown.lose(&destination);
    assert!(!reveal(&mut rt), "nothing is");
    assert_eq!(shown.all().len(), 3);
}

/// Torrent 1 ("Album") at Missing files, selected: its second file, or all three, gone from disk.
fn missing(files: &[usize]) -> (Runtime<Phantom>, Shown, PathBuf, PathBuf) {
    let mut rt = app(with_an_album().with_missing(1, files));
    let shown = finder(&mut rt);
    super::tap(&mut rt, "rows/1");
    settle(&mut rt);
    let t = rt.state.torrents.iter().find(|t| t.id == 1).expect("the album");
    assert_eq!(t.status, proto::Status::MissingFiles);
    let location = reveal_target(t).map(Path::to_owned).expect("a location");
    let destination = location.parent().expect("a destination").to_owned();
    (rt, shown, location, destination)
}

/// Missing files with the torrent's folder still there (#611): Reveal highlights that folder, from
/// the menu and the key; Open stays not offered, its key doing nothing.
#[test]
fn reveal_at_missing_files_highlights_what_of_the_torrent_is_there() {
    let (mut rt, shown, location, _) = missing(&[1]);
    let menu = row_menu(&mut rt, 1);
    assert_eq!(has(&menu), (false, true), "{menu:?}");
    row_pick(&mut rt, 1, REVEAL);
    settle(&mut rt);
    shortcut(&mut rt, OnTorrents::Reveal);
    shortcut(&mut rt, OnTorrents::Open);
    settle(&mut rt);
    assert_eq!(shown.all(), [(location.clone(), Show::Reveal), (location, Show::Reveal)]);
}

/// Missing files with nothing of the torrent left (#611): Reveal opens the destination folder, as
/// for a torrent with nothing on disk; with the destination gone too, it isn't offered.
#[test]
fn reveal_at_missing_files_with_nothing_left_opens_the_destination() {
    let (mut rt, shown, location, destination) = missing(&[0, 1, 2]);
    shown.lose(&location);
    let menu = row_menu(&mut rt, 1);
    assert_eq!(has(&menu), (false, true), "{menu:?}");
    row_pick(&mut rt, 1, REVEAL);
    settle(&mut rt);
    assert_eq!(shown.all(), [(destination.clone(), Show::Open)]);
    shown.lose(&destination);
    assert_eq!(has(&row_menu(&mut rt, 1)), (false, false));
}

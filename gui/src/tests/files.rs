//! The file menu and the file list's shortcuts (#151), over generated selections of generated files:
//! each file High, Normal, Low or Off, maybe one missing, a contiguous selection of them. After a right-click on
//! a selected file:
//! - the menu offers exactly what its selection allows: Open and Reveal in Finder for one file that
//!   is on disk, Priority ▸, whose submenu has the four, the common one checked, none for a mix, and Move
//!   to Trash while a selected file is on disk, which sets those Off and moves them (#276);
//! - every hint it shows is its command's from the one shortcuts table, and pressing that key with
//!   the file list focused does what picking the item does (the same commands, the same Finder
//!   calls), never to the torrent.
//!
//! 32 cases per `cargo test`; `PROPTEST_CASES` runs more.

use proptest::prelude::*;
use proptest::test_runner::Config;
use proto::{File, Priority, TorrentCommand};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{MIB, REVEAL, app, pick_choice, row_pick, settle, shift, tap, torrent, wait};
use crate::commands::{InApp, OnTorrents};
use crate::model::Phantom;
use crate::platform::{Show, Shown};
use crate::service::MemoryService;
use crate::shortcuts;

const NAMES: [&str; 3] = ["01 Intro.flac", "02 Song.flac", "Cover/front.jpg"];

/// The album, its files with these priorities, one of them maybe missing (which stops the torrent).
pub(super) fn album(offs: [bool; 3], progress: [bool; 3], missing: Option<usize>) -> MemoryService {
    album_of(offs.map(|off| if off { Priority::Off } else { Priority::Normal }), progress, missing)
}

/// The same, each file with the priority given.
pub(super) fn album_of(priorities: [Priority; 3], progress: [bool; 3], missing: Option<usize>) -> MemoryService {
    let file = |index: usize| File {
        original: None,
        index,
        path: NAMES[index].into(),
        size_bytes: (index as u64 + 1) * 100 * MIB,
        progress_bytes: Some(if progress[index] { 10 * MIB } else { 0 }),
        priority: priorities[index],
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let service = MemoryService::new().with_torrents(vec![torrent(1, "Album")]).with_files(1, (0..3).map(file).collect());
    match missing {
        Some(i) => service.with_missing(1, &[i]),
        None => service,
    }
}

/// The album's pane open with files `start..start + len` selected, the file list focused.
pub(super) fn selected(service: MemoryService, start: usize, len: usize) -> Runtime<Phantom> {
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    rt.update(move |_, tx| tx.scroll_into_view_in("files", start.to_string()));
    settle(&mut rt);
    tap(&mut rt, &format!("files/viewport/rows/{start}"));
    for _ in 1..len {
        rt.key(shift(Key::Down));
    }
    settle(&mut rt);
    rt
}

/// Right-clicks file row `row`, scrolled into view first as a person would: the pane is only as
/// tall as its share of the window (#33).
pub(super) fn right_click_file(rt: &mut Runtime<Phantom>, row: usize) {
    rt.update(move |_, tx| tx.scroll_into_view_in("files", row.to_string()));
    settle(rt);
    let (x, y) = rt.find(&format!("files/viewport/rows/{row}/path")).unwrap_or_else(|| panic!("no file row {row}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

/// A click on a file's Priority stays on/off (#10): High, Normal or Low goes Off, Off goes Normal. It
/// doesn't step through the four.
#[test]
fn a_click_on_a_files_priority_turns_high_normal_and_low_off_and_off_normal() {
    let mut rt = selected(album_of([Priority::High, Priority::Low, Priority::Off], [false; 3], None), 0, 1);
    let priorities = |rt: &Runtime<Phantom>| rt.state.pane.details.as_ref().unwrap().files.iter().map(|f| f.priority).collect::<Vec<_>>();
    for row in 0..3 {
        super::click_priority(&mut rt, row);
        settle(&mut rt);
    }
    assert_eq!(priorities(&rt), [Priority::Off, Priority::Off, Priority::Normal]);
    super::click_priority(&mut rt, 2);
    settle(&mut rt);
    assert_eq!(priorities(&rt)[2], Priority::Off, "Normal goes Off too");
}

/// The Priority word turns a file on or off, so the pointer over its cell is the pointing hand (the
/// look doesn't change); over the name beside it, it isn't.
#[test]
fn the_pointer_over_a_files_priority_is_the_pointing_hand() {
    let mut rt = selected(album_of([Priority::High, Priority::Off, Priority::Normal], [false; 3], None), 0, 1);
    for row in 0..3 {
        let (x, y) = rt.find(&format!("files/viewport/rows/{row}/priority")).expect("a priority cell");
        rt.pointer_move(x, y);
        assert_eq!(rt.cursor(), rune::Cursor::Pointer, "row {row}");
    }
    let (x, y) = rt.find("files/viewport/rows/0/path").expect("a path");
    rt.pointer_move(x, y);
    assert_ne!(rt.cursor(), rune::Cursor::Pointer, "not over the name");
}

/// Files with different priorities show no check, and a pick sets all of them; then the pick is checked.
#[test]
fn a_pick_in_the_file_menu_sets_every_selected_file_and_a_mix_has_no_check() {
    let mut rt = selected(album_of([Priority::High, Priority::Normal, Priority::Low], [false; 3], None), 0, 3);
    let checks = |rt: &Runtime<Phantom>| priority_sub(rt);
    right_click_file(&mut rt, 0);
    open_priority_sub(&mut rt);
    let every = |c: bool| ["High", "Normal", "Low", "Off"].map(|l| (l.to_owned(), c)).to_vec();
    assert_eq!(checks(&rt), every(false), "a mix: no check");
    click_in_sub(&mut rt, "Low");
    settle(&mut rt);
    let priorities: Vec<Priority> = rt.state.pane.details.as_ref().unwrap().files.iter().map(|f| f.priority).collect();
    assert_eq!(priorities, [Priority::Low; 3]);
    right_click_file(&mut rt, 0);
    open_priority_sub(&mut rt);
    let want: Vec<(String, bool)> = ["High", "Normal", "Low", "Off"].map(|l| (l.to_owned(), l == "Low")).to_vec();
    assert_eq!(checks(&rt), want);
}

/// The center of the open menu's item whose label starts with `label`, anywhere on screen.
fn item_center(rt: &Runtime<Phantom>, label: &str) -> (f32, f32) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role.starts_with("menuitem") && e.label.as_deref().is_some_and(|l| l.starts_with(label)))
        .unwrap_or_else(|| panic!("no item {label:?}"));
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

/// Rests the pointer on Priority ▸ until its submenu has opened, as a person's hover does.
fn open_priority_sub(rt: &mut Runtime<Phantom>) {
    let (x, y) = item_center(rt, "Priority");
    rt.pointer_move(x, y);
    wait(rt, 0.4);
    assert!(!priority_sub(rt).is_empty(), "Priority ▸ opens on hover");
}

/// The priority submenu as drawn: each item's label and whether it has the ✓ in its gutter; empty
/// while it's closed.
fn priority_sub(rt: &Runtime<Phantom>) -> Vec<(String, bool)> {
    let elements = rt.elements();
    let Some(surface) = elements.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sub-menu"))) else {
        return Vec::new();
    };
    let inside = format!("{}/", surface.path);
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.role.starts_with("menuitem"))
        .filter_map(|e| {
            let below = format!("{}/", e.path);
            let ticked = elements.iter().any(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("icon") && !c.exiting);
            Some((e.label.clone()?, ticked))
        })
        .collect()
}

/// A click on `label` in the open submenu.
fn click_in_sub(rt: &mut Runtime<Phantom>, label: &str) {
    let (x, y) = item_center(rt, label);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The label of the menu item with the keyboard focus.
fn focused_item(rt: &Runtime<Phantom>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && e.role.starts_with("menuitem")).and_then(|e| e.label)
}

fn press(rt: &mut Runtime<Phantom>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    wait(rt, 0.1);
}

/// The file menu has one item, Priority ▸, not a section of four (the user's review of #1080): it
/// opens its submenu when the pointer rests on it, not at once, and a pass over it opens nothing;
/// resting on another item closes it. The current priority is checked, none for a mix.
#[test]
fn priority_is_one_item_that_opens_its_submenu_on_hover() {
    let mut rt = selected(album_of([Priority::High, Priority::Normal, Priority::Low], [false; 3], None), 0, 1);
    right_click_file(&mut rt, 0);
    let labels: Vec<String> = drawn(&rt).into_iter().flatten().map(|(l, ..)| l).collect();
    assert!(labels.iter().any(|l| l == "Priority"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "High" || l == "Off"), "not the four, {labels:?}");
    assert!(priority_sub(&rt).is_empty(), "closed at first");
    let (x, y) = item_center(&rt, "Priority");
    rt.pointer_move(x, y);
    wait(&mut rt, 0.1);
    assert!(priority_sub(&rt).is_empty(), "not at once");
    wait(&mut rt, 0.2);
    let ticks = |p: Priority| Priority::ALL.map(|q| (client::display::priority(q).to_owned(), q == p)).to_vec();
    assert_eq!(priority_sub(&rt), ticks(Priority::High), "after the pause, the current one checked");
    // Another item: it closes after its pause, the menu stays.
    let (ox, oy) = item_center(&rt, "Move to Folder");
    rt.pointer_move(ox, oy);
    wait(&mut rt, 0.4);
    assert!(priority_sub(&rt).is_empty(), "closed on another item");
    assert!(rt.state.menu.is_open(), "the menu stays");
    // A pass shorter than the pause opens nothing.
    rt.pointer_move(x, y);
    wait(&mut rt, 0.05);
    rt.pointer_move(ox, oy);
    wait(&mut rt, 0.4);
    assert!(priority_sub(&rt).is_empty(), "a pass opens nothing");
}

/// Moving the pointer on a slant from Priority ▸ into its submenu, across the rows beside it, keeps
/// the submenu open, and a click on a choice there sets it.
#[test]
fn a_diagonal_move_into_the_priority_submenu_keeps_it_open() {
    let service = album_of([Priority::Normal; 3], [false; 3], None);
    let probe = service.probe();
    let mut rt = selected(service, 0, 1);
    right_click_file(&mut rt, 0);
    open_priority_sub(&mut rt);
    let (x, y) = item_center(&rt, "Priority");
    let (tx, ty) = item_center(&rt, "Low");
    assert!(tx > x && (ty - y).abs() > 20.0, "the submenu opens to the right, its Low on another row: {:?} {:?}", (x, y), (tx, ty));
    for step in 1..=20 {
        let t = step as f32 / 20.0;
        rt.pointer_move(x + (tx - x) * t, y + (ty - y) * t);
        wait(&mut rt, 0.03);
        assert!(!priority_sub(&rt).is_empty(), "still open at {step}/20");
    }
    click_in_sub(&mut rt, "Low");
    assert!(
        probe.commands().contains(&(vec![1], TorrentCommand::SetPriority { files: vec![0], priority: Priority::Low })),
        "{:?}",
        probe.commands()
    );
    assert!(!rt.state.menu.is_open(), "a pick closes the menu");
}

/// The keyboard opens and closes it as the ☰ menu's submenus: → or Return on Priority ▸ opens it
/// with its first choice focused, ← or Escape closes it back to the item, the menu staying open;
/// Escape once more closes the menu.
#[test]
fn the_priority_submenu_opens_with_right_or_return_and_closes_back_with_left_or_escape() {
    let mut rt = selected(album_of([Priority::Normal; 3], [false; 3], None), 0, 1);
    right_click_file(&mut rt, 0);
    for _ in 0..10 {
        if focused_item(&rt).as_deref() == Some("Priority") {
            break;
        }
        press(&mut rt, Key::Down);
    }
    assert_eq!(focused_item(&rt).as_deref(), Some("Priority"));
    for (open, close) in [(Key::Right, Key::Left), (Key::Enter, Key::Escape)] {
        press(&mut rt, open.clone());
        assert_eq!(priority_sub(&rt).len(), 4, "{open:?} opens it");
        assert_eq!(focused_item(&rt).as_deref(), Some("High"), "its first choice is focused");
        press(&mut rt, close.clone());
        assert!(priority_sub(&rt).is_empty(), "{close:?} closes it");
        assert_eq!(focused_item(&rt).as_deref(), Some("Priority"), "back on the item");
        assert!(rt.state.menu.is_open(), "the menu stays");
    }
    press(&mut rt, Key::Escape);
    assert!(!rt.state.menu.is_open(), "Escape closes the menu");
}

/// A click on Priority ▸ opens its submenu too, and → then Down and Return pick a choice in it.
#[test]
fn a_click_on_priority_opens_its_submenu_and_the_keys_pick_in_it() {
    let service = album_of([Priority::Normal; 3], [false; 3], None);
    let probe = service.probe();
    let mut rt = selected(service, 0, 1);
    right_click_file(&mut rt, 0);
    let (x, y) = item_center(&rt, "Priority");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(priority_sub(&rt).len(), 4, "a click opens it");
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(
        probe.commands().contains(&(vec![1], TorrentCommand::SetPriority { files: vec![0], priority: Priority::Low })),
        "{:?}",
        probe.commands()
    );
}

/// In the smallest window the submenu has little room: it opens to the left or moves up, and shows
/// whole inside the window.
#[test]
fn the_priority_submenu_stays_inside_the_smallest_window() {
    let mut rt = selected(album_of([Priority::Normal; 3], [false; 3], None), 0, 1);
    rt.set_viewport((640.0, 320.0), 2.0);
    settle(&mut rt);
    // The pane collapses to its header there: a click opens it.
    tap(&mut rt, "details-header");
    right_click_file(&mut rt, 2);
    open_priority_sub(&mut rt);
    let elements = rt.elements();
    let sub = elements.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sub-menu"))).expect("the submenu");
    let [x, y, w, h] = sub.rect;
    assert!(x >= -0.5 && y >= -0.5 && x + w <= 640.5 && y + h <= 320.5, "inside the window: {:?}", sub.rect);
    assert_eq!(priority_sub(&rt).len(), 4, "every choice shows");
}

/// While an undo puts the torrent back, its files can't have their priority changed: the menu still
/// lists Priority ▸, greyed, with the tip the other greyed items have, and it opens nothing.
#[test]
fn priority_is_greyed_with_its_tip_while_the_torrent_comes_back() {
    use crate::commands::{Context, Focus, Offer, OnFiles};
    use crate::ui::Entry;
    use proto::{Answer, TorrentRefusal};
    let off = Offer::Disabled(Some(Answer::Refused { why: TorrentRefusal::BeingPutBack }));
    let items: Vec<(OnFiles, Offer)> = Priority::ALL.map(|p| (OnFiles::Priority(p), off.clone())).to_vec();
    let entries = crate::views::file_menu::entries(&items, &Context::empty(crate::windows::Which::Main, Focus::List), None, None);
    let [Entry::Disabled { label, why, .. }] = entries.as_slice() else { panic!("one greyed item, {}", entries.len()) };
    assert_eq!(label, "Priority");
    assert_eq!(why.as_ref().map(|w| w.shown.as_str()), Some("Coming back from an Undo"));
}

/// Sorted by Priority, the files go High, Normal, Low, Off; descending, the other way round.
#[test]
fn the_files_sort_by_priority_high_normal_low_off() {
    use rune_kit::SortDir;
    let rt = selected(album_of([Priority::Off, Priority::Low, Priority::High], [false; 3], None), 0, 1);
    let mut details = rt.state.pane.details.clone().unwrap();
    crate::model::sort_files(&mut details, "priority", SortDir::Ascending);
    let order = |d: &proto::Details| d.files.iter().map(|f| f.priority).collect::<Vec<_>>();
    assert_eq!(order(&details), [Priority::High, Priority::Low, Priority::Off]);
    crate::model::sort_files(&mut details, "priority", SortDir::Descending);
    assert_eq!(order(&details), [Priority::Off, Priority::Low, Priority::High]);
}

/// A right-click in a file row's padding opens the file menu, selecting that file, as one on its
/// path does.
#[test]
fn a_right_click_on_a_file_rows_padding_opens_the_file_menu() {
    let mut rt = selected(album([false; 3], [false; 3], None), 0, 1);
    let ([x, y, _, h], _) = rt.presented("files/viewport/rows/2/size").expect("file row 2");
    rt.secondary_down(x + 2.0, y + h / 2.0);
    rt.secondary_up(x + 2.0, y + h / 2.0);
    settle(&mut rt);
    assert!(!drawn(&rt).is_empty(), "a file menu");
    assert!(rt.state.pane.files.is_selected("2"), "of file 2");
}

/// An item as the menu draws it: its label, its hint, and for a choice among values whether it's
/// checked.
type Item = (String, Option<String>, Option<bool>);

/// What the open file menu draws: each item, `None` for a separator.
pub(super) fn drawn(rt: &Runtime<Phantom>) -> Vec<Option<Item>> {
    let elements = rt.elements();
    let surface = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("file-menu-menu")).expect("a file menu");
    let inside = format!("{}/", surface.path);
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside))
        .filter_map(|e| match (e.role, e.key.as_deref()) {
            ("menuitem" | "menuitemcheckbox", _) => {
                let label = e.label.clone()?;
                let below = format!("{}/", e.path);
                let hint = elements.iter().filter(|c| c.path.starts_with(&below)).filter_map(|c| c.text.clone()).find(|t| *t != label);
                // The priorities have no icon of their own: the current one has the check in the icon
                // gutter, left of its label, where the other items have their icons; the kit's own mark
                // at the right edge is blanked (the item is still a menuitemcheckbox, whose checked
                // state screen readers hear). Every other item has its icon.
                let icon = elements.iter().find(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("icon") && !c.exiting);
                let text = elements.iter().find(|c| c.path.starts_with(&below) && c.text.as_deref() == Some(label.as_str()));
                match (e.role, icon, text) {
                    ("menuitem", None, _) if label != client::display::app::priority_title() => panic!("{label:?} has its icon"),
                    (_, Some(icon), Some(text)) => {
                        assert!(icon.rect[0] + icon.rect[2] <= text.rect[0] + 0.5, "{label:?}: the icon is left of it")
                    }
                    _ => {}
                }
                let checked = (e.role == "menuitemcheckbox").then(|| icon.is_some());
                Some(Some((label, hint, checked)))
            }
            (_, Some(key)) if key.starts_with("sep") => Some(None),
            _ => None,
        })
        .collect()
}

/// A menu item as the test compares it: its label, its hint and its check.
type Wanted<'a> = (&'a str, Option<String>, Option<bool>);

/// What the menu must offer, from the files and the selection alone: items with their hints and
/// checks, `None` for a separator. A priority is checked only while every selected file has it.
fn expected(
    priorities: [Priority; 3],
    progress: [bool; 3],
    missing: Option<usize>,
    start: usize,
    len: usize,
) -> Vec<Option<Wanted<'static>>> {
    // A file set Off isn't one the torrent misses; one it gets that's gone stops the torrent at
    // Missing files, which Open then doesn't offer, and Reveal does (#611). On disk is what's at a
    // file's path, whatever it downloaded (#276): every file but the one deleted, Off or not. Open
    // and Reveal act on every selected file: Open needs one on disk; Reveal, with its destination
    // there, shows the folder of one that isn't.
    let _ = progress;
    let torrent_missing = missing.is_some_and(|i| priorities[i] != Priority::Off);
    let on_disk = |i: usize| missing != Some(i);
    let any_on_disk = (start..start + len).any(on_disk);
    let mut items = Vec::new();
    if !torrent_missing && any_on_disk {
        items.push(Some(("Open", Some(shortcuts::shown("⌘O")), None)));
    }
    items.extend([Some((REVEAL, Some(shortcuts::shown("⇧⌘O")), None)), None]);
    // Where it goes (#358): Rename… for one file, Move to Folder… for files of a torrent of several.
    if len == 1 {
        items.push(Some(("Rename…", None, None)));
    }
    items.extend([Some(("Move to Folder…", None, None)), None]);
    // Copy ▸ holds the copies (#87), always there for a selected file.
    items.extend([Some(("Copy", None, None)), None]);
    // The four priorities are one item that opens a submenu (`priority_sub`).
    items.push(Some((client::display::app::priority_title(), None, None)));
    // Hidden with no selected file on disk, as Open is.
    if any_on_disk {
        items.extend([None, Some((concat!("Move to ", client::trash!()), Some(shortcuts::hint(OnTorrents::Delete)), None))]);
    }
    items
}

fn config() -> Config {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(32);
    Config { cases, ..Config::default() }
}

/// Each of the three files' priority: all four values, so a selection can be a mix.
fn priorities() -> impl Strategy<Value = [Priority; 3]> {
    prop::array::uniform3(prop::sample::select(Priority::ALL.to_vec()))
}

/// A selection: where it starts and how many files, within the three.
fn selection() -> impl Strategy<Value = (usize, usize)> {
    (0..3usize).prop_flat_map(|start| (Just(start), 1..=3 - start))
}

proptest! {
    #![proptest_config(config())]

    /// The menu offers exactly what its selection allows, each hint is its command's, and a
    /// priority is checked only when every selected file has it.
    #[test]
    fn the_file_menu_offers_what_its_selection_allows(
        priorities in priorities(),
        progress in any::<[bool; 3]>(),
        missing in prop::option::weighted(0.3, 0..3usize),
        (start, len) in selection(),
    ) {
        let mut rt = selected(album_of(priorities, progress, missing), start, len);
        right_click_file(&mut rt, start);
        let menu = drawn(&rt);
        let want = expected(priorities, progress, missing, start, len);
        let shown: Vec<Option<Wanted>> =
            menu.iter().map(|i| i.as_ref().map(|(l, h, c)| (l.as_str(), h.clone(), *c))).collect();
        prop_assert_eq!(shown, want);
        // The priorities are one item, its submenu the four words with the common one checked.
        let all = |p: Priority| priorities[start..start + len].iter().all(|o| *o == p);
        open_priority_sub(&mut rt);
        let want: Vec<(String, bool)> = Priority::ALL.map(|p| (client::display::priority(p).to_owned(), all(p))).to_vec();
        prop_assert_eq!(priority_sub(&rt), want);
        // Each hint is the one the table shows for the item's command.
        for (label, hint, _) in menu.iter().flatten() {
            let command = match label.as_str() {
                "Open" => Some(OnTorrents::Open),
                REVEAL => Some(OnTorrents::Reveal),
                concat!("Move to ", client::trash!()) => Some(OnTorrents::Delete),
                _ => None,
            };
            let shown_for = command.map(shortcuts::hint);
            prop_assert_eq!(hint.as_deref(), shown_for.as_deref(), "{}", label);
        }
    }

    /// Each item with a hint does the same picked as keyed (with the file list focused): the same
    /// commands, for the torrent's files, and the same call to Finder.
    #[test]
    fn every_hint_the_file_menu_shows_runs_its_item(
        priorities in priorities(),
        missing in prop::option::weighted(0.3, 0..3usize),
        (start, len) in selection(),
        which in 0..3usize,
    ) {
        let command = [OnTorrents::Open, OnTorrents::Reveal, OnTorrents::Delete][which];
        let label = ["Open", REVEAL, concat!("Move to ", client::trash!())][which];
        let effect = |keyed: bool| {
            let service = album_of(priorities, [false; 3], missing);
            let probe = service.probe();
            let mut rt = selected(service, start, len);
            let shown = Shown::default();
            rt.state.desktop = Box::new(shown.clone());
            if keyed {
                rt.key(shortcuts::keys(command)[0].event());
                settle(&mut rt);
            } else {
                right_click_file(&mut rt, start);
                if drawn(&rt).iter().flatten().all(|(l, ..)| l != label) {
                    // Not offered for this selection: nothing to pick.
                    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
                    settle(&mut rt);
                } else {
                    pick_choice(&mut rt, "file-menu", label);
                }
            }
            let priorities: Vec<Priority> = rt.state.pane.details.as_ref().map(|d| d.files.iter().map(|f| f.priority).collect()).unwrap_or_default();
            (probe.commands(), shown.all(), priorities, rt.state.torrents.len())
        };
        let (picked, keyed) = (effect(false), effect(true));
        prop_assert_eq!(&picked, &keyed, "{:?} keyed or picked", command);
        // Never the torrent: ⌘⌫ with a file focused moves files, it doesn't Delete the torrent.
        prop_assert_eq!(keyed.3, 1);
        prop_assert!(keyed.0.iter().all(|(_, c)| !matches!(c, TorrentCommand::Delete | TorrentCommand::Remove)));
        // Move to Trash moves only the selected files on disk, and is nothing with none (#276).
        if command == OnTorrents::Delete {
            let there: Vec<usize> = (start..start + len).filter(|i| missing != Some(*i)).collect();
            let sent: Vec<&Vec<usize>> = keyed.0.iter().filter_map(|(_, c)| match c {
                TorrentCommand::TrashFiles { files } => Some(files),
                _ => None,
            }).collect();
            let want: Vec<&Vec<usize>> = if there.is_empty() { Vec::new() } else { vec![&there] };
            prop_assert_eq!(sent, want);
        }
    }
}

/// Each file command's keys are its own in the file list: the key the file menu shows beside it is
/// the one that runs it there, and no other file command's.
#[test]
fn the_file_menu_and_the_keys_share_one_list() {
    use crate::commands::OnFiles;
    for item in OnFiles::ALL {
        for key in item.spec().keys {
            let pressed: Vec<OnFiles> =
                OnFiles::ALL.into_iter().filter(|c| c.spec().keys.iter().any(|k| k.matches(&key.event()))).collect();
            assert_eq!(pressed, [item], "{key:?}");
        }
    }
}

/// With the file list focused, Open and Reveal go to the selected file, not the torrent: the path of
/// the file in its folder (or the torrent's own location for a single file).
#[test]
fn open_and_reveal_with_a_file_focused_go_to_that_file() {
    let service = album([false; 3], [false; 3], None);
    let mut rt = selected(service, 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    rt.key(shortcuts::keys(OnTorrents::Open)[0].event());
    rt.key(shortcuts::keys(OnTorrents::Reveal)[0].event());
    settle(&mut rt);
    let file = folder.join(NAMES[1]);
    assert_eq!(shown.all(), [(file.clone(), Show::Open), (file, Show::Reveal)]);
}

/// Open and Reveal are offered by the file menu only while the file is on disk as the menu opens (#307):
/// a file deleted since the service last looked isn't offered, and its shortcut does nothing; one
/// there is, and the menu once open keeps what it offered.
#[test]
fn the_file_menu_offers_open_and_reveal_only_for_a_file_on_disk_now() {
    let mut rt = selected(album([false; 3], [false; 3], None), 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let file = rt.state.pane.details.as_ref().unwrap().location.join(NAMES[1]);
    let labels = |rt: &Runtime<Phantom>| drawn(rt).into_iter().flatten().map(|(l, ..)| l).collect::<Vec<_>>();
    let close = |rt: &mut Runtime<Phantom>| {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(rt);
    };

    right_click_file(&mut rt, 1);
    assert!(labels(&rt).starts_with(&["Open".to_owned(), REVEAL.to_owned()]), "there: {:?}", labels(&rt));
    shown.lose(&file);
    settle(&mut rt);
    assert!(labels(&rt).contains(&"Open".to_owned()), "an open menu isn't looked at again");
    close(&mut rt);

    right_click_file(&mut rt, 1);
    assert!(!labels(&rt).iter().any(|l| l == "Open"), "gone: {:?}", labels(&rt));
    assert!(labels(&rt).contains(&REVEAL.to_owned()), "its folder is shown instead (`tests::reveal_destination`)");
    assert!(labels(&rt).contains(&"Priority".to_owned()), "the rest stays");
    close(&mut rt);

    rt.key(shortcuts::keys(OnTorrents::Open)[0].event());
    settle(&mut rt);
    assert_eq!(shown.all(), [], "Open's shortcut does nothing for a file that's gone");
    rt.key(shortcuts::keys(OnTorrents::Reveal)[0].event());
    settle(&mut rt);
    let folder = file.parent().expect("a folder").to_owned();
    assert_eq!(shown.all(), [(folder, Show::Open)], "Reveal's shortcut opens the folder of a file that's gone");

    shown.restore(&file);
    rt.key(shortcuts::keys(OnTorrents::Open)[0].event());
    settle(&mut rt);
    assert_eq!(shown.all().last(), Some(&(file, Show::Open)), "back, it opens");
}

/// ⌫ is no file command's, and with the file list focused it isn't the torrent's Remove either (#1794).
#[test]
fn remove_key_in_the_file_list_does_nothing() {
    let service = album([false; 3], [false; 3], None);
    let probe = service.probe();
    let mut rt = selected(service, 0, 1);
    rt.key(shortcuts::keys(OnTorrents::Remove)[0].event());
    settle(&mut rt);
    assert_eq!((probe.commands(), rt.state.torrents.len()), (vec![], 1));
}

/// The torrent list keeps ⌘⌫ for torrents: the same key deletes the torrent when it has focus.
#[test]
fn the_same_key_deletes_the_torrent_when_the_torrent_list_has_focus() {
    let service = album([false; 3], [false; 3], None);
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    rt.key(shortcuts::keys(OnTorrents::Delete)[0].event());
    settle(&mut rt);
    assert_eq!(probe.commands(), [(vec![1], TorrentCommand::Delete)]);
}

/// #276: Move to Trash of a selection where one file isn't on disk (deleted by hand) moves only
/// those that are, and its notice counts those.
#[test]
fn move_to_trash_of_a_mixed_selection_moves_only_the_files_on_disk() {
    let service = album([false; 3], [true; 3], Some(1));
    let probe = service.probe();
    let mut rt = selected(service, 0, 3);
    rt.key(shortcuts::keys(OnTorrents::Delete)[0].event());
    for _ in 0..30 {
        settle(&mut rt);
    }
    let sent: Vec<TorrentCommand> =
        probe.commands().into_iter().map(|(_, c)| c).filter(|c| matches!(c, TorrentCommand::TrashFiles { .. })).collect();
    assert_eq!(sent, [TorrentCommand::TrashFiles { files: vec![0, 2] }]);
    let told = rt.state.bar.newest().map(|n| n.short.to_string());
    assert_eq!(told.as_deref(), Some(concat!("Moved 2 files to the ", client::trash!())));
}

/// #276, the user's steps: a file downloaded, set Off, then moved to the Trash shows none of it,
/// and its menu offers no Move to Trash (nor Open). Set Normal again, it's downloaded from nothing,
/// not Missing files. That's a priority change on the stack (#1032): Edit ▸ Undo names it, and ⌘Z
/// sets the file Off again, the new download staying at its path. ⌘Z again (ADR 0015's Q3, amended):
/// the new download, the torrent's own, goes to the Trash, the old copy comes back, and the priority it
/// remembered, Off, is restored.
#[test]
fn a_file_set_off_and_moved_to_the_trash_shows_none_and_its_undo_puts_the_old_copy_back() {
    let service = album([true, false, false], [true; 3], None);
    let probe = service.probe();
    let mut rt = selected(service, 0, 1);
    let file = |rt: &Runtime<Phantom>| rt.state.pane.details.as_ref().unwrap().files[0].clone();
    assert_eq!(file(&rt).progress_bytes, Some(10 * MIB));
    rt.key(shortcuts::keys(OnTorrents::Delete)[0].event());
    for _ in 0..10 {
        settle(&mut rt);
    }
    let gone = file(&rt);
    assert!(!gone.on_disk && gone.progress_bytes == Some(0), "in the Trash, it shows none of it: {gone:?}");
    right_click_file(&mut rt, 0);
    let menu: Vec<String> = drawn(&rt).into_iter().flatten().map(|(label, ..)| label).collect();
    // Placed elsewhere, it would only change where its torrent looks for it (#358).
    assert_eq!(menu, [REVEAL, "Rename…", "Move to Folder…", "Copy", "Priority"], "nothing to trash or open, its folder to show");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    tap(&mut rt, "files/viewport/rows/0/priority");
    for _ in 0..10 {
        settle(&mut rt);
    }
    let again = file(&rt);
    assert!(
        again.on_disk && !again.missing && again.progress_bytes.is_some_and(|had| had < 10 * MIB),
        "downloaded from nothing: {again:?}"
    );
    assert_ne!(rt.state.torrents.iter().find(|t| t.id == 1).unwrap().status, proto::Status::MissingFiles);
    assert_eq!(crate::changes::menu_title(&rt.state), "Undo Priority Change");
    rt.key(shortcuts::keys(InApp::Undo)[0].event());
    for _ in 0..200 {
        settle(&mut rt);
    }
    let off = file(&rt);
    assert_eq!((off.priority, off.on_disk), (Priority::Off, true), "Off again, the new download where it is: {off:?}");
    assert_eq!(crate::changes::menu_title(&rt.state), concat!("Undo Move to ", client::trash!()));
    rt.key(shortcuts::keys(InApp::Undo)[0].event());
    for _ in 0..200 {
        settle(&mut rt);
    }
    let back = file(&rt);
    assert_eq!((back.priority, back.on_disk), (Priority::Off, true), "the priority it had: {back:?}");
    assert_eq!(back.progress_bytes, Some(10 * MIB), "the old copy is back: {back:?}");
    let told = rt.state.bar.newest().map(|n| n.short.to_string()).unwrap_or_default();
    assert!(!told.contains("Couldn't"), "{told}");
    assert!(probe.commands().iter().all(|(_, c)| !matches!(c, TorrentCommand::Check)), "the service checks it itself");
}

/// #276: an album file set Off, deleted by hand, shows 0 % once it's let go of, and still does when
/// it's put back by hand: the service has let go of its pieces, and a check finds them again. A
/// named test, as a pinned generated seed goes stale once the strategy changes shape.
#[test]
fn an_off_file_deleted_by_hand_and_put_back_shows_none_of_it() {
    use crate::service::DiskChange;
    let service = album([true, false, false], [true; 3], None);
    let disk = service.disk();
    let mut rt = selected(service, 0, 1);
    let file = |rt: &Runtime<Phantom>| rt.state.pane.details.as_ref().unwrap().files[0].clone();
    assert_eq!(file(&rt).progress_bytes, Some(10 * MIB), "set Off, it still has what it had");
    disk.change(DiskChange::FilesDeleted { id: 1, files: vec![0] });
    for _ in 0..10 {
        settle(&mut rt);
    }
    let gone = file(&rt);
    assert!(!gone.on_disk && gone.progress_bytes == Some(0), "deleted: {gone:?}");
    disk.change(DiskChange::FilesPutBack { id: 1, files: vec![0] });
    for _ in 0..10 {
        settle(&mut rt);
    }
    let back = file(&rt);
    assert!(back.on_disk && back.progress_bytes == Some(0), "put back: let go of till a check: {back:?}");
}

/// What a double-click on file row `row` does.
fn double_click_file(rt: &mut Runtime<Phantom>, row: usize) {
    let (x, y) = rt.find(&format!("files/viewport/rows/{row}/path")).unwrap_or_else(|| panic!("no file row {row}"));
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(rt);
}

fn press_return(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(rt);
}

/// As in the torrent list, a double-click on a file opens it, selecting it first.
#[test]
fn a_double_click_on_a_file_opens_it() {
    let mut rt = selected(album([false; 3], [false; 3], None), 0, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    double_click_file(&mut rt, 1);
    assert_eq!(shown.all(), [(folder.join(NAMES[1]), Show::Open)]);
    assert!(rt.state.pane.files.is_selected("1") && !rt.state.pane.files.is_selected("0"), "the file clicked is the selection");
}

/// As in the torrent list, Return opens the selected file.
#[test]
fn return_in_the_files_list_opens_the_selected_file() {
    let mut rt = selected(album([false; 3], [false; 3], None), 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    press_return(&mut rt);
    assert_eq!(shown.all(), [(folder.join(NAMES[1]), Show::Open)], "the file, never the torrent");
}

/// A field keeps its Return: with a file selected, Return in the rename field opens nothing (it went
/// to the field, which still has the focus).
#[test]
fn return_in_a_field_does_not_open_the_selected_file() {
    let mut rt = selected(album([false; 3], [false; 3], None), 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    row_pick(&mut rt, 1, "Rename");
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("rename-field")), "the field has the focus");
    press_return(&mut rt);
    assert_eq!(shown.all(), [], "Return went to the field");
}

/// Open acts on every selected file: Return opens each, one open apiece, and not the torrent.
#[test]
fn return_with_several_files_selected_opens_each() {
    let mut rt = selected(album([false; 3], [false; 3], None), 0, 2);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    assert_eq!(crate::model::selected_files(&rt.state.pane).len(), 2, "two files selected");
    press_return(&mut rt);
    assert_eq!(shown.all(), [(folder.join(NAMES[0]), Show::Open), (folder.join(NAMES[1]), Show::Open)]);
    assert_eq!(shown.calls().len(), 2, "one open each");
}

/// Of several selected files one that isn't on disk is skipped, and says nothing; the others open.
#[test]
fn several_files_selected_open_those_on_disk_and_skip_the_rest() {
    let mut rt = selected(album([false; 3], [false; 3], None), 0, 2);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    shown.lose(&folder.join(NAMES[0]));
    press_return(&mut rt);
    assert_eq!(shown.all(), [(folder.join(NAMES[1]), Show::Open)], "the one on disk");
    assert_eq!(super::notice(&rt), None, "and nothing said");
}

/// Open is for what's on disk: a file that isn't, double-clicked or at Return, does nothing.
#[test]
fn a_file_not_on_disk_is_not_opened_by_a_double_click_or_return() {
    let mut rt = selected(album([false; 3], [false; 3], None), 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let file = rt.state.pane.details.as_ref().unwrap().location.join(NAMES[1]);
    shown.lose(&file);
    press_return(&mut rt);
    double_click_file(&mut rt, 1);
    assert_eq!(shown.all(), [], "nothing opened");
    assert_eq!(super::notice(&rt), None, "and nothing said");
}

/// A file too big for its drive says just "Too big" in the Progress column, which would cut the whole
/// sentence, and the whole reason (the drive's limit too) on hover (#1157).
#[test]
fn a_file_too_big_for_its_drive_says_too_big_and_its_reason_on_hover() {
    let big = File {
        original: None,
        index: 0,
        path: NAMES[0].into(),
        size_bytes: 5 * 1024 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: Some(u64::from(u32::MAX)),
    };
    let service = MemoryService::new().with_torrents(vec![torrent(1, "Album")]).with_files(1, vec![big]);
    let mut rt = selected(service, 0, 1);
    settle(&mut rt);
    let cell = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Too big")).expect("a Too big cell");
    assert_eq!(cell.help.as_deref(), Some("Too big for this drive (over 4 GiB)"));
}

/// Moving the selection in the file list with the keys draws the focus on the selected row only: no
/// ring around the list itself, which the pane's edge clips down to a line across the top of the
/// list. As the torrent list does, where the selected row shows the focus.
#[test]
fn the_file_list_has_no_ring_of_its_own_while_the_keys_move_its_selection() {
    let mut rt = selected(album_of([Priority::Normal; 3], [false; 3], None), 0, 1);
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    settle(&mut rt);
    // A ring is a border over a whole list's size (a row is 56 px tall at this scale); the rows' outlines are not.
    let rings: Vec<_> =
        rt.instances.iter().filter(|q| q.params[0] > 0.0 && q.border[3] > 0.4 && q.rect[3] > 100.0).map(|q| q.rect).collect();
    assert!(rings.is_empty(), "rings drawn around more than a row: {rings:?}");
}

/// A path too long for the File column is shown as `paths::path` shows one: cut in pairs of segments, its
/// first and last whole, the whole path on disk (below the torrent's folder) on hover, in
/// the list's own font and row. Wide enough, it's whole, still with the whole path on hover (#1250).
#[test]
fn a_long_path_in_the_files_list_is_cut_and_is_whole_on_hover() {
    const LONG: &str = "Season 01/Extras and bonus material from the collector's edition box set/Interviews/Director.mkv";
    let file = |index: usize, path: &str| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: 100 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let service = MemoryService::new()
        .with_torrents(vec![torrent(1, "Series")])
        .with_files(1, vec![file(0, LONG), file(1, "Season 01/Episode 1.mkv")]);
    let mut rt = selected(service, 0, 1);
    let whole = rt.state.pane.details.as_ref().unwrap().location.join(LONG).display().to_string();
    let cell = |rt: &Runtime<Phantom>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("file-path") && e.path.contains("rows/0/"))
            .expect("the path, by paths::path")
    };
    for (w, cut) in [(640.0, true), (2400.0, false)] {
        rt.set_viewport((w, 600.0), 2.0);
        for _ in 0..3 {
            settle(&mut rt);
        }
        let shown = cell(&rt);
        let text = shown.text.clone().unwrap_or_default();
        assert_eq!(shown.help.as_deref(), Some(whole.as_str()), "{w}: the whole path on hover");
        if cut {
            assert!(
                text.contains('…') && text.starts_with("Season 01/") && text.ends_with("/Director.mkv"),
                "{w}: cut between its first folder and its name: {text:?}"
            );
        } else {
            assert_eq!(text, LONG, "{w}: whole where it fits");
        }
    }
}

//! The command palette (#33) and the command list's places, driven as a person would against the
//! fake: ⌘P opens it over the window with the commands available for the selection, the same the
//! row menu offers, and the app's; typing filters; ↑ ↓ move; Return runs, Escape closes. And the
//! row menu: as wide as its widest item, inside the window, an icon on every item.

use proto::{TorrentCommand, TorrentId};
use rune::{Key, KeyEvent, Mods};

use super::grounds::{main_window, settings_window};
use super::*;
use crate::commands::{Command, InApp, OnTorrents};
use crate::model::palette::{Host, row_key};
use crate::style::reload::BOTH;
use crate::style::styles;
use crate::tests::progress::in_style;

fn press<S: 'static>(rt: &mut Runtime<S>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn cmd_p(rt: &mut Runtime<Phantom>) {
    rt.key(shortcuts::keys(InApp::Palette)[0].event());
    settle(rt);
}

fn type_text<S: 'static>(rt: &mut Runtime<S>, text: &str) {
    for c in text.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    settle(rt);
}

/// What the open palette draws, in order: each command's label and the key shown beside it; with
/// nothing typed, the commands above Settings' places and settings, which [`drawn_rows`] adds.
fn drawn_palette(rt: &Runtime<Phantom>) -> Vec<(String, Option<String>)> {
    drawn_rows(rt, rt.state.palette.query.text.trim().is_empty())
}

/// [`drawn_palette`] with Settings' entries too when `only_commands` is false.
fn drawn_rows(rt: &Runtime<Phantom>, only_commands: bool) -> Vec<(String, Option<String>)> {
    let elements = rt.elements();
    let Some(panel) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("palette-panel")) else { return Vec::new() };
    let inside = format!("{}/", panel.path);
    let rows: Vec<&rune::ElementInfo> =
        elements.iter().filter(|e| !e.exiting && e.role == "option" && e.path.starts_with(&inside)).collect();
    // Settings' own entries (its places and settings) come last, in the box under their heading.
    let heading = |e: &&rune::ElementInfo| e.role == "heading" && e.label.as_deref() == Some("Settings") && e.path.starts_with(&inside);
    let settings = elements.iter().find(heading).map(|h| h.path[..h.path.rfind('/').expect("in a box") + 1].to_owned());
    let settings = |row: &rune::ElementInfo| settings.as_deref().is_some_and(|s| row.path.starts_with(s));
    rows.iter()
        .filter(|row| !only_commands || !settings(row))
        .map(|row| {
            let below = format!("{}/", row.path);
            let hint =
                elements.iter().find(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("hint")).and_then(|c| c.text.clone());
            // Every command has its icon but the priorities, which have none (the file menu marks the
            // current one with a check).
            let icon = elements.iter().any(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("icon"));
            let priority = matches!(row.label.as_deref(), Some("Priority: High" | "Priority: Normal" | "Priority: Low" | "Priority: Off"));
            // A setting or a choice has none: its place and value take the room.
            let setting = elements.iter().any(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("place"));
            // Nor has one that opens the columns, or shows a tab of the details.
            let opens = row.label.as_deref().is_some_and(|l| {
                l.ends_with("has choices") || matches!(l, "Show Files" | "Show Info") || l == client::display::app::columns()
            });
            if !setting && !opens && rt.state.palette.sub.is_none() && !settings(row) {
                assert_eq!(icon, !priority, "{:?} has its icon, a priority has none", row.label);
            }
            (row.label.clone().expect("a row has its label"), hint)
        })
        .collect()
}

pub(super) fn labels(rt: &Runtime<Phantom>) -> Vec<String> {
    drawn_rows(rt, false).into_iter().map(|(l, _)| l).collect()
}

/// The palette's field has the focus.
fn field_focused(rt: &Runtime<Phantom>) -> bool {
    rt.elements().iter().any(|e| e.focused && !e.exiting && e.path.contains("palette-field"))
}

/// Selects torrent `id` alone, its details in.
pub(super) fn select(rt: &mut Runtime<Phantom>, id: TorrentId) {
    tap(rt, &format!("rows/{id}"));
    settle(rt);
}

/// Off macOS, Ctrl+P opens it, as Rune reports that key: Control, the primary modifier.
#[test]
#[cfg(not(target_os = "macos"))]
fn ctrl_p_opens_the_palette() {
    let mut rt = app(with_an_album());
    rt.key(KeyEvent { key: Key::Command('p'), mods: Mods { cmd: true, ctrl: true, ..Mods::default() } });
    settle(&mut rt);
    assert!(rt.state.palette.is_open(), "Ctrl+P");
    assert!(field_focused(&rt), "typing goes to its field");
}

/// ⌘P lists what the row menu offers the selection, worded the same, with the same keys, then the
/// app's own: for one torrent, for every torrent (⌘A), and for none.
#[test]
fn the_palette_lists_what_the_row_menu_offers_and_the_apps_commands() {
    let mut rt = app(with_an_album());
    let app_commands = || {
        vec![
            ("Add file…".to_owned(), Some(shortcuts::shown("⇧⌘A"))),
            ("Sort by…, has choices".to_owned(), None),
            (client::display::app::columns().to_owned(), None),
            ("Zoom In".to_owned(), Some(shortcuts::shown("⌘+"))),
            ("Zoom Out".to_owned(), Some(shortcuts::shown("⌘-"))),
        ]
    };
    for selection in ["one", "all"] {
        select(&mut rt, 1);
        if selection == "all" {
            rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
            settle(&mut rt);
        }
        right_click_row(&mut rt, 1);
        let menu: Vec<(String, Option<String>)> = generated::menu_hints(&rt, "row-menu");
        press(&mut rt, Key::Escape);
        cmd_p(&mut rt);
        assert!(rt.state.palette.is_open() && field_focused(&rt), "{selection}: open, its field focused");
        // Move to ▸ is one Move to… here, whose folders are a second step.
        let mut want: Vec<(String, Option<String>)> = Vec::new();
        for (label, hint) in menu {
            if label == "Copy" {
                // Copy ▸ is a command each in the palette (#87), the magnet link with its key.
                let magnet = if selection == "all" { "Copy magnet links" } else { "Copy magnet link" };
                let key = Some(shortcuts::keys(OnTorrents::CopyMagnet)[0].hint());
                want.extend([
                    ("Copy name".to_owned(), None),
                    ("Copy path".into(), None),
                    ("Copy info hash".into(), None),
                    (magnet.into(), key),
                ]);
                continue;
            }
            if label != "Move to" {
                want.push((label, hint));
                continue;
            }
            want.push(("Move to…".into(), None));
        }
        want.extend(app_commands());
        assert_eq!(drawn_palette(&rt), want, "{selection}");
        press(&mut rt, Key::Escape);
    }
    rt.update(|s, _| s.table.clear_selection());
    settle(&mut rt);
    cmd_p(&mut rt);
    assert_eq!(drawn_palette(&rt), app_commands(), "nothing selected: only the app's");
}

/// Typing keeps the commands whose name has its letters in order, the best first: "ren" puts
/// Rename… on top, and a text nothing has lists none.
#[test]
fn typing_filters_by_name_best_first() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let all: Vec<String> = drawn_palette(&rt).into_iter().map(|(l, _)| l).collect();
    type_text(&mut rt, "ren");
    let listed = labels(&rt);
    assert_eq!(listed.first().map(String::as_str), Some("Rename…"));
    let matching: Vec<&String> = all.iter().filter(|l| crate::model::palette::name_score("ren", l).is_some()).collect();
    assert_eq!(listed.len(), matching.len(), "every match and only those: {listed:?}");
    assert!(listed.iter().all(|l| matching.contains(&l)));
    type_text(&mut rt, "zzz");
    assert!(labels(&rt).is_empty());
    assert!(rt.find("empty").is_some(), "it says nothing matches");
}

/// ↓ and ↑ move the highlight and wrap around at the ends: ↑ on the first goes to the last, ↓ on the
/// last to the first; typing puts it back on the first.
#[test]
fn the_arrows_move_the_highlight_and_wrap_around_at_the_ends() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let n = labels(&rt).len();
    assert!(n >= 3);
    let rows: Vec<String> = (0..n).map(row_key).collect();
    let highlighted = |rt: &Runtime<Phantom>| {
        let elements = rt.elements();
        let at = crate::model::palette::highlighted(&rt.state);
        let key = row_key(at);
        let hover = elements.iter().find(|e| e.key.as_deref() == Some(key.as_str())).map(|e| e.fill);
        (at, rows.iter().filter(|row| elements.iter().any(|e| e.key.as_deref() == Some(row.as_str()) && Some(e.fill) == hover)).count())
    };
    assert_eq!(highlighted(&rt), (0, 1), "the first, alone");
    press(&mut rt, Key::Up);
    assert_eq!(highlighted(&rt), (n - 1, 1), "↑ on the first goes to the last");
    press(&mut rt, Key::Down);
    assert_eq!(highlighted(&rt), (0, 1), "↓ on the last goes to the first");
    for i in 1..n {
        press(&mut rt, Key::Down);
        assert_eq!(highlighted(&rt), (i, 1));
    }
    press(&mut rt, Key::Down);
    assert_eq!(highlighted(&rt).0, 0, "round again");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Up);
    assert_eq!(highlighted(&rt).0, 0);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_eq!(highlighted(&rt).0, n - 2);
    type_text(&mut rt, "c");
    assert_eq!(highlighted(&rt).0, 0, "typing goes back to the first");
}

/// With files selected in the details pane's Files list, the palette also lists the file commands,
/// worded as the file menu words them, between the torrent's and the app's; with none selected, it
/// doesn't.
#[test]
fn the_palette_lists_the_selected_files_commands_as_the_file_menu_words_them() {
    let file = |index, path: &str| proto::File {
        original: None,
        index,
        path: path.into(),
        size_bytes: 100 * MIB,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    let service = MemoryService::new()
        .with_torrents(vec![torrent(1, "Album")])
        .with_files(1, vec![file(0, "01 Intro.flac"), file(1, "02 Song.flac")]);
    let mut rt = app(service);
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let without: Vec<String> = drawn_palette(&rt).into_iter().map(|(l, _)| l).collect();
    assert!(
        !without.iter().any(|l| l.starts_with("Priority") || l == concat!("Move to ", client::trash!())),
        "no file selected: {without:?}"
    );
    press(&mut rt, Key::Escape);

    tap(&mut rt, "files/viewport/rows/0");
    settle(&mut rt);
    let (x, y) = rt.find("files/viewport/rows/0/path").expect("a file row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    // Every item of the file menu, the priorities (menuitemcheckbox) too, with its key.
    let elements = rt.elements();
    let file_menu: Vec<(String, Option<String>)> = elements
        .iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem") && e.path.contains("file-menu"))
        .filter_map(|item| {
            let label = item.label.clone()?;
            let inside = format!("{}/", item.path);
            let hint = elements.iter().filter(|e| e.path.starts_with(&inside)).filter_map(|e| e.text.clone()).find(|t| *t != label);
            Some((label, hint))
        })
        .collect();
    drop(elements);
    let wording: Vec<&str> = file_menu.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(wording, ["Open", REVEAL, "Rename…", "Move to Folder…", "Copy", "Priority", concat!("Move to ", client::trash!())]);
    press(&mut rt, Key::Escape);

    cmd_p(&mut rt);
    let drawn = drawn_palette(&rt);
    // The app's are the last five.
    let torrent_commands = without.len() - 5;
    let files: Vec<(String, Option<String>)> = drawn[torrent_commands..drawn.len() - 5].to_vec();
    // The palette has no heading over the priorities, so each item names what it sets.
    let in_palette: Vec<(String, Option<String>)> = file_menu
        .iter()
        .flat_map(|(l, k)| match l.as_str() {
            // The menu's Priority ▸ is the palette's four, listed only once typed.
            "Priority" => Vec::new(),
            // Copy ▸ is a command each in the palette (#87), the path with ⌘C.
            "Copy" => vec![
                ("Copy file name".to_owned(), None),
                ("Copy file path".to_owned(), Some(shortcuts::keys(crate::commands::OnFiles::CopyPath)[0].hint())),
            ],
            _ => vec![(l.clone(), k.clone())],
        })
        .collect();
    assert_eq!(files, in_palette, "the file commands, as the file menu has them but for the priorities, before the app's");
    // Each priority is found by its own word, and "priority" finds all four; "high" is no longer a
    // word for Normal.
    let priorities = ["Priority: High", "Priority: Normal", "Priority: Low", "Priority: Off"];
    for (query, wanted) in [
        ("priority", &priorities[..]),
        ("high", &priorities[..1]),
        ("normal", &priorities[1..2]),
        ("low", &priorities[2..3]),
        ("off", &priorities[3..]),
    ] {
        type_text(&mut rt, query);
        let found = labels(&rt);
        for p in priorities {
            assert_eq!(found.iter().any(|l| l == p), wanted.contains(&p), "{query:?} and {p:?}: {found:?}");
        }
        for _ in query.chars() {
            press(&mut rt, Key::Backspace);
        }
    }
    assert_eq!(drawn.get(drawn.len() - 5).map(|(l, _)| l.as_str()), Some("Add file…"));
    type_text(&mut rt, &format!("move to {}", client::display::TRASH.to_lowercase()));
    assert!(labels(&rt).iter().any(|l| l == concat!("Move to ", client::trash!())), "filtering finds a file command: {:?}", labels(&rt));
    press(&mut rt, Key::Enter);
    assert!(!rt.state.palette.is_open());
    let priorities: Vec<proto::Priority> = rt.state.pane.details.as_ref().expect("details").files.iter().map(|f| f.priority).collect();
    assert_eq!(priorities, [proto::Priority::Off, proto::Priority::Normal], "Move to Trash ran on the selected file only");
}

/// #1745: in every style, either window, whatever its size, a text nothing matches leaves "No command matches"
/// whole in the list's box, a torrent's name in it or not; and the rows are back as they were once it's gone.
#[test]
fn no_command_matches_is_read_whole() {
    fn holds<S: Host>(mut rt: Runtime<S>, window: &str) {
        let drawn = |rt: &Runtime<S>, wanted: fn(&rune::ElementInfo) -> bool| -> Vec<[f32; 4]> {
            rt.elements().iter().filter(|e| !e.exiting && wanted(e)).map(|e| e.rect).collect()
        };
        for size in [(960.0, 600.0), (640.0, 320.0)] {
            rt.set_viewport(size, 2.0);
            rt.update(|s, _| crate::model::palette::open(s));
            // Phantom Thieves' sheet comes by the clock, which settling leaves alone.
            wait(&mut rt, 0.5);
            settle(&mut rt);
            let rows = |rt: &Runtime<S>| drawn(rt, |e| e.role == "option").iter().map(|r| r.map(f32::round)).collect::<Vec<_>>();
            let before = rows(&rt);
            assert!(!before.is_empty(), "{window}, {size:?}: opened with rows");
            for typed in ["qwerty", "debian qwerty"] {
                let at = format!("{window}, {size:?}, {typed:?}");
                type_text(&mut rt, typed);
                assert_eq!(rows(&rt).len(), 0, "{at}");
                let [[_, text, _, high]] = drawn(&rt, |e| e.text.as_deref() == Some("No command matches"))[..] else {
                    panic!("{at}: said once")
                };
                let [[_, list, _, tall]] = drawn(&rt, |e| e.key.as_deref() == Some("scroll") && e.path.contains("palette-panel"))[..]
                else {
                    panic!("{at}: one list")
                };
                assert!(high > 0.0 && text >= list && text + high <= list + tall, "{at}: {text}+{high} in {list}+{tall}");
                assert!(list + tall <= size.1, "{at}: the list ends at {}", list + tall);
                for _ in typed.chars() {
                    rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
                }
                settle(&mut rt);
                assert_eq!(rows(&rt), before, "{at}: typed and deleted");
            }
            press(&mut rt, Key::Escape);
        }
    }
    for style in styles().iter().chain(crate::style::begun()).copied() {
        let debian = |s: &mut Phantom| s.service = Box::new(MemoryService::new().with_torrents(vec![torrent(0, "debian")]));
        holds(main_window(debian, style), &format!("{}'s main window", style.name()));
        holds(settings_window(crate::model::settings::open, style), &format!("{}'s Settings", style.name()));
    }
}

/// The palette is never narrower than its minimum, and anchored on its left: when a long command
/// widens it (Undo names what it takes back), or a filter narrows it again, only its right edge moves.
#[test]
fn the_palette_has_a_minimum_width_and_widens_to_the_right() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]));
    let panel = |rt: &Runtime<Phantom>| {
        rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some("palette-panel")).expect("the palette").rect
    };
    select(&mut rt, 0);
    cmd_p(&mut rt);
    let narrow = panel(&rt);
    assert!(narrow[2] >= 400.0, "a minimum width: {}", narrow[2]);
    press(&mut rt, Key::Escape);
    rt.update(|s, _| s.table.clear_selection());
    cmd_p(&mut rt);
    assert!((panel(&rt)[2] - narrow[2]).abs() < 0.5, "short lists are all the minimum wide");
    press(&mut rt, Key::Escape);

    // Another selection keeps its left edge, and a filter that leaves short commands brings it back
    // to the minimum.
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let long = panel(&rt);
    assert!((long[0] - narrow[0]).abs() < 0.5, "its left edge stays: {} against {}", long[0], narrow[0]);
    assert!(long[0] + long[2] <= 960.0 - 16.0 + 0.5, "it stays inside the window, 16 from its side: {long:?}");
    type_text(&mut rt, "copy");
    let again = panel(&rt);
    assert!((again[2] - narrow[2]).abs() < 0.5, "filtered to short commands, back at the minimum: {}", again[2]);
    assert!((again[0] - narrow[0]).abs() < 0.5, "its left edge stays");
}

/// A menu is never narrower than 280 points, however short its items, so it doesn't change width
/// from one menu to the next.
#[test]
fn a_short_menu_keeps_its_minimum_width() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    rt.update(|s, _| s.pane.files.select("0"));
    settle(&mut rt);
    let (x, y) = rt.find("files/viewport/rows/0/path").expect("a file row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    let rect = rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some("file-menu-menu")).expect("the menu").rect;
    assert!((rect[2] - 280.0).abs() < 0.5, "280 wide: {}", rect[2]);
}

/// Return runs the highlighted command on the selection and closes the palette: Pause pauses the
/// selected torrent, and only it.
#[test]
fn return_runs_the_highlighted_command() {
    let service = with_an_album();
    let probe = service.probe();
    let mut rt = app(service);
    select(&mut rt, 1);
    cmd_p(&mut rt);
    type_text(&mut rt, "pause");
    assert_eq!(labels(&rt).first().map(String::as_str), Some("Pause"));
    press(&mut rt, Key::Enter);
    assert!(!rt.state.palette.is_open(), "closed");
    assert!(probe.commands().contains(&(vec![1], TorrentCommand::Pause)), "{:?}", probe.commands());
    assert_eq!(find_torrent(&rt, 1).status, proto::Status::Paused);
    assert_eq!(find_torrent(&rt, 0).status, proto::Status::Downloading, "the other untouched");
}

/// A torrent whose files don't match has no Replace in the palette: it's asked only in the clash
/// dialog and by Resume.
#[test]
fn replace_is_not_in_the_palette_for_a_torrent_whose_files_dont_match() {
    let service = with_an_album().with_not_its_own(1, &[0]);
    let mut rt = app(service);
    select(&mut rt, 1);
    cmd_p(&mut rt);
    type_text(&mut rt, "replace");
    assert!(!labels(&rt).iter().any(|l| l == "Replace"), "{:?}", labels(&rt));
}

/// Select a torrent, ⌘P, "ren", Return: its Name cell is the field, focused, with its name; a name
/// typed and Return renames it.
#[test]
fn rename_from_the_palette_opens_the_name_field_of_the_selected_torrent() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    type_text(&mut rt, "ren");
    press(&mut rt, Key::Enter);
    assert!(!rt.state.palette.is_open());
    assert_eq!(rt.state.rename.id, Some(1));
    assert_eq!(rt.state.rename.field.text, "Album");
    assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("rename-field")), "the field has the focus");
    rt.update(|s, _| {
        s.rename.field = rune::TextEdit::new("Best of");
        s.rename.field.focused = true;
    });
    press(&mut rt, Key::Enter);
    assert_eq!(find_torrent(&rt, 1).display_name(), "Best of");
}

/// Rename… opens in the details pane's header: the palette lists it while one torrent is
/// selected, the Name column hidden too, and opens the field there.
#[test]
fn the_palette_has_rename_with_the_name_column_hidden() {
    let mut rt = app(with_an_album());
    rt.update(|s, _| {
        s.prefs.kept.hidden.insert(crate::model::layout::Column::Name);
    });
    settle(&mut rt);
    select(&mut rt, 1);
    cmd_p(&mut rt);
    type_text(&mut rt, "ren");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.rename.id, Some(1));
    assert!(rt.find("rename-field").is_some(), "the field, in the header");
}

/// Escape and a click outside close it, running nothing and keeping the selection; with nothing
/// matching, Return runs nothing either.
#[test]
fn escape_a_click_outside_or_no_match_runs_nothing() {
    let service = with_an_album();
    let probe = service.probe();
    let mut rt = app(service);
    select(&mut rt, 1);
    let before = probe.commands().len();
    cmd_p(&mut rt);
    type_text(&mut rt, "zzz");
    press(&mut rt, Key::Enter);
    assert!(rt.state.palette.is_open(), "Return with nothing listed leaves it open");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.palette.is_open());
    assert_eq!(selected_torrents(&rt.state.table), [1], "Escape closed the palette only");
    cmd_p(&mut rt);
    rt.pointer_down(950.0, 530.0);
    rt.pointer_up(950.0, 530.0);
    settle(&mut rt);
    assert!(!rt.state.palette.is_open(), "a click outside closes it");
    assert_eq!(probe.commands().len(), before, "nothing ran");
}

/// With a change to take back, Undo is listed by what it takes back, as Edit ▸ Undo names it, and
/// runs it.
#[test]
fn undo_is_listed_by_what_it_takes_back() {
    let mut rt = app(with_an_album());
    select(&mut rt, 0);
    rt.key(shortcuts::keys(OnTorrents::Remove)[0].event());
    settle(&mut rt);
    cmd_p(&mut rt);
    let undo = crate::changes::menu_title(&rt.state);
    assert!(undo.starts_with("Undo ") && undo.len() > "Undo ".len(), "{undo:?}");
    assert!(drawn_palette(&rt).contains(&(undo.clone(), Some(shortcuts::shown("⌘Z")))), "{:?}", drawn_palette(&rt));
    type_text(&mut rt, "undo");
    press(&mut rt, Key::Enter);
    wait(&mut rt, 0.5);
    assert!(rt.state.torrents.iter().any(|t| t.id == 0), "the torrent is back");
}

/// Dismiss all (#1513) is listed only while there's a notice, one included; typing what it's about
/// finds it, and Return takes every notice, as the popover's button does.
#[test]
fn dismiss_all_is_listed_while_there_are_notices_and_takes_them_all() {
    let all = client::display::app::dismiss_all_notices().to_owned();
    let mut rt = app(with_an_album());
    cmd_p(&mut rt);
    assert!(!labels(&rt).contains(&all), "no notice, no entry: {:?}", labels(&rt));
    press(&mut rt, Key::Escape);
    for (count, query) in [(1, "dismiss"), (3, "notifications")] {
        for i in 0..count {
            rt.update(move |s, _| s.bar.tell(crate::notice::Notice::error(format!("Failed {i}"))));
        }
        settle(&mut rt);
        cmd_p(&mut rt);
        type_text(&mut rt, query);
        assert_eq!(labels(&rt).first(), Some(&all), "{count} notices, typed {query:?}");
        press(&mut rt, Key::Enter);
        assert!(rt.state.bar.entries().is_empty(), "every notice goes");
        assert!(!rt.state.palette.is_open(), "and the palette");
        cmd_p(&mut rt);
        assert!(!labels(&rt).contains(&all), "nothing left to dismiss");
        press(&mut rt, Key::Escape);
    }
}

/// Every label of the row menu shows whole, however long ("Delete 2 torrents (files to the
/// Trash)"): the menu is as wide as its widest item. Each item has its icon.
#[test]
fn the_row_menu_is_as_wide_as_its_widest_item() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    right_click_row(&mut rt, 1);
    let elements = rt.elements();
    let look = rt.state.looks.borrow().shown(crate::style::theme::Appearance::Dark).clone();
    for item in elements.iter().filter(|e| !e.exiting && e.role == "menuitem" && e.path.contains("row-menu")) {
        let label = item.label.clone().unwrap();
        let below = format!("{}/", item.path);
        let text = elements.iter().find(|c| c.path.starts_with(&below) && c.text.as_deref() == Some(label.as_str())).unwrap();
        let needs = look.ui.label_width(&label);
        assert!(text.rect[2] + 0.5 >= needs, "{label:?} is cut: {} of {needs}", text.rect[2]);
        assert!(elements.iter().any(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("icon")), "{label:?} has its icon");
    }
    let menu = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("row-menu-menu")).expect("the menu");
    assert!(menu.rect[2] > 280.0, "wider than the 280 points that cut Delete's label: {}", menu.rect[2]);
}

/// In the smallest window, a menu opened near the bottom moves up and shows whole, inside the window.
#[test]
fn a_row_menu_near_the_bottom_moves_up_inside_the_window() {
    let mut rt = app(with_an_album());
    rt.set_viewport((640.0, 320.0), 2.0);
    settle(&mut rt);
    select(&mut rt, 1);
    right_click_row(&mut rt, 1);
    let elements = rt.elements();
    let menu = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("row-menu-menu")).expect("the menu");
    let [x, y, w, h] = menu.rect;
    assert!(x >= 0.0 && y >= 0.0 && x + w <= 640.0 && y + h <= 320.0, "inside the window: {:?}", menu.rect);
    for item in elements.iter().filter(|e| !e.exiting && e.role == "menuitem" && e.path.contains("row-menu")) {
        let (iy, ih) = (item.rect[1], item.rect[3]);
        assert!(iy >= y - 0.5 && iy + ih <= y + h + 0.5, "{:?} shows without scrolling", item.label);
    }
}

/// Each screen shown registers the commands it offers: the torrent list every torrent command but
/// Rename…, the details pane's header Rename… and its Files list every file command while they
/// show; a screen not shown, none. The
/// default style's conformance test: a style drawing its own screens must pass it too.
#[test]
fn each_screen_shown_registers_its_commands() {
    use crate::commands::{OnFiles, OnTorrents};
    let mut rt = app(with_an_album());
    let offered = |rt: &Runtime<Phantom>| {
        (
            OnTorrents::ALL.iter().filter(|c| rt.state.mounted.offers(**c)).count(),
            OnFiles::ALL.iter().filter(|c| rt.state.mounted.offers(**c)).count(),
        )
    };
    assert_eq!(offered(&rt), (OnTorrents::ALL.len() - 1, 0), "the list, no pane");
    assert!(!rt.state.mounted.offers(OnTorrents::Rename), "no header, no Rename…");
    select(&mut rt, 1);
    assert_eq!(offered(&rt), (OnTorrents::ALL.len(), OnFiles::ALL.len()), "the list, the header and the Files list");
    press(&mut rt, Key::Escape);
    assert_eq!(offered(&rt), (OnTorrents::ALL.len() - 1, 0), "the pane closed");
}

/// A style whose details screen leaves out the Files list and the header leaves their commands
/// offered nowhere: the file menu has nothing, the palette no Rename…, only the list's torrent
/// commands and the app's.
#[test]
fn a_screen_that_registers_no_command_offers_none() {
    use crate::commands::{OnFiles, on_files};
    use crate::style::setting::{Setting, Values};
    use crate::style::{AppStyle, Built, Parent, Screens, Style, ThemeHalf};

    struct NoFiles;
    impl AppStyle for NoFiles {
        fn screens(&self, _: &Values) -> Screens {
            Screens { details: std::rc::Rc::new(|_, _, _, _| rune::el()), ..Screens::phantom() }
        }
    }

    impl Style for NoFiles {
        fn id(&self) -> &'static str {
            "no-files"
        }
        fn name(&self) -> &'static str {
            "No files"
        }
        fn settings(&self) -> &'static [Setting] {
            &[]
        }
        fn build(&self, _: &Values, parent: Parent) -> Built {
            parent(true)
        }
    }
    static NO_FILES: NoFiles = NoFiles;

    let mut rt = app(with_an_album());
    let look = ThemeHalf { style: &NO_FILES, settings: Values::defaults(&[]) };
    rt.state.looks.borrow_mut().set(crate::style::theme::Appearance::Dark, look);
    select(&mut rt, 1);
    rt.update(|s, _| s.pane.files.select("0"));
    settle(&mut rt);
    assert!(OnFiles::ALL.iter().all(|c| !rt.state.mounted.offers(*c)), "no Files list, no file command");
    assert!(on_files(&rt.state).is_empty());
    cmd_p(&mut rt);
    let listed = labels(&rt);
    assert!(listed.iter().any(|l| l == "Copy magnet link"), "the list's commands still are: {listed:?}");
    assert!(!listed.iter().any(|l| l == "Rename…"), "no header, no Rename…: {listed:?}");
}

/// Copy magnet link acts on all selected: with several selected the palette lists it as "links",
/// and running it copies every link, a line each.
#[test]
fn the_palette_offers_and_runs_copy_magnet_links_for_several_selected() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    assert!(rt.state.torrents.len() > 1, "several to select");
    cmd_p(&mut rt);
    let listed = labels(&rt);
    assert!(listed.iter().any(|l| l == "Copy magnet links"), "plural: {listed:?}");
    assert!(!listed.iter().any(|l| l == "Copy magnet link"), "not both: {listed:?}");
    type_text(&mut rt, "copy magnet links");
    press(&mut rt, Key::Enter);
    let links: Vec<String> = rt.state.torrents.iter().map(client::magnet_link).collect();
    let copied = rt.copy_request.take().expect("copied");
    assert_eq!(copied.lines().collect::<Vec<_>>(), links, "every link, a line each");
}

/// Eleven torrents asked about before they open, from the palette too: Cancel opens nothing, and
/// Open opens all eleven.
#[test]
fn the_palette_asks_before_opening_eleven_torrents() {
    let (mut rt, shown) = super::all_selected(11);
    cmd_p(&mut rt);
    type_text(&mut rt, "open");
    press(&mut rt, Key::Enter);
    assert_eq!(super::open_many_asks(&rt).as_deref(), Some("Open 11 torrents?"));
    assert_eq!(shown.calls(), [], "nothing opened yet");
    super::tap(&mut rt, "open-many-cancel");
    assert_eq!(shown.calls(), [], "Cancel opens nothing");
    cmd_p(&mut rt);
    type_text(&mut rt, "open");
    press(&mut rt, Key::Enter);
    super::tap(&mut rt, "open-many-open");
    assert_eq!(shown.calls().len(), 11, "Open opens each");
}

/// Where an open palette's heading or row is in its list: a stuck heading isn't drawn where it lies, so where
/// things are drawn doesn't tell.
pub(super) fn place_in_list(e: &rune::ElementInfo) -> (usize, bool) {
    let key = e.key.as_deref().expect("keyed");
    let n = key.rsplit('-').next().and_then(|n| n.parse().ok()).expect("numbered");
    (n, e.role != "heading")
}

/// The headings the open palette draws, in order, with the labels of the commands under each.
pub(super) fn drawn_groups(rt: &Runtime<Phantom>) -> Vec<(String, Vec<String>)> {
    let elements = rt.elements();
    let Some(panel) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("palette-panel")) else { return Vec::new() };
    let inside = format!("{}/", panel.path);
    let mut shown: Vec<&rune::ElementInfo> =
        elements.iter().filter(|e| !e.exiting && e.path.starts_with(&inside) && (e.role == "option" || e.role == "heading")).collect();
    shown.sort_by_key(|e| place_in_list(e));
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for e in shown {
        if e.role == "heading" {
            groups.push((e.label.clone().expect("a heading has its text"), Vec::new()));
        } else {
            groups.last_mut().expect("a command under a heading").1.push(e.label.clone().expect("a label"));
        }
    }
    groups
}

pub(super) fn headings(rt: &Runtime<Phantom>) -> Vec<String> {
    drawn_groups(rt).into_iter().map(|(h, _)| h).collect()
}

/// Two of the album's files selected in the Files list.
fn select_two_files(rt: &mut Runtime<Phantom>) {
    tap(rt, "files/viewport/rows/0");
    rt.key(shift(Key::Down));
    settle(rt);
}

/// The list is grouped by what the commands act on, each group under a heading naming the actual
/// selection: the torrent's name, the file's, "Phantom" for the app's; for several, their count.
#[test]
fn the_palette_groups_its_commands_under_headings_naming_the_selection() {
    let mut rt = app(with_an_album());
    cmd_p(&mut rt);
    assert_eq!(headings(&rt), ["Phantom", "Settings"], "nothing selected: the app's, then Settings'");
    press(&mut rt, Key::Escape);

    select(&mut rt, 1);
    cmd_p(&mut rt);
    assert_eq!(headings(&rt), ["Album", "Phantom", "Settings"], "one torrent, by its name");
    let groups = drawn_groups(&rt);
    assert!(groups[0].1.contains(&"Pause".to_owned()) && !groups[0].1.contains(&"Add file…".to_owned()));
    assert!(groups[1].1.contains(&"Add file…".to_owned()) && !groups[1].1.contains(&"Pause".to_owned()));
    press(&mut rt, Key::Escape);

    tap(&mut rt, "files/viewport/rows/2");
    settle(&mut rt);
    cmd_p(&mut rt);
    assert_eq!(headings(&rt), ["Album", "front.jpg", "Phantom", "Settings"], "one file, by its name, between the torrent's and the app's");
    let groups = drawn_groups(&rt);
    assert!(
        groups[1].1.contains(&concat!("Move to ", client::trash!()).to_owned())
            && !groups[0].1.contains(&concat!("Move to ", client::trash!()).to_owned())
    );
    press(&mut rt, Key::Escape);

    select_two_files(&mut rt);
    cmd_p(&mut rt);
    assert_eq!(headings(&rt), ["Album", "2 files", "Phantom", "Settings"]);
    press(&mut rt, Key::Escape);

    select(&mut rt, 1);
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    cmd_p(&mut rt);
    assert_eq!(headings(&rt).first().map(String::as_str), Some("2 torrents"), "several torrents, by count: {:?}", headings(&rt));
    assert_eq!(headings(&rt).last().map(String::as_str), Some("Settings"), "everything else last");
}

/// While filtering, a heading shows only while one of its commands still matches; the fuzzy order
/// applies within a group.
#[test]
fn a_heading_is_hidden_once_nothing_under_it_matches() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    tap(&mut rt, "files/viewport/rows/2");
    settle(&mut rt);
    cmd_p(&mut rt);
    assert_eq!(headings(&rt), ["Album", "front.jpg", "Phantom", "Settings"], "every entry, Settings' last");
    type_text(&mut rt, "add file");
    assert_eq!(headings(&rt), ["Phantom"], "only the app's command matches");
    type_text(&mut rt, "zzz");
    assert!(headings(&rt).is_empty(), "nothing matches: no heading either");
    for _ in 0..3 + 8 {
        press(&mut rt, Key::Backspace);
    }
    assert_eq!(headings(&rt), ["Album", "front.jpg", "Phantom", "Settings"], "the text cleared, all are back");
    let trash = client::display::TRASH.to_lowercase();
    type_text(&mut rt, &trash);
    assert_eq!(headings(&rt), ["front.jpg", "Album"], "the Trash commands of the file, which match best, then the torrent's");
    for _ in 0..trash.len() {
        press(&mut rt, Key::Backspace);
    }
    let (first, rest) = trash.split_at(1);
    type_text(&mut rt, &format!("move to {first}"));
    assert_eq!(headings(&rt), ["front.jpg", "Album"], "{:?}", drawn_groups(&rt));
    type_text(&mut rt, rest);
    assert_eq!(headings(&rt), ["front.jpg"], "the torrent's group has nothing left: its heading goes");
    type_text(&mut rt, "zzz");
    assert!(headings(&rt).is_empty());
}

/// ↑ and ↓ step from command to command, skipping the headings, and wrap round the ends.
#[test]
fn the_arrows_skip_headings_and_wrap() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    tap(&mut rt, "files/viewport/rows/2");
    settle(&mut rt);
    cmd_p(&mut rt);
    let groups = drawn_groups(&rt);
    assert_eq!(groups.len(), 4, "four groups, so three headings to skip over");
    let commands: Vec<String> = groups.iter().flat_map(|(_, l)| l.clone()).collect();
    let highlighted = |rt: &Runtime<Phantom>| labels(rt)[crate::model::palette::highlighted(&rt.state)].clone();
    assert_eq!(highlighted(&rt), commands[0], "the first command, under the first heading");
    for command in &commands[1..] {
        press(&mut rt, Key::Down);
        assert_eq!(highlighted(&rt), *command, "↓ lands on the next command, across a heading");
    }
    press(&mut rt, Key::Down);
    assert_eq!(highlighted(&rt), commands[0], "↓ on the last wraps to the first");
    press(&mut rt, Key::Up);
    assert_eq!(highlighted(&rt), *commands.last().unwrap(), "↑ on the first wraps to the last");
    assert_eq!(labels(&rt), commands, "the rows are the commands, in the groups' order");
}

/// Return runs the highlighted command, never a heading: arrowing from the torrent's group into the
/// file's, Return runs the file's command on the file.
#[test]
fn return_runs_the_highlighted_command_not_a_heading() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    tap(&mut rt, "files/viewport/rows/2");
    settle(&mut rt);
    cmd_p(&mut rt);
    // Listed once typed; "o" lists the torrent's and the file's commands alike.
    type_text(&mut rt, "o");
    let all = labels(&rt);
    let off = all.iter().position(|l| l == "Priority: Off").expect("the Off priority");
    assert!(off > 0, "below a torrent's: {all:?}");
    for _ in 0..off {
        press(&mut rt, Key::Down);
    }
    press(&mut rt, Key::Enter);
    assert!(!rt.state.palette.is_open());
    let priorities: Vec<Priority> = files(&rt).into_iter().map(|(_, p)| p).collect();
    assert_eq!(priorities, [Priority::Normal, Priority::Normal, Priority::Off], "Off ran on the selected file");
}

/// Return runs the command that was highlighted, not whatever the position holds by then: arrowed
/// to "Remove", and a row above it going away (the torrent starts moving, so Rename… leaves), Return
/// still removes, and never deletes.
#[test]
fn return_runs_the_highlighted_command_when_rows_above_it_go_away() {
    let service = with_an_album().moves_take(5.0);
    let probe = service.probe();
    let mut rt = app(service);
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let before = labels(&rt);
    let remove = before.iter().position(|l| l.starts_with("Remove")).expect("Remove is offered");
    assert!(before.iter().position(|l| l == "Rename…").is_some_and(|rename| rename < remove), "Rename… is above it");
    for _ in 0..remove {
        press(&mut rt, Key::Down);
    }
    let folder = proto::platform::test_path("/Films");
    rt.update(|s, _| crate::model::moving::start(s, vec![1], folder));
    settle(&mut rt);
    streamed(&mut rt, &probe);
    let after = labels(&rt);
    assert!(!after.iter().any(|l| l == "Rename…"), "a moving torrent can't be renamed: {after:?}");
    assert!(after[crate::model::palette::highlighted(&rt.state)].starts_with("Remove"), "the highlight followed Remove");
    press(&mut rt, Key::Enter);
    let sent: Vec<TorrentCommand> = probe.commands().into_iter().map(|(_, c)| c).collect();
    assert!(sent.contains(&TorrentCommand::Remove), "Remove ran: {sent:?}");
    assert!(!sent.contains(&TorrentCommand::Delete), "Delete didn't: {sent:?}");
}

/// When the highlighted command itself goes away, the highlight moves to a neighbour that's drawn,
/// and Return runs that one: never a row that wasn't highlighted.
#[test]
fn return_runs_the_row_highlighted_when_the_highlighted_command_goes_away() {
    let service = with_an_album().moves_take(5.0);
    let probe = service.probe();
    let mut rt = app(service);
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let rename = labels(&rt).iter().position(|l| l == "Rename…").expect("Rename…");
    for _ in 0..rename {
        press(&mut rt, Key::Down);
    }
    let folder = proto::platform::test_path("/Films");
    rt.update(|s, _| crate::model::moving::start(s, vec![1], folder));
    settle(&mut rt);
    streamed(&mut rt, &probe);
    let after = labels(&rt);
    let shown = after[crate::model::palette::highlighted(&rt.state)].clone();
    assert_ne!(shown, "Rename…");
    press(&mut rt, Key::Enter);
    let sent: Vec<TorrentCommand> = probe.commands().into_iter().map(|(_, c)| c).collect();
    assert!(!sent.contains(&TorrentCommand::Delete) || shown.starts_with("Delete"), "ran {shown:?}, sent {sent:?}");
}

/// ADR 0013: a command no view registered is offered nowhere. With no torrent list registering the
/// torrent commands, a selected torrent has none in the palette, and ⌫ does nothing.
#[test]
fn a_torrent_command_is_not_offered_when_the_torrent_list_is_not_registered() {
    let service = with_an_album();
    let probe = service.probe();
    let mut rt = app(service);
    select(&mut rt, 1);
    rt.update(|s, _| s.mounted.begin());
    assert!(crate::commands::on_torrents(&rt.state).is_empty());
    assert!(
        crate::model::palette::offered(&rt.state)
            .iter()
            .all(|e| !matches!(e.kind, crate::model::palette::Kind::Action(crate::commands::Command::Torrents(_))))
    );
    rt.key(shortcuts::keys(OnTorrents::Remove)[0].event());
    assert!(probe.commands().is_empty(), "⌫ ran nothing: {:?}", probe.commands());
}

/// Resting on the magnifier lists what each key does, one line each, whole and inside the window
/// at the default and the minimum size; the icon takes no focus.
#[test]
fn the_magnifier_tooltip_lists_the_keys_inside_the_window() {
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        let mut rt = app(with_an_album());
        select(&mut rt, 1);
        rt.set_viewport(size, 2.0);
        cmd_p(&mut rt);
        let at = super::generated::rect_of(&rt, "search-icon").expect("the magnifier");
        rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
        wait(&mut rt, 1.0);
        let (text, [x, y, w, h]) = rt.help_tooltip().map(|(t, r)| (t.to_owned(), r)).expect("the tooltip shows");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [
                "Run and close Return".to_owned(),
                format!("Run and keep the palette open {} Return", if cfg!(target_os = "macos") { "⇧" } else { "Shift" }),
                "Back Esc".to_owned()
            ],
            "{size:?}"
        );
        assert!(x >= 0.0 && y >= 0.0 && x + w <= size.0 && y + h <= size.1, "{size:?}: inside the window: {:?}", [x, y, w, h]);
    }
}

/// With nothing typed the palette lists every entry without trigger words: Recent, then the
/// selection's commands, then the app's, then the places and Themes, scrolling; typing filters as before.
#[test]
fn nothing_typed_lists_every_entry_recent_and_the_selection_first() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let listed = crate::model::palette::listed(&rt.state);
    assert_eq!(headings(&rt), ["Album", "Phantom", "Settings"]);
    assert_eq!(labels(&rt).len(), listed.len(), "every entry is a row");
    assert!(labels(&rt).iter().any(|l| l == "Settings…"), "a place, found by scrolling");
    assert!(!labels(&rt).iter().any(|l| l.starts_with("Keep awake")), "a switch has triggers");
    let mut seen = Vec::new();
    for e in &listed {
        assert!(!seen.contains(&e.kind), "one row each: {}", e.label);
        seen.push(e.kind.clone());
    }
}

/// The panel stops growing at the field plus ten lines however tall the window, scrolls past
/// that, fits a small window, and a short list is shorter.
#[test]
fn the_palette_height_is_capped_at_ten_rows_and_fits_the_window() {
    let height = |size: (f32, f32), query: &str| {
        let mut rt = app(MemoryService::new());
        rt.set_viewport(size, 2.0);
        cmd_p(&mut rt);
        type_text(&mut rt, query);
        let find = |k: &str| rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(k)).map(|e| e.rect);
        (find("palette-panel").expect("the palette"), find("scroll").expect("the list"))
    };
    let (a, a_list) = height((960.0, 600.0), "");
    let (b, _) = height((1440.0, 900.0), "");
    assert!((a[3] - b[3]).abs() < 0.5, "the same cap at both sizes: {} and {}", a[3], b[3]);
    assert!((a_list[3] - (4.0 + 10.0 * 28.0)).abs() < 0.5, "the list's room at the top and ten lines: {}", a_list[3]);
    let (small, _) = height((640.0, 320.0), "");
    assert!(small[1] + small[3] <= 320.0 + 0.5, "inside the window: {small:?}");
    let (short, _) = height((960.0, 600.0), "copy");
    assert!(short[3] < a[3] - 20.0, "a short list is shorter: {} against {}", short[3], a[3]);
}

/// A row is 28 points tall, and a group's heading as tall, the first one too.
#[test]
fn a_palette_row_and_a_heading_are_28_points() {
    let mut rt = app(MemoryService::new());
    cmd_p(&mut rt);
    let rects: Vec<_> = rt.elements().iter().filter(|e| !e.exiting).map(|e| (e.role.to_string(), e.rect)).collect();
    let option = rects.iter().find(|(r, _)| r == "option").expect("a row");
    assert!((option.1[3] - 28.0).abs() < 0.5, "{:?}", option.1);
    let headings: Vec<_> = rects.iter().filter(|(r, _)| r == "heading").collect();
    assert!(headings.len() > 1 && headings.iter().all(|h| (h.1[3] - 28.0).abs() < 0.5), "{headings:?}");
}

/// Every entry's keywords (#434) are single lowercase words, none twice, none already a word of its
/// name: commands, places and every setting.
#[test]
fn keywords_are_single_lowercase_words_new_to_the_name() {
    let rt = app(with_an_album());
    let mut all: Vec<(String, &'static [&'static str])> = Command::all().map(|c| (c.spec().name.to_owned(), c.spec().keywords)).collect();
    all.extend(crate::model::palette::registry(&rt.state).into_iter().map(|e| (e.label, e.keywords)));
    assert!(all.len() > 40);
    for (name, keywords) in all {
        let name_words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        for (i, k) in keywords.iter().enumerate() {
            assert!(!k.is_empty() && k.chars().all(|c| c.is_lowercase() || c.is_ascii_digit()), "{name}: {k:?} is a lowercase word");
            assert!(!keywords[..i].contains(k), "{name}: {k:?} twice");
            assert!(!name_words.contains(&k.to_string()), "{name}: {k:?} is already in its name");
        }
    }
}

/// Words people type, not ours: "remove" lists Remove, then Delete, and "delete" the reverse; "copy
/// torrent" finds Copy magnet link; "sto" finds Pause; "re" lists no Check; a word nothing matches
/// leaves the entry out.
#[test]
fn a_command_is_found_by_keywords_across_our_words() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let search = |rt: &mut Runtime<Phantom>, text: &str| {
        if rt.state.palette.is_open() {
            press(rt, Key::Escape);
        }
        cmd_p(rt);
        type_text(rt, text);
        labels(rt)
    };
    let found = search(&mut rt, "remove");
    assert!(found[0].starts_with("Remove") && found[1].starts_with("Delete"), "{found:?}");
    let found = search(&mut rt, "delete");
    assert!(found[0].starts_with("Delete") && found[1].starts_with("Remove"), "{found:?}");
    let found = search(&mut rt, "copy torrent");
    assert_eq!(found.first().map(String::as_str), Some("Copy name"), "natural order, no ranking of its own: {found:?}");
    let found = search(&mut rt, "sto");
    assert!(found.iter().any(|l| l == "Pause"), "{found:?}");
    let found = search(&mut rt, "re");
    assert!(!found.iter().any(|l| l == "Check"), "recheck isn't a keyword: {found:?}");
    let found = search(&mut rt, "pause zzz");
    assert!(found.is_empty(), "an entry missing one word isn't listed: {found:?}");
    let found = search(&mut rt, "torrent");
    assert!(found.iter().any(|l| l == "Pause") && found.iter().any(|l| l == "Copy magnet link"), "the section: {found:?}");
    // "halt" is only Pause's: Return runs it, and Resume then answers "start".
    let found = search(&mut rt, "halt");
    assert_eq!(found, ["Pause"]);
    press(&mut rt, Key::Enter);
    assert_eq!(find_torrent(&rt, 1).status, proto::Status::Paused);
    let found = search(&mut rt, "start");
    let setting = "Start new torrents, On, General";
    assert_eq!(found, [setting, "Resume"], "the name's word (#1962), then the keyword, over letters scattered in Stop seeding at ratio");
    let found = search(&mut rt, "resmue");
    assert_eq!(found, ["Resume"], "a typo");
}

/// A typo is forgiven only where nothing matches as typed: "pasue" finds Pause, "verfy" Check,
/// "stp" nothing, and "stop" lists no entry one edit away.
#[test]
fn a_typo_finds_a_command_only_where_nothing_matches_as_typed() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let search = |rt: &mut Runtime<Phantom>, text: &str| {
        if rt.state.palette.is_open() {
            press(rt, Key::Escape);
        }
        cmd_p(rt);
        type_text(rt, text);
        labels(rt)
    };
    assert_eq!(search(&mut rt, "pasue"), ["Pause"]);
    assert_eq!(search(&mut rt, "verfy"), ["Check"]);
    let found = search(&mut rt, "stp");
    assert!(!found.iter().any(|l| l == "Pause"), "3 letters, no typo: {found:?}");
    search(&mut rt, "stop");
    for e in crate::model::palette::listed(&rt.state) {
        let typo = crate::model::palette::matched("stop", &e.label, e.keywords, &e.section(), None);
        assert_eq!(typo.map(|(_, typo)| typo), Some(false), "{} matches as typed", e.label);
    }
}

/// A match on a command's name ranks above a match on another's keyword: "open" lists Open before
/// Add file… (keyword "open").
#[test]
fn a_name_match_ranks_above_a_keyword_match() {
    let mut rt = app(with_an_album());
    rt.update(|s, _| s.looked = crate::model::Looked::found([1], []));
    select(&mut rt, 1);
    cmd_p(&mut rt);
    type_text(&mut rt, "open");
    let found = labels(&rt);
    let at = |name: &str| found.iter().position(|l| l == name);
    assert!(at("Open").is_some() && at("Add file…").is_some(), "{found:?}");
    assert!(at("Open") < at("Add file…"), "{found:?}");
}

/// Names match as in VS Code (#434): the letters in order, the first starting a word: "cml" and
/// "comli" put Copy magnet link first, "opy" finds it by no letters.
#[test]
fn a_name_is_found_by_letters_in_order_from_a_word_start() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    for query in ["cml", "comli", "COML"] {
        if rt.state.palette.is_open() {
            press(&mut rt, Key::Escape);
        }
        cmd_p(&mut rt);
        type_text(&mut rt, query);
        let found = labels(&rt);
        assert_eq!(found.first().map(String::as_str), Some("Copy magnet link"), "{query:?}: {found:?}");
    }
    press(&mut rt, Key::Escape);
    cmd_p(&mut rt);
    type_text(&mut rt, "opy");
    assert!(!labels(&rt).iter().any(|l| l == "Copy magnet link"), "the first letter starts no word: {:?}", labels(&rt));
}

/// Move to… is one row; its recent folders (the default tagged) and Choose folder… are a second step
/// that Escape, and Backspace with nothing typed, go back from. The folders are never rows of the first step.
#[test]
fn move_to_is_one_row_opening_the_recent_folders_as_a_second_step() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let labels = |rt: &Runtime<Phantom>| drawn_rows(rt, false).into_iter().map(|(l, _)| l).collect::<Vec<_>>();
    let first = labels(&rt);
    assert!(first.contains(&"Move to…".to_owned()));
    assert!(first.iter().all(|l| l == "Move to…" || !l.starts_with("Move to ")), "no row for a folder: {first:?}");
    type_text(&mut rt, "move");
    assert_eq!(labels(&rt), ["Move to…"], "'move' finds the one row, and no folder");
    press(&mut rt, Key::Enter);
    let folders = crate::model::recent::offered(&rt.state);
    let mut want: Vec<String> = crate::model::recent::names(&folders)
        .into_iter()
        .zip(&folders)
        .map(|(name, f)| match f.default {
            true => format!("{name}, {}", client::display::moving::default_folder()),
            false => name,
        })
        .collect();
    want.push("Choose folder…".to_owned());
    assert_eq!(labels(&rt), want, "the recent folders, then Choose folder…; the default says so");
    assert!(drawn_rows(&rt, false).iter().all(|(_, hint)| hint.is_none()), "and none has a key");
    press(&mut rt, Key::Escape);
    assert!(rt.state.palette.is_open() && rt.state.palette.sub.is_none(), "Escape goes back to the list");
    assert_eq!(rt.state.palette.query.text, "move", "with the text typed before");
    press(&mut rt, Key::Enter);
    assert!(rt.state.palette.sub.is_some());
    press(&mut rt, Key::Backspace);
    assert!(rt.state.palette.is_open() && rt.state.palette.sub.is_none(), "Backspace with nothing typed goes back too");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    // The last row is Choose folder…, which opens the picker and leaves the palette; the first one moves there.
    assert!(!rt.state.palette.is_open());
}

/// Sort by… is one row, whose second step is the columns; picking one sorts by it.
#[test]
fn sort_by_is_one_row_opening_the_columns() {
    let mut rt = app(with_an_album());
    cmd_p(&mut rt);
    type_text(&mut rt, "sort");
    assert_eq!(drawn_rows(&rt, false).into_iter().map(|(l, _)| l).collect::<Vec<_>>(), ["Sort by…, has choices"]);
    press(&mut rt, Key::Enter);
    let columns: Vec<String> = drawn_rows(&rt, false).into_iter().map(|(l, _)| l).collect();
    let want: Vec<String> = crate::model::layout::Column::ALL.iter().map(|c| c.title().to_owned()).collect();
    assert_eq!(columns, want, "the columns");
    type_text(&mut rt, "size");
    press(&mut rt, Key::Enter);
    let sorted = rt.state.table.sort().map(|(c, _)| c.to_owned());
    assert_eq!(sorted.as_deref(), Some(crate::model::layout::Column::Size.id()), "sorted by Size");
}

/// The list ends at a whole line at every size of the window, headings among its lines or not, and shows no scroll
/// bar. With ten lines or more it is as tall whatever is typed.
#[test]
fn the_palette_list_ends_at_a_whole_row_with_no_scroll_bar() {
    for style in super::wired::every_style() {
        for size in [(640.0, 320.0), (640.0, 410.0), (800.0, 437.0), (960.0, 600.0), (1440.0, 900.0)] {
            let mut full = Vec::new();
            for typed in ["", "s"] {
                let mut rt = app(with_an_album());
                super::progress::in_style(&mut rt, style);
                select(&mut rt, 1);
                rt.set_viewport(size, 2.0);
                cmd_p(&mut rt);
                type_text(&mut rt, typed);
                settle(&mut rt);
                let at = format!("{}, {typed:?}, {size:?}", style.id());
                let elements = rt.elements();
                let list = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("scroll")).expect("the list").rect;
                let bottom = list[1] + list[3];
                let lines: Vec<_> =
                    elements.iter().filter(|e| !e.exiting && matches!(e.role.to_string().as_str(), "option" | "heading")).collect();
                assert!(lines.len() >= 10, "{at}: {} lines", lines.len());
                for e in &lines {
                    let (top, end) = (e.rect[1], e.rect[1] + e.rect[3]);
                    assert!(
                        !(top < bottom - 0.5 && end > bottom + 0.5),
                        "{at}: a row cut by the list's end: {:?} {:?} (list ends at {bottom})",
                        e.label,
                        e.rect
                    );
                }
                assert!(elements.iter().all(|e| e.exiting || e.role != "scrollbar"), "{at}: no scroll bar");
                full.push(list[3]);
            }
            assert!((full[0] - full[1]).abs() < 0.5, "{}, {size:?}: one height, {full:?}", style.id());
        }
    }
}

/// Where Persona 3 Reload's white bar appears, in a list without one or on another list's row in ⌘P, it's there at once
/// with the inks on it, the words, icons and marks. Where it slides, a row is as it rests once it has landed.
#[test]
fn where_the_bar_appears_at_once_so_do_the_inks_on_it() {
    for style in BOTH {
        // How many bytes of the top of `key`'s picture a frame from now differ from it at rest.
        let off = |rt: &mut Runtime<Phantom>, key: &str| {
            rt.frame(FRAME);
            let soon = rt.capture_subtree_pixels(key).expect("drawn on the CPU").rgba().to_vec();
            wait(rt, 1.0);
            let rest = rt.capture_subtree_pixels(key).expect("drawn on the CPU");
            // The last step of the light's spring is a level or two, and on Windows some pixels at the letters' edges are
            // up to 9 levels off in the frame after a scroll. An ink that comes late is over 64 off.
            soon.iter().zip(rest.rgba()).filter(|(a, b)| a.abs_diff(*b) > 16).count()
        };
        let torrents = (0..8).map(|i| torrent(i, &format!("Torrent {i}"))).collect();
        let mut rt = app(MemoryService::new().with_torrents(torrents).paused());
        in_style(&mut rt, style);
        wait(&mut rt, 1.0);
        let (x, y) = rt.find("2/name").expect("a row");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        // Off the row, whose light under the pointer comes and goes on its own.
        rt.pointer_move(1.0, 1.0);
        // The details open under the list and cut its picture shorter: its rows stay where they were.
        assert_eq!(off(&mut rt, "table"), 0, "{style}: a row clicked in a list without the keys");
        cmd_p(&mut rt);
        wait(&mut rt, 1.0);
        // From one heading's rows to the next is from one list to another. Within one it slides.
        let mut at_once = 0;
        for _ in 0..12 {
            rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
            at_once += usize::from(off(&mut rt, "palette-panel") == 0);
        }
        assert!((1..6).contains(&at_once), "{style}: at once {at_once} times of 12");
    }
}

/// #1712: a word that begins a name outranks the same word whole further in; the other first
/// results are as they were.
#[test]
fn a_word_that_begins_a_name_ranks_over_a_whole_word_further_in() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    cmd_p(&mut rt);
    let mut first = |query: &str| {
        rt.update(|s, _| s.palette.query = rune::TextEdit::new(query));
        crate::model::palette::listed(&rt.state).first().map(|e| e.label.clone()).unwrap_or_default()
    };
    assert_eq!(first("the"), "Themes");
    // On Linux the reveal command is "Show in Files".
    assert_eq!(first("files"), if cfg!(target_os = "linux") { "Show in Files" } else { "Remove (keep files)" });
    assert_eq!(first("h"), "Copy info hash");
    assert_eq!(first("move"), "Move to…");
    assert_eq!(first("trash"), concat!("Delete (files to the ", client::trash!(), ")"));
    assert_eq!(first("folder"), "Move to…");
}

/// Persona 3 Reload's rows keep their room at their top: there's as much under the last.
#[test]
fn the_last_command_keeps_clear_of_the_foot() {
    for style in BOTH {
        for size in [(960.0, 600.0), (640.0, 320.0)] {
            let mut rt = app(with_an_album());
            in_style(&mut rt, style);
            select(&mut rt, 1);
            rt.set_viewport(size, 2.0);
            cmd_p(&mut rt);
            let elements = rt.elements();
            let end = |e: &rune::ElementInfo| e.rect[1] + e.rect[3];
            let of = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("drawn");
            let (panel, list) = (end(of("palette-panel")), end(of("scroll")));
            assert!(panel - list >= 3.0, "{style} {size:?}: the rows end at {list}, the panel at {panel}");
        }
    }
}

/// #1742: among equal matches the name of fewer words is first, whatever its letters, and names of as
/// many keep the order they're listed in with nothing typed: the priorities as the file menu has them,
/// the pages as Settings has them.
#[test]
fn names_of_as_many_words_keep_the_order_listed_with_nothing_typed() {
    let mut rt = app(with_an_album());
    select(&mut rt, 1);
    tap(&mut rt, "files/viewport/rows/2");
    settle(&mut rt);
    cmd_p(&mut rt);
    let mut found = |query: &str| -> Vec<String> {
        rt.update(|s, _| s.palette.query = rune::TextEdit::new(query));
        crate::model::palette::listed(&rt.state).into_iter().map(|e| e.label).collect()
    };
    assert_eq!(found("priority"), ["Priority: High", "Priority: Normal", "Priority: Low", "Priority: Off"]);
    // "Settings…" has the word in its name, so it's first.
    assert_eq!(found("settings")[..4], ["Settings…", "General", "Network", "Appearance"]);
}

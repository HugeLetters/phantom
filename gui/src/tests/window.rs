//! The main window's layout (#33): the list's columns are in the person's order, a drag on a header
//! moving one, and hide from the right end as it narrows, never cut and never all; the columns
//! menu hides and shows any of them; all kept in `gui.json`. The details pane is as tall as its
//! content, taking the room a short list leaves, its divider drags and is kept; its header is two
//! lines with a left and a right side; its tabs switch and are kept. The selected row stays in
//! view as the list shortens. The link field is centred in the band.

use proptest::prelude::*;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{FRAME, MIB, app, hovered, on_screen, settle, tap, toggle, toggle_of, torrent};
use crate::model::Phantom;
use crate::model::layout::{
    self, COLUMN_ORDER, COLUMN_WIDTHS, Column, ColumnOrder, ColumnWidths, HIDDEN_COLUMNS, Header, INFO_LINE, INFO_PAD, Kept, LINE,
    NAME_MIN, PaneTab, ROW, TABLE_HEADER, WindowPrefs,
};
use crate::service::{DiskChange, MemoryService};
use crate::settings::{Stores, file};
use crate::style::phantom::PHANTOM;
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Style};
use crate::style::{Look, ThemeHalf};
use crate::views::toolbar::{self, PLACEHOLDERS};
use proto::{Content, File, Priority, Status, TorrentFailure, TorrentInfo, Unavailable};

/// The lines Info has for a torrent as `torrent` makes it: what it uploaded, its ratio, its info hash and its magnet link.
const INFO_LINES: usize = 4;

/// The torrent list's header cells, in order, with their rects.
fn header(rt: &Runtime<Phantom>) -> Vec<(Column, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "columnheader" && e.path.contains("/list/table/header/"))
        .filter_map(|e| Some((Column::from_id(e.key.as_deref()?)?, e.rect)))
        .collect()
}

fn shown(rt: &Runtime<Phantom>) -> Vec<Column> {
    header(rt).into_iter().map(|(c, _)| c).collect()
}

/// The element keyed `key`, or whose path ends with it (`table/header/size`).
fn element(rt: &Runtime<Phantom>, key: &str) -> rune::ElementInfo {
    element_in(&rt.elements(), key).clone()
}

/// [`element`], in elements already read.
fn element_in<'a>(elements: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    let suffix = format!("/{key}");
    elements
        .iter()
        .find(|e| !e.exiting && (e.key.as_deref() == Some(key) || e.path.ends_with(&suffix)))
        .unwrap_or_else(|| panic!("no {key:?}"))
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    element(rt, key).rect
}

fn texts(rt: &Runtime<Phantom>, key: &str) -> Vec<String> {
    super::generated::texts_under(rt, key)
}

fn resize(rt: &mut Runtime<Phantom>, w: f32, h: f32) {
    rt.set_viewport((w, h), 2.0);
    for _ in 0..3 {
        settle(rt);
    }
}

/// `gui.json` in a temp dir, and the window's choices kept there.
struct Kept_ {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
}

impl Kept_ {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui.json");
        Self { _dir: dir, path }
    }

    /// The window's choices as the app opens them: read from the file, each change kept there.
    fn prefs(&self) -> WindowPrefs {
        Stores::open(&self.path, false).prefs
    }

    /// What the next start reads.
    fn read(&self) -> Kept {
        Kept::read_at(&self.path)
    }
}

/// Five torrents, one of them in each of the widest statuses.
fn listed() -> MemoryService {
    let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
    MemoryService::new()
        .with_torrents((0..5).map(|i| torrent(i, &format!("Torrent number {i}"))).collect())
        .at(0.0, DiskChange::DestinationGone { id: 4, reason })
}

/// `n` tracks of 10 MiB.
fn tracks(n: usize) -> Vec<File> {
    let file = |index| File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 10 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    (0..n).map(file).collect()
}

/// A torrent ("Album", id 1) of `n` files, beside a torrent of one ("a", id 0).
fn album(n: usize) -> MemoryService {
    MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "Album")]).with_files(1, tracks(n))
}

/// `rows` torrents, the one with id 1 of `n` files.
fn long_list(rows: usize, n: usize) -> MemoryService {
    MemoryService::new().with_torrents((0..rows as u64).map(|i| torrent(i, &format!("Torrent {i:02}"))).collect()).with_files(1, tracks(n))
}

/// Presses `key`'s centre and drags it by `dx` in steps, then lets go there.
fn drag(rt: &mut Runtime<Phantom>, key: &str, dx: f32) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key:?}"));
    rt.pointer_down(x, y);
    for step in 1..=20 {
        rt.pointer_move(x + dx * step as f32 / 20.0, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x + dx, y);
    settle(rt);
}

fn order() -> impl Strategy<Value = ColumnOrder> {
    Just(Column::ALL.to_vec()).prop_shuffle().prop_map(|o| ColumnOrder::try_from(o).unwrap())
}

/// The most a rect read back is off the height the layout used: the window is laid out at scale 2,
/// so rects snap to the device pixel, 0.5 point, and rounding to the nearest moves one at most half
/// of that.
const SNAP: f32 = 0.25;

fn pane_is_as_tall_as_its_content(w: f32, h: f32, n: usize) -> Result<(), TestCaseError> {
    let mut rt = app(album(n));
    resize(&mut rt, w, h);
    tap(&mut rt, "rows/1");
    for _ in 0..3 {
        settle(&mut rt);
    }
    let room = rect(&rt, "body")[3];
    let pane = rect(&rt, "details")[3];
    let list = rect(&rt, "list")[3];
    let under = |header: Header| header.height() + (TABLE_HEADER + n as f32 * ROW).max(2.0 * INFO_PAD + INFO_LINES as f32 * INFO_LINE);
    let whole = under(Header::Whole);
    prop_assert!(pane <= whole + 0.5, "no blank under the files: {} of {}", pane, whole);
    prop_assert!(list >= layout::LIST_MIN - 0.5, "the list keeps its header and three rows: {}", list);
    if whole <= layout::pane_most(room, ROW, layout::DIVIDER) {
        prop_assert!((pane - whole).abs() < 0.5, "all of it, a list of two leaving the room: {} of {}", pane, whole);
    }
    let header = rect(&rt, "details-header")[3];
    if (header - Header::OneLine.height()).abs() < 0.5 {
        prop_assert!(pane - Header::Whole.height() - TABLE_HEADER < 2.0 * ROW + SNAP, "one line only when short: {pane}");
        prop_assert!(pane <= under(Header::OneLine) + 0.5);
    }
    Ok(())
}

/// #388: at 640 x 371.4992 the list's room is 293.9992 and the layout, short of two files by that
/// much, draws a one-line header over a pane whose snapped height, 170, reads as exactly two.
#[test]
fn the_pane_is_as_tall_as_its_content_at_a_fractional_height() {
    pane_is_as_tall_as_its_content(640.0, 371.4992, 1).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(12).min(64), ..ProptestConfig::default() })]

    /// At any width the window can have and in any order, the columns shown are the start of the
    /// order (they hide from the right end), at least one; each is whole inside the list, Name has
    /// at least its least (less what Peers' header adds to Peers' own width), and a wider window shows every column a
    /// narrower one does.
    #[test]
    fn columns_hide_from_the_right_end_and_are_never_cut(a in 640.0f32..1600.0, b in 640.0f32..1600.0, order in order()) {
        let mut rt = app(listed());
        rt.state.prefs = WindowPrefs::unkept(Kept { order: order.clone(), ..Kept::default() });
        let ui = Look::build(&ThemeHalf::defaults(&PHANTOM)).ui;
        let least = NAME_MIN - (ui.header_width(Column::Peers.title()).ceil() - Column::Peers.width());
        let mut seen = Vec::new();
        for width in [a.min(b), a.max(b)] {
            resize(&mut rt, width, 540.0);
            let cells = header(&rt);
            let shown: Vec<Column> = cells.iter().map(|(c, _)| *c).collect();
            prop_assert!(!shown.is_empty());
            prop_assert_eq!(&shown[..], &order.columns()[..shown.len()], "the right end gone");
            let list = rect(&rt, "table");
            for (c, r) in &cells {
                prop_assert!(r[0] >= list[0] - 0.5 && r[0] + r[2] <= list[0] + list[2] + 0.5, "{:?} whole at {}: {:?} in {:?}", c, width, r, list);
            }
            if let Some((_, name)) = cells.iter().find(|(c, _)| *c == Column::Name) {
                prop_assert!(name[2] >= least - 0.5, "Name {} at {}", name[2], width);
            }
            seen.push(shown);
        }
        prop_assert!(seen[0].iter().all(|c| seen[1].contains(c)), "wider shows more: {:?}", seen);
    }

    /// The pane is never taller than its content, it's all of it when it fits in its share of the
    /// room, and the list keeps its header and three rows; the header is one line only where the
    /// whole one would leave fewer than two files showing.
    #[test]
    fn the_pane_is_as_tall_as_its_content(w in 640.0f32..1400.0, h in 320.0f32..1000.0, n in 1usize..14) {
        pane_is_as_tall_as_its_content(w, h, n)?;

    }
}

/// Dragging Size's header to the list's start moves it there, the others making way, and the rows'
/// cells follow; let go, the order is kept in `gui.json` and is the same after a restart. A click on
/// a header still sorts, and a drag doesn't.
#[test]
fn a_column_drags_to_another_place_and_is_kept() {
    let kept = Kept_::new();
    let mut rt = app(listed());
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 1400.0, 540.0);
    assert_eq!(shown(&rt), Column::ALL);
    let size = rect(&rt, "table/header/size")[0];
    let name = rect(&rt, "table/header/name")[0];
    drag(&mut rt, "table/header/size/inner/title/place", name - size);
    let expected = [Column::Size, Column::Name, Column::Progress, Column::Status, Column::Down, Column::Up, Column::Peers, Column::Eta];
    assert_eq!(shown(&rt), expected, "Size first");
    let cell = |rt: &Runtime<Phantom>, column: &str| {
        rt.elements().into_iter().find(|e| e.path.ends_with(&format!("rows/0/{column}"))).unwrap().rect
    };
    assert!(cell(&rt, "size")[0] < cell(&rt, "name")[0], "the rows' cells follow");
    assert_eq!(rt.state.table.sort(), None, "a drag doesn't sort");
    assert_eq!(kept.read().order.columns(), expected);

    let mut again = app(listed());
    again.state.prefs = kept.prefs();
    resize(&mut again, 1400.0, 540.0);
    assert_eq!(shown(&again), expected, "the same after a restart");
    tap(&mut again, "table/header/peers/inner/title/place");
    assert_eq!(again.state.table.sort(), Some(("peers", rune_kit::SortDir::Ascending)), "a click sorts");
}

/// Escape during a drag puts the column back, and nothing is kept.
#[test]
fn a_cancelled_drag_puts_the_column_back() {
    let kept = Kept_::new();
    let mut rt = app(listed());
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 1400.0, 540.0);
    let (x, y) = rt.find("table/header/eta/inner/title/place").unwrap();
    rt.pointer_down(x, y);
    for step in 1..=20 {
        rt.pointer_move(x - step as f32 * 30.0, y);
        rt.frame(FRAME);
    }
    assert_ne!(shown(&rt), Column::ALL, "ETA moves as it's dragged");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.pointer_up(x - 600.0, y);
    settle(&mut rt);
    assert_eq!(shown(&rt), Column::ALL, "back where it was");
    assert_eq!(file::read_at::<ColumnOrder>(&kept.path, COLUMN_ORDER), None);
}

/// As the window narrows, the columns hide from the right end of the person's order, one at a time:
/// with ETA moved first, it's Peers, Up and Down that go, and ETA stays.
#[test]
fn narrowing_hides_from_the_right_end() {
    let mut rt = app(listed());
    let order = [Column::Eta, Column::Name, Column::Progress, Column::Status, Column::Size, Column::Down, Column::Up, Column::Peers];
    rt.state.prefs = WindowPrefs::unkept(Kept { order: ColumnOrder::try_from(order.to_vec()).unwrap(), ..Kept::default() });
    let mut last = order.len();
    for width in (640..=1400).rev().step_by(40) {
        resize(&mut rt, width as f32, 540.0);
        let now = shown(&rt);
        assert_eq!(now, order[..now.len()], "at {width}");
        assert!(now.len() + 1 >= last, "one at a time at {width}: {now:?}");
        last = now.len();
    }
    assert!(shown(&rt).contains(&Column::Eta), "ETA stays at the start");
    assert!(last < order.len(), "something hid at 640");
}

/// A right-click on the header lists every column, in the list's order, each ticked while it's
/// wanted; a pick hides or shows it, Name too, kept in `gui.json`, the same after a restart. The
/// last column showing stays, whatever's picked.
#[test]
fn the_columns_menu_hides_any_column_but_the_last() {
    let kept = Kept_::new();
    let mut rt = app(listed());
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 1400.0, 540.0);

    let menu = |rt: &mut Runtime<Phantom>| -> Vec<(String, bool)> {
        let grip = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.contains("/table/header/") && e.key.as_deref() == Some("place"))
            .expect("the header");
        let (x, y) = (grip.rect[0] + grip.rect[2] / 2.0, grip.rect[1] + grip.rect[3] / 2.0);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.role == "menuitemcheckbox" && e.path.contains("columns-menu"))
            .map(|e| {
                (
                    e.label.clone().unwrap_or_default(),
                    rt.elements().iter().any(|c| c.path.starts_with(&format!("{}/", e.path)) && c.key.as_deref() == Some("icon")),
                )
            })
            .collect()
    };
    let pick = |rt: &mut Runtime<Phantom>, label: &str| {
        menu(rt);
        let item =
            rt.elements().into_iter().find(|e| !e.exiting && e.role == "menuitemcheckbox" && e.label.as_deref() == Some(label)).unwrap();
        let (x, y) = (item.rect[0] + item.rect[2] / 2.0, item.rect[1] + item.rect[3] / 2.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
        // The menu stays open as columns are ticked; a right-click outside it closes it.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(rt);
    };
    let all: Vec<(String, bool)> = Column::ALL.iter().map(|c| (c.title().to_owned(), true)).collect();
    assert_eq!(menu(&mut rt), all, "every column, all ticked");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    pick(&mut rt, "Name");
    assert!(!shown(&rt).contains(&Column::Name), "Name hides like any column");
    assert_eq!(file::read_at::<Vec<Column>>(&kept.path, HIDDEN_COLUMNS), Some(vec![Column::Name]));
    let ticks: Vec<bool> = menu(&mut rt).into_iter().map(|(_, on)| on).collect();
    assert_eq!(ticks, [false, true, true, true, true, true, true, true], "Name unticked");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);

    let mut again = app(listed());
    again.state.prefs = kept.prefs();
    resize(&mut again, 1400.0, 540.0);
    assert!(!shown(&again).contains(&Column::Name), "hidden after a restart");
    for c in ["Progress", "Status", "Size", "Down", "Up", "Peers"] {
        pick(&mut again, c);
    }
    assert_eq!(shown(&again), [Column::Eta]);
    pick(&mut again, "ETA");
    assert_eq!(shown(&again), [Column::Eta], "the last column stays");
    pick(&mut again, "Name");
    assert_eq!(shown(&again), [Column::Name, Column::Eta], "shown again, in its place");
}

/// The last column on screen stays when others are wanted but have no room: in a window that
/// shows only Name, a pick of Name leaves it, though seven more columns are wanted. (With all the
/// others hidden too, the check is the one a count of the wanted makes; this is the other.)
#[test]
fn the_last_column_on_screen_stays_though_others_are_wanted() {
    let mut rt = app(listed());
    resize(&mut rt, 300.0, 540.0);
    assert_eq!(shown(&rt), [Column::Name], "only Name has room");
    let grip =
        rt.elements().into_iter().find(|e| !e.exiting && e.path.contains("/table/header/") && e.key.as_deref() == Some("place")).unwrap();
    let (x, y) = (grip.rect[0] + grip.rect[2] / 2.0, grip.rect[1] + grip.rect[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    let item =
        rt.elements().into_iter().find(|e| !e.exiting && e.role == "menuitemcheckbox" && e.label.as_deref() == Some("Name")).unwrap();
    let (x, y) = (item.rect[0] + item.rect[2] / 2.0, item.rect[1] + item.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.prefs.hidden().is_empty(), "Name stays wanted: {:?}", rt.state.prefs.hidden());
    assert_eq!(shown(&rt), [Column::Name]);
}

/// With every column hidden (a `gui.json` written by hand) the list still shows its first, and the
/// columns menu ticks it: what shows is what's ticked.
#[test]
fn the_column_showing_when_all_are_hidden_is_ticked_in_the_menu() {
    let mut rt = app(listed());
    rt.state.prefs = WindowPrefs::unkept(Kept { hidden: Column::ALL.into_iter().collect(), ..Kept::default() });
    resize(&mut rt, 1400.0, 540.0);
    assert_eq!(shown(&rt), [Column::Name]);
    let grip =
        rt.elements().into_iter().find(|e| !e.exiting && e.path.contains("/table/header/") && e.key.as_deref() == Some("place")).unwrap();
    let (x, y) = (grip.rect[0] + grip.rect[2] / 2.0, grip.rect[1] + grip.rect[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    let ticked: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitemcheckbox" && e.path.contains("columns-menu"))
        .filter(|e| rt.elements().iter().any(|c| c.path.starts_with(&format!("{}/", e.path)) && c.key.as_deref() == Some("icon")))
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(ticked, ["Name"]);
}

/// Dragging the divider up makes the pane taller (never past what the list leaves); let go, the
/// height is kept in `gui.json`, and a window that reads it again has the pane that tall.
#[test]
fn the_divider_drags_and_its_height_is_kept() {
    let kept = Kept_::new();
    let service = || long_list(20, 30);
    let mut rt = app(service());
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let before = rect(&rt, "details")[3];
    let (x, y) = rt.find("divider").expect("a divider");
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x, y - step as f32 * 10.0);
        rt.frame(FRAME);
    }
    rt.pointer_up(x, y - 100.0);
    settle(&mut rt);
    let after = rect(&rt, "details")[3];
    assert!((after - (before + 100.0)).abs() < 1.0, "{before} → {after}");
    let height = kept.read().pane_height.expect("kept");
    assert!((height - after).abs() < 1.0, "kept {height}");
    assert!(rect(&rt, "list")[3] >= layout::LIST_MIN - 0.5);

    let mut again = app(service());
    again.state.prefs = kept.prefs();
    resize(&mut again, 960.0, 700.0);
    tap(&mut again, "rows/1");
    settle(&mut again);
    assert!((rect(&again, "details")[3] - after).abs() < 1.0, "the same after a restart");
}

/// Over a list of two torrents, a torrent of many files takes the room the list doesn't need, far
/// past 40 %; over a long list it keeps to its share.
#[test]
fn the_pane_takes_the_room_a_short_list_leaves() {
    let mut rt = app(album(40));
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let room = rect(&rt, "body")[3];
    let pane = rect(&rt, "details")[3];
    assert!((pane - layout::pane_most(room, ROW, layout::DIVIDER)).abs() < 0.5, "all but the list's least: {pane} of {room}");

    let mut rt = app(long_list(30, 40));
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let room = rect(&rt, "body")[3];
    assert!((rect(&rt, "details")[3] - room * layout::PANE_SHARE).abs() < 0.5, "its share");
}

/// A resize builds the view once for each of its frames, with the pane open and without. (A list that isn't seen whole has
/// Rune build it again on a frame that changes which of its rows are.)
#[test]
fn a_resize_builds_the_view_once_a_frame() {
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let mut rt = app(album(3));
        super::progress::in_style(&mut rt, style);
        for open in [false, true] {
            if open {
                tap(&mut rt, "rows/1");
            }
            resize(&mut rt, 960.0, 700.0);
            for step in 1..=20 {
                let built = rt.state.screen.locals.views();
                let by = 5.0 * step as f32;
                rt.set_viewport((960.0 - by, 700.0 - by), 2.0);
                rt.frame(FRAME);
                assert_eq!(rt.state.screen.locals.views() - built, 1, "{}, open: {open}, frame {step}", style.id());
            }
        }
    }
}

/// The room the view works out is what the window leaves, in every style and at every zoom: a pane of many files leaves a
/// short list just its least.
#[test]
fn the_pane_takes_the_room_there_is_in_every_style() {
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let spacing = ThemeHalf::defaults(style).build().spacing;
        let mut rt = app(album(40));
        super::progress::in_style(&mut rt, style);
        tap(&mut rt, "rows/1");
        for size in [(960.0, 700.0), (1500.0, 1000.0)] {
            for _ in 0..3 {
                resize(&mut rt, size.0, size.1);
                let (room, pane) = (rect(&rt, "body")[3], rect(&rt, "details")[3]);
                let at = format!("{}, {size:?} at {}: {pane} of {room}", style.id(), rt.zoom());
                // Both are read back snapped.
                assert!((pane - layout::pane_most(room, spacing.row, spacing.divider)).abs() <= 2.0 * SNAP, "{at}");
                rt.key(KeyEvent { key: Key::Command('='), mods: Mods { cmd: true, ..Mods::default() } });
            }
        }
    }
}

/// A torrent of one file: the pane is its header, its tabs and the taller of its one file and its
/// info, with nothing under them.
#[test]
fn a_one_file_torrent_has_no_blank_under_it() {
    let mut rt = app(album(3));
    resize(&mut rt, 960.0, 800.0);
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    let pane = rect(&rt, "details")[3];
    let expected = Header::Whole.height() + (TABLE_HEADER + ROW).max(2.0 * INFO_PAD + INFO_LINES as f32 * INFO_LINE);
    assert!((pane - expected).abs() < 0.5, "{pane} of {expected}");
}

/// Files shows first; a click on Info shows its info hash and magnet link (and the Files tab's
/// table goes), the pane's height staying; the tab is kept in `gui.json` and shown after a restart.
#[test]
fn the_tabs_switch_and_the_last_is_kept() {
    let kept = Kept_::new();
    let mut rt = app(album(3));
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert!(rt.find("info").is_none(), "Files first");
    let height = rect(&rt, "details")[3];
    tap(&mut rt, "tab-info");
    assert_eq!(texts(&rt, "info-hash"), [format!("{:040x}", 1)]);
    assert!(texts(&rt, "info-magnet").concat().starts_with(&format!("magnet:?xt=urn:btih:{:040x}", 1)));
    assert!(rt.find("copy-magnet").is_some(), "Copy beside the magnet link");
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.path.contains("/details/") && e.path.ends_with("/rows/2")), "the files are gone");
    assert!((rect(&rt, "details")[3] - height).abs() < 0.5, "the same height");
    assert_eq!(kept.read().tab, PaneTab::Info);

    tap(&mut rt, "copy-magnet");
    let copied = rt.copy_request.take().expect("a copy");
    assert!(copied.starts_with(&format!("magnet:?xt=urn:btih:{:040x}", 1)), "copied {}", &*copied);

    let mut again = app(album(3));
    again.state.prefs = kept.prefs();
    resize(&mut again, 960.0, 700.0);
    tap(&mut again, "rows/1");
    settle(&mut again);
    assert!(again.find("info-hash").is_some(), "Info after a restart");
    tap(&mut again, "tab-files");
    assert!(again.find("info-hash").is_none());
    assert_eq!(kept.read().tab, PaneTab::Files);
}

/// A torrent of 3.3 GiB with 4.1 GiB Off, which uploaded 960 MiB, its disk full, named `name`.
pub(super) fn tears(name: &str) -> MemoryService {
    let t = TorrentInfo { status: Status::Error { failure: TorrentFailure::DiskFull }, uploaded_bytes: 960 * MIB, ..torrent(1, name) };
    let file = |index, size_bytes, priority| File {
        original: None,
        index,
        path: format!("{index}.mkv").into(),
        size_bytes,
        progress_bytes: Some(0),
        priority,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    MemoryService::new()
        .with_torrents(vec![torrent(0, "a"), t])
        .with_files(1, vec![file(0, 3379 * MIB, Priority::Normal), file(1, 4198 * MIB, Priority::Off)])
}

const SIZE_AND_OFF: &str = "3.3 GiB · 4.1 GiB Off";

/// The header's two lines: the name, and on its right the Size and how much is Off, nothing else;
/// where it is, and on its right the problem it has, if it has one. Each right side ends at the
/// pane's right edge.
#[test]
fn the_header_has_two_lines_with_a_right_side() {
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        for width in [640.0, 960.0] {
            let at = format!("{} {width}", style.id());
            let mut rt = app(tears("Tears of Steel (2012)"));
            super::progress::in_style(&mut rt, style);
            resize(&mut rt, width, 700.0);
            tap(&mut rt, "rows/1");
            settle(&mut rt);
            // A look may draw a text in pieces, as Phantom Thieves' title and greyed Off are.
            assert_eq!(texts(&rt, "details-name").concat(), "Tears of Steel (2012)", "{at}");
            let side = texts(&rt, "details-side").concat().replace(' ', "");
            assert_eq!(side, SIZE_AND_OFF.replace(' ', ""), "{at}");
            assert_eq!(element(&rt, "details-side").help, None, "{at}: all of it shows");
            assert!(texts(&rt, "details-location").concat().contains("Tears of Steel"), "{at}: where it is");
            assert_eq!(texts(&rt, "details-reason").concat(), "The disk is full", "{at}");
            let pane = rect(&rt, "details");
            for key in ["details-side", "details-reason"] {
                let r = rect(&rt, key);
                assert!((pane[0] + pane[2] - (r[0] + r[2]) - 10.0).abs() < 1.0, "{at}: {key} on the right: {r:?} in {pane:?}");
            }
            let (name, side, path, reason) =
                (rect(&rt, "details-name"), rect(&rt, "details-side"), rect(&rt, "details-location"), rect(&rt, "details-reason"));
            assert!(
                name[1] < path[1] && (side[1] + side[3] / 2.0 - name[1] - name[3] / 2.0).abs() < 1.0,
                "{at}: the size on the name's line"
            );
            assert!((reason[1] - path[1]).abs() < 1.0, "{at}: the reason on the path's line");
            let sign = rect(&rt, "details-reason-icon");
            assert!(sign[0] + sign[2] <= reason[0], "{at}: the error sign before the reason: {sign:?} {reason:?}");
            assert!(!super::generated::overlaps(path, sign), "{at}: the path gives way to the sign: {path:?} {sign:?}");
            assert!(sign[3] <= LINE, "{at}: the sign fits the line: {sign:?}");
        }
    }
}

/// The size and Off stay whole as the pane narrows; it's the name that's shortened, in the middle,
/// its start and its end kept, and shown whole on hover (and not when it fits).
#[test]
fn a_long_name_is_shortened_in_the_middle_and_whole_on_hover() {
    let name = "Tears of Steel (2012) Open Movie Project by the Blender Foundation, the 4K Remastered Edition.mkv";
    let mut rt = app(tears(name));
    resize(&mut rt, 1600.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert_eq!(texts(&rt, "details-name"), [name], "whole where it fits");
    assert_eq!(element(&rt, "details-name").help, None, "nothing to add on hover");
    let mut cut = 0;
    for width in (640..=1400).rev().step_by(40) {
        resize(&mut rt, width as f32, 700.0);
        assert_eq!(texts(&rt, "details-side"), [SIZE_AND_OFF], "the right side is whole at {width}");
        let shown = texts(&rt, "details-name").concat();
        if shown != name {
            cut += 1;
            let (start, end) = shown.split_once('…').unwrap_or_else(|| panic!("no … in {shown:?} at {width}"));
            assert!(name.starts_with(start) && name.ends_with(end), "{shown:?} keeps its start and its end at {width}");
            assert!(!start.is_empty() && !end.is_empty(), "both kept: {shown:?}");
            assert_eq!(element(&rt, "details-name").help.as_deref(), Some(name), "whole on hover at {width}");
        }
        let (n, side) = (rect(&rt, "details-name"), rect(&rt, "details-side"));
        assert!(n[0] + n[2] <= side[0] + 0.5, "the name ends before the size at {width}");
    }
    assert!(cut > 0, "it was cut somewhere");
}

/// A long path is shortened in the middle as well, its last part kept, whole on hover.
#[test]
fn a_long_path_is_shortened_in_the_middle_and_whole_on_hover() {
    let name = "Tears of Steel (2012) Open Movie Project by the Blender Foundation, the 4K Remastered Edition";
    let mut rt = app(tears(name));
    resize(&mut rt, 640.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let location = element(&rt, "details-location");
    let shown = texts(&rt, "details-location").concat();
    let whole = location.help.clone().expect("whole on hover");
    assert!(shown.contains('…') && shown.chars().count() < whole.chars().count(), "{shown:?} of {whole:?}");
    assert!(whole.ends_with(shown.rsplit('…').next().unwrap()), "its end: {shown:?}");
    assert!(super::generated::rect_of(&rt, "details-location-line").is_some(), "shown by paths::path, with no folder icon");
    assert!(super::generated::rect_of(&rt, "details-location-icon").is_none(), "not a value to change");
}

/// A long name and path take the room up to the header's right side, shortened in the middle only past
/// that, the whole on hover. Before the size is the gap and the reach of the style's field frame, before
/// an error the gap; with no error the path runs to the header's inset.
#[test]
fn a_long_name_and_path_reach_up_to_the_header_s_right_side() {
    let name = "Tears of Steel (2012) Open Movie Project by the Blender Foundation, the 4K Remastered Edition, Director's Cut.mkv";
    let failed = TorrentInfo { status: Status::Error { failure: TorrentFailure::DiskFull }, ..torrent(1, name) };
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), failed.clone(), torrent(2, name)]));
        super::progress::in_style(&mut rt, style);
        let sp = ThemeHalf::defaults(style).build().spacing;
        let before_size = sp.s7 + sp.field_margin.right;
        tap(&mut rt, "rows/1");
        for width in [640.0, 960.0, 1400.0, 2000.0] {
            resize(&mut rt, width, 700.0);
            for (left, right, gap) in [("details-name", "details-side", before_size), ("details-location", "details-reason-icon", sp.s7)] {
                let (l, r) = (rect(&rt, left), rect(&rt, right));
                let free = r[0] - l[0] - l[2];
                assert!(free >= gap - 0.5, "{left} keeps the gap before {right} at {width}: {free}");
            }
            // A cut in the middle leaves up to a character or two of its room.
            let shown = texts(&rt, "details-name").concat();
            if shown != name {
                let free = rect(&rt, "details-side")[0] - rect(&rt, "details-name")[0] - rect(&rt, "details-name")[2];
                assert!(free < before_size + 24.0, "the name takes the room at {width}: {free} left");
                assert_eq!(element(&rt, "details-name").help.as_deref(), Some(name), "whole on hover");
            }
            // Past 60 % of the header at 960, and whole there in Phantom's narrower letters.
            if width != 960.0 || style.id() == "phantom" {
                assert_eq!(shown == name, width >= 960.0, "whole where it fits, at {width}: {shown:?}");
            }
        }
        tap(&mut rt, "rows/2");
        resize(&mut rt, 640.0, 700.0);
        let (header, path) = (rect(&rt, "details-header"), rect(&rt, "details-location"));
        let free = header[0] + header[2] - sp.s5 - path[0] - path[2];
        assert!(free < sp.s7 - 4.0, "the path runs to the inset with no error: {free} left");
    }
}

/// A renamed torrent's name, short enough to show whole, has a hover of the original name alone (the
/// heading already says the new one); a torrent never renamed has none.
#[test]
fn a_renamed_name_s_hover_is_the_original_name_only() {
    let renamed = TorrentInfo { original_name: Some("Big Buck Bunny (2008)".into()), ..torrent(1, "Bunny") };
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), renamed]));
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert_eq!(texts(&rt, "details-name"), ["Bunny"]);
    assert_eq!(element(&rt, "details-name").help.as_deref(), Some("Big Buck Bunny (2008)"));
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    assert_eq!(element(&rt, "details-name").help, None);
}

/// An all-well torrent's path line has nothing on its right; a problem is there, short, in the error
/// color. A seeding limit reached isn't a problem: it's on the Info tab.
#[test]
fn the_path_line_says_why_it_needs_the_user() {
    let reason = Unavailable::DriveNotConnected { name: "MyDisk".into() };
    let failed = |status| proto::TorrentInfo { status, ..torrent(1, "Album") };
    let ratio = proto::Ratio::new(200).unwrap();
    let cases: Vec<(MemoryService, Option<&str>)> = vec![
        (album(3), None),
        (album(3).with_missing(1, &[0, 2]), Some("2 files are gone from disk")),
        (album(3).at(0.0, DiskChange::DestinationGone { id: 1, reason }), Some("Drive MyDisk isn't connected")),
        (MemoryService::new().with_torrents(vec![failed(Status::Error { failure: TorrentFailure::DiskFull })]), Some("The disk is full")),
        (
            MemoryService::new().with_torrents(vec![TorrentInfo {
                content: Some(Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(1 << 30) }),
                ..failed(Status::Done { reached: Some(proto::Reached::Ratio(ratio)) })
            }]),
            None,
        ),
    ];
    for (service, why) in cases {
        let mut rt = app(service);
        resize(&mut rt, 960.0, 800.0);
        tap(&mut rt, "rows/1");
        settle(&mut rt);
        assert!(texts(&rt, "details-location").concat().contains("Album"), "where it is");
        assert_eq!(super::generated::rect_of(&rt, "details-reason-icon").is_some(), why.is_some(), "the sign goes with a reason");
        assert_eq!(texts(&rt, "details-reason"), why.into_iter().map(String::from).collect::<Vec<_>>());
    }
}

/// The selected row stays in view as the pane opens and the window shrinks.
#[test]
fn the_selected_row_stays_in_view() {
    let service = MemoryService::new().with_torrents((0..20).map(|i| torrent(i, &format!("Torrent {i:02}"))).collect());
    let mut rt = app(service);
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/0");
    rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
    for _ in 0..3 {
        settle(&mut rt);
    }
    assert!(rt.find("details").is_some(), "the pane opened");
    assert!(on_screen(&rt, "rows/19"), "in view once the pane opened");
    for (w, h) in [(960.0, 480.0), (800.0, 400.0), (640.0, 320.0)] {
        resize(&mut rt, w, h);
        assert!(on_screen(&rt, "rows/19"), "in view at {w}×{h}");
    }
}

/// The link field, with Add at its end, sits in the window's middle in the band, Add file…
/// after it, with free room either side to drag the window by; its placeholder shows whole at
/// the default size and at the smallest window. In full screen (no traffic lights) it's in the middle too.
/// The Mac's band, on every OS: the band's layout for Linux's is `tests/band.rs`.
///
/// The block (field, Add, Add file…) is in the middle where the field is at its widest; narrower,
/// the field takes all the room, and the block may sit off the middle.
#[test]
fn the_link_field_is_centred_in_the_band() {
    let mut rt = app(listed());
    rt.state.frame = Box::new(crate::platform::band::Mac);
    for (inset, width, placeholder) in [(67.0, 960.0, PLACEHOLDERS[0]), (0.0, 960.0, PLACEHOLDERS[0]), (67.0, 640.0, PLACEHOLDERS[0])] {
        rt.set_titlebar_inset(inset);
        resize(&mut rt, width, 400.0);
        let field = rect(&rt, "magnet-field");
        let add = rect(&rt, "add-focus");
        let band = rect(&rt, "toolbar");
        assert_eq!((band[1], band[3]), (0.0, crate::style::phantom::spacing().toolbar), "the band");
        assert!(field[1] >= 0.0 && field[1] + field[3] <= band[3], "the field in the band");
        assert!(add[0] > field[0] + field[2] && rect(&rt, "add-file")[0] > add[0] + add[2], "Add, then Add file…, after the field");
        let add_file = rect(&rt, "add-file");
        let middle = (field[0] + add_file[0] + add_file[2]) / 2.0;
        if field[2] >= toolbar::FIELD_MAX - 0.5 {
            assert!((middle - width / 2.0).abs() < 1.0, "the block in the middle at {width} (inset {inset}): {field:?} {add_file:?}");
        } else {
            let (left, right) = (rect(&rt, "band-left"), rect(&rt, "band-right"));
            assert!(left[2] < toolbar::DRAG_MIN + 1.0 && right[2] < toolbar::DRAG_MIN + 1.0, "a short field takes the room at {width}");
        }
        let (left, right) = (rect(&rt, "band-left"), rect(&rt, "band-right"));
        assert!(left[0] >= inset && left[0] + left[2] <= field[0] + 0.5, "free room left of the field");
        assert!(right[0] >= rect(&rt, "add-file")[0], "free room right of Add file…");
        assert!(left[2] >= toolbar::DRAG_MIN - 0.5 && right[2] >= toolbar::DRAG_MIN - 0.5, "room to drag at {width}: {left:?} {right:?}");
        assert!(
            right[0] >= rect(&rt, "add-file")[0] + rect(&rt, "add-file")[2] && (right[0] + right[2] - (width - 12.0)).abs() < 1.0,
            "free to the band's edge"
        );
        assert_eq!(texts(&rt, "magnet-field").concat(), placeholder, "at {width}");
        assert!(rect(&rt, "list")[1] >= band[3], "the list under the band");
    }
}

/// A torrent selected before the window first lays out (as a scene, or a selection kept) is in
/// view at the smallest size, under its pane.
#[test]
fn a_row_selected_from_the_start_is_in_view() {
    let service = MemoryService::new().with_torrents((0..20).map(|i| torrent(i, &format!("Torrent {i:02}"))).collect());
    let mut rt = app(service);
    rt.state.table.select("15");
    resize(&mut rt, 640.0, 320.0);
    assert!(rt.find("details").is_some(), "the pane is open");
    assert!(on_screen(&rt, "rows/15"));
}

// ---- The row toggle ----

/// A torrent running, one paused, one in Error (disk full), ids 0, 1 and 2.
fn of_each_status() -> MemoryService {
    let with = |id, status| TorrentInfo { status, ..torrent(id, &format!("Torrent {id}")) };
    MemoryService::new().with_torrents(vec![
        torrent(0, "Torrent 0"),
        with(1, Status::Paused),
        with(2, Status::Error { failure: TorrentFailure::DiskFull }),
    ])
}

fn status_of(rt: &Runtime<Phantom>, id: u64) -> Status {
    rt.state.torrents.iter().find(|t| t.id == id).unwrap().status.clone()
}

/// A running torrent's toggle pauses it (❚❚), a paused one's resumes it (▶), and so does one in
/// Error's, which retries.
#[test]
fn a_row_toggle_pauses_what_runs_and_resumes_the_rest() {
    let mut rt = app(of_each_status());
    resize(&mut rt, 960.0, 600.0);
    assert_eq!([0, 1, 2].map(|id| toggle(&rt, id)), [Some("Pause".into()), Some("Resume".into()), Some("Resume".into())]);
}

/// A click on a toggle acts on its torrent only, and the selection stays where it was.
#[test]
fn a_click_on_a_toggle_acts_on_its_torrent_only_and_leaves_the_selection() {
    let mut rt = app(of_each_status());
    resize(&mut rt, 960.0, 600.0);
    tap(&mut rt, "rows/2");
    tap(&mut rt, "rows/0/toggle");
    assert_eq!(status_of(&rt, 0), Status::Paused, "its own torrent");
    assert_eq!(status_of(&rt, 1), Status::Paused, "the other rows are as they were");
    assert!(matches!(status_of(&rt, 2), Status::Error { .. }), "even the selected one");
    assert_eq!(crate::model::selected_torrents(&rt.state.table), [2], "the selection stays");
    assert_eq!(toggle(&rt, 0).as_deref(), Some("Resume"), "and it offers the way back");

    tap(&mut rt, "rows/1/toggle");
    assert_eq!(status_of(&rt, 1), Status::Downloading, "a paused one runs");
    assert_eq!(crate::model::selected_torrents(&rt.state.table), [2]);
}

/// A row's toggle is offered as its command is for its torrent alone, as the row menu and Space offer
/// it: a running torrent whose Delete left some of its files (Error, Not trashed) can't Resume, part
/// of it being gone, but can Pause, so its ❚❚ pauses it, and then shows ▶, greyed.
#[test]
fn a_toggle_is_offered_as_its_command_is_for_its_torrent() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "Album")]).trash_partly("Album"));
    resize(&mut rt, 960.0, 600.0);
    tap(&mut rt, "rows/0");
    rt.key(crate::shortcuts::keys(crate::commands::OnTorrents::Delete)[0].event());
    settle(&mut rt);
    let t = rt.state.torrents.iter().find(|t| t.id == 0).expect("listed");
    assert!(matches!(t.status, Status::Error { failure: TorrentFailure::NotTrashed { .. } }), "{:?}", t.status);
    assert!(t.actions.does(proto::Action::Pause) && !t.actions.does(proto::Action::Resume), "{:?}", t.actions);
    assert_eq!(toggle(&rt, 0).as_deref(), Some("Pause"));
    assert_eq!(toggle_of(&rt, 0).expect("a toggle").opacity, 1.0, "not greyed");
    tap(&mut rt, "rows/0/toggle");
    let t = rt.state.torrents.iter().find(|t| t.id == 0).expect("listed");
    assert!(!t.actions.does(proto::Action::Pause), "paused: {:?}", t.actions);
    assert_eq!(toggle(&rt, 0).as_deref(), Some("Resume"), "and it shows what it would do next");
    assert!(toggle_of(&rt, 0).expect("a toggle").opacity < 1.0, "greyed: part of it is gone");
}

/// Where the service lists neither Pause nor Resume (a torrent whose info couldn't be fetched) the
/// row's toggle is the same button greyed: a click on it does nothing and doesn't select the row, it
/// has no hover or press state, and its tip says why, as the service does. Its icon is what it would do: ❚❚ where it isn't known stopped.
#[test]
fn a_toggle_the_service_lists_no_action_for_is_shown_disabled() {
    let failed = TorrentInfo {
        status: Status::Error { failure: TorrentFailure::FetchFailed { detail: "no peers".into() } },
        ..torrent(1, "Torrent 1")
    };
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "Torrent 0"), failed]));
    resize(&mut rt, 960.0, 600.0);
    tap(&mut rt, "rows/0");
    let neither = rt.state.torrents.iter().find(|t| t.id == 1).unwrap();
    assert_ne!(
        crate::commands::row_toggle(&rt.state, neither).1,
        crate::commands::Offer::Enabled,
        "the service lists neither: {:?}",
        neither.actions
    );

    let off = toggle_of(&rt, 1).expect("a toggle");
    assert_eq!(off.help.as_deref(), Some("No info: fetching it failed"), "its tip says why, as the service does");
    assert!(off.opacity < 1.0 && off.fill.a > 0.0, "the same button, greyed: {} {:?}", off.opacity, off.fill);
    assert_eq!(toggle_of(&rt, 0).expect("a toggle").opacity, 1.0, "a torrent that can act isn't");
    assert_eq!(toggle(&rt, 1), Some("Pause".into()), "it isn't known stopped: ❚❚");
    let (x, y) = (off.rect[0] + off.rect[2] / 2.0, off.rect[1] + off.rect[3] / 2.0);
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(toggle_of(&rt, 1).expect("a toggle").hover, 0.0, "no hover state");
    rt.pointer_down(x, y);
    settle(&mut rt);
    assert_eq!(toggle_of(&rt, 1).expect("a toggle").press, 0.0, "no press state");
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(crate::model::selected_torrents(&rt.state.table), [0], "a click on it doesn't select its row");
    assert!(matches!(status_of(&rt, 1), Status::Error { .. }), "and does nothing");
}

/// The toggle is no column: not in the order, not in the columns menu, in front of every column
/// whatever the order, and there at the narrowest window, where columns hide.
#[test]
fn the_toggle_is_no_column_and_stays_first() {
    let mut rt = app(of_each_status());
    let mut order = Column::ALL.to_vec();
    order.reverse();
    rt.state.prefs = WindowPrefs::new(Kept { order: ColumnOrder::try_from(order).unwrap(), ..Kept::default() }, |_, _| {});
    for (w, h) in [(960.0, 600.0), (640.0, 320.0)] {
        resize(&mut rt, w, h);
        let toggle = rect(&rt, "rows/0/toggle");
        for (column, at) in header(&rt) {
            assert!(toggle[0] + toggle[2] <= at[0] + 0.5, "the toggle before {column:?} at {w}");
        }
        assert!(rt.find("rows/0/toggle").is_some() && !header(&rt).is_empty());
    }
    assert!(!rt.state.prefs.order().columns().iter().any(|c| c.id() == "toggle"));
    let grip = element(&rt, "table/header/eta");
    rt.secondary_down(grip.rect[0] + grip.rect[2] / 2.0, grip.rect[1] + grip.rect[3] / 2.0);
    rt.secondary_up(grip.rect[0] + grip.rect[2] / 2.0, grip.rect[1] + grip.rect[3] / 2.0);
    settle(&mut rt);
    let items: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitemcheckbox" && e.path.contains("columns-menu"))
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(items.len(), Column::ALL.len(), "the columns menu lists the columns only: {items:?}");
}

/// The toggle's glyph color in row `id`.
fn glyph(rt: &Runtime<Phantom>, id: u64) -> Option<rune::Color> {
    let inside = format!("/toggle-button-{id}/");
    rt.elements().into_iter().find(|e| !e.exiting && e.role == "icon" && e.path.contains(&inside)).and_then(|e| e.text_color)
}

/// The toggle is muted, and in full strength while its row is hovered or selected.
#[test]
fn the_toggle_is_muted_until_its_row_is_hovered_or_selected() {
    let mut rt = app(of_each_status());
    resize(&mut rt, 960.0, 600.0);
    let rest = glyph(&rt, 1).expect("a glyph");
    assert_eq!([glyph(&rt, 0), glyph(&rt, 2)], [Some(rest); 2], "muted all alike");
    tap(&mut rt, "rows/2");
    let strong = glyph(&rt, 2).unwrap();
    assert_ne!(strong, rest, "selected: full strength");
    assert_eq!([glyph(&rt, 0), glyph(&rt, 1)], [Some(rest); 2], "the others rest");
    // Over any cell of a row, not the toggle's own.
    let (x, y) = rt.find("rows/1/name").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(glyph(&rt, 1), Some(strong), "hovered: full strength");
    assert_eq!(glyph(&rt, 0), Some(rest), "the row beside doesn't");
    let (x, y) = rt.find("rows/0/size").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!([glyph(&rt, 0), glyph(&rt, 1)], [Some(strong), Some(rest)], "it follows the pointer");
    // In a cell's padding too: the hover is the whole row's.
    let ([x, y, _, h], _) = rt.presented("rows/1/size").unwrap();
    rt.pointer_move(x + 2.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!([glyph(&rt, 0), glyph(&rt, 1)], [Some(rest), Some(strong)], "the padding is the row's");
}

/// In Phantom's look the pointer going from row to row, in the list and in Files, builds no view: Rune paints the row's
/// light, and their toggles' by it (#1433).
#[test]
fn in_phantom_the_pointer_over_the_rows_builds_no_view() {
    let album = super::files::album([false; 3], [false; 3], None);
    let mut rt = app(album.with_torrents(vec![torrent(2, "Two"), torrent(3, "Three")]).paused());
    resize(&mut rt, 960.0, 600.0);
    // Rune builds the view again in a debug build, to check that nothing it says is stale.
    rt.check_live_only(false);
    tap(&mut rt, "rows/1");
    super::wait(&mut rt, 1.0);
    let rest = glyph(&rt, 2).expect("a glyph");
    let views = rt.state.screen.locals.views();
    for row in [2, 3, 2] {
        let (x, y) = rt.find(&format!("rows/{row}/name")).expect("a row");
        rt.pointer_move(x, y);
        super::wait(&mut rt, 0.4);
        assert_eq!([2, 3].map(|id| glyph(&rt, id) == Some(rest)), [2, 3].map(|id| id != row), "the toggle of row {row} alone is lit");
    }
    for row in [0, 1, 2] {
        let (x, y) = rt.find(&format!("files/viewport/rows/{row}/path")).expect("a file's row");
        rt.pointer_move(x, y);
        super::wait(&mut rt, 0.4);
    }
    assert_eq!(rt.state.screen.locals.views(), views, "views built");
}

/// In Phantom Thieves and Jose's Shop a row steps in under the pointer, in the list and in Files, the chosen row's list
/// too, and the view isn't built: the pointer moves the row itself (#1768).
#[test]
fn in_styles_whose_rows_step_the_pointer_over_the_rows_builds_no_view() {
    use crate::style::{AppStyle, jose::JOSE, thieves::THIEVES};
    for style in [&THIEVES as &'static dyn AppStyle, &JOSE] {
        let album = super::files::album([false; 3], [false; 3], None);
        let mut rt = app(album.with_torrents(vec![torrent(2, "Two"), torrent(3, "Three")]).paused());
        super::progress::in_style(&mut rt, style);
        resize(&mut rt, 960.0, 600.0);
        rt.check_live_only(false);
        tap(&mut rt, "rows/1");
        super::wait(&mut rt, 1.5);
        let at = |rt: &Runtime<Phantom>, cell: &str| rt.find(cell).unwrap_or_else(|| panic!("no {cell}"));
        let views = rt.state.screen.locals.views();
        for (list, rows, column) in [("rows", [2, 3], "name"), ("files/viewport/rows", [0, 1], "path")] {
            let cells = rows.map(|row| format!("{list}/{row}/{row}/{column}"));
            let rest = cells.each_ref().map(|cell| at(&rt, cell).0);
            for on in [0, 1, 0] {
                let (x, y) = at(&rt, &cells[on]);
                rt.pointer_move(x, y);
                super::wait(&mut rt, 0.6);
                let stepped = [0, 1].map(|i| (at(&rt, &cells[i]).0 - rest[i]).round());
                assert_eq!(stepped, [0, 1].map(|i| if i == on { 8.0 } else { 0.0 }), "{}, {list}: row {on} alone steps in", style.id());
            }
        }
        assert_eq!(rt.state.screen.locals.views(), views, "{}: views built", style.id());
    }
}

/// In Persona 3's styles a row's light comes and goes under the pointer and its name turns with it, in the list and in
/// Files, the chosen row's list too, and the view isn't built (#1768).
#[test]
fn in_persona_3_the_pointer_over_the_rows_builds_no_view() {
    for style in crate::style::reload::BOTH {
        let album = super::files::album([false; 3], [false; 3], None);
        let mut rt = app(album.with_torrents(vec![torrent(2, "Two"), torrent(3, "Three")]).paused());
        super::progress::in_style(&mut rt, style);
        resize(&mut rt, 960.0, 600.0);
        rt.state.screen.locals.hold_turning(true);
        rt.check_live_only(false);
        tap(&mut rt, "rows/1");
        super::wait(&mut rt, 1.5);
        let ink = |rt: &Runtime<Phantom>, i: usize| super::text_color(rt, &format!("rows/{}/", i + 2), ["Two", "Three"][i]);
        let rest = ink(&rt, 0);
        let mut views = rt.state.screen.locals.views();
        for (list, rows, column) in [("rows", [2, 3], "name"), ("files/viewport/rows", [0, 1], "path")] {
            let paths = rows.map(|row| format!("{list}/{row}"));
            let shots = |rt: &mut Runtime<Phantom>| {
                paths.each_ref().map(|path| rt.capture_subtree_pixels(path).expect("drawn on the CPU").rgba().to_vec())
            };
            let dark = shots(&mut rt);
            for on in [0, 1, 0] {
                let (x, y) = rt.find(&format!("{}/{column}", paths[on])).expect("a row");
                rt.pointer_move(x, y);
                super::wait(&mut rt, 0.6);
                assert_eq!(rt.state.screen.locals.views(), views, "{style}, {list}: views built");
                let now = shots(&mut rt);
                assert_eq!([0, 1].map(|i| now[i] != dark[i]), [0, 1].map(|i| i == on), "{style}, {list}: row {on} alone is lit");
                if list == "rows" {
                    assert_eq!([0, 1].map(|i| ink(&rt, i) != rest), [0, 1].map(|i| i == on), "{style}: its name alone turns");
                }
                rt.update(|_, _| ());
                super::wait(&mut rt, 0.6);
                assert!(shots(&mut rt) == now, "{style}, {list}: row {on} looks as a view built for it has it");
                views = rt.state.screen.locals.views();
            }
        }
    }
}

/// With motion reduced a row is there and gone at once, painted again though nothing moves and no view is built (#1768).
#[test]
fn with_motion_reduced_the_pointer_over_the_rows_shows_at_once() {
    use crate::style::{AppStyle, jose::JOSE, thieves::THIEVES};
    for style in [&THIEVES as &'static dyn AppStyle, &JOSE] {
        let mut rt = app(MemoryService::new().with_torrents((1..4).map(|id| torrent(id, "One")).collect()).paused());
        super::progress::in_style(&mut rt, style);
        resize(&mut rt, 960.0, 600.0);
        rt.set_system_reduced_motion(true);
        rt.state.screen.locals.hold_turning(true);
        rt.check_live_only(false);
        super::wait(&mut rt, 1.5);
        let shot = |rt: &mut Runtime<Phantom>| rt.capture_subtree_pixels("list").expect("drawn on the CPU").rgba().to_vec();
        let mut last = shot(&mut rt);
        for row in [Some(1), Some(2), Some(3), Some(2), None] {
            match row.map(|row| rt.find(&format!("rows/{row}/{row}/name")).expect("a row")) {
                Some((x, y)) => rt.pointer_move(x, y),
                None => rt.pointer_leave(),
            }
            rt.frame(FRAME);
            let moved = shot(&mut rt);
            assert!(moved != last, "{}: {row:?} shows", style.id());
            rt.update(|_, _| ());
            rt.frame(FRAME);
            assert!(shot(&mut rt) == moved, "{}: {row:?} looks as a view built for it has it", style.id());
            last = moved;
        }
    }
}

/// The toggle looks like a button: a small rounded fill at rest (in the light look as in the dark),
/// a hover and a press state, inside its row's height, so the row doesn't grow.
#[test]
fn the_toggle_looks_like_a_button() {
    for dark in [false, true] {
        let mut rt = super::app_in(of_each_status(), dark);
        resize(&mut rt, 960.0, 600.0);
        let button = toggle_of(&rt, 0).expect("a toggle");
        assert!(button.fill.a > 0.0 && button.radius > 0.0, "a rounded fill at rest (dark: {dark}): {:?}", button.fill);
        assert_eq!(button.hover, 0.0, "not hovered");
        let row = rect(&rt, "rows/0");
        assert!(button.rect[3] <= row[3] - 4.0 && button.rect[2] <= 36.0, "compact: {:?} in {row:?}", button.rect);
        let (x, y) = (button.rect[0] + button.rect[2] / 2.0, button.rect[1] + button.rect[3] / 2.0);
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert!(toggle_of(&rt, 0).expect("a toggle").hover > 0.0, "a hover state");
        rt.pointer_down(x, y);
        settle(&mut rt);
        assert!(toggle_of(&rt, 0).expect("a toggle").press > 0.0, "a pressed state");
        rt.pointer_up(x, y);
    }
}

/// The toolbar has the field, Add and Add file…: no Resume or Pause (the row has its toggle, the
/// row menu its items).
#[test]
fn the_toolbar_has_no_resume_or_pause() {
    let mut rt = app(listed());
    tap(&mut rt, "rows/0");
    settle(&mut rt);
    assert!(rt.find("pause").is_none() && rt.find("resume").is_none());
    assert!(rt.find("add").is_some() && rt.find("add-file").is_some() && rt.find("magnet-field").is_some());
}

// ---- Info: the facts ----

/// Info holds what it uploaded and its ratio, with the info hash and the magnet link, in that order;
/// the original name after a Rename. None of it is in the header.
#[test]
fn the_info_tab_has_the_facts_the_hash_and_the_link() {
    let mut rt = app(tears("Tears of Steel (2012)"));
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    tap(&mut rt, "tab-info");
    assert_eq!(texts(&rt, "info-uploaded"), ["960.0 MiB"]);
    assert_eq!(texts(&rt, "info-ratio"), ["0.28"]);
    assert_eq!(texts(&rt, "info-hash"), [format!("{:040x}", 1)]);
    assert!(rt.find("info-limit").is_none() && rt.find("info-original").is_none(), "no limit, never renamed");
    let labels: Vec<String> =
        texts(&rt, "info").into_iter().filter(|t| ["Uploaded", "Ratio", "Info hash", "Magnet link"].contains(&t.as_str())).collect();
    assert_eq!(labels, ["Uploaded", "Ratio", "Info hash", "Magnet link"], "in this order");
    let header = texts(&rt, "details-header").concat();
    assert!(!header.contains("Uploaded") && !header.contains("Ratio") && !header.contains("960"), "not in the header: {header:?}");
}

/// A torrent stopped at a seeding limit says so on Info, and a renamed one its original name.
#[test]
fn the_info_tab_has_the_seeding_limit_and_the_original_name() {
    let ratio = proto::Ratio::new(200).unwrap();
    let done = TorrentInfo {
        status: Status::Done { reached: Some(proto::Reached::Ratio(ratio)) },
        content: Some(Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(1 << 30) }),
        uploaded_bytes: 2 << 30,
        original_name: Some("Big Buck Bunny (2008)".into()),
        ..torrent(1, "Bunny")
    };
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), done]));
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    tap(&mut rt, "tab-info");
    assert_eq!(texts(&rt, "info-limit"), ["Stopped seeding at ratio 2.0"]);
    assert_eq!(texts(&rt, "info-ratio"), ["2.00"]);
    assert_eq!(texts(&rt, "info-original"), ["Big Buck Bunny (2008)"]);
    assert!(rt.find("details-reason").is_none(), "not a problem: nothing on the header's second line");
}

/// A torrent's only file set Off and back moves nothing: with no size left there's no ratio to
/// say, so its line on Info says "–" and stays, and the pane keeps its height, on either tab.
#[test]
fn a_torrents_only_file_set_off_and_back_keeps_the_panes_height() {
    let content = Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(1 << 30) };
    let done = TorrentInfo { content: Some(content), uploaded_bytes: 1 << 29, ..torrent(1, "Movie.mkv") };
    let movie = File {
        original: None,
        index: 0,
        path: "Movie.mkv".into(),
        size_bytes: 1 << 30,
        progress_bytes: Some(1 << 30),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), done]).with_files(1, vec![movie]));
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let height = rect(&rt, "details")[3];
    for (size, ratio) in [(0, "–"), (1 << 30, "0.50")] {
        super::click_priority(&mut rt, 0);
        settle(&mut rt);
        let wanted = rt.state.torrents.iter().find(|t| t.id == 1).unwrap().content.unwrap().size_bytes;
        assert_eq!(wanted, size);
        assert!((rect(&rt, "details")[3] - height).abs() < 0.5, "{} of {height} with {size} wanted", rect(&rt, "details")[3]);
        tap(&mut rt, "tab-info");
        settle(&mut rt);
        assert_eq!(texts(&rt, "info-ratio"), [ratio]);
        assert!((rect(&rt, "details")[3] - height).abs() < 0.5);
        tap(&mut rt, "tab-files");
        settle(&mut rt);
    }
}
/// Editing moves nothing (#87): the pane keeps its height in every frame while a torrent stopped at
/// its seeding limit, renamed before, is renamed again from its file's menu and then moved: Moving
/// keeps the limit's line on Info, which the user saw go for the moment a rename ran, and so does
/// Waiting to move, when it's moved behind another torrent. (The fake's
/// Rename is done at once; its Move shows Moving, as the engine's Rename does.)
#[test]
fn a_rename_or_a_move_keeps_the_panes_height_in_every_frame() {
    let ratio = proto::Ratio::new(200).unwrap();
    let stopped = TorrentInfo {
        status: Status::Done { reached: Some(proto::Reached::Ratio(ratio)) },
        content: Some(Content { size_bytes: 1 << 30, full_size_bytes: 1 << 30, progress_bytes: Some(1 << 30) }),
        original_name: Some("Movie (2025).mkv".into()),
        ..torrent(1, "Movie.mkv")
    };
    let movie = File {
        original: None,
        index: 0,
        path: "Movie.mkv".into(),
        size_bytes: 1 << 30,
        progress_bytes: Some(1 << 30),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    let service = MemoryService::new().with_torrents(vec![torrent(0, "a"), stopped]).with_files(1, vec![movie]).moves_take(1.0);
    let mut rt = app(service);
    resize(&mut rt, 960.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let height = rect(&rt, "details")[3];
    let mut heights = Vec::new();
    let frames = |rt: &mut Runtime<Phantom>, n: usize, heights: &mut Vec<f32>| {
        for _ in 0..n {
            rt.frame(FRAME);
            heights.push(rect(rt, "details")[3]);
        }
    };
    super::placing::file_pick(&mut rt, 0, "Rename…");
    rt.paste("Film");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    frames(&mut rt, 30, &mut heights);
    assert_eq!(status_of(&rt, 1), Status::Done { reached: Some(proto::Reached::Ratio(ratio)) });
    assert_eq!(rt.state.torrents.iter().find(|t| t.id == 1).unwrap().display_name(), "Film.mkv", "renamed");

    rt.update(|s, _| crate::model::moving::start(s, vec![1], proto::platform::test_path("/Films")));
    let mut moving = false;
    for _ in 0..120 {
        frames(&mut rt, 1, &mut heights);
        moving |= matches!(status_of(&rt, 1), Status::Moving { .. });
    }
    assert!(moving, "it showed Moving");
    assert!(matches!(status_of(&rt, 1), Status::Done { .. }), "{:?}", status_of(&rt, 1));

    // Moved again behind another torrent's Move: it waits its turn, then moves.
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1], proto::platform::test_path("/Elsewhere")));
    let mut waited = false;
    for _ in 0..240 {
        frames(&mut rt, 1, &mut heights);
        waited |= matches!(status_of(&rt, 1), Status::WaitingToMove { .. });
    }
    assert!(waited, "it waited to move");
    assert!(matches!(status_of(&rt, 1), Status::Done { .. }), "{:?}", status_of(&rt, 1));
    let moved: Vec<(usize, f32)> = heights.iter().copied().enumerate().filter(|(_, h)| (h - height).abs() > 0.5).collect();
    assert!(moved.is_empty(), "the pane was {height} tall; frames where it wasn't: {moved:?}");
}

/// With nothing selected, a click on a toggle still selects nothing, and no pane opens.
#[test]
fn a_toggle_clicked_with_nothing_selected_selects_nothing() {
    let mut rt = app(super::with_an_album().paused());
    resize(&mut rt, 960.0, 900.0);
    tap(&mut rt, "rows/0/toggle");
    assert_eq!(status_of(&rt, 0), Status::Downloading, "it resumed");
    assert_eq!(crate::model::selected_torrents(&rt.state.table), Vec::<u64>::new());
    assert!(rt.find("details").is_none(), "no pane");
}

/// Presses the resize handle of `column` and drags it by `dx`.
fn resize_column(rt: &mut Runtime<Phantom>, column: Column, dx: f32) {
    drag(rt, &format!("table/edges/{}/resize", column.id()), dx);
}

/// A column's resize handle lies over the edge: half of it on the next column's title, which neither sorts by a
/// press there nor moves.
#[test]
fn a_resize_handle_takes_a_press_on_both_sides_of_its_edge() {
    for off in [-3.0, 3.0] {
        let mut rt = app(listed());
        resize(&mut rt, 1400.0, 540.0);
        let (before, own) = (shown(&rt), width_of(&rt, Column::Size));
        let edge = right_of(&rt, Column::Size);
        let [_, y, _, h] = rect(&rt, "table/header/size");
        let (x, y) = (edge + off, y + h / 2.0);
        rt.pointer_down(x, y);
        for step in 1..=10 {
            rt.pointer_move(x + step as f32 * 3.0, y);
            rt.frame(FRAME);
        }
        rt.pointer_up(x + 30.0, y);
        settle(&mut rt);
        assert!((width_of(&rt, Column::Size) - own - 30.0).abs() < 1.0, "{off} from the edge: {own} then {}", width_of(&rt, Column::Size));
        // None changed places: the last ones may no longer fit beside a wider Size.
        assert!(before.starts_with(&shown(&rt)), "{off} from the edge: {:?}", shown(&rt));
        assert_eq!(rt.state.table.sort(), None, "{off} from the edge");
    }
}

/// A title dragged away and back, let go where it was pressed, is no click.
#[test]
fn a_title_dragged_and_brought_back_does_not_sort() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    let (x, y) = rt.find("table/header/size/inner/title/place").unwrap();
    rt.pointer_down(x, y);
    for dx in [10.0, 20.0, 10.0, 0.0] {
        rt.pointer_move(x + dx, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!((shown(&rt), rt.state.table.sort()), (Column::ALL.to_vec(), None));
}

/// The right edge of `column`'s header cell.
fn right_of(rt: &Runtime<Phantom>, column: Column) -> f32 {
    let r = header(rt).into_iter().find(|(c, _)| *c == column).unwrap_or_else(|| panic!("{column:?} not shown")).1;
    r[0] + r[2]
}

/// Where the last shown column ends, and where the list does.
fn ends(rt: &Runtime<Phantom>) -> (f32, f32) {
    let last = header(rt).last().map(|(_, r)| r[0] + r[2]).unwrap();
    let list = rect(rt, "table");
    (last, list[0] + list[2])
}

/// Dragging Progress's right edge by +40 moves that edge and nothing left of it: its own left
/// edge, Name's width and every column before it stay.
#[test]
fn a_dragged_edge_leaves_the_columns_left_of_it_in_place() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    let before = header(&rt);
    resize_column(&mut rt, Column::Progress, 40.0);
    let after = header(&rt);
    let progress = before.iter().position(|(c, _)| *c == Column::Progress).unwrap();
    for i in 0..=progress {
        assert!((after[i].1[0] - before[i].1[0]).abs() < 0.5, "{:?}'s left edge: {:?} then {:?}", after[i].0, before[i].1, after[i].1);
    }
    assert!((after[progress].1[2] - before[progress].1[2] - 40.0).abs() < 0.5, "Progress is 40 wider");
    for i in 0..progress {
        assert!((after[i].1[2] - before[i].1[2]).abs() < 0.5, "{:?} keeps its width", after[i].0);
    }
}

/// Name keeps the width it had when another column is dragged, wider or narrower.
#[test]
fn name_keeps_its_width_while_another_column_is_dragged() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    let name = width_of(&rt, Column::Name);
    resize_column(&mut rt, Column::Size, 60.0);
    assert!((width_of(&rt, Column::Name) - name).abs() < 0.5, "wider Size");
    resize_column(&mut rt, Column::Progress, -30.0);
    assert!((width_of(&rt, Column::Name) - name).abs() < 0.5, "narrower Progress");
}

/// The dragged edge is under the pointer at every step, whatever the columns do: the room a
/// narrower Name frees stays empty until the next column fits whole, then that column appears.
#[test]
fn a_drag_follows_the_pointer_and_a_column_appears_when_it_fits() {
    let mut rt = app(listed());
    resize(&mut rt, 800.0, 540.0);
    let (x, y) = rt.find("table/edges/name/resize").unwrap();
    let start = right_of(&rt, Column::Name);
    let (mut count, mut gap, mut appeared) = (shown(&rt).len(), false, false);
    assert!(count < Column::ALL.len());
    rt.pointer_down(x, y);
    for step in 1..=60 {
        let dx = -2.0 * step as f32;
        rt.pointer_move(x + dx, y);
        rt.frame(FRAME);
        let edge = right_of(&rt, Column::Name);
        assert!((edge - (start + dx)).abs() < 0.5, "step {step}: the edge is at {edge}, the pointer moved {dx} from {start}");
        let (last, end) = ends(&rt);
        assert!(last <= end + 0.5, "step {step}: columns reach {last}, the list {end}");
        let n = shown(&rt).len();
        if n > count {
            assert!(gap, "a column appears only after the room was empty");
            appeared = true;
        } else if end - last > 0.5 {
            gap = true;
        }
        assert!(n >= count, "no column goes while Name shrinks");
        count = n;
    }
    rt.pointer_up(x - 120.0, y);
    settle(&mut rt);
    assert!(appeared, "a column came");
}

/// Growing a column pushes the last one out once it no longer fits, and the others stay where
/// they were.
#[test]
fn growing_a_column_pushes_the_last_out() {
    let mut rt = app(listed());
    resize(&mut rt, 900.0, 540.0);
    let before = shown(&rt);
    resize_column(&mut rt, Column::Name, -400.0);
    let roomy = shown(&rt);
    assert!(roomy.len() > before.len(), "Name narrower brings columns: {before:?} then {roomy:?}");
    let progress = header(&rt).into_iter().find(|(c, _)| *c == Column::Progress).unwrap().1;
    resize_column(&mut rt, Column::Progress, 250.0);
    assert!(shown(&rt).len() < roomy.len(), "the last column hides");
    let now = header(&rt).into_iter().find(|(c, _)| *c == Column::Progress).unwrap().1;
    assert!((now[0] - progress[0]).abs() < 0.5, "Progress's left edge stays");
    let (last, end) = ends(&rt);
    assert!(last <= end + 0.5);
}

/// A window resize: Name, unsized, takes the change; sized, it keeps its width and the room at
/// the right end grows and shrinks, columns appearing and hiding there.
#[test]
fn a_window_resize_goes_to_name_unless_it_was_sized() {
    let mut rt = app(listed());
    resize(&mut rt, 1000.0, 540.0);
    let name = width_of(&rt, Column::Name);
    resize(&mut rt, 1100.0, 540.0);
    assert!((width_of(&rt, Column::Name) - name - 100.0).abs() < 0.5, "Name takes the change");

    resize_column(&mut rt, Column::Name, -40.0);
    let sized = width_of(&rt, Column::Name);
    let count = shown(&rt).len();
    resize(&mut rt, 1300.0, 540.0);
    assert!((width_of(&rt, Column::Name) - sized).abs() < 0.5, "Name keeps its width");
    assert!(shown(&rt).len() >= count);
    resize(&mut rt, 760.0, 540.0);
    assert!((width_of(&rt, Column::Name) - sized).abs() < 0.5, "Name keeps its width");
    assert!(shown(&rt).len() < count, "columns hide at the right end");
    let (last, end) = ends(&rt);
    assert!(last <= end + 0.5);
}

/// Whether each grip lies over its header cell, and the columns end inside the list.
fn assert_grips_over_cells(rt: &Runtime<Phantom>, at: &str) {
    let elements = rt.elements();
    for (c, cell) in header(rt) {
        let grip = element_in(&elements, &format!("table/header/{}", c.id())).rect;
        assert!((grip[0] - cell[0]).abs() < 0.5 && (grip[2] - cell[2]).abs() < 0.5, "{at}: {c:?}: grip {grip:?} over its cell {cell:?}");
    }
    let (last, end) = ends(rt);
    assert!(last <= end + 0.5, "{at}: the columns reach {last}, the list {end}");
}

/// Every edge, in a narrow and a wide window, wider and narrower: the edge is under the pointer
/// until it reaches its bounds or the list's end, where it stops (the column never drags itself
/// out of the list); the grips stay over the cells at every step, and Escape puts it all back.
#[test]
fn every_edge_follows_the_pointer_until_it_stops_and_escape_puts_it_back() {
    for c in [Column::Name, Column::Progress, Column::Size, Column::Down, Column::Up, Column::Peers, Column::Eta] {
        for (w, sign) in [(700.0, 1.0), (700.0, -1.0), (1400.0, 1.0), (1400.0, -1.0)] {
            let mut rt = app(listed());
            resize(&mut rt, w, 540.0);
            if !shown(&rt).contains(&c) {
                continue;
            }
            let start = right_of(&rt, c);
            let (x, y) = rt.find(&format!("table/edges/{}/resize", c.id())).unwrap();
            rt.pointer_down(x, y);
            let mut stopped = false;
            for step in 1..=40 {
                let dx = sign * 7.0 * step as f32;
                rt.pointer_move(x + dx, y);
                rt.frame(FRAME);
                let at = format!("{c:?} at {w}, {dx}");
                assert!(shown(&rt).contains(&c), "{at}: it dragged itself out");
                let under = (right_of(&rt, c) - (start + dx)).abs() < 0.5;
                assert!(!(stopped && under), "{at}: under the pointer again after it stopped");
                stopped |= !under;
                assert_grips_over_cells(&rt, &at);
            }
            rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            rt.pointer_up(x, y);
            settle(&mut rt);
            assert!((right_of(&rt, c) - start).abs() < 0.5, "{c:?} at {w}: Escape puts the edge back");
            assert_eq!(rt.state.prefs.width(Column::Name), None, "{c:?} at {w}: and Name to taking the rest");
        }
    }
}

/// A drag that comes back to where it began leaves the edge there, not where it last moved from.
#[test]
fn a_drag_back_to_where_it_began_puts_the_edge_back() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    let own = width_of(&rt, Column::Size);
    let (x, y) = rt.find("table/edges/size/resize").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 20.0, y);
    rt.frame(FRAME);
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    assert!((width_of(&rt, Column::Size) - own).abs() < 0.5, "back under the pointer: {own} then {}", width_of(&rt, Column::Size));
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!((width_of(&rt, Column::Size) - own).abs() < 0.5, "and kept there");
}

/// `gui.json` widths far wider or narrower than any list: the first column is cut to the list,
/// the rest hide, the grips lie over the cells, and its edge still drags.
#[test]
fn a_kept_width_wider_than_the_window_is_cut_to_it() {
    let progress_first = ColumnOrder::try_from(vec![
        Column::Progress,
        Column::Name,
        Column::Status,
        Column::Size,
        Column::Down,
        Column::Up,
        Column::Peers,
        Column::Eta,
    ])
    .unwrap();
    for order in [ColumnOrder::default(), progress_first] {
        let widths = ColumnWidths::try_from(
            [(Column::Name, 1.0e30), (Column::Size, 1.0e-30)].into_iter().collect::<std::collections::BTreeMap<_, _>>(),
        )
        .unwrap();
        let mut rt = app(listed());
        rt.state.prefs = WindowPrefs::unkept(Kept { order: order.clone(), widths, ..Kept::default() });
        resize(&mut rt, 1000.0, 540.0);
        assert_grips_over_cells(&rt, &format!("{order:?}"));
        let first = shown(&rt)[0];
        let edge = right_of(&rt, first);
        // Name, cut to the list, can only narrow; Progress, at its own width, widens.
        let dx = if first == Column::Name { -50.0 } else { 50.0 };
        resize_column(&mut rt, first, dx);
        assert!((right_of(&rt, first) - (edge + dx)).abs() < 0.5, "{first:?}'s edge drags");
        assert_grips_over_cells(&rt, &format!("{order:?}, dragged"));
    }
}

/// Name the only column wanted, sized or not: its edge follows the pointer and the grips stay
/// over it.
#[test]
fn names_edge_drags_when_it_is_the_only_column() {
    for sized in [false, true] {
        let widths: std::collections::BTreeMap<Column, f32> =
            if sized { [(Column::Name, 500.0)].into_iter().collect() } else { Default::default() };
        let widths = ColumnWidths::try_from(widths).unwrap();
        let hidden = Column::ALL.iter().copied().filter(|c| *c != Column::Name).collect();
        let mut rt = app(listed());
        rt.state.prefs = WindowPrefs::unkept(Kept { widths, hidden, ..Kept::default() });
        resize(&mut rt, 1000.0, 540.0);
        assert_eq!(shown(&rt), [Column::Name]);
        let start = right_of(&rt, Column::Name);
        let (x, y) = rt.find("table/edges/name/resize").unwrap();
        rt.pointer_down(x, y);
        for step in 1..=20 {
            let dx = -10.0 * step as f32;
            rt.pointer_move(x + dx, y);
            rt.frame(FRAME);
            assert!((right_of(&rt, Column::Name) - (start + dx)).abs() < 0.5, "sized {sized}, {dx}: under the pointer");
            assert_grips_over_cells(&rt, &format!("sized {sized}, {dx}"));
        }
        rt.pointer_up(x - 200.0, y);
        settle(&mut rt);
        assert_grips_over_cells(&rt, &format!("sized {sized}, let go"));
    }
}

/// A window too narrow for every column: Name dragged narrower gives the room back, so a hidden
/// column comes back once it fits.
#[test]
fn shrinking_name_brings_back_a_hidden_column() {
    let mut rt = app(listed());
    resize(&mut rt, 800.0, 540.0);
    let before = shown(&rt);
    assert!(before.len() < Column::ALL.len(), "something is hidden at 800: {before:?}");
    let name = rect(&rt, "table/header/name")[2];
    resize_column(&mut rt, Column::Name, -(name - 130.0));
    let after = shown(&rt);
    assert!(after.len() > before.len(), "a column comes back: {before:?} then {after:?}");
    let (last, end) = ends(&rt);
    assert!(last <= end + 0.5, "the columns stay in the list: {last} of {end}");
}

/// After Name and two more columns are resized, the grips lie exactly over the header's cells, and
/// a double-click at each cell's drawn edge (the resize handle there, not covered by a grip) puts
/// that column back.
#[test]
fn every_resize_handle_can_be_grabbed_after_resizing() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    for (c, dx) in [(Column::Name, -60.0), (Column::Progress, 40.0), (Column::Size, -20.0)] {
        resize_column(&mut rt, c, dx);
    }
    for (c, cell) in header(&rt) {
        let grip = rect(&rt, &format!("table/header/{}", c.id()));
        assert!((grip[0] - cell[0]).abs() < 0.5 && (grip[2] - cell[2]).abs() < 0.5, "{c:?}: grip {grip:?} over its cell {cell:?}");
    }
    for c in [Column::Name, Column::Progress, Column::Size] {
        assert!(rt.state.prefs.width(c).is_some(), "{c:?} was resized");
        let cell = header(&rt).into_iter().find(|(h, _)| *h == c).unwrap().1;
        let (x, y) = (cell[0] + cell[2] - 1.0, cell[1] + cell[3] / 2.0);
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        settle(&mut rt);
        assert!(rt.state.prefs.width(c).is_none(), "{c:?}'s edge at {x} gives it back");
    }
}

/// A double-click on Name's edge puts Name back to taking the rest.
#[test]
fn a_double_click_on_names_edge_puts_it_back() {
    let mut rt = app(listed());
    resize(&mut rt, 800.0, 540.0);
    let before = shown(&rt);
    resize_column(&mut rt, Column::Name, -150.0);
    assert!(shown(&rt).len() > before.len(), "a narrower Name brings columns back");
    double_click_at(&mut rt, "table/edges/name/resize");
    assert_eq!(shown(&rt), before, "back to taking the rest");
    assert!(rt.state.prefs.width(Column::Name).is_none());
}

/// A double-click on another column's edge puts it back to its own width.
#[test]
fn a_double_click_on_a_columns_edge_puts_it_back() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    let own = header(&rt).into_iter().find(|(c, _)| *c == Column::Size).unwrap().1[2];
    resize_column(&mut rt, Column::Size, 50.0);
    let wider = header(&rt).into_iter().find(|(c, _)| *c == Column::Size).unwrap().1[2];
    assert!((wider - own - 50.0).abs() < 1.0, "Size follows the pointer: {own} then {wider}");
    double_click_at(&mut rt, "table/edges/size/resize");
    let back = header(&rt).into_iter().find(|(c, _)| *c == Column::Size).unwrap().1[2];
    assert!((back - own).abs() < 0.5, "back to {own}: {back}");
}

fn double_click_at(rt: &mut Runtime<Phantom>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key:?}"));
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(rt);
}

fn width_of(rt: &Runtime<Phantom>, column: Column) -> f32 {
    header(rt).into_iter().find(|(c, _)| *c == column).unwrap_or_else(|| panic!("{column:?} not shown")).1[2]
}

/// The widths dragged are kept in `gui.json` when the drag is let go, and drawn again after a
/// restart; a width that isn't one (negative, for no column) is ignored, the file read as if it
/// had none.
#[test]
fn dragged_widths_are_kept_and_restored() {
    let kept = Kept_::new();
    let mut rt = app(listed());
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 1400.0, 540.0);
    assert_eq!(file::read_at::<ColumnWidths>(&kept.path, COLUMN_WIDTHS), None, "nothing kept before");
    resize_column(&mut rt, Column::Size, 50.0);
    resize_column(&mut rt, Column::Name, -30.0);
    let (kept_widths, size) = (kept.read().widths.clone(), width_of(&rt, Column::Size));
    assert!(kept_widths != ColumnWidths::default(), "kept");

    let mut again = app(listed());
    again.state.prefs = kept.prefs();
    resize(&mut again, 1400.0, 540.0);
    assert!((width_of(&again, Column::Size) - size).abs() < 0.5, "Size as it was");
    assert_eq!(again.state.prefs.width(Column::Name), rt.state.prefs.width(Column::Name), "Name's width too");

    for bad in [
        serde_json::json!({"size": -3.0}),
        serde_json::json!({"nonsense": 90.0}),
        serde_json::json!({"status": 90.0}),
        serde_json::json!("wide"),
        // NaN is written as null; 1e39 is no f32 (infinite).
        serde_json::json!({"size": null}),
        serde_json::json!({"size": 1e39}),
    ] {
        file::keep_at(&kept.path, COLUMN_WIDTHS, Some(&bad)).unwrap();
        assert_eq!(file::read_at::<ColumnWidths>(&kept.path, COLUMN_WIDTHS), None, "{bad} ignored");
    }
}

/// A drag cancelled with Escape keeps nothing.
#[test]
fn a_cancelled_resize_keeps_nothing() {
    let kept = Kept_::new();
    let mut rt = app(listed());
    rt.state.prefs = kept.prefs();
    resize(&mut rt, 1400.0, 540.0);
    let own = width_of(&rt, Column::Size);
    let (x, y) = rt.find("table/edges/size/resize").unwrap();
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x + step as f32 * 5.0, y);
        rt.frame(FRAME);
    }
    assert!(width_of(&rt, Column::Size) > own + 10.0, "it follows the pointer");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.pointer_up(x + 50.0, y);
    settle(&mut rt);
    assert!((width_of(&rt, Column::Size) - own).abs() < 0.5, "back");
    assert_eq!(file::read_at::<ColumnWidths>(&kept.path, COLUMN_WIDTHS), None);
}

/// The columns menu's items, by label, with whether each is ticked; none while it isn't open.
fn columns_menu(rt: &Runtime<Phantom>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitemcheckbox" && e.path.contains("columns-menu"))
        .filter_map(|e| e.label.clone())
        .collect()
}

fn open_columns_menu(rt: &mut Runtime<Phantom>) {
    let (x, y) = rt.find("table/header/name/inner/title/place").expect("the header");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

fn pick_column(rt: &mut Runtime<Phantom>, label: &str) {
    let item = rt.elements().into_iter().find(|e| !e.exiting && e.role == "menuitemcheckbox" && e.label.as_deref() == Some(label)).unwrap();
    let (x, y) = (item.rect[0] + item.rect[2] / 2.0, item.rect[1] + item.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The header's menu stays open while columns are ticked on and off, and closes on Escape or a
/// press outside it.
#[test]
fn the_columns_menu_stays_open_across_picks() {
    let mut rt = app(listed());
    resize(&mut rt, 1400.0, 540.0);
    open_columns_menu(&mut rt);
    assert_eq!(columns_menu(&rt).len(), 8);
    pick_column(&mut rt, "Size");
    assert_eq!(columns_menu(&rt).len(), 8, "open after the first");
    pick_column(&mut rt, "Peers");
    assert_eq!(columns_menu(&rt).len(), 8, "open after the second");
    assert!(!shown(&rt).contains(&Column::Size) && !shown(&rt).contains(&Column::Peers), "both hidden");
    pick_column(&mut rt, "Size");
    assert!(shown(&rt).contains(&Column::Size), "and back");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(columns_menu(&rt).is_empty(), "Escape closes it");

    open_columns_menu(&mut rt);
    assert_eq!(columns_menu(&rt).len(), 8);
    rt.pointer_down(2.0, 2.0);
    rt.pointer_up(2.0, 2.0);
    settle(&mut rt);
    assert!(columns_menu(&rt).is_empty(), "a press outside closes it");
}

/// The list keeps its header and five rows (#87): the pane, over a list of rows, never takes them.
#[test]
fn the_list_keeps_five_rows_and_the_pane_collapses_below_that() {
    let content = layout::PaneContent { files: Some(5), row: ROW, info: INFO_LINES };
    let room = |rows: f32| layout::LIST_MIN + layout::DIVIDER + rows;
    // Where the room leaves the pane its least, it's drawn; the list is never under its least.
    let roomy = layout::pane(room(layout::PANE_LEAST), content, None, 20, false);
    assert_ne!(roomy.header, Header::Collapsed);
    assert!(room(layout::PANE_LEAST) - roomy.height - layout::DIVIDER >= layout::LIST_MIN - 0.01);
    // One point short of it: only the header line.
    let short = layout::pane(room(layout::PANE_LEAST - 1.0), content, None, 20, false);
    assert_eq!((short.header, short.height), (Header::Collapsed, Header::Collapsed.height()));
    // A dragged height doesn't open it by itself in a window too short; opening does, at its least.
    assert_eq!(layout::pane(room(10.0), content, Some(300.0), 20, false).header, Header::Collapsed);
    let opened = layout::pane(room(10.0), content, Some(300.0), 20, true);
    assert_ne!(opened.header, Header::Collapsed);
    assert!((opened.height - layout::PANE_LEAST).abs() < 0.01, "at its least: {}", opened.height);
    assert_eq!(layout::LIST_MIN, TABLE_HEADER + 5.0 * ROW);
}

/// At the minimum size the pane is its header line, the list has room for more than five rows; a
/// click on the header opens the pane (over the list's rows), and a bigger window collapses it
/// again once it has the room.
#[test]
fn a_short_window_collapses_the_pane_to_its_header_and_a_click_opens_it() {
    let mut rt = app(long_list(20, 10));
    resize(&mut rt, 640.0, 320.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let (pane, list) = (rect(&rt, "details")[3], rect(&rt, "list")[3]);
    assert!((pane - Header::Collapsed.height()).abs() < 0.5, "the header line only: {pane}");
    assert!(list >= layout::LIST_MIN - 0.5, "the list keeps five rows: {list}");
    assert!(rt.find("tab-files").is_none(), "no tabs while it's collapsed");

    tap(&mut rt, "details-header");
    settle(&mut rt);
    assert!(rt.find("tab-files").is_some(), "a click opens it");
    assert!((rect(&rt, "details")[3] - layout::PANE_LEAST).abs() < 0.5, "at its least");

    resize(&mut rt, 640.0, 700.0);
    resize(&mut rt, 640.0, 320.0);
    assert!(rt.find("tab-files").is_none(), "collapsed again after the room was there");
}

/// A drag of the divider opens a collapsed pane.
#[test]
fn a_drag_of_the_divider_opens_a_collapsed_pane() {
    let mut rt = app(long_list(20, 10));
    resize(&mut rt, 640.0, 320.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert!(rt.find("tab-files").is_none());
    let (x, y) = rt.find("divider").expect("a divider");
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x, y - step as f32 * 10.0);
        rt.frame(FRAME);
    }
    rt.pointer_up(x, y - 100.0);
    settle(&mut rt);
    assert!(rt.find("tab-files").is_some(), "the pane is open");
}

/// While the service isn't connected the list's area says so, with its button; no "No torrents", no
/// pane, a toolbar that's off, and the bar's totals empty.
#[test]
fn a_service_that_isnt_connected_replaces_the_list_with_its_state() {
    use crate::service::Connection;
    use client::connection::Lost;
    use std::time::Instant;
    let mut rt = app(long_list(5, 3));
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    assert!(rt.find("rows/1").is_some() && rt.find("unavailable").is_none() && rt.find("empty").is_none());
    settle(&mut rt);
    assert!(!drawn(&rt, "totals").is_empty(), "the speeds, while connected with torrents");
    let states = [
        (Connection::Connecting, None),
        (Connection::Lost { why: Lost::DidNotStart, retry_at: Instant::now() }, Some("show-log")),
        (Connection::Stuck { refused: None }, Some("try-again")),
        (Connection::Outdated, Some("restart")),
    ];
    for (connection, button) in states {
        rt.update(|s, _| s.connection = connection);
        settle(&mut rt);
        assert!(rt.find("unavailable").is_some(), "the state");
        assert!(rt.find("empty").is_none() && rt.find("rows/1").is_none() && rt.find("details").is_none(), "no list, no pane");
        assert_eq!(button.is_some(), ["show-log", "try-again", "restart"].iter().any(|k| rt.find(k).is_some()), "its button");
        if let Some(button) = button {
            assert!(rt.find(button).is_some(), "{button}");
        }
        assert!(drawn(&rt, "totals").is_empty(), "no totals with no service");
        // The toolbar is off: neither button takes the focus.
        let focusable = |rt: &Runtime<Phantom>, key: &str| {
            rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).is_some_and(|e| e.focusable)
        };
        assert!(!focusable(&rt, "add") && !focusable(&rt, "add-file"), "the toolbar's buttons are off");
    }
}

/// The bar's totals are the speeds alone: no torrent count; none at all with no torrents.
#[test]
fn the_totals_are_the_speeds_without_a_count() {
    let mut rt = app(long_list(5, 3));
    settle(&mut rt);
    let totals = drawn(&rt, "totals");
    assert!(totals.starts_with("↓ ") && totals.contains(" · ↑ ") && !totals.contains("torrent"), "{totals:?}");
    let mut rt = app(MemoryService::new());
    settle(&mut rt);
    assert!(rt.find("empty").is_some(), "No torrents, while connected");
    assert!(drawn(&rt, "totals").is_empty(), "{:?}", drawn(&rt, "totals"));
}

/// What the element keyed `key` draws, if it's text.
fn drawn(rt: &Runtime<Phantom>, key: &str) -> String {
    super::notices::drawn_text(rt, key).unwrap_or_default()
}

/// At the minimum size the field takes the room the block may have, not a centred share of it
/// (the field was cut to "Magnet link or…" with free room left of it): with the traffic lights'
/// room at the left it is the window less the lights, Add, Add file…, the gaps and the least free
/// room (`DRAG_MIN`) either side, and shows the longest placeholder that fits.
#[test]
fn the_link_field_fills_the_room_at_the_minimum_size() {
    let mut rt = app(listed());
    rt.state.frame = Box::new(crate::platform::band::Mac);
    rt.set_titlebar_inset(67.0);
    resize(&mut rt, crate::model::zoom::MAIN_MIN.0, crate::model::zoom::MAIN_MIN.1);
    let (field, add, add_file) = (rect(&rt, "magnet-field"), rect(&rt, "add-focus"), rect(&rt, "add-file"));
    let (left, right) = (rect(&rt, "band-left"), rect(&rt, "band-right"));
    assert!(left[2] < toolbar::DRAG_MIN + 1.0 && right[2] < toolbar::DRAG_MIN + 1.0, "no room left unused: {left:?} {right:?}");
    assert!(field[2] > 300.0, "the field is {} wide at the minimum size", field[2]);
    assert!(add[0] > field[0] + field[2], "Add after the field");
    let gap = right[0] - (add_file[0] + add_file[2]);
    assert!((0.0..=10.0).contains(&gap), "the block ends where the free room starts: {add_file:?} {right:?}");
    assert_eq!(texts(&rt, "magnet-field").concat(), PLACEHOLDERS[0], "the whole placeholder fits");
}

/// ❚❚ on a torrent waiting for its destination says what it stops.
#[test]
fn pause_on_an_unavailable_destination_says_what_it_stops() {
    let status = Status::DestinationUnavailable { reason: proto::Unavailable::DriveNotConnected { name: "MyDisk".into() } };
    let mut rt = app(MemoryService::new().with_torrents(vec![crate::scenes::t(0, "Album", status, 1, 2, 0, 0, 0)]));
    resize(&mut rt, 960.0, 600.0);
    assert_eq!(toggle(&rt, 0).as_deref(), Some("Pause"));
    assert_eq!(toggle_of(&rt, 0).expect("a toggle").help.as_deref(), Some(crate::views::table::PAUSE_UNAVAILABLE_TIP));
}

/// Where the header is one line (a short window) it holds Files · Info at its right, and the row
/// under it is gone; whole, the tabs are a row of their own under the header.
#[test]
fn a_one_line_header_holds_the_tabs_at_its_right() {
    let mut rt = app(album(3));
    tap(&mut rt, "rows/1");
    resize(&mut rt, 960.0, 800.0);
    assert!(rt.find("pane-tabs").is_some(), "whole: the tabs have their row");
    let (header, files) = (rect(&rt, "details-header"), rect(&rt, "tab-files"));
    assert!(files[1] >= header[1] + header[3] - 0.5, "under the header: {files:?} {header:?}");

    // At the minimum size the pane is collapsed to its header line; a click opens it.
    resize(&mut rt, 640.0, 320.0);
    tap(&mut rt, "details-header");
    settle(&mut rt);
    assert!((rect(&rt, "details-header")[3] - Header::OneLine.height()).abs() < 0.5, "one line");
    assert!(rt.find("pane-tabs").is_none(), "no row of their own");
    let (header, info, place, size) =
        (rect(&rt, "details-header"), rect(&rt, "tab-info"), rect(&rt, "details-location"), rect(&rt, "details-side"));
    assert!(info[1] >= header[1] && info[1] + info[3] <= header[1] + header[3] + 0.5, "inside the line: {info:?} {header:?}");
    assert!(info[0] + info[2] <= header[0] + header[2] + 0.5, "inside the pane's width");
    assert!(place[0] + place[2] <= rect(&rt, "tab-files")[0] + 0.5 && size[0] < info[0], "the path ends before the tabs");
    tap(&mut rt, "tab-info");
    assert!(rt.find("info").is_some(), "the tabs work in the line");
}

/// The widest size and speed, "999.9" of a unit, say themselves one unit smaller on hover in the list and in
/// Files, in both looks, on the chosen row and another (#1479). Whole in Phantom Thieves. Phantom's figures are
/// the system's, which this runtime sets wider than the app draws them (66.8 points for "999.9 MiB", against 59.2
/// in a render, which shows it whole), so whether they're cut isn't asked here.
#[test]
fn the_widest_size_and_speed_are_finer_on_hover() {
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        for (unit, name) in [(1 << 10, "KiB"), (MIB, "MiB"), (1 << 30, "GiB"), (1_u64 << 40, "TiB")] {
            let n = unit * 9999 / 10;
            let listed = [0, 1].map(|id| crate::scenes::t(id, "x", Status::Seeding, n, n, n, n, 1));
            let file = File {
                index: 0,
                path: "a.bin".into(),
                original: None,
                size_bytes: n,
                progress_bytes: Some(n),
                priority: Priority::Normal,
                missing: false,
                mismatched: false,
                on_disk: true,
                too_big: None,
            };
            let files = |id| [file.clone()].into_iter().map(move |f| File { path: format!("{id}.bin").into(), ..f }).collect();
            let service = MemoryService::new().with_torrents(listed.to_vec()).with_files(0, files(0)).with_files(1, files(1));
            let mut rt = app(service);
            for half in Appearance::BOTH {
                rt.state.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
            }
            rt.state.table.select("0");
            resize(&mut rt, 960.0, 600.0);

            let finer = client::display::bytes_finer(n).expect("not in bytes");
            // Each cell's figure (Phantom Thieves may set its unit apart), not the pane's header nor the totals.
            let cells: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text.as_ref().is_some_and(|t| t.starts_with("999.9")))
                .filter(|e| ["/size/", "/down/", "/up/"].iter().any(|column| e.path.contains(column)))
                .collect();
            // Size, Down and Up of two rows, and the one file's Size.
            assert_eq!(cells.len(), 7, "{} {name}: {:?}", style.id(), texts(&rt, "table"));
            for cell in cells {
                assert!(style.id() == PHANTOM.id() || !cell.text_cut, "{} {name}: {} is cut", style.id(), cell.path);
                let [x, y, w, h] = cell.rect;
                rt.pointer_move(1.0, 1.0);
                crate::tests::wait(&mut rt, 1.0);
                rt.pointer_move(x + w / 2.0, y + h / 2.0);
                crate::tests::wait(&mut rt, 1.0);
                let expected = if cell.path.contains("/size/") { finer.clone() } else { format!("{finer}/s") };
                assert_eq!(rt.help_tooltip().map(|(t, _)| t), Some(expected.as_str()), "{} {name}: {}", style.id(), cell.path);
            }
        }
    }
}

/// Info's values are cut in the middle where the pane is too narrow for them, and whole on hover only then (#1706).
#[test]
fn infos_long_values_are_cut_in_the_middle_and_whole_on_hover() {
    let original = "tears_of_steel_2012_4096x1716_60fps_remastered_by_the_blender_foundation_from_the_original_footage_final.mkv";
    let torrent = TorrentInfo { original_name: Some(original.into()), ..torrent(1, "Tears of Steel") };
    let magnet = client::magnet_link(&torrent);
    let hash = torrent.info_hash.clone();
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent]));
    resize(&mut rt, 640.0, 700.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    tap(&mut rt, "tab-info");
    settle(&mut rt);
    for (width, cut) in [(640.0, true), (2000.0, false)] {
        resize(&mut rt, width, 700.0);
        for (key, whole, cut) in [("info-hash", hash.as_str(), false), ("info-magnet", &magnet, cut), ("info-original", original, cut)] {
            let value = element(&rt, key);
            let shown = rt.element_details(&value.path).and_then(|d| d.displayed_text().map(str::to_owned)).expect("drawn");
            if cut {
                let (start, end) = shown.split_once('…').unwrap_or_else(|| panic!("{width} {key}: no … in {shown:?}"));
                assert!(!start.is_empty() && whole.starts_with(start), "{width} {key}: its start: {shown:?}");
                assert!(!end.is_empty() && whole.ends_with(end), "{width} {key}: its end: {shown:?}");
            } else {
                assert_eq!(shown, whole, "{width} {key}");
            }
            assert_eq!(hovered(&mut rt, value.rect), cut.then(|| whole.to_owned()), "{width} {key}");
        }
    }
}

/// A check that passes in a moment moves no column: Status has room for "Unchecked" and "Checking" from the start (#1819).
#[test]
fn a_check_changes_no_columns_width() {
    for style in super::wired::every_style() {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        let widths = |status: Status, had: u64| {
            let rt = app(MemoryService::new().with_torrents(vec![crate::scenes::t(1, "Album", status, had, 100, 0, 0, 0)]));
            crate::views::table::fitted(&rt.state, &ui, 1200.0)
        };
        let done = widths(Status::Done { reached: None }, 100);
        for status in [Status::Seeding, Status::Paused, Status::Unchecked, Status::Checking] {
            assert_eq!(widths(status.clone(), 100), done, "{}: {status:?}", style.id());
        }
        assert_ne!(widths(Status::Downloading, 10), done, "{}: a longer one still shows whole", style.id());
    }
}

/// The empty list's hint is one sentence that names two shortcuts. Each is drawn as a key in the sentence, with no
/// brackets, and a screen reader hears it once, brackets and all. In a narrow window it wraps, and stays inside.
#[test]
fn in_every_style_the_empty_list_s_shortcuts_are_keys_in_one_sentence() {
    use crate::shortcuts::shown;
    let sentence = format!("Paste a magnet link ({}), drop a .torrent file here, or click Add file… ({})", shown("⌘V"), shown("⇧⌘A"));
    for style in super::wired::every_style() {
        let id = style.id();
        let mut rt = super::wired::in_style_with(style, MemoryService::new());
        let hint = |rt: &Runtime<Phantom>| {
            let elements = rt.elements();
            let mut found = elements.into_iter().filter(|e| e.role == "label" && e.label.as_deref() == Some(&sentence));
            let hint = found.next().unwrap_or_else(|| panic!("{id}: the sentence is heard"));
            assert!(found.next().is_none(), "{id}: once");
            hint
        };
        let wide = hint(&rt);
        let drawn = wide.text.clone().unwrap_or_default();
        assert!(!drawn.is_empty() && !drawn.contains('('), "{id}: {drawn:?}");
        rt.set_viewport((360.0, 400.0), 2.0);
        settle(&mut rt);
        let [x, _, w, h] = hint(&rt).rect;
        assert!(h > wide.rect[3] * 1.5 && x >= 0.0 && x + w <= 360.0, "{id}: wraps: {:?} then {:?}", wide.rect, [x, w, h]);
    }
}

//! The two lists' parts a style draws itself: a file that's off, the speeds, the column titles. Phantom's look
//! is what it was before they were parts, to the pixel; Phantom Thieves' is grey, on plates, on a band.

use std::borrow::Cow;

use rune::{Align, El, Env, Runtime, el, row};
use rune_kit::{SortDir, TableState, TableStyle};

use super::progress::in_style;
use super::wired::{every_style, in_style_with};
use super::*;
use crate::model::Phantom;
use crate::model::layout::Column;
use crate::service::MemoryService;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::{THIEVES, palette::Palette};
use crate::style::{AppStyle, Look, Style, ThemeHalf};
use crate::ui::{Ground, Locals, Role, Shape, Table, TableColumn, Tint, Titles, Tone, Ui};

fn ui(style: &'static dyn AppStyle) -> Ui {
    Look::build(&ThemeHalf::defaults(style)).ui
}

struct Drawn {
    ui: Ui,
    table: TableState,
    draw: fn(&Drawn) -> El,
}

fn drawn(style: &'static dyn AppStyle, table: TableState, scale: f32, draw: fn(&Drawn) -> El) -> Runtime<Drawn> {
    let view = |s: &Drawn, _: &mut rune::Cx<Drawn>| el().key("root").w_full().h_full().child((s.draw)(s));
    let mut rt = Runtime::new(Drawn { ui: ui(style), table, draw }, view, (420.0, 90.0), Env { system_dark: true, scale });
    settle(&mut rt);
    rt
}

/// Whether two ways to draw a thing come to the same pixels, some of them not blank.
fn alike(table: impl Fn() -> TableState, ours: fn(&Drawn) -> El, before: fn(&Drawn) -> El) {
    for scale in [1.0, 2.0] {
        let [ours, before] = [ours, before].map(|draw| {
            let mut rt = drawn(&PHANTOM, table(), scale, draw);
            rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
        });
        assert!(before.chunks(4).any(|p| p != &before[..4]), "something is drawn");
        assert!(ours == before, "at {scale}");
    }
}

/// Titles at either end, each column as wide as its header: a narrower one is widened ([`Ui::titled`]).
fn columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name").flex(1.0).sortable().resizable(false),
        TableColumn::new("progress", "Progress").width(100.0).sortable().resizable(false),
        TableColumn::new("size", "Size").width(84.0).align(Align::End).sortable().resizable(false),
        TableColumn::new("peers", "Peers").width(84.0).align(Align::End).sortable().resizable(false),
    ]
}

fn empty() -> Table<Drawn> {
    Table::new(|s: &Drawn| &s.table, |s: &mut Drawn| &mut s.table, |_: &Drawn| 0, |_: &Drawn, _| Cow::Borrowed(""))
}

/// Rune-kit draws a header by itself as it did before the titles were texts of the look.
#[test]
fn phantoms_column_titles_are_the_tables_own() {
    for sorted in [None, Some(("size", SortDir::Ascending)), Some(("peers", SortDir::Descending)), Some(("progress", SortDir::Ascending))] {
        let table = || {
            let mut table = TableState::new();
            if let Some((column, dir)) = sorted {
                table.set_sort(column, dir);
            }
            table
        };
        alike(
            table,
            |s| s.ui.table(s, &s.table, empty(), columns(), Titles::new("table", |s: &mut Drawn| &mut s.table, |_, _, _, _| {})),
            |s| {
                let clear = rune::Color::TRANSPARENT;
                let style = TableStyle { selected: clear, stripe: clear, ..TableStyle::from_kit(s.ui.tokens()) };
                let table = columns().into_iter().fold(empty(), Table::column);
                table.style(style).cursor_outline(false).build(s, s.ui.tokens()).no_focus_ring()
            },
        );
    }
}

#[test]
fn phantom_draws_a_tinted_figure_as_any_other() {
    alike(
        TableState::new,
        |s| s.ui.text(Role::Value, "68.0 MiB/s").column().tint(Tint::In).key("1").in_cell(),
        |s| s.ui.text(Role::Value, "68.0 MiB/s").column().in_cell(),
    );
}

/// The plate is cut by whose it is: the same words for another torrent lie on another.
#[test]
fn each_torrents_plate_is_cut_its_own_way() {
    let pixels = |draw: fn(&Drawn) -> El| {
        let mut rt = drawn(&THIEVES, TableState::new(), 2.0, draw);
        rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
    };
    let one = |s: &Drawn| row().pl(20.0).child(s.ui.text(Role::Value, "68.0 MiB/s").column().tint(Tint::In).key("1").in_cell());
    let two = |s: &Drawn| row().pl(20.0).child(s.ui.text(Role::Value, "68.0 MiB/s").column().tint(Tint::In).key("2").in_cell());
    assert!(pixels(one) == pixels(one));
    assert!(pixels(one) != pixels(two));
}

/// Grey is what's off, in either list's row: every kind of text, but an error's red stays.
#[test]
fn a_row_thats_off_is_grey() {
    let base = ui(&THIEVES);
    for (ground, grey) in [(Ground::Panel, Palette::default().off_text), (Ground::Chosen, Palette::default().off_on_primary)] {
        let on = base.on(ground);
        let off = on.off(true);
        for role in [Role::Text, Role::Value, Role::Status] {
            assert_ne!(on.text(role, "Off").ink(), grey);
            assert_eq!(off.text(role, "Off").ink(), grey, "{role:?} on {ground:?}");
            assert_eq!(off.text(role, "Off").tone(Tone::Error).ink(), on.text(role, "Off").tone(Tone::Error).ink());
        }
        assert!(off.on(Ground::Raised).is_off(), "whatever is drawn on");
    }
    let phantom = ui(&PHANTOM);
    let ink = |ui: &Ui| ui.text(Role::Text, "Off").ink();
    assert_eq!(ink(&phantom.off(true)), ink(&phantom), "Phantom's name stays as it is");
}

/// Where the element whose path ends with `path` is.
fn rect(rt: &Runtime<Phantom>, path: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path));
    found.unwrap_or_else(|| panic!("no {path}")).rect
}

/// Where a row's cell is. The row's place is keyed as its content is, so its key is there twice.
fn cell(rt: &Runtime<Phantom>, list: &str, row: u32, column: &str) -> [f32; 4] {
    let row = format!("{list}/viewport/rows/{row}/");
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.path.contains(&row) && e.path.ends_with(&format!("/{column}")));
    found.unwrap_or_else(|| panic!("no {column} in {row}")).rect
}

/// How much of the window there is in `color`, of all of it, from 0 to 1.
fn share(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4], color: rune::Color) -> f32 {
    let shot = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let pixels = shot.rgba();
    let (width, scale) = (shot.size().0 as usize, shot.size().0 as f32 / rect(rt, "kit-root")[2]);
    let px = |v: f32| (v * scale).round() as usize;
    let hex = u32::from_str_radix(&color.hex()[1..7], 16).expect("a color").to_be_bytes();
    let near = |p: &[u8]| hex[1..].iter().zip(p).all(|(a, b)| a.abs_diff(*b) < 12);
    let at = (px(y)..px(y + h)).flat_map(|y| (px(x)..px(x + w)).map(move |x| (y * width + x) * 4));
    let (mut all, mut found) = (0, 0);
    for at in at {
        all += 1;
        found += usize::from(near(&pixels[at..at + 3]));
    }
    found as f32 / all as f32
}

/// An album, its second file off, both half there.
fn album(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let files = (0..3).map(|index| proto::File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 4 << 20,
        progress_bytes: Some(2 << 20),
        priority: if index == 1 { proto::Priority::Off } else { proto::Priority::Normal },
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    });
    let content = Content { size_bytes: 8 << 20, full_size_bytes: 12 << 20, progress_bytes: Some(4 << 20) };
    let t = TorrentInfo { content: Some(content), ..torrent(1, "Album") };
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(vec![t]).with_files(1, files.collect()));
    rt.update(|s, _| s.table.select("1"));
    for _ in 0..3 {
        settle(&mut rt);
    }
    rt
}

#[test]
fn an_off_files_bar_is_grey() {
    let mut rt = album(&THIEVES);
    for (file, off) in [(0, false), (1, true)] {
        let at = cell(&rt, "files", file, "progress");
        for color in [Palette::default().primary, Palette::default().paper] {
            assert_eq!(share(&mut rt, at, color) < 0.001, off, "file {file}, {color:?}");
        }
        assert_eq!(share(&mut rt, at, Palette::default().off_text) > 0.05, off, "file {file}");
    }
    rt.update(|s, _| s.pane.files.select("1"));
    settle(&mut rt);
    settle(&mut rt);
    let at = cell(&rt, "files", 1, "progress");
    assert!(share(&mut rt, at, Palette::default().off_text) > 0.05, "as grey on the red band");
    assert_eq!(share(&mut rt, at, Palette::default().primary_deep), 0.0);
}

/// A paused bar shows a block of its grey however little is there, as SPEC has the smallest stub (#1864).
#[test]
fn a_paused_bar_is_never_empty() {
    let grey = Palette::default().frozen;
    let drawn = |percent: u64| {
        let content = Content { size_bytes: 1000, full_size_bytes: 1000, progress_bytes: Some(percent * 10) };
        let t = TorrentInfo { content: Some(content), status: proto::Status::Paused, download_bytes_per_sec: 0, ..torrent(1, "Album") };
        let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![t]).paused());
        for _ in 0..3 {
            settle(&mut rt);
        }
        let at = cell(&rt, "table", 1, "progress");
        share(&mut rt, at, grey)
    };
    let least = drawn(0);
    assert!(least > 0.005, "nothing shows at 0: {least}");
    assert!([1, 5, 9].map(drawn).iter().all(|shown| (shown - least).abs() < 0.001), "one block till the second");
    assert!(drawn(50) > 2.0 * least, "half of it");
}

/// The Files list's first title keeps as clear of its band's slanted end as it can: it starts over its rows' names, which step
/// right, not at the band's edge (#1864). The torrent list's Name has room before it, and stays.
#[test]
fn the_first_title_starts_clear_of_its_bands_slant() {
    let rt = album(&THIEVES);
    let first = |list: &str, column: &str| {
        let header = format!("{list}/header/{column}");
        let letters = rt.elements().into_iter().filter(|e| e.path.contains(&header) && e.text.is_some());
        letters.map(|e| e.rect[0]).fold(f32::MAX, f32::min)
    };
    let (file, tab) = (
        first("files", "path"),
        rt.elements().into_iter().find(|e| e.path.contains("tab-files") && e.text.is_some()).expect("the tab").rect[0],
    );
    assert!((file - tab).abs() < 1.0, "under its tab's word: {file}, {tab}");
}
/// Down and up at once, one of them the chosen row.
fn busy(down: u64) -> Runtime<Phantom> {
    let t = |id, name| TorrentInfo { download_bytes_per_sec: down, upload_bytes_per_sec: 3 << 19, ..torrent(id, name) };
    let idle = TorrentInfo { status: Status::Paused, download_bytes_per_sec: 0, ..torrent(3, "Idle") };
    let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![t(1, "One"), t(2, "Two"), idle]));
    rt.update(|s, _| s.table.select("2"));
    settle(&mut rt);
    settle(&mut rt);
    rt
}

#[test]
fn a_speed_lies_on_its_plate_but_on_the_red_band() {
    let mut rt = busy(68 << 20);
    for (id, plates) in [(1, [true, false, false, true]), (2, [false; 4]), (3, [false; 4])] {
        for (i, (column, color)) in [
            ("down", Palette::default().speed_down),
            ("down", Palette::default().speed_up),
            ("up", Palette::default().speed_down),
            ("up", Palette::default().speed_up),
        ]
        .into_iter()
        .enumerate()
        {
            let at = cell(&rt, "table", id, column);
            assert_eq!(share(&mut rt, at, color) > 0.1, plates[i], "torrent {id}, {column}, {color:?}");
        }
    }
    let totals = rect(&rt, "/totals");
    assert_eq!(share(&mut rt, totals, Palette::default().speed_down), 0.0, "none in the status bar");
}

/// Each speed is heard as its cell and the figure in it, on a plate or not: the plate is no third thing.
#[test]
fn a_plate_is_nothing_to_a_screen_reader() {
    let rt = busy(68 << 20);
    let heard = rt.accessibility_json().to_string();
    assert_eq!(heard.matches("\"name\":\"68.0 MiB/s\"").count(), 4, "{heard}");
}

/// The widest speed is whole on its plate, which stays off the size before it.
#[test]
fn the_widest_speed_fits_on_its_plate() {
    for (down, words) in [(9999 * MIB / 10, "999.9 MiB/s"), (100 << 20, "100.0 MiB/s")] {
        let rt = busy(down);
        let elements = rt.elements();
        let speed = elements
            .iter()
            .find(|e| e.path.contains("rows/1/") && e.path.contains("/down/") && e.text.as_deref() == Some(words))
            .expect(words);
        let plate = elements[speed.parent.expect("a plate")].rect;
        assert!(!speed.text_cut, "{words} is cut: {:?} on {plate:?}", speed.rect);
        let size = elements
            .iter()
            .filter(|e| e.path.contains("rows/1/") && e.path.contains("/size/") && e.text.is_some())
            .map(|e| e.rect[0] + e.rect[2])
            .fold(0.0, f32::max);
        let column = cell(&rt, "table", 1, "down");
        println!("{words}: plate {plate:?}, column {column:?}, words {:?}", speed.rect);
        assert!(
            plate[0] >= column[0] - ui(&THIEVES).spacing().cell_pad - 0.01,
            "{words}: the column's edge cuts the plate at {}, {column:?}",
            plate[0]
        );
        assert!(plate[0] - size > 2.5, "{words}: the plate starts at {}, the size ends at {size}", plate[0]);
    }
}

/// Wider titles leave Name the room for a common name, with every column there: at the default 960 less what Peers'
/// header takes from Name (a column is never narrower than its title and sort mark).
#[test]
fn a_common_name_is_whole_beside_every_column() {
    let t = TorrentInfo { download_bytes_per_sec: 20 << 20, ..torrent(1, "Big Buck Bunny (2008)") };
    let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![t]));
    rt.set_viewport((975.0, 600.0), 2.0);
    settle(&mut rt);
    settle(&mut rt);
    rect(&rt, "table/header/eta");
    let elements = rt.elements();
    let name = elements.iter().filter(|e| !e.exiting && e.path.contains("table/viewport/rows/1/") && e.path.contains("/name"));
    let words: Vec<_> = name.filter_map(|e| e.text.as_deref()).collect();
    assert!(!words.is_empty() && !words.iter().any(|w| w.contains('…')), "{words:?}");
}

/// In both lists, in every style, at any width and sorted by any column, each title is whole.
#[test]
fn the_column_titles_are_whole() {
    let lists = [
        ("table", &["name", "progress", "status", "size", "down", "up", "peers", "eta"][..]),
        ("files", &["path", "progress", "size", "priority"]),
    ];
    for style in every_style() {
        let mut rt = album(style);
        for (width, shown) in [(640.0, 3), (960.0, 8)] {
            rt.set_viewport((width, 600.0), 2.0);
            for (list, columns) in lists {
                for sorted in columns {
                    rt.update(|s, _| if list == "table" { &mut s.table } else { &mut s.pane.files }.set_sort(*sorted, SortDir::Descending));
                    settle(&mut rt);
                    settle(&mut rt);
                    let elements = rt.elements();
                    let (mut drawn, mut end) = (0, f32::MIN);
                    for column in columns {
                        let header = format!("{list}/header/{column}");
                        let Some(cell) = elements.iter().find(|e| !e.exiting && e.path.ends_with(&header)) else { continue };
                        drawn += 1;
                        let letters: Vec<_> = elements.iter().filter(|e| e.path.contains(&header) && e.text.is_some()).collect();
                        let own = style.id() == THIEVES.id();
                        assert!(letters.len() > usize::from(own), "{header}: {}", if own { "in letters of its own" } else { "a title" });
                        let before = end;
                        for letter in letters {
                            let [x, _, w, _] = letter.rect;
                            end = end.max(x + w);
                            let inside = x > before + 2.0 && x >= cell.rect[0] && x + w <= cell.rect[0] + cell.rect[2];
                            assert!(
                                !letter.text_cut && inside,
                                "{header}, by {sorted}, {width} wide, in {}: {:?}",
                                style.id(),
                                letter.text
                            );
                        }
                    }
                    assert!(drawn >= columns.len().min(shown), "{list} at {width}: {drawn}");
                }
            }
        }
    }
}

/// In both lists, in every style, a column dragged as narrow as it goes and sorted by has its title whole and its sort
/// mark, both inside its padding.
#[test]
fn no_column_is_dragged_narrower_than_its_header() {
    let lists = [("table", &Column::ALL.map(Column::id)[..]), ("files", &["path", "progress", "size", "priority"])];
    for style in every_style() {
        let pad = ui(style).spacing().cell_pad;
        for (list, columns) in lists {
            for column in columns {
                // A window each, wide enough for every column: a drag leaves widths behind.
                let mut rt = album(style);
                rt.set_viewport((1400.0, 700.0), 2.0);
                settle(&mut rt);
                settle(&mut rt);
                let header = format!("{list}/header/{column}");
                let handle = if list == "table" { format!("table/edges/{column}/resize") } else { format!("{header}/resize") };
                // Status is as wide as its longest word: no edge to drag.
                if *column != "status" {
                    let (x, y) = rt.find(&handle).unwrap_or_else(|| panic!("no {handle}"));
                    rt.pointer_down(x, y);
                    for step in 1..=20 {
                        rt.pointer_move(x - 60.0 * step as f32, y);
                        rt.frame(1.0 / 60.0);
                    }
                    rt.pointer_up(x - 1200.0, y);
                }
                rt.update(|s, _| if list == "table" { &mut s.table } else { &mut s.pane.files }.set_sort(*column, SortDir::Descending));
                settle(&mut rt);
                settle(&mut rt);
                let [x, _, w, _] = rect(&rt, &header);
                let elements = rt.elements();
                let inner = format!("{header}/inner");
                let parts: Vec<_> = elements
                    .iter()
                    .filter(|e| !e.exiting && e.path.contains(&inner) && (e.text.is_some() || e.path.ends_with("/sort")))
                    .collect();
                assert!(parts.iter().any(|e| e.path.ends_with("/sort")), "{header} in {}: a mark", style.id());
                for part in parts {
                    let [from, _, wide, _] = part.rect;
                    // A boxed letter stands a little inside or outside its box.
                    assert!(
                        !part.text_cut && from > x + pad - 2.0 && from + wide < x + w - pad + 2.0,
                        "{header} in {}, {x} + {w}: {:?} at {from} + {wide}",
                        style.id(),
                        part.text
                    );
                }
            }
        }
    }
}

/// In both lists, in every style, at any width and sorted by any column, a title lies on the edge its column's
/// content does, and the column is as wide in a row as in the header: a row has only stepped to the right.
#[test]
fn each_column_title_lies_on_its_columns_edge() {
    // The furthest a row stands from the list's edge at rest.
    const STEP: f32 = 7.0;
    let lists = [
        ("table", 1..2, &["name", "progress", "status", "size", "down", "up", "peers", "eta"][..]),
        ("files", 0..3, &["path", "progress", "size", "priority"]),
    ];
    for style in every_style() {
        let mut rt = album(style);
        let ui = ui(style);
        // In Jose's shop a chosen row is further in too.
        let most = if style.id() == "joses-shop" { ui.spacing().row_step } else { STEP };
        let (pad, step) = (ui.spacing().cell_pad, ui.spacing().row_step.min(most));
        for width in [640.0, 960.0] {
            rt.set_viewport((width, 600.0), 2.0);
            for (list, rows, columns) in &lists {
                for sorted in std::iter::once(None).chain(columns.iter().map(Some)) {
                    rt.update(|s, _| {
                        let shown = if *list == "table" { &mut s.table } else { &mut s.pane.files };
                        match sorted {
                            Some(column) => shown.set_sort(*column, SortDir::Descending),
                            None => shown.clear_sort(),
                        }
                    });
                    settle(&mut rt);
                    settle(&mut rt);
                    let elements = rt.elements();
                    let shown =
                        |column: &&&str| elements.iter().any(|e| !e.exiting && e.path.ends_with(&format!("{list}/header/{column}")));
                    let shown: Vec<_> = columns.iter().filter(shown).collect();
                    assert!(shown.len() > 3, "{list} at {width}: {shown:?}");
                    for column in shown {
                        let what = format!("{list}/{column}, by {sorted:?}, {width} wide, in {}", style.id());
                        let header = format!("{list}/header/{column}");
                        let [x, _, w, _] = rect(&rt, &header);
                        if *list == "table" {
                            let [grip, _, wide, _] = rect(&rt, &format!("table/header/{column}"));
                            assert!((grip - x).abs() < 0.1 && (wide - w).abs() < 0.1, "{what}: its grip is at {grip}, {wide} wide");
                        }
                        let title = elements.iter().filter(|e| !e.exiting && e.path.contains(&format!("{header}/inner")));
                        let title = title.filter(|e| e.text.is_some() || e.path.ends_with("/sort")).map(|e| e.rect);
                        let (from, to) = title.fold((f32::MAX, f32::MIN), |(from, to), r| (from.min(r[0]), to.max(r[0] + r[2])));
                        let at_end = matches!(*column, "size" | "down" | "up" | "peers" | "eta");
                        // The pane's words start further in than its list.
                        let lead = if *column == "path" { ui.spacing().pane_ends } else { 0.0 };
                        // Phantom Thieves' first title keeps clear of its band's slanted end.
                        let lead = if *column == "path" && style.id() == THIEVES.id() { lead + 10.0 } else { lead };
                        let off = if at_end { to - (x + w - pad) } else { from - (x + pad + lead) };
                        // A boxed letter stands a little inside its box.
                        assert!(off.abs() < 2.0, "{what}: the title is {off} off the header's edge");
                        for row in rows.clone() {
                            let [cell, _, wide, _] = cell(&rt, list, row, column);
                            assert!((wide - w).abs() < 0.1, "{what}: {w} wide in the header, {wide} in row {row}");
                            let stepped = cell - x;
                            assert!((-0.1..=step + 0.1).contains(&stepped), "{what}: row {row} is {stepped} off its title");
                        }
                    }
                }
            }
        }
    }
}

/// The band runs under all of a list's titles, and the sort mark is as black as they are, solid, and
/// points the way it's sorted.
#[test]
fn the_column_titles_lie_on_a_band() {
    let mut rt = album(&THIEVES);
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    let header = |list: &str| format!("{list}/header");
    for list in ["table", "files"] {
        let at = rect(&rt, &header(list));
        let on_band = share(&mut rt, at, Palette::default().paper);
        assert!(on_band > 0.6, "{list}: {on_band}");
    }
    for dir in [SortDir::Ascending, SortDir::Descending] {
        rt.update(|s, _| {
            s.table.set_sort("size", dir);
            s.pane.files.set_sort("path", dir);
        });
        settle(&mut rt);
        settle(&mut rt);
        for mark in ["table/header/size/inner/title/place/sort", "files/header/path/inner/title/place/sort"] {
            let [x, y, w, h] = rect(&rt, mark);
            let solid = share(&mut rt, [x, y, w, h], Palette::default().black);
            assert!(solid > 0.06, "{mark}, {dir:?}: {solid} of it");
            // In the middle there's its tip, at the end it points to, and the notch between its halves at the other.
            let [top, foot] = [y + 3.0, y + h - 6.0].map(|y| share(&mut rt, [x + 5.5, y, 3.0, 3.0], Palette::default().black));
            assert_eq!(top > foot, dir == SortDir::Ascending, "{mark}, {dir:?}: {top} at its top, {foot} at its foot");
        }
    }
}

/// The header is heard as the table says it, once, and never its letters.
#[test]
fn a_column_is_heard_by_its_title() {
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let mut rt = album(style);
        rt.update(|s, _| s.table.set_sort("status", SortDir::Ascending));
        settle(&mut rt);
        let heard = rt.accessibility_json().to_string();
        for title in ["Status", "Priority"] {
            assert_eq!(heard.matches(&format!("\"{title}\"")).count(), 1, "{title} in {}: {heard}", style.id());
        }
    }
}

/// Two rows of a list, the second `OVERLAP` points up under the first: where a band's tilt takes its foot
/// over the next row's line, which the renderer here draws unturned.
struct Rows {
    ui: Ui,
    locals: Locals,
    selected: [bool; 2],
}

const OVERLAP: f32 = 4.0;

fn two_rows(selected: [bool; 2]) -> Runtime<Rows> {
    let view = |s: &Rows, _: &mut rune::Cx<Rows>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Panel).into_owned();
        let lit = |i: usize| {
            let key = format!("row{i}");
            let content = row().key(key.clone()).w_full().h(28.0);
            ui.highlight(key, Shape::Row).index(i).several(true).end_room(ui.spacing().row_step).selected(s.selected[i]).build(|_| content)
        };
        let rows = rune::col().key("rows").size(400.0, 56.0).child(lit(0)).child(lit(1).mt(-OVERLAP));
        el().key("root").w_full().h_full().child(rows.absolute(10.0, 10.0))
    };
    let state = Rows { ui: ui(&THIEVES), locals: Locals::default(), selected };
    let mut rt = Runtime::new(state, view, (420.0, 90.0), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    rt
}

/// How much of the second row's line shows, from `from` to `to` of its width.
fn line_shows(selected: [bool; 2], from: f32, to: f32) -> f32 {
    let mut rt = two_rows(selected);
    let shot = rt.capture_subtree_pixels("root").expect("the window draws on the CPU");
    let (across, color) = (shot.size().0 as usize, Palette::default().row_line.hex());
    let color = u32::from_str_radix(&color[1..7], 16).expect("a color").to_be_bytes();
    // The second row's top, at 2 pixels a point.
    let top = (2.0 * (10.0 + 28.0 - OVERLAP)) as usize;
    let (left, right) = ((2.0 * (10.0 + 400.0 * from)) as usize, (2.0 * (10.0 + 400.0 * to)) as usize);
    let shown = (top..top + 2)
        .flat_map(|y| (left..right).map(move |x| 4 * (y * across + x)))
        .filter(|&at| color[1..].iter().zip(&shot.rgba()[at..]).all(|(a, b)| a.abs_diff(*b) < 12))
        .count();
    shown as f32 / (2 * (right - left)) as f32
}

/// The line between two rows lies under every band: the one of the row above, selected or not the row whose
/// line it is, and its own row's.
#[test]
fn the_line_between_rows_lies_under_every_band() {
    assert!(line_shows([false; 2], 0.1, 0.9) > 0.9, "the line is there");
    for selected in [[true, false], [true, true]] {
        assert_eq!(line_shows(selected, 0.1, 0.9), 0.0, "{selected:?}: under the band above");
    }
    // Its own band's top slants up to the right, over the line's place.
    assert!(line_shows([false, true], 0.85, 0.9) < 0.5, "under its own band");
}

/// The rows of a dialog's list step too, each at another place than the one above; what's at their right ends stays
/// in line. A grid's rows stay in their columns.
#[test]
fn a_dialogs_rows_step_and_a_grids_dont() {
    struct Lists {
        ui: Ui,
        locals: Locals,
    }
    let view = |s: &Lists, _: &mut rune::Cx<Lists>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Secondary).into_owned();
        let line = |list: &str, i: usize| {
            let content = row().key(format!("{list}{i}")).w_full().h(28.0).child(el().key("start").size(9.0, 9.0));
            content.child(el().grow(1.0)).child(el().key("end").size(9.0, 9.0))
        };
        let rows = (0..12).map(|i| ui.highlight(format!("row{i}"), Shape::Row).index(i).build(|_| line("row", i)));
        let tiles = (0..12).map(|i| ui.highlight(format!("tile{i}"), Shape::Row).build(|_| line("tile", i)));
        let list = |lines: Vec<rune::El>| rune::col().w(300.0).children(lines);
        el().key("root").w_full().h_full().child(list(rows.collect())).child(list(tiles.collect()))
    };
    let mut rt =
        Runtime::new(Lists { ui: ui(&THIEVES), locals: Locals::default() }, view, (400.0, 800.0), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    settle(&mut rt);
    let at = |list: &str, part: &str| -> Vec<f32> {
        let elements = rt.elements();
        let part = |i: usize| elements.iter().find(|e| e.path.ends_with(&format!("{list}{i}/{part}"))).map(|e| e.rect[0]);
        (0..12).map(|i| part(i).expect("a row's part")).collect()
    };
    let starts = at("row", "start");
    assert!(starts.windows(2).all(|w| (w[0] - w[1]).abs() > 3.0), "no row near the one above: {starts:?}");
    assert!(starts.iter().all(|x| (starts[0] - 7.0..=starts[0] + 7.0).contains(x)), "7 points at most: {starts:?}");
    for level in [at("row", "end"), at("tile", "start"), at("tile", "end")] {
        assert!(level.iter().all(|x| (x - level[0]).abs() < 0.01), "in line: {level:?}");
    }
}

/// How a row of a dialog's list is marked, and where: the share of the box over its first letter that's in the
/// mark's color, how far left of its words the mark starts, how far inside the list, and how tall its left end is.
struct Marked {
    covers: f32,
    before: f32,
    inside: f32,
    end: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Lit,
    Hovered,
    Cursor,
}

/// Row `row` of a dialog's list, marked.
fn marked_row(mark: Mark, row: usize) -> Marked {
    struct List {
        ui: Ui,
        locals: Locals,
        mark: Mark,
        row: usize,
    }
    const LETTER: f32 = 9.0;
    let view = |s: &List, _: &mut rune::Cx<List>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Secondary).into_owned();
        let rows = (0..12).map(|i| {
            let [lit, cursor] = [Mark::Lit, Mark::Cursor].map(|m| s.mark == m && s.row == i);
            let content = rune::row().key(format!("row{i}")).w_full().h(28.0).center_y();
            let content = content.child(el().key("letter").size(LETTER, LETTER));
            ui.highlight(format!("row{i}"), Shape::Row).index(i).room(ui.list_reach()).selected(lit).cursor(cursor).build(|_| content)
        });
        let list = rune::col().key("list").max_h(336.0).scroll(rune::ScrollSpec { stick_bottom: false });
        let list = ui.list_room(list, 0.0).children(rows.collect::<Vec<_>>());
        el().key("root").w_full().h_full().child(rune::col().w(300.0).child(list).absolute(40.0, 10.0))
    };
    let state = List { ui: ui(&THIEVES), locals: Locals::default(), mark, row };
    let mut rt = Runtime::new(state, view, (400.0, 360.0), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    if mark == Mark::Hovered {
        rt.pointer_move(200.0, 10.0 + 28.0 * (row as f32 + 0.5));
        settle(&mut rt);
    }
    let at = |path: &str| rt.elements().iter().find(|e| e.path.ends_with(path)).unwrap_or_else(|| panic!("no {path}")).rect;
    let [x, y, w, h] = at(&format!("row{row}/letter"));
    let list = at("/list")[0];
    let shot = rt.capture_subtree_pixels("root").expect("the window draws on the CPU");
    let color = if mark == Mark::Cursor { Palette::default().cyan } else { Palette::default().primary };
    let color = u32::from_str_radix(&color.hex()[1..7], 16).expect("a color").to_be_bytes();
    let (across, pixels) = (shot.size().0 as usize, shot.rgba());
    let is = |px: usize, py: usize| (0..3).all(|c| pixels[(py * across + px) * 4 + c].abs_diff(color[c + 1]) < 40);
    let px = |v: f32| (v * 2.0).round() as usize;
    let letter: Vec<bool> = (px(y)..px(y + h)).flat_map(|py| (px(x)..px(x + w)).map(move |px| (px, py))).map(|(a, b)| is(a, b)).collect();
    // Its own row's middle: the next row's band may dip into its ends.
    let rows = px(y - 5.0)..px(y + h + 5.0);
    let left = (0..px(x)).find(|px| rows.clone().any(|py| is(*px, py))).unwrap_or_else(|| panic!("{mark:?} {row}: nothing drawn"));
    Marked {
        covers: letter.iter().filter(|on| **on).count() as f32 / letter.len() as f32,
        before: x - left as f32 / 2.0,
        inside: left as f32 / 2.0 - list,
        end: rows.filter(|py| is(left + 1, *py)).count() as f32 / 2.0,
    }
}

/// On a dialog, at every step a row may stand at: the red band runs under the row's first letter and starts at its
/// point, well left of it; the pointer's shard and the keyboard's stand clear of the letter. The list cuts none flat.
#[test]
fn a_dialogs_row_is_marked_from_left_of_its_first_letter() {
    for row in 0..12 {
        for mark in [Mark::Lit, Mark::Hovered, Mark::Cursor] {
            let m = marked_row(mark, row);
            let what = format!("{mark:?}, row {row}: starts {} before, {} inside the list, {} tall there", m.before, m.inside, m.end);
            assert!(m.before >= 18.0, "{what}");
            assert!(m.inside > 0.4, "{what}");
            if mark == Mark::Lit {
                assert!(m.covers > 0.99, "{what}: covers {}", m.covers);
                assert!(m.end < 5.0, "{what}: a point");
            } else {
                // But for a tip of the zigzag under it.
                assert!(m.covers < 0.01, "{what}: covers {}", m.covers);
            }
        }
    }
}

/// The real lists: in the conflict dialog the file asked about has its first letter on the band, whichever it is.
#[test]
fn the_file_asked_about_lies_whole_on_its_band() {
    use crate::ui::Asks;
    use crate::views::file_lines::{FileLine, file_lines};
    struct List {
        ui: Ui,
        locals: Locals,
        current: usize,
    }
    let view = |s: &List, _: &mut rune::Cx<List>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Secondary).into_owned();
        let path = std::path::Path::new("Planet Earth/S01E01.mkv");
        let lines = (0..8).map(|i| FileLine { path, below: path, current: i == s.current, answer: None });
        let asks = Asks { key: "asks", title: "?", name: None, kind: None, window: Some((960.0, 600.0)) };
        el().key("root").w_full().h_full().child(rune::col().w(484.0).child(file_lines(&ui, "all", lines, asks)).absolute(40.0, 10.0))
    };
    for current in 0..8 {
        let state = List { ui: ui(&THIEVES), locals: Locals::default(), current };
        let mut rt = Runtime::new(state, view, (570.0, 220.0), Env { system_dark: true, scale: 2.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        rt.set_system_reduced_motion(true);
        settle(&mut rt);
        let elements = rt.elements();
        let words = elements.iter().find(|e| e.text.is_some() && e.path.contains(&format!("all-{current}/"))).expect("its path").rect;
        let shot = rt.capture_subtree_pixels("root").expect("the window draws on the CPU");
        let grey = |x: f32, y: f32| shot.rgba()[((y * 2.0) as usize * shot.size().0 as usize + (x * 2.0) as usize) * 4 + 3] == 0;
        // Along the middle of the line, from before its first letter to past it.
        let y = words[1] + words[3] / 2.0;
        let bare: Vec<i32> = (-14..12).filter(|dx| grey(words[0] + *dx as f32, y)).collect();
        assert!(bare.is_empty(), "file {current}: nothing drawn {bare:?} points from its first letter");
    }
}

/// An item of a list on a float, chosen, with `room` past its ends, `over_edge` of its float or inside it: how far left
/// of the item its band starts.
fn band_starts_before(room: f32, over_edge: bool) -> f32 {
    struct Float {
        ui: Ui,
        locals: Locals,
        room: f32,
        over_edge: bool,
    }
    let view = |s: &Float, _: &mut rune::Cx<Float>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Raised).into_owned();
        let item = ui.highlight("item", Shape::Item).index(0).selected(true);
        let item = if s.over_edge { item.over_edge(s.room) } else { item.room(s.room) };
        let item = item.build(|_| row().size(300.0, 28.0));
        el().key("root").w_full().h_full().child(item.absolute(60.0, 20.0))
    };
    let state = Float { ui: ui(&THIEVES), locals: Locals::default(), room, over_edge };
    let mut rt = Runtime::new(state, view, (420.0, 70.0), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    let shot = rt.capture_subtree_pixels("root").expect("the window draws on the CPU");
    let (across, pixels) = (shot.size().0 as usize, shot.rgba());
    let drawn = |x: &usize| (0..shot.size().1 as usize).any(|y| pixels[(y * across + x) * 4 + 3] > 128);
    60.0 - (0..across).find(drawn).expect("the band") as f32 / 2.0
}

/// More room beside a list's rows doesn't make them a menu's (#1552): only a list whose rows end at its float's edge has
/// its band out over it.
#[test]
fn a_band_goes_over_the_edge_only_where_the_list_says_so() {
    let palette = band_starts_before(17.0, false);
    assert!((1.0..12.0).contains(&palette), "in the palette's room: {palette}");
    for room in [19.0, 34.0, 50.0] {
        assert_eq!(band_starts_before(room, false), palette, "with {room} points beside the rows");
    }
    let menu = band_starts_before(34.0, true);
    assert!(menu > 14.0, "over a menu's edge: {menu}");
}

/// Where the parts of a panel's row at its ends lie, with `end_room` empty points after the last, in a list that selects
/// `several` or one.
fn row_parts(several: bool, end_room: f32) -> Vec<[f32; 2]> {
    struct List {
        ui: Ui,
        locals: Locals,
        several: bool,
        end_room: f32,
    }
    let view = |s: &List, _: &mut rune::Cx<List>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Panel).into_owned();
        let part = |i: usize, end: &str| el().key(format!("{end}{i}")).size(9.0, 9.0);
        let rows = (0..8).map(|i| {
            let content = row().key(format!("row{i}")).w_full().h(28.0).child(part(i, "start")).child(el().grow(1.0));
            let content = content.child(part(i, "end")).child(el().w(s.end_room));
            ui.highlight(format!("row{i}"), Shape::Row).index(i).several(s.several).end_room(s.end_room).build(|_| content)
        });
        el().key("root").w_full().h_full().child(rune::col().w(300.0).children(rows.collect::<Vec<_>>()))
    };
    let state = List { ui: ui(&THIEVES), locals: Locals::default(), several, end_room };
    let mut rt = Runtime::new(state, view, (300.0, 240.0), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    settle(&mut rt);
    let at = |key: String| rt.elements().into_iter().find(|e| e.key.as_ref() == Some(&key)).expect("a row's part").rect[0];
    (0..8).map(|i| [at(format!("start{i}")), at(format!("end{i}"))]).collect()
}

/// A row steps whole into the room at its end, whether its list selects several or one (#1552); with none, what's at its
/// end stays put.
#[test]
fn a_row_steps_into_the_room_at_its_end_however_many_its_list_selects() {
    let rows = row_parts(true, 15.0);
    assert_eq!(rows, row_parts(false, 15.0), "the same in a list that selects one");
    let steps: Vec<f32> = rows.iter().map(|[start, _]| *start).collect();
    assert!(steps.iter().any(|x| *x > 3.0), "they step: {steps:?}");
    for ([start, end], none) in rows.iter().zip(row_parts(true, 0.0)) {
        assert!((end - start - (300.0 - 15.0 - 9.0)).abs() < 0.01, "whole: {start} to {end}");
        assert!((none[1] - 291.0).abs() < 0.01 && (none[0] - start).abs() < 0.01, "with no room: {none:?}, not {start}");
    }
}

/// The window in Phantom Thieves with a few torrents, the pointer on `column`'s grip.
fn on_title(column: &str) -> (Runtime<Phantom>, (f32, f32)) {
    let torrents = (0..3).map(|i| torrent(i, &format!("Torrent {i}"))).collect();
    let mut rt = app(MemoryService::new().with_torrents(torrents).paused());
    in_style(&mut rt, &THIEVES);
    rt.set_viewport((960.0, 540.0), 2.0);
    for _ in 0..3 {
        settle(&mut rt);
    }
    let at = rt.find(&format!("table/header/{column}/inner/title/place")).expect("its grip");
    rt.pointer_move(at.0, at.1);
    land(&mut rt);
    (rt, at)
}

/// How many red pixels are drawn over `column`'s title. Only the grips' own drawing is captured: the whole window
/// takes many seconds to draw on the CPU in this look.
fn red_over(rt: &mut Runtime<Phantom>, column: &str) -> usize {
    let [left, ..] = rect_of(rt, "/table/header");
    let [x, _, w, _] = grip(rt, column);
    let shot = rt.capture_subtree_pixels("table/header").expect("the grips draw on the CPU");
    let (width, height) = shot.size();
    let px = |v: f32| ((v * 2.0) as u32).min(width);
    let is_red = |p: &[u8]| p[0] > 215 && p[1] < 40 && p[2] < 60 && p[3] > 200;
    let at = |x: u32, y: u32| ((y * width + x) * 4) as usize;
    let span = px(x - left)..px(x - left + w);
    (0..height).flat_map(|y| span.clone().map(move |x| at(x, y))).filter(|i| is_red(&shot.rgba()[*i..*i + 4])).count()
}

fn rect_of(rt: &Runtime<Phantom>, path: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path)).unwrap_or_else(|| panic!("no {path}")).rect
}

/// Frames until the grips' springs have landed.
fn land(rt: &mut Runtime<Phantom>) {
    for _ in 0..40 {
        rt.frame(FRAME);
    }
}

fn grip(rt: &Runtime<Phantom>, column: &str) -> [f32; 4] {
    rect_of(rt, &format!("table/header/{column}/inner/title/place"))
}

/// Drags to `x` in steps, holding the press.
fn drag_to(rt: &mut Runtime<Phantom>, from: (f32, f32), x: f32) {
    for step in 1..=10 {
        rt.pointer_move(from.0 + (x - from.0) * step as f32 / 10.0, from.1);
        rt.frame(FRAME);
    }
}

/// A title pointed at is underlined in red, thicker while pressed, one at its column's left or right end.
#[test]
fn a_title_pointed_at_is_underlined_and_thicker_while_pressed() {
    for column in ["progress", "size"] {
        let (mut rt, (x, y)) = on_title(column);
        let hovered = red_over(&mut rt, column);
        rt.pointer_down(x, y);
        land(&mut rt);
        let pressed = red_over(&mut rt, column);
        rt.pointer_up(x, y);
        rt.pointer_move(x, y + 200.0);
        land(&mut rt);
        let rest = red_over(&mut rt, column);
        assert!(rest == 0 && hovered > 100 && pressed > hovered * 5 / 4, "{column}: {rest}, {hovered}, {pressed}");
    }
}

/// A title being dragged is a red slab, which glides to where its column went with no view built for it, and is
/// gone once let go.
#[test]
fn a_dragged_title_is_a_red_slab_that_glides_with_its_column() {
    let (mut rt, from) = on_title("progress");
    let start = grip(&rt, "progress");
    rt.pointer_down(from.0, from.1);
    drag_to(&mut rt, from, from.0 + 8.0);
    land(&mut rt);
    let slab = red_over(&mut rt, "progress");
    let area = (start[2] * start[3] * 4.0) as usize;
    assert!(slab > area / 2, "{slab} of {area} red");

    // Past the next column: it changes places at once, the slab is on its way there.
    let next = grip(&rt, "status");
    rt.pointer_move(next[0] + next[2], from.1);
    rt.frame(FRAME);
    assert!(grip(&rt, "progress")[0] > start[0], "its column moved");
    let (mut seen, views) = (vec![red_over(&mut rt, "progress")], rt.state.screen.locals.views());
    for _ in 0..30 {
        rt.frame(FRAME);
        seen.push(red_over(&mut rt, "progress"));
    }
    assert_eq!(rt.state.screen.locals.views(), views, "no view is built for the glide");
    assert!(seen[0] < slab / 2 && seen[30] > slab * 9 / 10, "it glides in: {seen:?}");

    let at = (next[0] + next[2], from.1);
    rt.pointer_up(at.0, at.1);
    rt.pointer_move(at.0, at.1 + 200.0);
    land(&mut rt);
    assert_eq!(red_over(&mut rt, "progress"), 0, "let go, it's gone");
}

/// With Reduce Motion the slab is at its column's new place at once.
#[test]
fn with_reduce_motion_the_slab_is_at_its_columns_place_at_once() {
    let (mut rt, from) = on_title("progress");
    rt.set_system_reduced_motion(true);
    rt.pointer_down(from.0, from.1);
    drag_to(&mut rt, from, from.0 + 8.0);
    rt.frame(FRAME);
    let slab = red_over(&mut rt, "progress");
    let next = grip(&rt, "status");
    rt.pointer_move(next[0] + next[2], from.1);
    rt.frame(FRAME);
    let moved = red_over(&mut rt, "progress");
    assert!(slab > 0 && moved > slab * 9 / 10, "{slab}, then {moved}");
}

/// A sort lights no row but the chosen one, on any frame, in either list and every style: a row that came to the top
/// was drawn as if the thin line over it filled it, and faded (#1780).
#[test]
fn a_sort_lights_no_row() {
    // Torrent 3 is as large as its files together: neither the smallest nor the largest.
    let sizes = [30_u64, 1, 40, 2];
    let files = sizes.iter().enumerate().map(|(index, size)| proto::File {
        original: None,
        index,
        path: format!("{index}.flac").into(),
        size_bytes: size << 20,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    });
    let torrents = sizes.iter().zip(0..).map(|(size, id)| {
        let content = Content { size_bytes: size << 22, full_size_bytes: size << 22, progress_bytes: Some(0) };
        TorrentInfo { content: Some(content), ..torrent(id, &id.to_string()) }
    });
    let (files, torrents): (Vec<_>, Vec<_>) = (files.collect(), torrents.collect());
    for style in every_style() {
        for (list, title) in [("table", "table/header/size/inner/title/place"), ("files", "files/header/size")] {
            let service = MemoryService::new().with_torrents(torrents.clone()).with_files(3, files.clone()).paused();
            let mut rt = in_style_with(style, service);
            rt.update(|s, _| {
                s.table.select("3");
                s.pane.files.select("3");
            });
            for _ in 0..3 {
                settle(&mut rt);
            }
            let [x, y, w, h] = rect(&rt, title);
            // One way, then the other: another row comes to the top each time.
            for top in [1, 2] {
                rt.pointer_move(x + w / 2.0, y + h / 2.0);
                rt.pointer_down(x + w / 2.0, y + h / 2.0);
                rt.frame(FRAME);
                rt.pointer_up(x + w / 2.0, y + h / 2.0);
                for frame in 0..30 {
                    rt.frame(FRAME);
                    let elements = rt.elements();
                    for id in 0..3 {
                        let row = format!("{list}/viewport/rows/{id}");
                        let [_, _, w, h] = rect(&rt, &row);
                        let lit = elements.iter().find(|e| {
                            let over = e.path.contains(&row) && e.rect[2] > w / 2.0 && e.rect[3] > h / 2.0;
                            over && e.effective_fill.is_some_and(|fill| fill.a > 0.0)
                        });
                        let lit = lit.map(|e| (&e.path, e.effective_fill));
                        assert_eq!(lit, None, "{list} in {}, {top} to the top, frame {frame}", style.id());
                    }
                }
                settle(&mut rt);
                let y = |id| rect(&rt, &format!("{list}/viewport/rows/{id}"))[1];
                assert!((0..4).all(|id| y(top) <= y(id)), "{list} in {}: {top} comes to the top", style.id());
            }
        }
    }
}

/// Files' titles are the list's in every look: at rest, pointed at, pressed, sorted by, a title of the same name and
/// width comes to the same pixels in both tables.
#[test]
fn files_titles_are_drawn_as_the_lists() {
    let files = vec![File {
        original: None,
        index: 0,
        path: "a.flac".into(),
        size_bytes: 1 << 20,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    }];
    for style in every_style() {
        let service = MemoryService::new().with_torrents(vec![torrent(0, "A")]).with_files(0, files.clone()).paused();
        let mut rt = in_style_with(style, service);
        rt.update(|s, _| s.table.select("0"));
        for _ in 0..3 {
            settle(&mut rt);
        }
        let [list, files] = ["table", "files"].map(|table| {
            let place = format!("{table}/header/size/inner/title/place");
            let [x, y, w, h] = rect(&rt, &place);
            let at = (x + w / 2.0, y + h / 2.0);
            let shot = |rt: &mut Runtime<Phantom>| {
                land(rt);
                (w, rt.capture_subtree_pixels(&place).expect("a title draws on the CPU").rgba().to_vec())
            };
            let rest = shot(&mut rt);
            rt.pointer_move(at.0, at.1);
            let pointed = shot(&mut rt);
            rt.pointer_down(at.0, at.1);
            let pressed = shot(&mut rt);
            rt.pointer_up(at.0, at.1);
            let pointed_sorted = shot(&mut rt);
            rt.pointer_move(at.0, at.1 + 200.0);
            [rest, pointed, pressed, pointed_sorted, shot(&mut rt)]
        });
        for (state, (list, files)) in
            ["at rest", "pointed at", "pressed", "pointed at, sorted", "sorted"].iter().zip(list.iter().zip(&files))
        {
            assert_eq!(list.0, files.0, "{}: as wide", style.id());
            assert!(list.1 == files.1, "{} {state}: Files' title isn't the list's", style.id());
        }
        assert!(list[0].1 != list[4].1, "{}: sorting shows", style.id());
    }
}

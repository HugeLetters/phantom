//! The panes of Phantom Thieves as drawn: rows are cut along the bent foot with nothing between them and the
//! rim, "Add file…" stays clear of the list's in every state, and no bend trembles as the window is resized.

use rune::{FramePixels, Runtime};

use super::progress::in_style;
use super::{FRAME, app, settle, torrent};
use crate::model::Phantom;
use crate::model::zoom::{Zoom, Zooms};
use crate::service::MemoryService;
use crate::style::thieves::THIEVES;

/// Pixels of a point.
const PX: f32 = 2.0;

/// A long list with one far down selected, and a file of it chosen: more of both than fit.
pub(super) fn window(size: (f32, f32), zoom: u16) -> Runtime<Phantom> {
    let mut torrents: Vec<_> = (0..40).map(|i| torrent(i, &format!("Torrent {i}"))).collect();
    for t in &mut torrents {
        (t.status, t.download_bytes_per_sec) = (proto::Status::Paused, 0);
    }
    let files = (0..30).map(|index| proto::File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 1 << 20,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    });
    let mut rt = app(MemoryService::new().with_torrents(torrents).with_files(20, files.collect()).paused());
    in_style(&mut rt, &THIEVES);
    rt.set_viewport(size, PX);
    rt.update(move |s, _| {
        *s.zoom.borrow_mut() = Zooms::new(Zoom::try_from(zoom).ok(), |_| {});
        s.table.select("20");
    });
    for _ in 0..4 {
        settle(&mut rt);
    }
    // The pane's files are there only now.
    rt.update(|s, _| s.pane.files.select("15"));
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<Phantom>, path: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path));
    found.unwrap_or_else(|| panic!("no {path}")).rect
}

/// Scrolls `pane` until half of `row` is out under its foot.
pub(super) fn half_out(rt: &mut Runtime<Phantom>, pane: &str, row: &str) {
    let [x, y, w, h] = rect(rt, pane);
    let foot = y + h;
    let top = |rt: &Runtime<Phantom>| {
        let row = |path: &str| path.contains(&format!("{pane}/")) && path.ends_with(row);
        rt.elements().into_iter().find(|e| !e.exiting && row(&e.path)).map(|e| e.rect[1])
    };
    let mut at = None;
    for _ in 0..12 {
        at = top(rt);
        // A row far from what shows isn't built: it's further down.
        rt.wheel(x + w / 2.0, foot - 20.0, at.map_or(-90.0, |at| foot - 14.0 - at));
        settle(rt);
        settle(rt);
    }
    assert!(at.is_some_and(|at| (at - foot + 14.0).abs() < 2.0), "{pane}: the row is at {at:?}, the foot at {foot}");
}

struct Picture {
    pixels: std::sync::Arc<FramePixels>,
    /// Pixels of a point of the page, which may be zoomed.
    scale: f32,
}

impl Picture {
    fn of(rt: &mut Runtime<Phantom>) -> Picture {
        let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let page = rect(rt, "kit-root")[2];
        let (width, height) = pixels.size();
        let shot = FramePixels { width, height, scale: PX, rgba: std::sync::Arc::from(pixels.rgba().to_vec()) };
        Picture { scale: width as f32 / page, pixels: shot.into() }
    }
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.pixels.width as usize + x) * 4;
        [self.pixels.rgba[at], self.pixels.rgba[at + 1], self.pixels.rgba[at + 2]]
    }
}

fn is_paper([r, g, b]: [u8; 3]) -> bool {
    r > 236 && g > 234 && b > 226
}
fn is_red([r, g, b]: [u8; 3]) -> bool {
    r > 215 && g < 40 && b < 60
}
fn is_cyan([r, g, b]: [u8; 3]) -> bool {
    r < 110 && g > 180 && b > 190
}

/// A selected row half scrolled out under each pane's foot: going down, its red meets the rim with nothing dark
/// between, and none of it shows past the rim.
#[test]
fn a_row_at_a_panes_foot_is_cut_along_the_rim() {
    for (size, zoom) in [((960.0, 640.0), 100), ((1200.0, 900.0), 110), ((640.0, 600.0), 100)] {
        let mut rt = window(size, zoom);
        for (pane, row) in [("/list", "rows/20"), ("/details", "rows/15")] {
            half_out(&mut rt, pane, row);
            let [x, y, w, h] = rect(&rt, pane);
            let (foot, at) = (y + h, format!("{size:?}, {zoom}%, {pane}"));
            let p = Picture::of(&mut rt);
            let px = |v: f32| (v * p.scale).round() as usize;
            let (mut seen, mut missed, mut inside, mut bent) = (0, 0, 0, std::collections::BTreeSet::new());
            for cx in px(x + 40.0)..px(x + w - 12.0) {
                // Where the row has something of its own over the foot, a letter or its bar, there's nothing to see.
                let from = px(foot - 5.0);
                if !(from..from + 3).all(|cy| is_red(p.at(cx, cy))) {
                    continue;
                }
                // Up from under the pane: the rim's lower end, then its upper one.
                let up = |from: usize, paper: bool| (0..from).rev().find(|&cy| is_paper(p.at(cx, cy)) == paper).expect("a rim") + 1;
                let end = up(px(foot + 5.0), true);
                let rim = up(end, false);
                assert!(end + 1 >= px(foot), "{at}: no rim under the foot at {cx}");
                bent.insert(rim);
                inside += usize::from(rim < px(foot));
                seen += usize::from((rim - 4..rim).all(|cy| p.at(cx, cy)[0] > 180));
                missed += usize::from((rim - 4..rim).any(|cy| p.at(cx, cy)[0] <= 180));
                for cy in end..px(foot + 6.0) {
                    assert!(!is_red(p.at(cx, cy)), "{at}: the row past the rim at {cx}, {cy}");
                }
            }
            // A few columns end in the row's own dark: the foot of its bar.
            assert!(seen > 400 && missed * 20 < seen, "{at}: the red meets the rim in {seen} columns, and doesn't in {missed}");
            // The kit cuts the row straight, at the box's foot: the bent edge over it is inside.
            assert!(inside * 2 > seen, "{at}: the rim cuts the row inside the box in {inside} columns of {seen}");
            assert!(bent.len() >= 3, "{at}: the foot is bent: {bent:?}");
        }
    }
}

/// At rest, all the way through a hover and a press, and focused, "Add file…" never touches the list's rim: the
/// black line round it and some of the poster stay between.
#[test]
fn add_file_stays_clear_of_the_list_in_every_state() {
    for size in [(640.0, 320.0), (960.0, 600.0)] {
        // The button moves the same in any window: the smallest is looked at on the way too, the other once it's still.
        let small = size.0 == 640.0;
        let mut rt = window(size, 100);
        let ([x, y, w, h], list) = (rect(&rt, "add-file"), rect(&rt, "/list")[1]);
        let check = |rt: &mut Runtime<Phantom>, state: &str| {
            let p = Picture::of(rt);
            let button = |c: [u8; 3]| is_paper(c) || is_red(c) || is_cyan(c);
            for cx in ((x - 8.0) * PX) as usize..((x + w + 8.0) * PX) as usize {
                // Up from the pane's black, over the band of its titles: the rim, then the button.
                let up = |from: usize, is: &dyn Fn([u8; 3]) -> bool| (0..=from).rev().find(|&cy| is(p.at(cx, cy)));
                let rim = up(((list + 3.0) * PX) as usize, &is_paper).expect("the rim");
                let top = up(rim, &|c| !is_paper(c)).expect("over the rim");
                if let Some(low) = up(top - 1, &button) {
                    let clear = (top - low) as f32 / PX;
                    assert!(clear >= 4.0, "{size:?}, {state}: {clear} points over the rim at {}", cx as f32 / PX);
                }
            }
        };
        check(&mut rt, "at rest");
        let (mx, my) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(mx, my);
        for frame in 0..60 {
            rt.frame(FRAME);
            if frame == 59 || small && frame % 5 == 4 && frame < 25 {
                check(&mut rt, &format!("hovered, frame {frame}"));
            }
        }
        rt.pointer_down(mx, my);
        for frame in 0..30 {
            rt.frame(FRAME);
            if frame == 29 || small && frame == 6 {
                check(&mut rt, &format!("pressed, frame {frame}"));
            }
        }
        // Let go elsewhere, it opens nothing.
        rt.pointer_move(mx, my + 200.0);
        rt.pointer_up(mx, my + 200.0);
        settle(&mut rt);
        rt.pointer_move(2.0, 2.0);
        rt.update(|_, tx| tx.focus("add-file", true));
        for _ in 0..60 {
            rt.frame(FRAME);
        }
        assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("add-file")), "it's focused");
        check(&mut rt, "focused");
    }
}

/// As the window is resized a point at a time, the details' side and foot stay as they are from the pane's foot, which
/// is as far from the window's: no bend jumps, nor trembles where the pane isn't whole pixels tall.
#[test]
fn no_bend_moves_as_the_window_is_resized() {
    for zoom in [100, 110] {
        let mut rt = window((960.0, 640.0), zoom);
        let mut first: Option<(f32, Vec<u8>)> = None;
        let mut heights = std::collections::BTreeSet::new();
        for step in 0..6 {
            let size = (960.0 + step as f32 * 3.0, 640.0 + step as f32 * 3.0);
            rt.set_viewport(size, PX);
            settle(&mut rt);
            settle(&mut rt);
            let [x, y, _, h] = rect(&rt, "/details");
            heights.insert((h * 100.0).round() as i32);
            let p = Picture::of(&mut rt);
            let up = p.pixels.height as f32 - (y + h) * p.scale;
            // The rim down the left side, and the foot's first bends, under the rows.
            let (left, foot) = (((x - 12.0) * p.scale) as usize, p.pixels.height as usize - up.round() as usize);
            // Each line of pixels goes out over the rim and ends in the black line round it: past that is the poster,
            // which does stretch with the window.
            let out = |line: &mut dyn Iterator<Item = (usize, usize)>| {
                let (mut on, mut past) = (false, false);
                let green = line.map(|(cx, cy)| {
                    let green = p.at(cx, cy)[1];
                    past |= on && green < 30;
                    on |= green > 100;
                    if past { 0 } else { green }
                });
                green.collect::<Vec<_>>()
            };
            let side = (foot - 200..foot).flat_map(|cy| out(&mut (left..left + 26).rev().map(|cx| (cx, cy))));
            let under = (left + 26..left + 260).flat_map(|cx| out(&mut (foot..foot + 8).map(|cy| (cx, cy))));
            let rims: Vec<_> = side.chain(under).collect();
            assert!(rims.iter().filter(|green| **green > 200).count() > 500, "{zoom}%: the rim is in the picture");
            let (was, seen) = first.get_or_insert_with(|| (up, rims.clone()));
            assert!((up - *was).abs() < 0.1, "{zoom}%, {size:?}: the pane's foot is {up} over the window's, was {was}");
            let moved: Vec<_> = seen.iter().zip(&rims).filter(|(a, b)| a.abs_diff(**b) > 40).collect();
            assert!(moved.is_empty(), "{zoom}%, {size:?}: {} pixels of the rim moved: {moved:?}", moved.len());
        }
        assert!(heights.len() > 4, "{zoom}%: the pane grew with the window: {heights:?}");
    }
}

/// Whether some pixel in the points `x`, `y`, `w`, `h` of `shot` is as `like` says.
fn some(shot: &Picture, [x, y, w, h]: [f32; 4], like: fn([u8; 3]) -> bool) -> bool {
    let at = |v: f32| (v * shot.scale) as usize;
    (at(y)..at(y + h)).any(|py| (at(x)..at(x + w)).any(|px| like(shot.at(px, py))))
}

/// The pane's name lies on an off-white plate which reaches past it and takes no room, in either header.
#[test]
fn the_panes_name_lies_on_a_plate() {
    for size in [(960.0, 640.0), (640.0, 320.0)] {
        let mut rt = window(size, 100);
        let [x, y, w, h] = rect(&rt, "details-name");
        let shot = Picture::of(&mut rt);
        let middle = y + h / 2.0;
        for at in [x - 6.0, x + w + 5.0] {
            assert!(is_paper(shot.at((at * shot.scale) as usize, (middle * shot.scale) as usize)), "{size:?}: no plate at {at}");
        }
        // Rename's field takes the plate's place, and the name's own.
        rt.update(|s, _| crate::model::renaming::open(s, 20));
        settle(&mut rt);
        let [over, ..] = rect(&rt, crate::views::details::RENAME_ROOM);
        assert!((over - x).abs() < 0.5, "{size:?}: the name moved from {x} to {over}");
    }
}

/// A thin grey line between two rows, in the torrent list and the Files list; none over the first.
#[test]
fn a_line_parts_two_rows() {
    let mut rt = window((960.0, 640.0), 100);
    let shot = Picture::of(&mut rt);
    let grey = |[r, g, b]: [u8; 3]| r == g && g == b && (40..64).contains(&r);
    // Each list's chosen row, whose band covers the lines beside it.
    for (list, chosen) in [("/list", 20u32), ("/details", 15)] {
        let elements = rt.elements();
        let pane = &elements.iter().find(|e| !e.exiting && e.path.ends_with(list)).expect("the pane").path;
        let mut seen = 0;
        for e in elements.iter().filter(|e| !e.exiting && e.path.starts_with(pane) && e.visible[3] == e.rect[3]) {
            let Some(id) = e.path.rsplit_once("rows/").and_then(|(_, id)| id.parse::<u32>().ok()) else { continue };
            if id.abs_diff(chosen) <= 1 {
                continue;
            }
            seen += 1;
            let first = list == "/details" && id == 0;
            // Near the row's end, clear of every letter and bar.
            let [x, y, w, _] = e.rect;
            let end = x + w - 40.0;
            assert_eq!(some(&shot, [end, y - 0.5, 10.0, 2.0], grey), !first, "{list}, row {id}");
            assert!(!some(&shot, [end, y + 3.0, 10.0, 2.0], grey), "{list}, row {id}: more than a line");
        }
        assert!(seen >= 3, "{list}: {seen} rows");
    }
}

/// Files and Info are plain words in the style's rounded face, in full strength both: grey means Off.
#[test]
fn the_panes_tabs_are_off_white() {
    let rt = window((960.0, 640.0), 100);
    let ui = crate::style::Look::build(&crate::style::ThemeHalf::defaults(&THIEVES)).ui;
    let ink = |ground| ui.on(ground).text(crate::ui::Role::Text, "Info").ink();
    for (label, ink) in [("Files", ink(crate::ui::Ground::Chosen)), ("Info", ink(crate::ui::Ground::Panel))] {
        let tab = rt.elements().into_iter().find(|e| !e.exiting && e.path.contains("tab-") && e.text.as_deref() == Some(label));
        let tab = tab.unwrap_or_else(|| panic!("no {label}"));
        assert_eq!(tab.text_color, Some(ink), "{label}");
    }
}

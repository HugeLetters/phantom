//! How the details pane opens in Persona 3 Reload's two styles (#12): when its splash plays and when it doesn't, that it's
//! never in the way of a press, the strip along the pane's top, and how it closes.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{FRAME, app_in, on_screen, settle, tap, wait, with_an_album};
use crate::model::Phantom;
use crate::model::layout::PaneTab;
use crate::style::ThemeHalf;
use crate::style::reload::{DARK_HOUR, FULL_MOON, Reload, SEED};
use crate::style::theme::Appearance;

/// Each style, with the color of its strip and one that only its splash has: foam, and the gust's edge.
static LOOKS: [(&Reload, [u8; 3], [u8; 3]); 2] =
    [(&FULL_MOON, [0x6b, 0xf5, 0xff], [0xb4, 0xfd, 0xff]), (&DARK_HOUR, [0x7d, 0xff, 0x8e], [0xcd, 0xf0, 0x62])];

fn window(look: &'static Reload) -> Runtime<Phantom> {
    let mut rt = app_in(with_an_album().paused(), true);
    in_look(&mut rt, look);
    settle(&mut rt);
    rt
}

/// Every splash from here on is one and the same.
fn in_look(rt: &mut Runtime<Phantom>, look: &'static Reload) {
    SEED.set(Some(7));
    rt.update(|s, _| s.looks.borrow_mut().set(Appearance::Dark, ThemeHalf::defaults(look)));
}

/// Clicks a row and draws until the pane is there, on its first frame.
fn opened(rt: &mut Runtime<Phantom>, row: &str) {
    press(rt, row);
    for _ in 0..30 {
        rt.frame(FRAME);
        if on_screen(rt, "details") {
            return;
        }
    }
    panic!("the pane opens");
}

fn press(rt: &mut Runtime<Phantom>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// Where the pane is `color`: how many pixels are, and how far they go from left to right.
fn seen(rt: &mut Runtime<Phantom>, color: [u8; 3]) -> (usize, usize) {
    // The window's, as what's opening lies on what's behind it.
    let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let pane = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("details")).expect("the pane").rect;
    let (wide, top) = (pixels.size().0 as usize, (pane[1] * 2.0).round() as usize);
    let rgba = pixels.rgba();
    let rows = rgba.chunks(4).enumerate().skip(top * wide);
    let at: Vec<_> = rows.filter(|(_, p)| p[..3] == color && p[3] == 255).map(|(i, _)| i % wide).collect();
    (at.len(), at.iter().max().map_or(0, |last| last - at.iter().min().expect("one") + 1))
}

/// Whether anything of the splash is drawn from now on, for longer than it takes.
fn splashes(rt: &mut Runtime<Phantom>, splash: [u8; 3]) -> bool {
    let mut any = false;
    for _ in 0..8 {
        any |= seen(rt, splash).0 > 0;
        wait(rt, 0.08);
    }
    any
}

#[test]
fn it_splashes_each_time_it_opens_and_not_for_another_torrent() {
    for (look, _, splash) in LOOKS {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        assert!(splashes(&mut rt, splash), "{look}: it opens");
        assert!(!splashes(&mut rt, splash), "{look}: it's over in half a second");
        tap(&mut rt, "rows/1");
        assert!(!splashes(&mut rt, splash), "{look}: another torrent, in the pane that's open");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        opened(&mut rt, "rows/0");
        assert!(splashes(&mut rt, splash), "{look}: it opens again");
    }
}

/// Its own picture each time, but for one that's given a seed.
#[test]
fn each_opening_has_a_splash_of_its_own() {
    for (look, ..) in LOOKS {
        let splash = |seed: Option<u32>| {
            let mut rt = window(look);
            SEED.set(seed);
            opened(&mut rt, "rows/0");
            rt.frame(FRAME);
            rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU").rgba().to_vec()
        };
        assert!(splash(None) != splash(None), "{look}");
        assert!(splash(Some(7)) == splash(Some(7)), "{look}");
    }
}

/// As the title bar does: from the window's left side to its right.
#[test]
fn the_splash_sets_out_at_the_left_and_goes_right() {
    for (look, _, splash) in LOOKS {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        // How far across its middle is, in each drawing.
        let mut at = Vec::new();
        for _ in 0..12 {
            let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
            let wide = pixels.size().0 as usize;
            let rgba = pixels.rgba();
            let ink = rgba.chunks(4).enumerate().filter(|(_, p)| p[..3] == splash);
            let ink: Vec<f32> = ink.map(|(i, _)| (i % wide) as f32 / wide as f32).collect();
            at.push(ink.iter().sum::<f32>() / ink.len() as f32);
            rt.frame(FRAME);
        }
        assert!(at.is_sorted() && at[0] < 0.3 && at[11] > 0.6, "{look}: {at:?}");
    }
}

#[test]
fn a_pane_there_already_and_reduce_motion_have_no_splash() {
    for (look, strip, splash) in LOOKS {
        let mut rt = app_in(with_an_album().paused(), true);
        opened(&mut rt, "rows/0");
        in_look(&mut rt, look);
        rt.frame(FRAME);
        assert!(!splashes(&mut rt, splash), "{look}: the pane is there as the style comes");

        let mut rt = window(look);
        rt.set_system_reduced_motion(true);
        rt.frame(FRAME);
        opened(&mut rt, "rows/0");
        assert!(seen(&mut rt, strip).0 > 0, "{look}: the strip is there at once");
        assert!(!splashes(&mut rt, splash), "{look}: Reduce Motion");
    }
}

/// A press on the frame the pane comes does what it would later.
#[test]
fn a_press_goes_through_the_splash() {
    for (look, _, splash) in LOOKS {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        assert!(seen(&mut rt, splash).0 > 0, "{look}: it's on");
        press(&mut rt, "tab-info");
        rt.frame(FRAME);
        assert_eq!(rt.state.prefs.tab(), PaneTab::Info, "{look}");
    }
}

#[test]
fn the_strip_goes_from_the_title_bar_to_the_windows_side_at_any_size() {
    for (look, strip, _) in LOOKS {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        wait(&mut rt, 0.6);
        for (w, h) in [(960.0, 540.0), (1400.0, 900.0), (640.0, 320.0)] {
            rt.set_viewport((w, h), 2.0);
            settle(&mut rt);
            let (_, wide) = seen(&mut rt, strip);
            assert!(wide as f32 > w, "{look} at {w}: over half the window: {wide} pixels");
        }
    }
}

/// How far right the strip and the title bar's edge go in this frame, in the whole window's pixels: along the pane's top,
/// or its picture's as it leaves.
fn reach(rt: &mut Runtime<Phantom>, color: [u8; 3]) -> usize {
    let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let slot = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with("/pane-slot")).map(|e| e.rect);
    let Some([_, top, _, h]) = slot.or_else(|| leaving(rt)) else { return 0 };
    let wide = pixels.size().0 as usize;
    let rows = (top * 2.0).round() as usize..((top + h.min(16.0)) * 2.0) as usize;
    let rgba = pixels.rgba();
    let at = rgba.chunks(4).enumerate().skip(rows.start * wide).take(rows.len() * wide);
    // The picture that's about to take the pane's place lies over it, all but clear.
    let is = |p: &[u8]| p.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 1);
    at.filter(|(_, p)| is(&p[..3])).map(|(i, _)| i % wide + 1).max().unwrap_or(0)
}

/// The edge behind the title bar, in each look.
const EDGES: [[u8; 3]; 2] = [[0xff, 0x14, 0x50], [0xff, 0xe6, 0x00]];

#[test]
fn the_name_over_the_details_lies_on_its_bar() {
    for ((look, ..), edge) in LOOKS.into_iter().zip(EDGES) {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        wait(&mut rt, 0.8);
        let name = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("details-name")).expect("the name").rect;
        let past = reach(&mut rt, edge) as f32 / 2.0 - (name[0] + name[2]);
        assert!((10.0..40.0).contains(&past), "{look}: it ends {past} past the name");
    }
}

/// The strip goes back past the title bar's place while the pane is wiped away, all in a third of a second.
#[test]
fn as_it_closes_the_strip_pulls_back_after_the_title_bar() {
    for (look, strip, _) in LOOKS {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        wait(&mut rt, 0.8);
        let mut last = reach(&mut rt, strip);
        assert_eq!(last, 1920, "{look}: from side to side");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        let mut all = vec![last];
        for _ in 0..24 {
            rt.frame(FRAME);
            let now = reach(&mut rt, strip);
            assert!(now <= last, "{look}: only back: {now} after {all:?}");
            all.push(now);
            last = now;
        }
        assert!(all.iter().filter(|x| (1..1900).contains(*x)).count() >= 5, "{look}: over frames: {all:?}");
        assert!(!on_screen(&rt, "details") && leaving(&rt).is_none() && last == 0, "{look}: gone: {all:?}");
    }
}

/// A press on the list while the pane closes is the list's: the pane is back whole at once, its title bar in place.
#[test]
fn a_row_pressed_as_it_closes_opens_it_again() {
    for (look, strip, _) in LOOKS {
        let mut rt = window(look);
        opened(&mut rt, "rows/0");
        wait(&mut rt, 0.8);
        let name = |rt: &Runtime<Phantom>| rt.find("details-name");
        let there = name(&rt);
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..6 {
            rt.frame(FRAME);
        }
        press(&mut rt, "rows/0");
        rt.frame(FRAME);
        rt.frame(FRAME);
        assert_eq!(name(&rt), there, "{look}");
        press(&mut rt, "tab-info");
        rt.frame(FRAME);
        assert_eq!(rt.state.prefs.tab(), PaneTab::Info, "{look}: it takes presses");
        wait(&mut rt, 0.8);
        assert_eq!(reach(&mut rt, strip), 1920, "{look}");
    }
}

#[test]
fn with_reduce_motion_it_closes_at_once() {
    for (look, ..) in LOOKS {
        let mut rt = window(look);
        rt.set_system_reduced_motion(true);
        rt.frame(FRAME);
        opened(&mut rt, "rows/0");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(FRAME);
        rt.frame(FRAME);
        assert!(!rt.elements().iter().any(|e| e.path.ends_with("/pane-slot")) && leaving(&rt).is_none(), "{look}");
    }
}

/// Where the element is whose path ends in `key`.
fn place(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

/// The picture of the pane on its way out, if there's one.
fn leaving(rt: &Runtime<Phantom>) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("details\u{0}leaving")).map(|e| e.rect)
}

/// Closes the pane and draws until the pane itself is gone and its picture is on its way.
fn closing(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    for _ in 0..30 {
        rt.frame(FRAME);
        if leaving(rt).is_some() && !rt.elements().iter().any(|e| !e.exiting && e.path.ends_with("/pane-slot")) {
            return;
        }
    }
    panic!("the pane closes");
}

/// Draws until nothing of the pane is left.
fn closed(rt: &mut Runtime<Phantom>) {
    for _ in 0..60 {
        rt.frame(FRAME);
        if leaving(rt).is_none() {
            return;
        }
    }
    panic!("the picture goes");
}

/// The window's pixels in `rect`, in points.
fn pixels(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4]) -> Vec<[u8; 4]> {
    let all = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let (wide, high) = (all.size().0 as usize, all.size().1 as usize);
    let at = |v: f32| (v * 2.0).round().max(0.0) as usize;
    let (from, to) = (at(x), at(x + w).min(wide));
    let rgba = all.rgba();
    (at(y)..at(y + h).min(high)).flat_map(|row| rgba[(row * wide + from) * 4..(row * wide + to) * 4].as_chunks::<4>().0.to_vec()).collect()
}

/// A list longer than the window, whose rows don't change, scrolled a little. Torrent 12 has more files than its pane shows.
fn long(look: &'static Reload) -> Runtime<Phantom> {
    let mut torrents: Vec<_> = (0..60).map(|i| super::torrent(i as _, &format!("Torrent {i}"))).collect();
    for t in &mut torrents {
        (t.status, t.download_bytes_per_sec) = (proto::Status::Paused, 0);
    }
    let file = |index: usize| proto::File {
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
    };
    let service = crate::service::MemoryService::new().with_torrents(torrents).with_files(12, (0..40).map(file).collect()).paused();
    let mut rt = app_in(service, true);
    in_look(&mut rt, look);
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_to_instant("table/viewport", 0.0, 250.0));
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    rt.frame(FRAME);
    rt
}

const ROW: &str = "table/viewport/rows/12";

/// The rows the pane comes over show, where they were, until the splash covers them, and the splash goes out over the list.
#[test]
fn the_lists_lower_rows_stay_until_the_splash_covers_them_and_it_reaches_over_the_list() {
    // One that only the splash has over the list: foam, a feather.
    for (look, ink) in [(&FULL_MOON, [0xb4, 0xfd, 0xff]), (&DARK_HOUR, [0x01, 0x06, 0x03])] {
        let mut rt = long(look);
        let list = place(&rt, "/list");
        // The numbers of the last rows, at the right, which the front reaches last.
        let foot = [list[0] + list[2] - 120.0, list[1] + list[3] - 70.0, 110.0, 60.0];
        let before = pixels(&mut rt, foot);
        opened(&mut rt, ROW);
        let (mut shown, mut over) = (0, 0);
        for _ in 0..14 {
            let pane = place(&rt, "/details");
            assert!(pane[1] < foot[1], "{look}: the pane is over them");
            let now = pixels(&mut rt, foot);
            // Drawn in a layer they round otherwise.
            let same = |(a, b): (&[u8; 4], &[u8; 4])| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 2);
            shown += usize::from(now.iter().zip(&before).all(same));
            over = over.max(pixels(&mut rt, [0.0, pane[1] - 60.0, 960.0, 56.0]).iter().filter(|p| p[..3] == ink).count());
            rt.frame(FRAME);
        }
        assert!(pixels(&mut rt, foot) != before, "{look}: covered in the end");
        assert!(shown >= 4, "{look}: {shown} frames");
        assert!(over > 200, "{look}: {over} pixels over the list");
    }
}

/// What reaches over the list takes no press.
#[test]
fn a_row_under_the_splash_takes_a_press_and_the_splash_isnt_played_again() {
    for (look, _, splash) in LOOKS {
        let mut rt = long(look);
        opened(&mut rt, ROW);
        for _ in 0..5 {
            rt.frame(FRAME);
        }
        let top = place(&rt, "/details")[1];
        let over = |i: &u64| rt.find(&format!("table/viewport/rows/{i}")).is_some_and(|(_, y)| y < top - 14.0);
        let row = (8..40).rev().find(over).expect("a row right over the pane");
        press(&mut rt, &format!("table/viewport/rows/{row}"));
        rt.frame(FRAME);
        assert!(rt.state.table.is_selected(&row.to_string()), "{look}: row {row}");
        wait(&mut rt, 0.8);
        assert!(!splashes(&mut rt, splash), "{look}: only once");
    }
}

/// While the pane is wiped away a press goes to the row there, and that opens the pane again.
#[test]
fn a_press_as_it_closes_goes_to_the_row_under_it() {
    for (look, strip, splash) in LOOKS {
        let mut rt = long(look);
        opened(&mut rt, ROW);
        wait(&mut rt, 0.8);
        let pane = place(&rt, "/details");
        closing(&mut rt);
        let inside = |i: &u64| {
            let at = rt.find(&format!("table/viewport/rows/{i}"));
            at.is_some_and(|(_, y)| (pane[1] + 14.0..pane[1] + pane[3] - 14.0).contains(&y))
        };
        let row = (8..50).find(inside).expect("a row where the pane was");
        press(&mut rt, &format!("table/viewport/rows/{row}"));
        rt.frame(FRAME);
        assert!(rt.state.table.is_selected(&row.to_string()), "{look}: row {row}");
        assert!(splashes(&mut rt, splash), "{look}: it opens again");
        assert_eq!(leaving(&rt), None, "{look}");
        assert!(on_screen(&rt, "details") && reach(&mut rt, strip) == 1920, "{look}: whole in the end");
        closing(&mut rt);
        closed(&mut rt);
    }
}

/// It's wiped away where it stood, at the window's foot and as wide as it, also as that changes its size.
#[test]
fn resized_as_it_opens_or_closes_it_goes_along() {
    for (look, strip, _) in LOOKS {
        let mut rt = long(look);
        opened(&mut rt, ROW);
        for size in [(1100.0, 640.0), (900.0, 560.0)] {
            rt.set_viewport(size, 2.0);
            rt.frame(FRAME);
            rt.frame(FRAME);
            assert!(on_screen(&rt, "details"), "{look} at {size:?}");
        }
        wait(&mut rt, 0.8);
        settle(&mut rt);
        assert_eq!(reach(&mut rt, strip), 1800, "{look}: the strip goes from side to side");
        let stood = place(&rt, "/details");
        closing(&mut rt);
        let from = leaving(&rt).expect("on its way");
        assert!((from[1] - stood[1]).abs() < 0.6 && (from[3] - stood[3]).abs() < 0.6 && from[2] == 900.0, "{look}: {from:?}, {stood:?}");
        rt.set_viewport((1000.0, 600.0), 2.0);
        rt.frame(FRAME);
        rt.frame(FRAME);
        let to = leaving(&rt).expect("still on its way");
        assert_eq!([to[2], to[1] - from[1]], [1000.0, 40.0], "{look}");
        closed(&mut rt);
    }
}

/// Its files stay scrolled where they were.
#[test]
fn what_closes_stays_scrolled() {
    for (look, ..) in LOOKS {
        let mut rt = long(look);
        opened(&mut rt, ROW);
        wait(&mut rt, 0.8);
        rt.update(|_, tx| tx.scroll_to_instant("files/viewport", 0.0, 300.0));
        settle(&mut rt);
        let files = |rt: &Runtime<Phantom>| {
            let of = |e: rune::ElementInfo| {
                let row = e.path.split_once("files/viewport/rows/")?.1.parse::<usize>().ok()?;
                (!e.exiting).then_some((row, e.rect[1].round() as i32))
            };
            rt.elements().into_iter().filter_map(of).collect::<std::collections::BTreeMap<_, _>>()
        };
        let before = files(&rt);
        closing(&mut rt);
        rt.frame(FRAME);
        let now = files(&rt);
        let same: Vec<_> = now.iter().filter_map(|(row, y)| before.get(row).map(|at| (at - y).abs())).collect();
        assert!(!same.is_empty() && same.iter().all(|off| *off <= 1), "{look}: {now:?}, not {before:?}");
        // Nor was it at its top.
        assert!(before.get(&0).is_none_or(|y| *y < place(&rt, "files/viewport")[1] as i32), "{look}: {before:?}");
    }
}

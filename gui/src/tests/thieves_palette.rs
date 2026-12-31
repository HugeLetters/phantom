//! The command palette in Phantom Thieves (#1012): its field in the turned search bar takes a press on the letter it
//! lands on, its keys and its leaving are as in any style, its sheet stays in the window and comes from behind the
//! bar, and at rest nothing of it is drawn again. What it lists and does is `tests/palette.rs`'s.

use rune::{Family, Key, KeyEvent, Mods, Runtime, TextEdit, TextStyle};

use super::asleep::Asleep;
use super::progress::in_style;
use super::*;
use crate::model::Phantom;
use crate::style::thieves::{THIEVES, fonts};

/// The main window at `size`, a torrent chosen.
fn window(size: (f32, f32)) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]).paused());
    in_style(&mut rt, &THIEVES);
    rt.set_viewport(size, 2.0);
    rt.update(|s, _| s.table.select("0"));
    wait(&mut rt, 1.0);
    rt
}

fn open(rt: &mut Runtime<Phantom>) {
    rt.key(shortcuts::keys(crate::commands::InApp::Palette)[0].event());
    rt.frame(FRAME);
}

fn press_key(rt: &mut Runtime<Phantom>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(FRAME);
}

fn press(rt: &mut Runtime<Phantom>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

/// Each element keyed so: its rect, and whether it's only a picture of what's leaving.
fn all(rt: &Runtime<Phantom>, key: &str) -> Vec<([f32; 4], bool)> {
    rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).map(|e| (e.rect, e.inert || e.exiting)).collect()
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    let shown: Vec<_> = all(rt, key).into_iter().filter(|(_, gone)| !gone).collect();
    let [(rect, _)] = shown[..] else { panic!("one {key}: {:?}", all(rt, key)) };
    rect
}

fn focused(rt: &Runtime<Phantom>) -> String {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path).unwrap_or_default()
}

/// A press on each letter of what's typed puts the caret before it, at both ends of the bar and in windows of each
/// size, though the bar is turned: a letter 400 points from the bar's middle is 5 off the level line.
#[test]
fn a_press_lands_on_the_letter_under_it() {
    const TYPED: &str = "Reveal in Finder, then rename it to something longer";
    let font = TextStyle::new(15.5, 700.0).family(Family::Named(fonts::ROUNDED));
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        let mut rt = window(size);
        open(&mut rt);
        rt.update(|s, _| {
            s.palette.query = TextEdit::new(TYPED);
            s.palette.query.focused = true;
        });
        wait(&mut rt, 1.0);
        // As the bar is turned.
        let (sin, cos) = (-0.012f32).sin_cos();
        // The bar's middle, and where its text starts, level, from there.
        let middle = (size.0 / 2.0, 62.0);
        let start = 42.0 - 237.0;
        for i in 1..TYPED.len() {
            let x = start + rune::text::measure(&TYPED[..i], &[], font, None).0;
            // Over and under the letters' middle, a point into the letter.
            for y in [-7.0, 0.0, 7.0] {
                let at = (middle.0 + (x + 1.0) * cos - y * sin, middle.1 + (x + 1.0) * sin + y * cos);
                wait(&mut rt, 0.6);
                press(&mut rt, at);
                let edit = &rt.state.palette.query;
                assert_eq!((edit.anchor, edit.focus), (i, i), "{size:?}: a press at {at:?}, before {:?}", &TYPED[i..=i]);
            }
        }
    }
}

/// Escape and a press outside close it; the window has its focus, its keys and its presses back at once, while the
/// palette is still to be seen, and Reduce Motion leaves nothing to be seen.
#[test]
fn a_closed_palette_gives_the_window_back_at_once() {
    for by_key in [true, false] {
        for still in [false, true] {
            let mut rt = window((960.0, 600.0));
            rt.set_system_reduced_motion(still);
            tap(&mut rt, "magnet-field");
            settle(&mut rt);
            let before = focused(&rt);
            assert!(before.contains("magnet-field"), "{before}");
            open(&mut rt);
            wait(&mut rt, 0.5);
            assert!(focused(&rt).contains("palette-panel"), "{}", focused(&rt));
            press_key(&mut rt, Key::Text("c".into()));
            press_key(&mut rt, Key::Down);
            assert_eq!(rt.state.palette.query.text, "c", "its field has the keys");
            if by_key {
                press_key(&mut rt, Key::Escape)
            } else {
                press(&mut rt, (930.0, 500.0))
            }
            rt.frame(FRAME);
            assert!(!rt.state.palette.is_open());
            assert_eq!(focused(&rt), before, "by a key: {by_key}");
            let pictures = all(&rt, "palette-panel");
            assert_eq!((pictures.len(), pictures.iter().all(|(_, gone)| *gone)), (usize::from(!still), true), "{pictures:?}");
            assert!(all(&rt, "palette-scrim").iter().all(|(_, gone)| *gone), "no scrim is left to take a press");
            press_key(&mut rt, Key::Text("m".into()));
            assert!(rt.state.magnet.text.contains('m'), "the link field has the keys");
            wait(&mut rt, 0.3);
            assert!(all(&rt, "palette-panel").is_empty());
        }
    }
}

/// Opened again as it leaves, it's live at once.
#[test]
fn a_palette_opened_again_as_it_leaves_takes_the_keys() {
    let mut rt = window((960.0, 600.0));
    open(&mut rt);
    wait(&mut rt, 0.5);
    press_key(&mut rt, Key::Escape);
    rt.frame(FRAME);
    open(&mut rt);
    rt.frame(FRAME);
    press_key(&mut rt, Key::Text("c".into()));
    assert_eq!((rt.state.palette.query.text.as_str(), rt.state.palette.is_open()), ("c", true));
    wait(&mut rt, 0.5);
    let [(_, false)] = all(&rt, "palette-panel")[..] else { panic!("{:?}", all(&rt, "palette-panel")) };
}

/// The bar comes first, from the left, and the sheet drops from behind it; with Reduce Motion both are there in
/// their first frame.
#[test]
fn the_sheet_drops_from_behind_the_bar() {
    for still in [false, true] {
        let mut rt = window((960.0, 600.0));
        rt.set_system_reduced_motion(still);
        open(&mut rt);
        let places = |rt: &Runtime<Phantom>| (rect(rt, "palette-field"), rect(rt, "rows"));
        let mut seen = vec![places(&rt)];
        for _ in 0..30 {
            rt.frame(FRAME);
            seen.push(places(&rt));
        }
        let (bar, rows) = seen[30];
        let (bar_from, rows_from) = seen[1];
        if still {
            assert!(seen.iter().all(|at| *at == seen[30]), "{seen:?}");
        } else {
            assert!(bar_from[0] < bar[0] - 5.0 && (bar_from[1] - bar[1]).abs() < 1.0, "{bar_from:?} to {bar:?}");
            assert!(rows_from[1] < rows[1] - 40.0 && rows_from[0] == rows[0], "{rows_from:?} to {rows:?}");
        }
    }
}

/// Rune moves it as it's painted: once it's laid out, no view is built for a frame of its coming.
#[test]
fn it_comes_without_a_view_for_each_frame() {
    let mut rt = window((960.0, 600.0));
    open(&mut rt);
    rt.frame(FRAME);
    let (built, from) = (rt.state.screen.locals.views(), rect(&rt, "rows"));
    (0..30).for_each(|_| _ = rt.frame(FRAME));
    assert!(from[1] < rect(&rt, "rows")[1] - 40.0, "it was on its way");
    assert_eq!(rt.state.screen.locals.views(), built);
}

/// Nothing fades it but its own motion: all there in a tenth of a second, and as it's closed it goes from all there
/// to nothing, never back up.
#[test]
fn only_its_own_motion_fades_it() {
    let mut rt = window((960.0, 600.0));
    open(&mut rt);
    // The faintest of the bar's texts, and of the rows'.
    let seen = |rt: &Runtime<Phantom>| {
        let texts: Vec<_> = rt.elements().into_iter().filter(|e| e.text.is_some() && e.path.contains("palette-panel")).collect();
        let least = |bar: bool| {
            let part = texts.iter().filter(|e| e.path.contains("/search/") == bar);
            part.map(|e| e.opacity).reduce(f32::min).unwrap_or(0.0)
        };
        (least(true), least(false))
    };
    for _ in 0..6 {
        rt.frame(FRAME);
    }
    let (bar, rows) = seen(&rt);
    assert!(bar > 0.99 && rows > 0.95, "after a tenth of a second: {bar}, {rows}");
    wait(&mut rt, 0.5);
    assert_eq!(seen(&rt), (1.0, 1.0));
    press_key(&mut rt, Key::Escape);
    let mut last = seen(&rt);
    assert!(last.0 > 0.9 && last.1 > 0.6, "still there as it's closed: {last:?}");
    for _ in 0..12 {
        rt.frame(FRAME);
        let now = seen(&rt);
        assert!(now.0 <= last.0 && now.1 <= last.1, "{last:?}, then {now:?}");
        last = now;
    }
    assert_eq!(last, (0.0, 0.0));
}

/// Closed with its list scrolled, it leaves with the rows it showed, not back at the first.
#[test]
fn it_leaves_with_its_list_where_it_was() {
    let mut rt = window((960.0, 600.0));
    open(&mut rt);
    wait(&mut rt, 0.5);
    let row = |rt: &Runtime<Phantom>| {
        let (list, scroll) = (all(rt, "palette-row-0"), all(rt, "scroll"));
        Some(list.first()?.0[1] - scroll.first()?.0[1])
    };
    let top = row(&rt).expect("listed");
    let [x, y, w, h] = rect(&rt, "scroll");
    rt.wheel(x + w / 2.0, y + h / 2.0, -120.0);
    wait(&mut rt, 1.0);
    let was = row(&rt).expect("listed");
    assert!(was < top - 100.0, "scrolled: {top} to {was}");
    // Its view built once more and not drawn, as when what closes it comes with other news.
    rt.update(|_, _| ());
    press_key(&mut rt, Key::Escape);
    for frame in 0..4 {
        let now = row(&rt).unwrap_or_else(|| panic!("gone in frame {frame}"));
        assert!((now - was).abs() < 0.5, "frame {frame} of its leaving: {was} to {now}");
        rt.frame(FRAME);
    }
}

/// Whatever it lists, in a window of any size: its sheet, rim and shadow stay in the window, no row is cut in half
/// where the window is low, and "No command matches" is there to read.
#[test]
fn it_stays_in_the_window_whatever_it_lists() {
    for size in [(960.0, 600.0), (640.0, 600.0), (640.0, 320.0)] {
        for typed in ["", "c", "sort", "qwerty"] {
            let mut rt = window(size);
            open(&mut rt);
            for c in typed.chars() {
                press_key(&mut rt, Key::Text(c.to_string()));
            }
            wait(&mut rt, 0.5);
            let at = format!("{size:?}, {typed:?}");
            let [x, y, w, h] = rect(&rt, "palette-panel");
            assert!(x - 17.0 >= 0.0 && x + w + 24.0 <= size.0 && y + h + 14.0 <= size.1, "{at}: {:?}", [x, y, w, h]);
            let [_, top, _, tall] = rect(&rt, "scroll");
            assert!(top + tall <= y + h - 9.5, "{at}: the rows end over the sheet's foot");
            let nothing = all(&rt, "empty");
            assert_eq!(nothing.len(), usize::from(typed == "qwerty"), "{at}");
            if let [([_, line, _, high], _)] = nothing[..] {
                assert!(line >= top && line + high <= top + tall + 0.1, "{at}: whole, in {top} to {}", top + tall);
            }
        }
    }
}

/// At rest under Reduce Motion the window sleeps with the palette open, but for the caret's blink.
#[test]
fn at_rest_nothing_is_drawn_again() {
    let mut rt = window((960.0, 600.0));
    rt.set_system_reduced_motion(true);
    rt.set_system_caret_blink(None);
    open(&mut rt);
    let mut window = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    assert_eq!(window.pass(5.0), 0);
}

/// Each key of a command's shortcut is on a chip of its own: the primary's, black on the lit row.
#[test]
fn a_shortcuts_keys_are_chips() {
    let mut rt = window((960.0, 600.0));
    rt.set_viewport((960.0, 600.0), 1.0);
    open(&mut rt);
    wait(&mut rt, 0.5);
    let mut seen = [0; 2];
    for _ in 0..12 {
        let elements = rt.elements();
        let on = |path: &str| elements.iter().any(|e| e.trace_name == Some("on Chosen") && path.starts_with(&e.path));
        let [_, top, _, tall] = rect(&rt, "scroll");
        // Clear of the heading stuck at the list's top.
        let hints = elements.iter().filter(|e| e.key.as_deref() == Some("hint") && !e.exiting);
        let hints: Vec<_> = hints.filter(|e| e.rect[1] > top + 32.0 && e.rect[1] + e.rect[3] < top + tall).collect();
        let picture = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        for hint in hints {
            let lit = on(&hint.path);
            let inside = elements.iter().filter(|t| t.path.starts_with(&format!("{}/", hint.path)));
            let keys: Vec<_> = inside.filter(|t| t.text.is_some()).collect();
            assert_eq!(keys.len(), kit::keys_of(hint.label.as_deref().expect("its shortcut")).len(), "{:?}", hint.label);
            for key in keys {
                let (x, y) = (key.rect[0] - 1.0, key.rect[1] + key.rect[3] / 2.0);
                let i = (y as usize * picture.size().0 as usize + x as usize) * 4;
                let [r, g, b] = [0, 1, 2].map(|n| picture.rgba()[i + n]);
                let right = if lit { r.max(g).max(b) < 30 } else { r > 180 && g < 50 && b < 60 };
                assert!(right, "{:?}, lit {lit}: {:?}", hint.label, [r, g, b]);
                seen[usize::from(lit)] += 1;
            }
        }
        press_key(&mut rt, Key::Down);
        wait(&mut rt, 0.5);
    }
    assert!(seen[0] > 0 && seen[1] > 0, "some lit, some not: {seen:?}");
}

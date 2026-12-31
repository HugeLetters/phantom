//! What ⌘P's Themes step previews and when, and that lists stay where they were as the look changes (#1816).

use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::files::selected;
use super::folders::{SMALL, open, pack};
use super::*;
use crate::model::palette::{PREVIEW_AFTER, highlighted, row_key};
use crate::model::settings::Tab;
use crate::style::phantom::PHANTOM;
use crate::style::reload::DARK_HOUR;
use crate::style::saved::{Name, Saved, SavedTheme};
use crate::style::theme::{Appearance, Theme};
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, ThemeHalf};

fn theme(light: &'static dyn AppStyle, dark: &'static dyn AppStyle) -> Theme {
    let mut theme = Theme::fresh();
    *theme.get_mut(Appearance::Light) = ThemeHalf::defaults(light);
    *theme.get_mut(Appearance::Dark) = ThemeHalf::defaults(dark);
    theme
}

fn key(d: &mut Desk, key: Key) {
    d.key(KeyEvent { key, mods: Mods::default() });
}

/// ⌘P ▸ Themes in `which` window, in the Dark Appearance, with `current` the theme. Nine are saved, more rows than fit, by
/// turns Phantom and Dark Hour, whose rows are taller: three rows each, both halves, Light and Dark.
fn themes_step(which: Which, current: Theme) -> Desk {
    let mut d = desk(MemoryService::new());
    d.main.set_viewport((960.0, 600.0), 2.0);
    d.settings.set_viewport((600.0, 600.0), 2.0);
    let of = |i: usize| if i.is_multiple_of(2) { theme(&PHANTOM, &PHANTOM) } else { theme(&DARK_HOUR, &DARK_HOUR) };
    let saved = (0..9).map(|i| SavedTheme { name: Name::parse(&format!("Theme {i}")).expect("a name"), theme: of(i) });
    d.settings.state.saved = Saved::new(saved.collect(), |_: &[SavedTheme]| {});
    for a in Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(a, current.get(a).clone());
    }
    d.settle();
    if which == Which::Settings {
        d.key(KeyEvent { key: Key::Command(','), mods: Mods { cmd: true, ..Default::default() } });
        d.wait(0.5);
    }
    d.key(shortcuts::keys(InApp::Palette)[0].event());
    d.settle();
    "themes".chars().for_each(|c| key(&mut d, Key::Text(c.to_string())));
    d.settle();
    key(&mut d, Key::Enter);
    d.settle();
    d
}

/// What's drawn, but for what's leaving.
fn drawn<S: 'static>(rt: &Runtime<S>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && !e.inert).collect()
}

/// Where the palette's list is, and its `row`-th row.
fn places(d: &Desk, which: Which, row: usize) -> [[f32; 4]; 2] {
    let all = match which {
        Which::Main => drawn(&d.main),
        Which::Settings => drawn(&d.settings),
    };
    let rect = |end: String| all.iter().find(|e| e.path.ends_with(&end)).unwrap_or_else(|| panic!("no {end}")).rect;
    [rect("palette-panel/scroll".into()), rect(format!("/{}", row_key(row)))]
}

/// The palette's `row`-th row, whole in its list.
fn in_view(d: &Desk, which: Which, row: usize) -> bool {
    let [[_, top, _, height], [_, y, _, h]] = places(d, which, row);
    y >= top - 0.1 && y + h <= top + height + 0.1
}

/// The style the windows are drawn in, and whether it's a preview.
fn shown(d: &Desk) -> (&'static str, bool) {
    let looks = d.main.state.looks.borrow();
    let half = |t: &Theme| t.dark.style.id();
    (looks.previewed().map_or_else(|| half(looks.theme()), half), looks.previewed().is_some())
}

const PHANTOMS: (&str, bool) = ("phantom", false);
const DARK_HOURS: (&str, bool) = ("dark-hour", true);

/// Each theme down the list in turn, its look another than the last one's or not.
#[test]
fn the_picked_row_stays_in_view_as_its_theme_is_previewed() {
    for which in [Which::Main, Which::Settings] {
        let mut d = themes_step(which, theme(&PHANTOM, &PHANTOM));
        let mut looks = Vec::new();
        for row in 1..27 {
            key(&mut d, Key::Down);
            d.wait(1.0);
            for frame in 0..90 {
                d.frame(FRAME);
                assert!(in_view(&d, which, row), "{which:?}, row {row}, frame {frame}, in {:?}", shown(&d));
            }
            looks.push(shown(&d).0);
        }
        looks.dedup();
        assert_eq!(looks.len(), 17, "{which:?}: Dark Hour's rows but its Light half's change it: {looks:?}");
    }
}

#[test]
fn the_picked_row_stays_in_view_as_the_appearance_changes() {
    for which in [Which::Main, Which::Settings] {
        let mut d = themes_step(which, theme(&PHANTOM, &DARK_HOUR));
        // The highlight goes up from the first row to the last, "Show in Settings", then to the middle.
        for row in [27, 26, 25, 18, 17, 12] {
            while (match which {
                Which::Main => highlighted(&d.main.state),
                Which::Settings => highlighted(&d.settings.state),
            }) != row
            {
                key(&mut d, Key::Up);
                d.frame(FRAME);
            }
            d.settle();
            for dark in [false, true] {
                d.main.set_system_dark(dark);
                d.settings.set_system_dark(dark);
                for frame in 0..30 {
                    d.frame(FRAME);
                    assert!(in_view(&d, which, row), "{which:?}, row {row}, dark {dark}, frame {frame}");
                }
            }
        }
    }
}

/// The pointer rests on a row, in lists scrolled or not and going to taller rows or lower ones: its theme is previewed, and
/// that's the one shown for as long as the pointer rests, whichever row the new look puts under it. That one is previewed
/// once the pointer moves over it. The list stays about where it was scrolled, the picked row far out of sight or not.
#[test]
fn a_pointer_at_rest_previews_one_theme() {
    let (phantom, dark_hour) = (theme(&PHANTOM, &PHANTOM), theme(&DARK_HOUR, &DARK_HOUR));
    let phantoms = [(3, 0.0), (5, 30.0), (17, 400.0)].map(|(row, down)| (&phantom, row, down));
    let dark_hours = [(6, 0.0), (8, 100.0), (14, 400.0)].map(|(row, down)| (&dark_hour, row, down));
    let mut others = 0;
    for (current, row, down) in phantoms.into_iter().chain(dark_hours) {
        for part in [0.1, 0.5, 0.9] {
            let mut d = themes_step(Which::Main, current.clone());
            let [[x, top, ..], _] = places(&d, Which::Main, 0);
            d.main.wheel(x + 60.0, top + 60.0, -down);
            d.wait(0.6);
            let [_, [_, y, _, h]] = places(&d, Which::Main, row);
            let y = y + part * h;
            // In one move, from outside the panel.
            d.main.pointer_move(x + 60.0, y);
            d.wait(PREVIEW_AFTER - 0.1);
            let case = format!("row {row}, {down} down, {part} of it");
            assert!(!shown(&d).1, "{case}: waiting");
            d.wait(0.2);
            let was = shown(&d);
            assert!(was.1 && was.0 != current.dark.style.id(), "{case}: previewed");
            for _ in 0..300 {
                d.frame(FRAME);
                assert_eq!(shown(&d), was, "{case}");
            }
            let under = (0..28).find(|row| {
                drawn(&d.main).iter().any(|e| e.key.as_deref() == Some(&row_key(*row)) && e.rect[1] <= y && y < e.rect[1] + e.rect[3])
            });
            let under = under.unwrap_or_else(|| panic!("{case}: a row is under the pointer"));
            assert!(under.abs_diff(row) <= 1, "{case}: the list stayed about there, not {under}");
            others += usize::from(under != row);
            // Each theme has a row for both halves, its Light one and its Dark one.
            let looks_so = |row: usize| if (row / 3).is_multiple_of(2) || row % 3 == 1 { "phantom" } else { "dark-hour" };
            if current == &phantom {
                d.main.pointer_move(x + 61.0, y);
                d.wait(PREVIEW_AFTER + 0.1);
                assert_eq!(shown(&d).0, looks_so(under), "{case}: the row there now, {under}");
            }
        }
    }
    assert!(others > 0, "in some, another row came under the pointer");
}

/// The palette opens under a pointer at rest: that's no row picked, so the keys' row is previewed. Once the pointer has
/// moved over the list, the row under it is, also after the list was scrolled or typed over; off the list, nothing is, until
/// a key is pressed. Return picks the highlighted row all along.
#[test]
fn the_pointer_counts_once_it_moves() {
    let dark = |d: &Desk| shown(d) == DARK_HOURS;
    let mut d = themes_step(Which::Main, theme(&PHANTOM, &PHANTOM));
    let [_, [x, y, _, h]] = places(&d, Which::Main, 3);
    let mut d = {
        d.main.pointer_move(5.0, 590.0);
        key(&mut d, Key::Escape);
        key(&mut d, Key::Escape);
        d.settle();
        // On a Dark Hour row, once the step is open.
        d.main.pointer_move(x + 60.0, y + h / 2.0);
        d.key(shortcuts::keys(InApp::Palette)[0].event());
        d.settle();
        "themes".chars().for_each(|c| key(&mut d, Key::Text(c.to_string())));
        key(&mut d, Key::Enter);
        d
    };
    d.wait(2.0 * PREVIEW_AFTER);
    assert!(!shown(&d).1, "open under the pointer");
    key(&mut d, Key::Down);
    d.wait(PREVIEW_AFTER + 0.1);
    assert_eq!(shown(&d).0, "phantom", "Theme 0's Light half, the picked one");
    d.main.pointer_move(x + 61.0, y + h / 2.0);
    d.wait(PREVIEW_AFTER + 0.1);
    assert!(dark(&d), "the pointer moved, on the same row");
    key(&mut d, Key::Down);
    d.wait(PREVIEW_AFTER + 0.1);
    assert!(dark(&d), "a key goes on, the pointer still there");
    // Off the panel: what's shown stays, and the next key's row is previewed.
    d.main.pointer_move(5.0, 590.0);
    d.wait(2.0 * PREVIEW_AFTER);
    assert!(dark(&d), "off the list");
    key(&mut d, Key::Up);
    d.wait(PREVIEW_AFTER + 0.1);
    assert_eq!(shown(&d).0, "phantom", "the key's");
    // Across the list and off again in less than it takes.
    d.main.pointer_move(x + 60.0, y + h / 2.0);
    d.wait(1.0);
    d.main.pointer_leave();
    d.wait(2.0 * PREVIEW_AFTER);
    assert_eq!(shown(&d).0, "phantom", "it left");
}

/// A pointer resting far down a list that typing makes shorter: the list scrolls back under it, and no theme is previewed
/// that's neither under it nor picked. Return applies the first match, as it says there.
#[test]
fn typing_under_a_resting_pointer_previews_the_row_there_now() {
    let mut d = themes_step(Which::Main, theme(&PHANTOM, &PHANTOM));
    let [[x, top, _, height], _] = places(&d, Which::Main, 0);
    d.main.wheel(x + 60.0, top + 60.0, -10_000.0);
    d.wait(0.6);
    let y = top + height - 40.0;
    d.main.pointer_move(x + 60.0, y);
    d.wait(0.1);
    // The Light halves are nine, of 28 rows.
    key(&mut d, Key::Text("☀".into()));
    d.wait(PREVIEW_AFTER + 0.2);
    let list = crate::model::palette::listed(&d.main.state);
    let half = |i: usize| list[i].label.clone();
    assert_eq!((list.len(), half(7), highlighted(&d.main.state)), (9, "Theme 7 ☀".into(), 0));
    let [_, [_, at, _, h]] = places(&d, Which::Main, 7);
    assert!((at..at + h).contains(&y), "Theme 7's is under the pointer now");
    let light = |d: &Desk| {
        let looks = d.main.state.looks.borrow();
        (looks.previewed().unwrap_or(looks.theme()).light.style.id(), looks.previewed().is_some())
    };
    assert_eq!(light(&d), DARK_HOURS, "Theme 7's Light half");
    key(&mut d, Key::Enter);
    d.settle();
    assert_eq!(light(&d), PHANTOMS, "Theme 0's, highlighted");
}

/// Opening the step previews nothing, however long its first row is highlighted: nobody picked it. Then a row has to be
/// the picked one for a second and a half, and what's shown stays until then.
#[test]
fn a_theme_is_previewed_once_its_row_was_picked_a_second_and_a_half() {
    for which in [Which::Main, Which::Settings] {
        let mut d = themes_step(which, theme(&PHANTOM, &PHANTOM));
        d.wait(2.0 * PREVIEW_AFTER);
        assert_eq!(shown(&d), PHANTOMS, "{which:?}: opened");
        for _ in 0..6 {
            key(&mut d, Key::Down);
            d.wait(PREVIEW_AFTER - 0.1);
            assert_eq!(shown(&d), PHANTOMS, "{which:?}: going on");
        }
        // Back to Theme 1's Dark half.
        key(&mut d, Key::Up);
        d.settle();
        let views = |d: &Desk| (d.main.state.screen.locals.views(), d.settings.state.locals.views());
        let before = views(&d);
        d.wait(PREVIEW_AFTER - 0.2);
        assert_eq!(views(&d), before, "{which:?}: no view is built as it waits");
        assert_eq!(shown(&d), PHANTOMS, "{which:?}: waiting");
        d.wait(0.3);
        assert_eq!(shown(&d), DARK_HOURS, "{which:?}: previewed");
        key(&mut d, Key::Down);
        d.wait(PREVIEW_AFTER - 0.1);
        assert_eq!(shown(&d), DARK_HOURS, "{which:?}: it stays while the next one waits");
        d.wait(0.2);
        assert_eq!(shown(&d).0, "phantom", "{which:?}: the next one");
    }
}

/// Escape, a click outside and Return, while a preview is shown and while one waits.
#[test]
fn leaving_the_themes_puts_the_look_back_at_once_and_return_applies_at_once() {
    for (waited, was) in [(0.5, PHANTOMS), (PREVIEW_AFTER + 0.1, DARK_HOURS)] {
        for leave in ["back", "outside", "return"] {
            let mut d = themes_step(Which::Main, theme(&PHANTOM, &PHANTOM));
            (0..3).for_each(|_| key(&mut d, Key::Down));
            d.wait(waited);
            assert_eq!(shown(&d), was);
            match leave {
                "back" => key(&mut d, Key::Escape),
                "outside" => {
                    d.main.pointer_down(5.0, 590.0);
                    d.main.pointer_up(5.0, 590.0);
                }
                _ => key(&mut d, Key::Enter),
            }
            d.frame(FRAME);
            d.frame(FRAME);
            let then = if leave == "return" { ("dark-hour", false) } else { PHANTOMS };
            assert_eq!(shown(&d), then, "{leave} after {waited} s");
            d.wait(2.0 * PREVIEW_AFTER);
            assert_eq!(shown(&d), then, "{leave} after {waited} s: and nothing comes later");
        }
    }
}

/// The torrents, a torrent's files, Settings' page and the theme's editor, each scrolled some way down.
#[test]
fn every_list_stays_scrolled_as_the_look_changes() {
    let file = |index| File {
        original: None,
        index,
        path: format!("{index}.flac").into(),
        size_bytes: MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let torrents = (0..60).map(|i| torrent(i, &format!("Torrent {i}"))).collect();
    let mut d = desk(MemoryService::new().with_torrents(torrents).with_files(3, (0..60).map(file).collect()));
    d.main.set_viewport((960.0, 700.0), 2.0);
    d.settings.set_viewport((600.0, 420.0), 2.0);
    d.settle();
    let saved = (0..9).map(|i| SavedTheme { name: Name::parse(&format!("Theme {i}")).expect("a name"), theme: Theme::fresh() });
    d.settings.state.saved = Saved::new(saved.collect(), |_: &[SavedTheme]| {});
    // Its files show.
    tap(&mut d.main, "rows/3");
    d.key(KeyEvent { key: Key::Command(','), mods: Mods { cmd: true, ..Default::default() } });
    d.wait(0.5);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Appearance);
    d.settle();
    for editor in [false, true] {
        if editor {
            d.settings.update(|s, _| crate::model::settings::themes::edit_active(s));
            d.settle();
        }
        let page = if editor { "edit-sheet/body-and-rule/body" } else { "sheet-body" };
        // Little enough for the row selected to stay in sight.
        for list in ["table/viewport", "files/viewport"] {
            let (x, y) = d.main.find(list).expect(list);
            d.main.wheel(x, y, -60.0);
        }
        let (x, y) = d.settings.find(page).expect(page);
        d.settings.wheel(x, y, -60.0);
        // With a row lit under the pointer, Rune's check of the paint it kept fails in a debug build: as many elements go at
        // once, its list of live canvases is left out of order (`TreeState::apply_slot_remap_table`). Without the check, a few
        // frames are off by one level of 255.
        d.main.pointer_leave();
        d.wait(1.0);
        let styles: [&'static dyn AppStyle; 5] = [&DARK_HOUR, &PHANTOM, &THIEVES, &DARK_HOUR, &PHANTOM];
        for style in styles {
            // The editor's box has more round it in some looks.
            let ends = |path: &str, key: &str| path.ends_with(&format!("/{key}"));
            let scrolled = |d: &Desk| {
                let page = drawn(&d.settings).into_iter().find(|e| if editor { ends(&e.path, "body") } else { ends(&e.path, page) });
                let main = ["table/viewport", "files/viewport"].map(|list| d.main.scroll_offset_f64(list).expect(list).1);
                (main, d.settings.scroll_offset_f64(&page.expect("the page").path).expect("it scrolls").1)
            };
            let before = scrolled(&d);
            assert!(before.0.iter().all(|at| *at > 1.0) && before.1 > 1.0, "{before:?}");
            d.main.update(|s, _| s.looks.borrow_mut().preview(Some(&theme(style, style))));
            d.settings.update(|_, _| {});
            d.frame(FRAME);
            // The table keeps its selected row where it was, so with rows of another height it scrolls by a little.
            let (now, near) = (scrolled(&d), |a: f64, b: f64| (a - b).abs() < 20.0);
            let kept = near(now.0[0], before.0[0]) && near(now.0[1], before.0[1]) && near(now.1, before.1);
            assert!(kept, "to {}, the editor open: {editor}: {before:?}, then {now:?}", style.id());
            d.wait(0.5);
        }
    }
}

/// A torrent's Info, and a dialog's list.
#[test]
fn info_and_a_dialogs_list_stay_scrolled_as_the_look_changes() {
    let mut info = selected(pack(0), 0, 0);
    info.state.prefs.set_tab(crate::model::layout::PaneTab::Info);
    info.set_viewport((960.0, 400.0), 2.0);
    settle(&mut info);
    for (mut rt, list) in [(info, "info"), (open(pack(14), SMALL), "folders-body")] {
        let (x, y) = rt.find(list).expect(list);
        rt.wheel(x, y, -30.0);
        settle(&mut rt);
        for style in [&DARK_HOUR as &'static dyn AppStyle, &THIEVES, &PHANTOM] {
            let before = rt.scroll_offset_f64(list).expect(list).1;
            assert!(before > 1.0, "{list}: {before}");
            rt.update(|s, _| s.looks.borrow_mut().preview(Some(&theme(style, style))));
            rt.frame(FRAME);
            let now = rt.scroll_offset_f64(list).expect(list).1;
            assert!((now - before).abs() < 20.0 && now > 1.0, "{list}, to {}: {before}, then {now}", style.id());
            settle(&mut rt);
        }
    }
}

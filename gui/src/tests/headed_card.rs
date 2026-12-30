//! Phantom Thieves draws the rows under a card's head row, the saved themes', as one black field
//! (design/persona5/SPEC.md, Ground and window): nothing shows through where two rows meet, and the field is right
//! from the first frame after a theme comes or goes.

use kit::style::Style as _;
use rune::{ElementInfo, Pixels, Runtime};

use super::grounds::settings_window;
use super::{FRAME, settle, wait};
use crate::model::settings::{SettingsWindow, themes};
use crate::model::zoom::Step;
use crate::platform::app_icon::Icons;
use crate::scenes::SETTINGS;
use crate::style::AppStyle;
use crate::style::phantom::PHANTOM;
use crate::style::saved::{Name, SavedTheme};
use crate::style::theme::Appearance;
use crate::style::thieves::{THIEVES, palette::Palette};

/// A window's size, its scale, and its zoom in steps from 100%.
type Seen = ((f32, f32), f32, i32);

/// How far off a color may be where two pieces of one shape meet, of 255: nobody sees it.
const ROUNDING: u8 = 4;

/// Appearance with `count` saved themes, the focus's mark put away.
fn window(count: usize, seen: Seen) -> Runtime<SettingsWindow> {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == "thieves-settings-themes").expect("the scene");
    let mut rt = settings_window(*set, &THIEVES);
    let theme = rt.state.saved.list()[0].theme.clone();
    let named = |i| SavedTheme { name: Name::parse(&format!("Theme {i}")).expect("a name"), theme: theme.clone() };
    rt.state.saved.set((0..count).map(named).collect());
    show(&mut rt, seen);
    rt
}

/// An image added as an App icon, called `name`, in `dir`: an icon without settings. Its id.
fn added(rt: &mut Runtime<SettingsWindow>, dir: &std::path::Path, name: &str) -> String {
    let path = dir.join(name).with_extension("png");
    std::fs::copy(crate::platform::app_icon::manifest_dir().join("../01g-blindfold-mask.png"), &path).expect("an image");
    rt.update(|s, _| crate::model::settings::add_image(s, &path));
    let id = format!("{}{}", crate::platform::app_icon::FILE, path.display());
    settle(rt);
    assert!(rt.state.app_icon.manifest.as_ref().is_some_and(|m| m.icon(&id).is_some()), "{name} is read");
    id
}

fn show(rt: &mut Runtime<SettingsWindow>, (size, scale, zoom): Seen) {
    for _ in 0..zoom.abs() {
        rt.state.zoom.borrow_mut().step(if zoom > 0 { Step::In } else { Step::Out });
    }
    rt.set_viewport(size, scale);
    rt.update(|_, tx| tx.blur());
    settle(rt);
    settle(rt);
}

/// The boxes of the card's rows, in points of the page.
fn rows(rt: &Runtime<SettingsWindow>) -> Vec<[f32; 4]> {
    let elements = rt.elements();
    let row = |i: usize| {
        let key = format!("themes-card-row-{i}");
        let line = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&*key))?;
        Some(elements[line.parent.expect("the row")].rect)
    };
    (0..).map_while(row).collect()
}

fn picture(rt: &mut Runtime<SettingsWindow>) -> Pixels {
    rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU")
}

/// Pixels for each point of the page.
fn density(rt: &Runtime<SettingsWindow>, shot: &Pixels) -> f32 {
    let root = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("kit-root")).expect("the page");
    shot.size().0 as f32 / root.rect[2]
}

/// The pixels of the box `x` by `y`, in points, a line at a time.
fn part(rt: &Runtime<SettingsWindow>, shot: &Pixels, x: [f32; 2], y: [f32; 2]) -> Vec<Vec<[u8; 3]>> {
    let k = density(rt, shot);
    let ([left, right], [top, foot]) = (x.map(|x| (x * k).round() as usize), y.map(|y| (y * k).round() as usize));
    let (wide, high) = (shot.size().0 as usize, shot.size().1 as usize);
    let pixel = |x: usize, y: usize| <[u8; 3]>::try_from(&shot.rgba()[(y * wide + x) * 4..][..3]).expect("three");
    (top..foot.min(high)).map(|y| (left..right.min(wide)).map(|x| pixel(x, y)).collect()).collect()
}

fn bytes(color: rune::Color) -> [u8; 3] {
    let [_, rest @ ..] = u32::from_str_radix(&color.hex()[1..7], 16).expect("a color").to_be_bytes();
    rest
}

/// From under the head's plate to the field's foot there's black and, where two rows meet, the list's line, at every
/// zoom, on a screen of either density.
#[test]
fn the_rows_under_the_head_lie_on_one_black_field() {
    let zooms = (-2..=5).map(|zoom| (1.0, zoom)).chain([(2.0, -1), (2.0, 0)]).map(|(scale, zoom)| ((640.0, 420.0), scale, zoom));
    let sizes = [(640.0, 320.0), (640.0, 600.0), (961.0, 601.0)].map(|size| (size, 1.0, 0));
    for seen in zooms.chain(sizes) {
        let mut rt = window(3, seen);
        let shot = picture(&mut rt);
        let rows = rows(&rt);
        assert_eq!(rows.len(), 4);
        let [x, y, ..] = rows[1];
        let foot = rows[3][1] + rows[3][3];
        // Clear of the sides' teeth, before the names.
        let seen_part = part(&rt, &shot, [x + 28.0, x + 35.0], [y + 5.0, foot - 1.0]);
        let (black, line) = (bytes(Palette::default().black), bytes(Palette::default().row_line));
        let mut lit = 0.0;
        for (at, pixels) in seen_part.iter().enumerate() {
            for pixel in pixels {
                let on_the_way = pixel.iter().zip(black.iter().zip(line)).all(|(p, (black, line))| (*black..=line + ROUNDING).contains(p));
                assert!(
                    on_the_way && pixel.iter().zip(&pixels[0]).all(|(p, q)| p.abs_diff(*q) <= ROUNDING),
                    "{seen:?}: {pixels:?} at pixel {at} down the field, {rows:?}"
                );
            }
            lit += f32::from(pixels[0][0] - black[0]) / f32::from(line[0] - black[0]);
        }
        // Two lines a point thick, as much of each as shows in the window.
        let shown = rows[2..].iter().filter(|row| row[1] + 1.0 < rt.elements()[0].rect[3]).count() as f32;
        let thick = lit / density(&rt, &shot);
        assert!((thick - shown).abs() < 0.35 * shown.max(1.0), "{seen:?}: {shown} lines, {thick} points in all");
    }
}

/// Both sides of the field, from the head's foot to under the last row: the teeth, the lines' ends, the foot's corners.
fn sides(rt: &mut Runtime<SettingsWindow>) -> Vec<Vec<[u8; 3]>> {
    let shot = picture(rt);
    let rows = rows(rt);
    let ([x, y, w, h], last) = (rows[0], rows[rows.len() - 1]);
    let down = [y + h - 4.0, last[1] + last[3] + 8.0];
    let mut all = part(rt, &shot, [x - 6.0, x + 35.0], down);
    all.extend(part(rt, &shot, [x + w - 9.0, x + w + 6.0], down));
    all
}

/// The next frames after `act` have the field as a window opened with what's saved then has it.
fn right_at_once(rt: &mut Runtime<SettingsWindow>, seen: Seen, what: &str, act: impl FnOnce(&mut Runtime<SettingsWindow>)) {
    act(rt);
    rt.frame(FRAME);
    let open = rt.state.sheet.as_ref().is_some_and(|sheet| sheet.save_as.is_some());
    let mut fresh = window(rt.state.saved.list().len(), seen);
    if open {
        fresh.update(|s, _| themes::save_as(s));
        settle(&mut fresh);
    }
    let due = sides(&mut fresh);
    for frame in 0..3 {
        assert!(sides(rt) == due, "{what}: frame {frame}");
        rt.frame(FRAME);
    }
    settle(rt);
    assert!(sides(rt) == due, "{what}: at rest");
}

fn press(rt: &mut Runtime<SettingsWindow>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// The first row and the last are drawn as such from the first frame, whichever theme comes or goes and as Save as…
/// opens, saves and closes, down to none.
#[test]
fn the_field_is_right_from_the_first_frame_a_theme_comes_or_goes() {
    let seen = ((640.0, 330.0), 1.0, 0);
    let mut rt = window(3, seen);
    for (what, key) in [
        ("the last deleted", "preset-2-delete"),
        ("the first deleted", "preset-0-delete"),
        ("Save as… opened", "save-as-open"),
        ("Save as… closed", "save-as-close"),
        ("the only one deleted", "preset-0-delete"),
        ("Save as… opened with none", "save-as-open"),
    ] {
        if key.ends_with("-delete") {
            // It asks first.
            press(&mut rt, key);
            wait(&mut rt, 0.6);
        }
        right_at_once(&mut rt, seen, what, |rt| press(rt, key));
    }
    let save = |rt: &mut Runtime<SettingsWindow>, name: &str| {
        let name = rune::TextEdit::new(name);
        rt.update(move |s, tx| {
            s.sheet.as_mut().and_then(|sheet| sheet.save_as.as_mut()).expect("Save as… is open").name = name;
            themes::save(s, tx);
        });
    };
    right_at_once(&mut rt, seen, "the first saved", |rt| save(rt, "Theme 0"));
    press(&mut rt, "save-as-open");
    settle(&mut rt);
    right_at_once(&mut rt, seen, "another saved", |rt| save(rt, "Theme 1"));
}

/// Every frame of a resize has the field of that size.
#[test]
fn the_field_is_right_in_every_frame_of_a_resize() {
    let mut rt = window(3, ((760.0, 420.0), 1.0, 0));
    for size in [(733.0, 415.0), (680.5, 401.0), (640.0, 330.0), (702.0, 330.0)] {
        rt.set_viewport(size, 1.0);
        rt.frame(FRAME);
        let now = sides(&mut rt);
        assert!(now == sides(&mut window(3, (size, 1.0, 0))), "{size:?}");
    }
}

/// Zoomed to 200 %, every chip and button of a theme's row, and of Save as…'s line, lies within the themes' card, in
/// every look. The view is never under Settings' narrowest, 480 points: a 640 pt window shows 133 % (#1527).
#[test]
fn a_theme_rows_chips_and_buttons_stay_within_the_card_at_200_percent() {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == "settings-presets").expect("the scene");
    let keys = [
        ["active-light", "active-dark", "active-edit", "save-as-open"].as_slice(),
        &["preset-0-both", "preset-0-light", "preset-0-dark", "preset-0-edit", "preset-0-delete"],
        &["preset-1-both", "preset-1-light", "preset-1-dark", "preset-1-edit", "preset-1-delete"],
    ]
    .concat();
    let mut out = Vec::new();
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        for dark in [false, true] {
            // Settings' smallest window, the main window's narrowest, and the narrowest that shows 200 % in full.
            for size in [(480.0, 320.0), (640.0, 600.0), (960.0, 640.0)] {
                let mut rt = settings_window(*set, style);
                rt.set_system_dark(dark);
                show(&mut rt, (size, 2.0, 5));
                for saving in [false, true] {
                    if saving {
                        rt.update(|s, _| themes::save_as(s));
                        settle(&mut rt);
                    }
                    let elements = rt.elements();
                    let at = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
                    let [left, _, wide, _] = at("themes-card").expect("the card");
                    let more = if saving { ["save-as-close"].as_slice() } else { &[] };
                    for key in keys.iter().chain(more) {
                        let [x, _, w, _] = at(key).unwrap_or_else(|| panic!("no {key}"));
                        if x < left - 0.5 || x + w > left + wide + 0.5 {
                            let right = left + wide;
                            out.push(format!("{} {dark} {size:?} {saving}: {key} {x}..{} of {left}..{right}", style.id(), x + w));
                        }
                    }
                }
            }
        }
    }
    assert!(out.is_empty(), "look, dark, window, Save as…: {out:#?}");
}

/// What the tooltip says with the pointer in the middle of the box `at`, then moved away.
fn on_hover(rt: &mut Runtime<SettingsWindow>, [x, y, w, h]: [f32; 4]) -> Option<String> {
    rt.pointer_move(1.0, 1.0);
    rt.frame(FRAME);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    [FRAME, 1.0, FRAME].into_iter().for_each(|secs| {
        rt.frame(secs);
    });
    let says = rt.help_tooltip().map(|(words, _)| words.to_string());
    rt.pointer_leave();
    says
}

/// A theme's row is one line at every width and zoom, in every look: a name that doesn't fit is cut, and is on hover
/// only while it is; so does the Replace? question under it (#1729).
#[test]
fn a_theme_rows_name_is_cut_never_wrapped_and_on_hover_only_while_it_is() {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == "settings-presets").expect("the scene");
    let long = "The forty letter long name of this theme";
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let mut rt = settings_window(*set, style);
        let theme = rt.state.saved.list()[0].theme.clone();
        let named = |name| SavedTheme { name: Name::parse(name).expect("a name"), theme: theme.clone() };
        rt.state.saved.set(["Io", long].map(named).to_vec());
        for (size, zoom) in [((480.0, 560.0), 0), ((640.0, 600.0), 5), ((1200.0, 700.0), 0)] {
            show(&mut rt, (size, 2.0, zoom));
            let at = format!("{} {size:?} zoom {zoom}", style.id());
            let elements = rt.elements();
            let keyed = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("a row");
            let rows = ["look_preset", "preset-0", "preset-1"].map(|key| keyed(key).rect[3]);
            assert!(rows.iter().all(|h| (h - rows[0]).abs() < 0.5), "{at}: one line each: {rows:?}");
            // At 1200 wide the whole of it fits.
            let cut = size.0 < 1000.0;
            for (name, says) in [("Io", None), (long, cut.then_some(long))] {
                let found = elements.iter().find(|e| !e.exiting && e.text.as_deref() == Some(name)).expect("the name");
                assert_eq!(on_hover(&mut rt, found.visible).as_deref(), says, "{at}: {name}");
            }
            // Save as…'s question for a name that's taken stays in the card, on its one line, cut the same way (#1729).
            for name in ["Io", long] {
                rt.update(move |s, tx| {
                    themes::save_as(s);
                    s.sheet.as_mut().and_then(|sheet| sheet.save_as.as_mut()).expect("Save as… is open").name = rune::TextEdit::new(name);
                    themes::save(s, tx);
                });
                settle(&mut rt);
                let elements = rt.elements();
                let keyed = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("Replace?");
                let [card_x, _, card_w, _] = keyed("themes-card").rect;
                let ask = keyed("save-as-replace-ask");
                let [x, _, w, _] = ask.rect;
                assert!(x >= card_x && x + w <= card_x + card_w, "{at}: {name}: {x}+{w} in {card_x}+{card_w}");
                assert!((keyed("save-as").rect[3] - rows[0]).abs() < 0.5, "{at}: {name}: one line");
                let question = client::display::settings::replace_theme(name);
                let says = (cut && name == long).then_some(&*question);
                assert_eq!(on_hover(&mut rt, ask.visible).as_deref(), says, "{at}: {name}");
                rt.update(|s, _| s.sheet.as_mut().expect("the sheet").save_as = None);
                settle(&mut rt);
            }
            // Back to 100 %.
            show(&mut rt, (size, 2.0, -zoom));
        }
    }
}

/// The App icon row's Edit… and Choose… stand in the current theme row's two columns, in every look and at every
/// width. An icon without settings has Choose…
/// alone, in its column. In Phantom the buttons' own edges are the theme row's too; a Phantom Thieves button's keyed
/// box is its press area, cut round a slab that differs by key, so there the columns are what's held (#1703).
#[test]
fn the_app_icons_buttons_stand_under_the_current_themes() {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == "settings-appearance").expect("the scene");
    let one = |icon: &str| Some(Icons::One { icon: icon.to_owned() });
    let dir = tempfile::tempdir().expect("a folder");
    let mut out = Vec::new();
    let (mut with_edit, mut without) = (false, false);
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        for dark in [false, true] {
            for (size, zoom) in [((480.0, 320.0), 0), ((640.0, 600.0), 0), ((640.0, 600.0), 5), ((760.0, 640.0), 0), ((1200.0, 700.0), 0)] {
                let mut rt = settings_window(*set, style);
                rt.set_system_dark(dark);
                show(&mut rt, (size, 2.0, zoom));
                let moon = added(&mut rt, dir.path(), "moon");
                for choice in [None, one("memento-mori-dark-hour"), one(&moon)] {
                    rt.update(|s, _| s.app_icon.choice = choice.clone());
                    settle(&mut rt);
                    let elements = rt.elements();
                    // The left and right of `key`'s box in the row `row`.
                    let across = |row: &str, key: &str| {
                        let row = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(row)).expect("the row");
                        let found = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key) && e.path.starts_with(&row.path));
                        found.map(|e| (e.rect[0], e.rect[0] + e.rect[2]))
                    };
                    let edit = across("app_icon", "app-icon-edit").is_some();
                    with_edit |= edit;
                    without |= !edit;
                    let buttons = style.id() == PHANTOM.id();
                    let pairs = [
                        ("edit-column", "edit-column", edit),
                        ("last", "last", true),
                        ("app-icon-edit", "active-edit", edit && buttons),
                        ("app-icon-choose", "save-as-open", buttons),
                    ];
                    for (own, theme, held) in pairs {
                        if !held {
                            continue;
                        }
                        let (own_at, theirs) = (across("app_icon", own), across("look_preset", theme));
                        let theirs = theirs.unwrap_or_else(|| panic!("no {theme}"));
                        if own_at.is_none_or(|at| (at.0 - theirs.0).abs() > 0.5 || (at.1 - theirs.1).abs() > 0.5) {
                            let at = format!("{} dark {dark} {size:?} zoom {zoom} {choice:?}", style.id());
                            out.push(format!("{at}: {own} {own_at:?} under {theme} {theirs:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(with_edit && without, "an icon with settings and one without");
    assert!(out.is_empty(), "{out:#?}");
}

/// The App icon's row in every look, at 200 % zoom and at rest: the setting's name keeps its width, and the value
/// beside it keeps off it by at least what it keeps off the picture; Choose… stays in the card. The value gives way,
/// its name cut in the middle (#1549).
#[test]
fn the_app_icon_rows_name_keeps_its_gap_from_the_value_at_200_percent() {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == "settings-appearance").expect("the scene");
    let one = |icon: &str| Some(Icons::One { icon: icon.to_owned() });
    let pair = |dark: &str, light: &str| Some(Icons::Pair { dark: dark.to_owned(), light: light.to_owned() });
    let choices = [
        None,
        one("memento-mori-dark-hour"),
        pair("phantom-thief-alt-2", "sea-of-souls-dark-hour"),
        pair("theme", "calling-card-alt-2"),
        pair("dark-hour", "full-moon"),
        one("file:/Users/me/Pictures/A moon over the sea of a very long night.png"),
    ];
    let mut out = Vec::new();
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        for dark in [false, true] {
            for (size, zoom) in [((480.0, 320.0), 0), ((640.0, 600.0), 5), ((760.0, 640.0), 5), ((960.0, 640.0), 0)] {
                let mut rt = settings_window(*set, style);
                rt.set_system_dark(dark);
                show(&mut rt, (size, 2.0, zoom));
                for choice in &choices {
                    rt.update(|s, _| s.app_icon.choice = choice.clone());
                    settle(&mut rt);
                    let appearance = Appearance::of(dark);
                    let natural = rt.state.looks().shown(appearance).ui.row_label_width("App icon");
                    let elements = rt.elements();
                    let find = |what: &str, found: &dyn Fn(&ElementInfo) -> bool| {
                        elements.iter().find(|e| !e.exiting && found(e)).unwrap_or_else(|| panic!("no {what}")).rect
                    };
                    let keyed = |key: &str| find(key, &|e| e.key.as_deref() == Some(key));
                    let [x, _, w, _] = find("the name", &|e| e.text.as_deref() == Some("App icon"));
                    let [value_x, _, value_w, _] = keyed("app_icon-note");
                    let [picture_x, ..] = keyed("app-icon-preview");
                    let [card_x, _, card_w, _] = keyed("app-icon-card");
                    let [choose_x, _, choose_w, _] = keyed("app-icon-choose");
                    let gap = picture_x - (value_x + value_w);
                    let at = format!("{} dark {dark} {size:?} zoom {zoom} {choice:?}", style.id());
                    if w < natural - 0.5 || value_x - (x + natural) < gap - 0.5 {
                        out.push(format!("{at}: name {natural} in {w}, value {} after it, gap {gap}", value_x - (x + natural)));
                    }
                    if choose_x + choose_w > card_x + card_w + 0.5 {
                        out.push(format!("{at}: Choose… ends {} of {}", choose_x + choose_w, card_x + card_w));
                    }
                }
            }
        }
    }
    assert!(out.is_empty(), "{out:#?}");
}

/// The App icon's name is on hover only while it's cut, in every look, also where the letters can't be cut as short
/// as their room and are clipped. Two long names, each shortened to go beside the other, are whole on hover always.
#[test]
fn the_app_icons_name_is_on_hover_only_while_its_cut() {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == "settings-appearance").expect("the scene");
    let dir = tempfile::tempdir().expect("a folder");
    let long = "file:/Users/me/Pictures/A moon over the sea of a very long night.png";
    let one = |icon: &str| Icons::One { icon: icon.to_owned() };
    let pair = |dark: &str, light: &str| Icons::Pair { dark: dark.to_owned(), light: light.to_owned() };
    let (wide, narrow) = (((960.0, 640.0), 2.0, 0), ((640.0, 600.0), 2.0, 5));
    let cases = [
        (one("theme"), wide, None),
        (one("memento-mori-dark-hour"), wide, None),
        (one(long), narrow, Some("A moon over the sea of a very long night")),
        (pair(long, "phantom"), wide, Some("Phantom · A moon over the sea of a very long night")),
    ];
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let mut rt = settings_window(*set, style);
        // Two icons with no settings: beside an Edit… too, Phantom Thieves has no room left for a name this narrow.
        let [sea, mori] =
            ["Sea of Souls in its darkest hour", "Memento Mori in its darkest hour"].map(|name| added(&mut rt, dir.path(), name));
        let two = (pair(&mori, &sea), narrow, Some("Sea of Souls in its darkest hour · Memento Mori in its darkest hour"));
        for (choice, seen, says) in cases.iter().chain([&two]) {
            rt.update(|s, _| s.app_icon.choice = Some(choice.clone()));
            show(&mut rt, *seen);
            let at = format!("{} {choice:?} {seen:?}", style.id());
            let elements = rt.elements();
            let note = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("app_icon-note")).expect("the name");
            let [x, y, w, h] = note.visible;
            rt.pointer_move(1.0, 1.0);
            rt.frame(FRAME);
            rt.pointer_move(x + w / 2.0, y + h / 2.0);
            [FRAME, 1.0, FRAME].into_iter().for_each(|secs| {
                rt.frame(secs);
            });
            assert_eq!(rt.help_tooltip().map(|(words, _)| words), *says, "{at}");
            rt.pointer_leave();
            // Back to 100 %.
            show(&mut rt, (seen.0, seen.1, -seen.2));
        }
    }
}

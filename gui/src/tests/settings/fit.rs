//! Settings' rows fit the window (#425, #457): a label or a segment is never cut; a row's
//! controls sit beside its label where they fit whole, else on a line of their own under it; a
//! dropdown's trigger cuts its value with "…" (its menu and tooltip show it whole).

use super::*;

/// The widths checked: the widest the Theme sheet gets, two in between, and Settings' minimum.
const WIDTHS: [f32; 4] = [960.0, 640.0, 560.0, 480.0];

/// Every text Settings shows (the Theme sheet's, while it's open) is whole: not cut or shortened,
/// as wide as it needs, inside the window and, in the Theme sheet, inside its half. `at` names
/// the case.
fn texts_whole(d: &Desk, width: f32, at: &str) {
    let elements = d.settings.elements();
    let sheet = elements.iter().any(|e| e.key.as_deref() == Some("edit-sheet") && !e.exiting);
    let half_of = |path: &str| {
        elements.iter().filter(|e| !e.exiting && path.starts_with(&e.path)).find(|e| {
            let key = e.key.as_deref().unwrap_or("");
            key.starts_with("edit-") && (key.ends_with("-left") || key.ends_with("-right"))
        })
    };
    let mut seen = 0;
    for e in elements.iter().filter(|e| !e.exiting && e.opacity > 0.0) {
        let Some(text) = e.text.as_deref().filter(|t| !t.trim().is_empty()) else { continue };
        if sheet && !e.path.contains("edit-sheet") {
            continue;
        }
        seen += 1;
        let [x, _, w, _] = e.rect;
        // Rune keeps the whole text here; `text_cut` says whether it drew it shortened. A
        // dropdown's value may be: its trigger's tooltip then reads it whole.
        if e.key.as_deref() == Some("value") && e.path.contains("-trigger") {
            if e.text_cut {
                let trigger = elements.iter().find(|t| !t.exiting && e.path.starts_with(&t.path) && t.role == "combobox");
                assert_eq!(trigger.and_then(|t| t.help.as_deref()), Some(text), "{at}: the cut {text:?} is whole in its trigger's tooltip");
            }
            continue;
        }
        assert!(!e.text_cut, "{at}: {text:?} is cut");
        if let Some([needs, _]) = e.text_size {
            assert!(needs <= w + 0.5, "{at}: {text:?} needs {needs} but is {w} wide");
        }
        assert!(x >= -0.5 && x + w <= width + 0.5, "{at}: {text:?} at {:?} spills out of the window", e.rect);
        if let Some(half) = half_of(&e.path) {
            let [hx, _, mut hw, _] = half.rect;
            // One control for both halves may reach into the right one.
            if e.path.contains("-both") {
                let right = half.key.as_deref().unwrap_or("").replace("-left", "-right");
                let right = elements.iter().find(|r| !r.exiting && r.key.as_deref() == Some(&*right)).expect("the right half").rect;
                hw = right[0] + right[2] - hx;
            }
            assert!(x >= hx - 0.5 && x + w <= hx + hw + 0.5, "{at}: {text:?} at {:?} spills out of its half {:?}", e.rect, half.rect);
        }
    }
    assert!(seen >= 6, "{at}: the texts were found");
}

/// The Theme sheet's rows, one style in both halves: each row's control cell and its half.
/// Whether a row is stacked: its control is on a line under its label, not beside it.
fn stacked_rows(d: &Desk) -> Vec<(String, bool)> {
    let elements = d.settings.elements();
    let rect = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect);
    let mut rows = Vec::new();
    for e in elements.iter().filter(|e| !e.exiting) {
        let Some(key) = e.key.as_deref() else { continue };
        let Some(row) = key.strip_suffix("-both-cell").or_else(|| key.strip_suffix("-light-cell")) else { continue };
        let half = rect(&format!("{row}-left")).unwrap_or_else(|| panic!("{row}'s left half"));
        let dark = rect(&format!("{row}-dark-cell")).unwrap_or_else(|| panic!("{row}'s dark cell"));
        let stacked = e.rect[1] - half[1] > 1.0;
        assert_eq!(stacked, dark[1] - half[1] > 1.0, "{row}: both halves stack together");
        assert!((e.rect[1] - dark[1]).abs() < 0.5, "{row}: the halves' controls are on one line");
        rows.push((row.to_owned(), stacked));
    }
    rows
}

/// The Theme sheet at `width`, in `dark`; `split`, its Style, Tone, Corners and Motion each split,
/// else each joined.
fn theme_sheet(width: f32, dark: bool, split: bool) -> Desk {
    let mut d = appearance_tab();
    d.settings.set_system_dark(dark);
    d.settings.set_viewport((width, 900.0), 2.0);
    d.settle();
    press(&mut d, "active-edit");
    for key in ["theme", "tone", "corners", "motion"] {
        let (now, want) = if split { ("split", "join") } else { ("join", "split") };
        if d.settings.find(&format!("edit-{key}-{now}")).is_some() && d.settings.find(&format!("edit-{key}-{want}")).is_none() {
            press(&mut d, &format!("edit-{key}-{now}"));
        }
    }
    d
}

/// Every label, segment and menu value in the Theme sheet is whole at every width, both Tones,
/// joined and split; a dropdown's trigger stays on its row, its value cut with "…" if need be.
/// At 960 and 640 every row is aligned, as before; no shipped row needs to stack down to 480 pt.
#[test]
fn the_theme_sheets_rows_show_every_label_and_value_whole() {
    for dark in [false, true] {
        for width in WIDTHS {
            for split in [false, true] {
                let d = theme_sheet(width, dark, split);
                let at = format!("at {width} pt, dark {dark}, split {split}");
                texts_whole(&d, width, &at);
                let rows = stacked_rows(&d);
                assert!(rows.len() >= 6, "{at}: the rows were found: {rows:?}");
                if width >= 640.0 {
                    assert!(rows.iter().all(|(_, s)| !s), "{at}: every row inline, as before: {rows:?}");
                }
                // Dropdowns never stack.
                assert!(!rows.iter().any(|(r, s)| *s && (r == "edit-theme" || r == "edit-motion")), "{at}: a dropdown stacked: {rows:?}");
                assert!(rows.iter().all(|(_, s)| !s), "{at}: every shipped row fits beside its label: {rows:?}");
                let side = if split { "light" } else { "both" };
                assert!(d.settings.find(&format!("edit-tone-{side}/#0/segment1")).is_some(), "{at}: Tone's segments whole, still segments");
            }
        }
    }
}

/// Tone's controls start right after its label where the label column leaves them no room, and in
/// the column (as at 960) where it does: the same line as the label either way.
#[test]
fn tone_is_beside_its_label_wherever_that_fits() {
    let x_of = |d: &Desk, key: &str| d.settings.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect[0]);
    let wide = theme_sheet(960.0, false, false);
    let narrow = theme_sheet(480.0, false, false);
    let (wide_tone, wide_motion) = (x_of(&wide, "edit-tone-both-cell").unwrap(), x_of(&wide, "edit-motion-both-cell").unwrap());
    assert_eq!(wide_tone, wide_motion, "at 960 the controls share a column");
    let (tone, left) = (x_of(&narrow, "edit-tone-both-cell").unwrap(), x_of(&narrow, "edit-tone-left").unwrap());
    assert!(tone > left, "the control is after the label");
    assert!(narrow.settings.find("edit-tone-both/#0/segment1").is_some(), "still segments");
}

/// A dropdown's menu shows every value whole at every width, even where its trigger cuts the
/// value: Motion's "Follow Reduce Motion" and every Style name.
#[test]
fn a_dropdowns_menu_shows_every_value_whole() {
    for width in WIDTHS {
        for trigger in ["edit-motion-both-trigger", "edit-theme-both-trigger"] {
            let mut d = theme_sheet(width, false, false);
            press(&mut d, trigger);
            let elements = d.settings.elements();
            let items: Vec<_> = elements.iter().filter(|e| !e.exiting && e.role.starts_with("menuitem") || e.role == "option").collect();
            assert!(items.len() >= 2, "{trigger} at {width}: the menu is open");
            for item in items {
                let texts =
                    elements.iter().filter(|t| t.path.starts_with(&item.path) && t.text.as_deref().is_some_and(|t| !t.trim().is_empty()));
                let mut seen = 0;
                for t in texts {
                    seen += 1;
                    assert!(!t.text_cut, "{trigger} at {width}: {:?} is cut in the menu", t.text);
                    if let Some([needs, _]) = t.text_size {
                        assert!(needs <= t.rect[2] + 0.5, "{trigger} at {width}: {:?} is squeezed", t.text);
                    }
                }
                assert!(seen > 0, "{trigger} at {width}: an item shows its value");
            }
        }
    }
}

/// With a style in each half, each column's rows show their labels and values whole at every
/// width: a control that doesn't fit beside its label goes under it.
#[test]
fn a_style_in_each_half_shows_every_label_and_value_whole() {
    for dark in [false, true] {
        for width in WIDTHS {
            let mut d = theme_sheet(width, dark, true);
            let sample = crate::style::styles().iter().position(|t| t.id() == "sample").expect("the tests' second theme");
            choose(&mut d, "edit-theme-dark", sample);
            assert!(d.settings.find("halves-columns").is_some(), "a column for each theme");
            texts_whole(&d, width, &format!("apart at {width} pt, dark {dark}"));
        }
    }
}

/// General's and Network's rows show their labels and values whole at every width.
#[test]
fn the_service_tabs_show_every_label_and_value_whole() {
    for tab in [Tab::General, Tab::Network] {
        for width in WIDTHS {
            let mut d = appearance_tab();
            d.settings.set_viewport((width, 900.0), 2.0);
            d.settle();
            press(&mut d, &format!("settings-tabs/#0/segment{}", Tab::ALL.iter().position(|t| *t == tab).unwrap()));
            texts_whole(&d, width, &format!("{} at {width} pt", tab.label()));
        }
    }
}

/// Dragging the window from 960 to 480 and back, the rows follow the width and settle at each
/// step: the same at a width on the way down as on the way up, and every text whole.
#[test]
fn dragging_the_window_moves_rows_without_jitter() {
    let mut d = theme_sheet(960.0, false, true);
    let widths: Vec<f32> = (0..=24).map(|i| 960.0 - 20.0 * i as f32).collect();
    let mut down = Vec::new();
    for &width in &widths {
        d.settings.set_viewport((width, 900.0), 2.0);
        d.settle();
        texts_whole(&d, width, &format!("down at {width} pt"));
        down.push(stacked_rows(&d));
    }
    for (&width, down) in widths.iter().zip(down).rev() {
        d.settings.set_viewport((width, 900.0), 2.0);
        d.settle();
        let rows = stacked_rows(&d);
        d.settle();
        assert_eq!(rows, stacked_rows(&d), "settled at {width} pt");
        assert_eq!(rows, down, "the same at {width} pt both ways");
    }
}

/// A choice shown as segments whose labels don't fit whole on a line of their own is a dropdown
/// instead, its widest value whole there (#425); Tone's Light | Dark fit and stay segments. On the
/// stacked line of a half at Settings' 480 pt minimum, both Tones.
#[test]
fn segments_too_long_for_their_line_are_a_dropdown() {
    use crate::style::setting::{Choice, Kind, Setting, Show};
    use crate::views::settings::{control_width, segments_fit};
    const LONG: Setting = Setting::new(
        "motion",
        "Motion",
        Kind::Choice {
            choices: &[
                Choice { id: "follow", label: "Follow Reduce Motion" },
                Choice { id: "on", label: "On" },
                Choice { id: "off", label: "Off" },
            ],
            default: "follow",
            show: Show::Segments,
        },
    );
    const SHORT: Setting = Setting::new(
        "tone",
        "Tone",
        Kind::Choice {
            choices: &[Choice { id: "light", label: "Light" }, Choice { id: "dark", label: "Dark" }],
            default: "light",
            show: Show::Segments,
        },
    );
    let d = theme_sheet(480.0, false, true);
    let elements = d.settings.elements();
    let half = elements.iter().find(|e| e.key.as_deref() == Some("edit-theme-left")).expect("the Theme row's left half").rect[2];
    for dark in [false, true] {
        let ui = crate::style::Look::phantom(dark).ui;
        let room = ui.stacked_room(Some(half));
        assert!(!segments_fit(&LONG, &ui, room), "dark {dark}: the long labels are a dropdown");
        assert!(control_width(&LONG, &ui, false) <= room.unwrap(), "dark {dark}: its widest value whole there");
        assert!(segments_fit(&SHORT, &ui, room), "dark {dark}: Light | Dark stay segments");
        assert!(control_width(&SHORT, &ui, true) <= room.unwrap(), "dark {dark}: their labels whole there");
    }
}

/// Both of Persona 3 Reload's styles in the Theme sheet, every label and value whole and no dropdown under its label: at
/// Settings' own width and in small windows, one theme for both halves and one in each.
#[test]
fn persona_3_reloads_sheet_fits() {
    crate::style::BEGUN_LISTED.set(true);
    for style in crate::style::reload::BOTH {
        for width in [720.0, 560.0, 480.0] {
            for split in [false, true] {
                let mut d = theme_sheet(width, true, split);
                for half in Appearance::BOTH {
                    d.main.state.looks.borrow_mut().set(half, crate::style::ThemeHalf::defaults(style));
                }
                d.settle();
                for key in ["motion", "power-saving"] {
                    if split && d.settings.find(&format!("edit-{key}-split")).is_some() {
                        press(&mut d, &format!("edit-{key}-split"));
                    }
                }
                let at = format!("{style} at {width} pt, split {split}");
                texts_whole(&d, width, &at);
                let rows = stacked_rows(&d);
                for key in ["edit-motion", "edit-power-saving"] {
                    assert!(rows.iter().any(|(r, stacked)| r == key && !stacked), "{at}: {key}: {rows:?}");
                }
            }
        }
    }
}
/// The current theme's sheet in Phantom Thieves at `width`, its Power saving `saving`, the styles
/// begun listed as in the builds people run.
fn thieves_sheet(width: f32, saving: &'static str) -> Desk {
    crate::style::BEGUN_LISTED.set(true);
    let mut d = theme_sheet(width, false, false);
    let mut look = crate::style::ThemeHalf::defaults(crate::style::find("phantom-thieves").expect("listed"));
    assert!(look.settings.set(crate::style::PowerSaving::KEY, Value::Choice(saving)));
    for half in Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(half, look.clone());
    }
    d.settle();
    d
}

/// How far right of its left end the control at `rect` is drawn, in points: the last column of the
/// window that isn't the page's color, sampled 16 points past its box.
fn drawn_to(d: &mut Desk, [x, y, w, h]: [f32; 4]) -> f32 {
    let root = d.settings.elements()[0].path.clone();
    let pixels = d.settings.capture_subtree_pixels(&root).expect("the window draws on the CPU");
    let (width, data) = (pixels.size().0 as usize, pixels.rgba());
    let at = |v: f32| (v * 2.0).round() as usize;
    let pixel = |x: usize, y: usize| &data[(y * width + x) * 4..][..4];
    let row = at(y + h / 2.0);
    let page = pixel(at(x + w + 16.0), row).to_vec();
    let drawn = |x: &usize| pixel(*x, row).iter().zip(&page).any(|(a, b)| a.abs_diff(*b) > 24);
    let last = (at(x)..at(x + w + 16.0)).rev().find(drawn).expect("it's drawn");
    last as f32 / 2.0 - x
}

/// At 640, the narrowest window, each value of a joined dropdown in Phantom Thieves is whole, and
/// nothing covers its slab's right end, at rest, under the pointer and with its list open.
#[test]
fn phantom_thieves_joined_dropdowns_are_whole_at_640() {
    let saving = crate::style::begun()[0].settings().iter().find(|s| s.key == crate::style::PowerSaving::KEY).expect("its setting");
    let Kind::Choice { choices, .. } = saving.kind else { panic!("Power saving is a choice") };
    let cases = choices.iter().map(|c| ("edit-power-saving-both-trigger", c.id, c.label));
    for (key, saving, shows) in cases.chain([("edit-theme-both-trigger", "never", "Persona 5: Phantom Thieves")]) {
        let mut d = thieves_sheet(640.0, saving);
        d.wait(1.0);
        for pose in ["at rest", "hovered", "open"] {
            let at = format!("{shows:?} {pose}");
            let (x, y) = d.settings.find(key).unwrap_or_else(|| panic!("{at}: {key}"));
            match pose {
                "at rest" => {}
                "hovered" => d.settings.pointer_move(x, y),
                _ => press(&mut d, key),
            }
            d.wait(1.0);
            let elements = d.settings.elements();
            let of = |ends: &str| elements.iter().find(|e| !e.exiting && e.path.ends_with(ends)).unwrap_or_else(|| panic!("{at}: {ends}"));
            let trigger = of(key);
            let value = elements.iter().find(|e| e.path.starts_with(&trigger.path) && e.key.as_deref() == Some("value"));
            let value = value.expect("its value");
            assert_eq!(value.text.as_deref(), Some(shows));
            assert!(!value.text_cut, "{at}: cut to {:?}", value.rect);
            let [x, _, w, _] = trigger.rect;
            assert!(x + w < of(&key.replace("both-trigger", "split")).rect[0], "{at}: clear of Split");
            let to = drawn_to(&mut d, trigger.rect);
            assert!((w - 6.0..w + 14.0).contains(&to), "{at}: drawn to {to} of {w}");
        }
    }
}

/// Split at 640, each half's dropdown in Phantom Thieves starts at its column's left edge, under its
/// heading, and stays in its column, cut if need be; hovered, so swollen, it doesn't reach the
/// other half's value or the Join.
#[test]
fn phantom_thieves_split_dropdowns_keep_to_their_columns_at_640() {
    let mut d = thieves_sheet(640.0, "on-battery");
    let rows = ["edit-theme", "edit-power-saving"];
    d.wait(1.0);
    for row in rows {
        press(&mut d, &format!("{row}-split"));
        d.wait(1.0);
    }
    d.settings.pointer_move(1.0, 1.0);
    d.wait(1.0);
    let elements = d.settings.elements();
    let of = |ends: &str| elements.iter().find(|e| !e.exiting && e.path.ends_with(ends)).unwrap_or_else(|| panic!("{ends}"));
    let value = |row: &str, side: &str| {
        let trigger = of(&format!("{row}-{side}-trigger"));
        elements.iter().find(|e| e.path.starts_with(&trigger.path) && e.key.as_deref() == Some("value")).expect("its value").rect
    };
    for row in rows {
        for side in ["light", "dark"] {
            let [x, _, w, _] = of(&format!("{row}-{side}-trigger")).rect;
            let [column, _, wide, _] = of(&format!("{row}-{side}-cell")).rect;
            assert_eq!(x, of(&format!("halves-header-{side}")).rect[0], "{row} {side}: starts under its heading");
            assert!(x >= column && x + w <= column + wide + 0.5, "{row} {side}: {x} + {w} in {column} + {wide}");
        }
    }
    // What the hover draws anew across the middle of the button, from and to, on the card: the
    // window behind it moves by itself.
    let [left, _, wide, _] = of("halves-card").rect;
    let card = (left * 2.0) as usize..((left + wide) * 2.0) as usize;
    let root = elements[0].path.clone();
    let line = |d: &mut Desk, y: f32| {
        let pixels = d.settings.capture_subtree_pixels(&root).expect("the window draws on the CPU");
        let width = pixels.size().0 as usize * 4;
        pixels.rgba()[(y * 2.0) as usize * width..][..width].to_vec()
    };
    for row in rows {
        for side in ["light", "dark"] {
            let key = format!("{row}-{side}-trigger");
            let [_, y, _, h] = of(&key).rect;
            let rest = line(&mut d, y + h / 2.0);
            let (px, py) = d.settings.find(&key).expect("the dropdown");
            d.settings.pointer_move(px, py);
            d.wait(1.0);
            let hovered = line(&mut d, y + h / 2.0);
            d.settings.pointer_move(1.0, 1.0);
            // Until the card is as it was: its text moves with the last of the swing back, which isn't the next one's hover.
            let there = |line: &[u8]| line[card.start * 4..card.end * 4] == rest[card.start * 4..card.end * 4];
            let back = (0..60).any(|_| {
                d.wait(0.05);
                there(&line(&mut d, y + h / 2.0))
            });
            assert!(back, "{key}: at rest again once the pointer is away");
            let differ = |i: &usize| rest[i * 4..][..4].iter().zip(&hovered[i * 4..][..4]).any(|(a, b)| a.abs_diff(*b) > 24);
            let from = card.clone().find(differ).expect("the hover shows") as f32 / 2.0;
            let to = card.clone().rev().find(differ).expect("the hover shows") as f32 / 2.0;
            if side == "light" {
                assert!(to < value(row, "dark")[0], "{row}: Light's hover is drawn to {to}, Dark's value from {:?}", value(row, "dark"));
            } else {
                let [x, _, w, _] = value(row, "light");
                assert!(from > x + w, "{row}: Dark's hover is drawn from {from}, Light's value to {}", x + w);
                assert!(to < of(&format!("{row}-join")).rect[0], "{row}: Dark's hover is drawn to {to}, over Join");
            }
        }
    }
}

/// The width the editor's rows lay out by is the one the button takes, in every style.
#[test]
fn a_dropdowns_width_is_its_buttons_in_every_style() {
    struct One(crate::ui::Ui, crate::ui::Locals, &'static str);
    for style in crate::style::styles().iter().chain(crate::style::begun()).copied() {
        let ui = crate::style::Look::build(&crate::style::ThemeHalf::defaults(style)).ui;
        for value in ["Persona 5: Phantom Thieves", "Phantom", "Follow Reduce Motion", "On battery", "Off"] {
            let view = |s: &One, _: &mut rune::Cx<One>| {
                s.1.begin();
                let button = s.0.in_window(&s.1).button("p", s.2).opens(false).build();
                rune::row().w_full().h_full().items_start().child(button)
            };
            let env = rune::Env { system_dark: false, scale: 1.0 };
            let mut rt = Runtime::new(One(ui.clone(), Default::default(), value), view, (600.0, 100.0), env);
            rt.frame(0.0);
            let drawn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("p")).expect("the button").rect[2];
            let said = ui.dropdown_width(&[value]);
            assert!((0.0..1.0).contains(&(said - drawn)), "{}: {value:?} takes {drawn}, laid out by {said}", style.id());
        }
    }
}

/// At 640, the narrowest window, Style's dropdown starts at its column's left edge, under the Light
/// heading and, split, the Dark one, though the longest style name doesn't fit beside the label
/// column (#1487). Its value stays whole and it stays clear of the Split or Join.
#[test]
fn the_style_dropdown_starts_under_its_heading_at_640() {
    for dark in [false, true] {
        for (split, sides) in [(false, &[("both", "light")][..]), (true, &[("light", "light"), ("dark", "dark")][..])] {
            crate::style::BEGUN_LISTED.set(true);
            let d = theme_sheet(640.0, dark, split);
            let elements = d.settings.elements();
            let of = |ends: &str| elements.iter().find(|e| !e.exiting && e.path.ends_with(ends)).unwrap_or_else(|| panic!("{ends}"));
            for (side, heading) in sides {
                let at = format!("{side}, dark {dark}");
                let trigger = of(&format!("edit-theme-{side}-trigger"));
                assert_eq!(trigger.rect[0], of(&format!("halves-header-{heading}")).rect[0], "{at}: starts under its heading");
                let value = elements.iter().find(|e| e.path.starts_with(&trigger.path) && e.key.as_deref() == Some("value"));
                assert!(!value.expect("its value").text_cut, "{at}: whole");
            }
        }
    }
}

/// Every style's name but the longest is whole in the Theme sheet's Style dropdown, and every one in its list, in each style and
/// in two of them, in the narrowest window; and it's clear of Split, Join and the other half.
#[test]
fn every_styles_name_is_whole_in_the_style_dropdown() {
    let all = ["phantom", "phantom-thieves", "full-moon", "dark-hour"].map(|id| {
        let mut all = crate::style::styles().iter().chain(crate::style::begun());
        *all.find(|style| style.id() == id).expect("it's a style")
    });
    let names = all.map(|style| style.name());
    let [_, thieves, moon, hour] = all;
    let pairs = all.map(|style| [style; 2]).into_iter().chain([[moon, hour], [thieves, hour]]);
    let width = 640.0;
    for styles in pairs {
        let [one, other] = styles.map(|style| style.name());
        crate::style::BEGUN_LISTED.set(true);
        let mut d = theme_sheet(width, false, styles[0].id() != styles[1].id());
        for (half, style) in Appearance::BOTH.into_iter().zip(styles) {
            d.main.state.looks.borrow_mut().set(half, crate::style::ThemeHalf::defaults(style));
        }
        d.settle();
        d.wait(1.0);
        let elements = d.settings.elements();
        let shown = |ends: &str| elements.iter().find(|e| !e.exiting && e.path.ends_with(ends));
        let mut triggers = Vec::new();
        for side in ["both", "light", "dark"] {
            let key = format!("edit-theme-{side}-trigger");
            let Some(trigger) = shown(&key) else { continue };
            let at = format!("{one} and {other}, {side} at {width}");
            let value =
                elements.iter().find(|e| e.path.starts_with(&trigger.path) && e.key.as_deref() == Some("value")).expect("its value");
            assert!(names.contains(&value.text.as_deref().expect("a name")), "{at}: {:?}", value.text);
            let cut = value.text_cut.then_some(value.rect);
            if value.text.as_deref() == Some(kit::style::Style::name(&crate::style::thieves::THIEVES)) {
                // The one name longer than half of the narrowest window: its tooltip has it whole there.
                assert!(cut.is_none() || trigger.help == value.text, "{at}: {:?} is cut to {cut:?}", value.text);
            } else {
                assert_eq!(cut, None, "{at}: {:?} is cut", value.text);
            }
            let ends = trigger.rect[0] + trigger.rect[2];
            for next in ["edit-theme-split", "edit-theme-join"].into_iter().filter_map(shown) {
                assert!(ends <= next.rect[0], "{at}: clear of {:?}", next.key);
            }
            triggers.push((key, trigger.rect));
        }
        assert!(!triggers.is_empty(), "the dropdowns were found");
        if let [(_, light), (_, dark)] = &triggers[..] {
            assert!(light[0] + light[2] <= dark[0], "{one} and {other} at {width}: Light's is clear of Dark's");
        }
        press(&mut d, &triggers[0].0);
        d.wait(1.0);
        let elements = d.settings.elements();
        for name in &names {
            let item = elements
                .iter()
                .find(|e| !e.exiting && ["menuitemcheckbox", "option"].contains(&e.role) && e.label.as_deref() == Some(name));
            let item = item.unwrap_or_else(|| panic!("{name} is listed"));
            let below = format!("{}/", item.path);
            let text = elements.iter().find(|e| e.path.starts_with(&below) && e.text.as_deref() == Some(name));
            let text = text.unwrap_or_else(|| panic!("{one}, at {width}: {name} is whole in the list"));
            assert!(!text.text_cut, "{one}, at {width}: {name} is cut in the list");
        }
    }
}

/// With Phantom Thieves in both halves, each line of the theme's sheet and of Edit App icon lies on a black plate of
/// its own across both halves, the sheet's grey between two, joined and split.
#[test]
fn phantom_thieves_lines_across_both_halves_lie_on_plates() {
    use super::super::grounds::settings_window;
    use crate::style::thieves::{THIEVES, palette::Palette};
    crate::style::BEGUN_LISTED.set(true);
    for name in ["thieves-settings-theme", "settings-customize"] {
        let (_, set) = crate::scenes::SETTINGS.iter().find(|(scene, _)| *scene == name).expect("the scene");
        let mut rt = settings_window(*set, &THIEVES);
        // With its own settings, not Phantom's.
        rt.update(|s, _| {
            for half in Appearance::BOTH {
                s.looks.borrow_mut().set(half, crate::style::ThemeHalf::defaults(&THIEVES));
            }
        });
        rt.set_viewport((640.0, 640.0), 2.0);
        for split in [false, true] {
            if split {
                let toggles = ["edit-theme-split", "customize-tile-split"];
                let Some((x, y)) = toggles.iter().find_map(|key| rt.find(key)) else { panic!("{name}: a Split") };
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.pointer_move(1.0, 1.0);
            }
            super::super::wait(&mut rt, 1.0);
            let elements = rt.elements();
            let card = elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some("halves-card")).expect("the card");
            let inside = |e: &&rune::ElementInfo| !e.exiting && e.path.starts_with(&elements[card].path);
            let key = |e: &rune::ElementInfo| e.key.clone().unwrap_or_default();
            let lefts = elements.iter().filter(inside).filter(|e| key(e).ends_with("-left"));
            let mut lines: Vec<[f32; 4]> = lefts.map(|e| elements[e.parent.expect("its line")].rect).collect();
            lines.sort_by(|a, b| a[1].total_cmp(&b[1]));
            assert!(lines.len() >= 3, "{name}: {} lines", lines.len());
            let shot = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
            let [x, _, w, _] = elements[card].rect;
            // In the free room right of the label's start and left of its control, and near the right end.
            let at = |x: f32, y: f32| {
                let i = ((y * 2.0) as usize * shot.size().0 as usize + (x * 2.0) as usize) * 4;
                [shot.rgba()[i], shot.rgba()[i + 1], shot.rgba()[i + 2]]
            };
            let bytes = |c: rune::Color| [c.r, c.g, c.b].map(|v| (crate::style::oklab::encode(v) * 255.0).round() as u8);
            let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
            for x in [x + 100.0, x + w / 2.0 - 4.0] {
                for (i, [_, y, _, h]) in lines.iter().enumerate() {
                    let inner = at(x, y + h - 6.0);
                    assert!(
                        near(inner, bytes(Palette::default().black)),
                        "{name}, split {split}: {inner:?} at {x} in line {i} of {lines:?}"
                    );
                }
                for (i, pair) in lines.windows(2).enumerate() {
                    let (foot, next) = (pair[0][1] + pair[0][3], pair[1][1]);
                    assert!(next - foot >= 4.0, "{name}, split {split}: {} between lines {i} and the next", next - foot);
                    let between = at(x, (foot + next) / 2.0);
                    assert!(near(between, bytes(Palette::default().surface)), "{name}, split {split}: {between:?} after line {i} at {x}");
                }
            }
        }
    }
}

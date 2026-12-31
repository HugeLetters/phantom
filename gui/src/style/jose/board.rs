//! Every control in every state, side by side, for the pictures the user chooses from (#1324, round 3). `PHANTOM_JOSE_BOARD` names one, and
//! Settings then shows it for its page.

use rune::{Color, El, TextEdit, col, row};

use kit::wiring::Flags;
use kit::{HalfPicture, Icon, PictureOf, Role, Swatch, Ui};

use kit::{ButtonData, Emphasis, Ground, Size};

use super::{button, chip, dropdown, options, picture, toggle};

const AT_REST: Flags = Flags { hovered: false, pressed: false, focused: false, disabled: false, is_default: false };
const STATES: [(&str, Flags); 4] = [
    ("At rest", AT_REST),
    ("Pointed at", Flags { hovered: true, ..AT_REST }),
    ("Pressed", Flags { hovered: true, pressed: true, ..AT_REST }),
    ("Can't be changed", Flags { disabled: true, ..AT_REST }),
];

pub fn asked() -> Option<String> {
    std::env::var("PHANTOM_JOSE_BOARD").ok().filter(|board| !board.is_empty())
}

pub fn board(ui: &Ui, which: &str) -> El {
    let cards = match which {
        "switches" => (1..=3)
            .map(|n| {
                let name = ["1  Waxing moon", "2  Comet", "3  Shop sign"][n as usize - 1];
                card(ui, name, &STATES.map(|s| s.0), [("Off", false), ("On", true)], |ui, on, i| {
                    toggle::switch(ui, n, &format!("switch-{n}-{on}-{i}"), on, STATES[i].1)
                })
            })
            .collect(),
        "checkboxes" => (1..=2)
            .map(|n| {
                let name = ["1  Stuck star", "2  Moon in a ring"][n as usize - 1];
                card(ui, name, &STATES.map(|s| s.0), [("Off", false), ("On", true)], |ui, on, i| {
                    toggle::checkbox(ui, n, &format!("check-{n}-{on}-{i}"), "Delete files", on, STATES[i].1).w(108.0)
                })
            })
            .collect(),
        "dropdown" => {
            let states = ["At rest", "Pointed at", "Pressed", "List open", "Can't be changed"];
            vec![card(ui, "Dropdown", &states, [("Short", false), ("Cut", true)], |ui, long, i| {
                let f = [STATES[0].1, STATES[1].1, STATES[2].1, AT_REST, STATES[3].1][i];
                let value = if long { "Persona 5: Jose's shop" } else { "Phantom" };
                row().w(108.0).child(dropdown::button(ui, &format!("drop-{long}-{i}"), value, i == 3, f, false))
            })]
        }
        // The second is pointed at and the third has the keyboard, by the picture's script.
        "folding" => {
            let ui = &ui.on(Ground::Secondary);
            let titles =
                [("rest", "At rest", false), ("over", "Pointed at", false), ("keys", "With the keyboard", false), ("open", "Open", true)];
            let titles = titles.map(|(key, name, open)| {
                ui.section_title(&format!("fold-{key}"), name, Some(open), |_: &mut crate::model::settings::SettingsWindow| {})
            });
            vec![ui.card("folding", |_| [col().w_full().px(12.0).pb(8.0).children(titles)])]
        }
        "chips" => {
            let states = ["At rest", "Pointed at", "Pressed", "In use"];
            let rows = [("Light", 0), ("Dark", 1), ("Both", 2)];
            let both = (3..=3).map(|n| {
                let name = "In use: a star";
                let built = card(ui, name, &states, rows, |ui, half, i| {
                    let flags = if i == 3 { AT_REST } else { STATES[i].1 };
                    chip::chip(ui, &format!("chip-{n}-{half}-{i}"), i == 3, flags, &half_picture(half))
                });
                built
            });
            both.collect()
        }
        "swatches" => {
            let states = ["At rest", "Pointed at", "Pressed", "Picker open"];
            let rows = [("The theme's", (0x3f8cff, false)), ("Set by hand", (0xff7a2f, true)), ("Close to the page", (0x0b1f5c, false))];
            vec![card(ui, "A color", &states, rows, |ui, (color, by_hand), i| {
                let swatch = Swatch { color: Color::srgb(color), by_hand, dark: false };
                let flags = if i == 3 { AT_REST } else { STATES[i].1 };
                picture::color(ui, &format!("swatch-{color}-{i}"), swatch, i == 3, flags, 22.0)
            })]
        }
        "fields" => {
            let states = ["At rest", "Being typed in", "Refused", "Can't be changed"];
            vec![card(ui, "Field", &states, [("A value", "51413"), ("Empty", "")], |ui, value, i| {
                let mut edit = TextEdit::new(value);
                edit.focused = i == 1;
                let field = ui.text_field(format!("field-{value}-{i}"), &edit, "Port").placeholder("Unlimited").width(108.0);
                field.refused(i == 2).disabled(i == 3).build()
            })]
        }
        // The main window's button on a card, large, and on the glass of a dialog (#1324, round 4b).
        "plain" => {
            let states = ["At rest", "Pointed at", "Pressed", "Off"];
            let kinds = [("Button", 0), ("Dropdown", 1), ("Leads", 2), ("Delete", 3)];
            let one = |ui: &Ui, kind: usize, i: usize| {
                let (key, flags) = (format!("plain-{kind}-{i}"), STATES[i].1);
                let (label, emphasis) = match kind {
                    1 => return dropdown::button(ui, &key, "Small", false, flags, false),
                    0 => ("Choose…", Emphasis::Secondary),
                    2 => ("Done", Emphasis::Primary),
                    _ => ("Delete", Emphasis::Destructive),
                };
                let (icon, picture, after, opens, asks) = (None, None, None, None, None);
                let size = Size::Regular;
                let b =
                    ButtonData { key: &key, label, icon, picture, selected: false, emphasis, size, fill: false, after, flags, opens, asks };
                if kind == 3 { super::destructive::falling_star(ui, &b, [30.0, 17.0, 15.0]) } else { button::plain(ui, &b) }
            };
            vec![card(ui, "On a card", &states, kinds, one)]
        }
        "buttons" => {
            let states = ["At rest", "Pointed at", "Pressed", "Off"];
            let kinds = [("Leads", Emphasis::Primary), ("Any other", Emphasis::Secondary)];
            let one = |ui: &Ui, key: &str, emphasis: Emphasis, i: usize| {
                let label = if emphasis == Emphasis::Primary { "Done" } else { "Choose…" };
                let (icon, picture, after, opens, asks) = (None, None, None, None, None);
                let flags = STATES[i].1;
                let b = ButtonData {
                    key,
                    label,
                    icon,
                    picture,
                    selected: false,
                    emphasis,
                    size: Size::Regular,
                    fill: false,
                    after,
                    flags,
                    opens,
                    asks,
                };
                button::plain(ui, &b)
            };
            let sky = lines(ui, &states, kinds, |ui, emphasis, i| one(&ui.on(Ground::Main), &format!("sky-{emphasis:?}-{i}"), emphasis, i));
            let approved = col().w_full().gap(4.0).child(ui.text(Role::Heading, "Approved, over the sky").build()).children(sky);
            let ours = (1..=3).map(|n| {
                let name = ["1  Window on the night", "2  Paper with a cream lip", "3  Printed tape"][n as usize - 1];
                options::BUTTON.set(Some(n));
                let rows = kinds.map(|(name, emphasis)| (name, Some(emphasis))).into_iter().chain([("Dropdown", None)]);
                let built = card(ui, name, &states, rows, |ui, kind, i| match kind {
                    Some(emphasis) => one(ui, &format!("{n}-{emphasis:?}-{i}"), emphasis, i),
                    None => dropdown::button(ui, &format!("{n}-drop-{i}"), "Small", false, STATES[i].1, false),
                });
                options::BUTTON.set(None);
                built
            });
            std::iter::once(approved).chain(ours).collect()
        }
        _ => vec![1, 2].into_iter().map(|n| choices(ui, n)).collect(),
    };
    col().w_full().gap(16.0).children(cards)
}

/// The two drawings of a choice, each really there: the pointer goes on it.
fn choices(ui: &Ui, n: u8) -> El {
    options::with_segments(n, || {
        let name = ["1  Flag in a glass track", "2  Price tags"][n as usize - 1];
        let set = |ui: &Ui, i: usize| {
            let values: [&[&str]; 3] = [&["Light", "Dark", "Auto"], &["Slow", "Normal", "Fast", "Off"], &["On", "Off"]];
            ui.segments(&format!("choice-{n}-{i}"), "A choice", values[i], [1, 0, 0][i])
                .on_pick(|_: &mut crate::model::settings::SettingsWindow, _| {})
        };
        col().w_full().gap(8.0).child(ui.text(Role::Heading, name).build()).child(
            ui.card(&format!("card-{n}"), |ui| (0..3).map(|i| row().w_full().px(12.0).py(9.0).child(set(ui, i))).collect::<Vec<_>>()),
        )
    })
}

fn half_picture(half: usize) -> HalfPicture {
    let (light, dark, on_light, on_dark) = (0xf6f6f8, 0x1c1c22, 0x1c1c22, 0xf6f6f8);
    let both = |a: u32, b: u32| if half == 2 { vec![Color::srgb(a), Color::srgb(b)] } else { vec![Color::srgb([a, b][half])] };
    HalfPicture {
        side: 22.0,
        glyph: [Icon::Light, Icon::Dark, Icon::Both][half],
        of: PictureOf::Theme,
        pages: both(light, dark),
        texts: both(on_light, on_dark),
        accent: Color::srgb(0x3f8cff),
    }
}

/// A card of a control: a line for each of `rows`, a column for each of `states`.
fn card<T: Copy>(
    ui: &Ui,
    title: &str,
    states: &[&str],
    rows: impl IntoIterator<Item = (&'static str, T)>,
    draw: impl Fn(&Ui, T, usize) -> El,
) -> El {
    let card = ui.card(&format!("board-{title}"), |ui| lines(ui, states, rows, draw));
    col().w_full().gap(8.0).child(ui.text(Role::Heading, title).build()).child(card)
}

fn lines<T: Copy>(
    ui: &Ui,
    states: &[&str],
    rows: impl IntoIterator<Item = (&'static str, T)>,
    draw: impl Fn(&Ui, T, usize) -> El,
) -> Vec<El> {
    let line = |first: El, cells: Vec<El>| {
        let cells = cells.into_iter().map(|cell| row().w(124.0).center_y().child(cell));
        row().w_full().px(12.0).py(7.0).center_y().child(row().w(128.0).child(first)).children(cells)
    };
    let words = |words: &str| ui.text(Role::Detail, words).build();
    let head = line(words(""), states.iter().map(|state| words(state)).collect());
    let rows = rows
        .into_iter()
        .map(|(name, value)| line(ui.text(Role::Text, name).build(), (0..states.len()).map(|i| draw(ui, value, i)).collect()));
    std::iter::once(head).chain(rows).collect()
}

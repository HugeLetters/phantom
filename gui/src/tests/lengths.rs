//! What a style's lengths say (#1552): each is only the room it names. What the kit draws there, and how rows lie, a
//! style says by itself.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, Runtime};

use super::grounds::{main_window, settings_window};
use super::settle;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::phantom::PHANTOM;
use crate::style::setting::{Setting, Values};
use crate::style::{AppStyle, Built, CardRows, Look, Sides, Style, ThemeHalf};
use crate::ui::{Backdrop, BackdropData, Backing, Ground, TableColumn, Ui};

/// Phantom, but for what it changes.
pub(super) struct Altered(pub fn(&mut Built));

impl AppStyle for Altered {}

impl Style for Altered {
    fn id(&self) -> &'static str {
        "altered"
    }
    fn name(&self) -> &'static str {
        "Altered"
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let mut built = PHANTOM.build(settings, parent);
        (self.0)(&mut built);
        built
    }
}

pub(super) fn scene<W>(scenes: &[Scene<W>], name: &str) -> fn(&mut W) {
    scenes.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("the scene {name}")).1
}

pub(super) fn shown<W: 'static>(mut rt: Runtime<W>) -> Runtime<W> {
    rt.frame(0.0);
    settle(&mut rt);
    settle(&mut rt);
    rt
}

/// How many hairlines the column titles of the list and of the files have.
fn header_lines(style: &'static dyn AppStyle) -> [usize; 2] {
    let rt = shown(main_window(scene(MAIN, "thieves-details"), style));
    ["table/header", "files/header"].map(|header| {
        let lines = rt.elements();
        let lines =
            lines.iter().filter(|e| !e.exiting && e.path.contains(header) && (e.path.ends_with("/rule") || e.path.ends_with("/line")));
        lines.filter(|e| e.fill.a > 0.0).count()
    })
}

/// Room past a list's edges takes no line from its column titles; a style whose own band does without them says so.
#[test]
fn a_list_with_room_past_its_edges_keeps_its_headers_lines() {
    static ROOM: Altered = Altered(|b| b.spacing.list_bleed = 12.0);
    static UNLINED: Altered = Altered(|b| {
        b.blocks.backdrop = Backdrop { table_lines: rune::Color::TRANSPARENT, ..crate::style::phantom::built(true).blocks.backdrop };
    });
    let phantoms = header_lines(&PHANTOM);
    assert!(phantoms.iter().all(|n| *n > 3), "{phantoms:?}");
    let room = header_lines(&ROOM);
    assert!(room.iter().zip(phantoms).all(|(n, of)| *n >= of), "{room:?} of {phantoms:?}");
    assert_eq!(header_lines(&UNLINED), [0; 2]);
}

/// How far a highlight may draw past a list's edges in a panel, and on a dialog.
#[test]
fn a_dialogs_list_has_the_room_a_style_leaves_there() {
    static PANEL: Altered = Altered(|b| b.spacing.list_bleed = 4.0);
    static DIALOG: Altered = Altered(|b| b.spacing.dialog_bleed = 9.0);
    for (style, reach) in [(&PHANTOM as &'static dyn AppStyle, [0.0; 2]), (&PANEL, [4.0, 0.0]), (&DIALOG, [0.0, 9.0])] {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        assert_eq!([Ground::Panel, Ground::Secondary].map(|ground| ui.on(ground).list_reach()), reach);
    }
}

/// How much lies between a card's rows, each two of them.
fn between(style: &'static dyn AppStyle, name: &str, card: &str) -> Vec<f32> {
    let rt = shown(settings_window(scene(SETTINGS, name), style));
    let elements = rt.elements();
    let at = elements.iter().position(|e| e.key.as_deref() == Some(card) && !e.exiting).expect("the card");
    // What isn't a row is lower.
    let rows = elements.iter().filter(|e| e.parent == Some(at) && !e.exiting && e.rect[3] > 20.0);
    let mut rows: Vec<_> = rows.map(|e| [e.rect[1], e.rect[1] + e.rect[3]]).collect();
    rows.sort_by(|a, b| a[0].total_cmp(&b[0]));
    rows.windows(2).map(|w| w[1][0] - w[0][1]).collect()
}

/// A card's rows, and those under a head row, lie as the style says, however little room it leaves them.
#[test]
fn a_cards_rows_lie_as_the_style_says() {
    static TOUCH: Altered = Altered(|b| b.spacing.card_rows = CardRows::Gap(0.0));
    static APART: Altered = Altered(|b| b.spacing.card_rows = CardRows::Gap(5.0));
    static JOINED: Altered = Altered(|b| b.spacing.under_head = Some(Sides::default()));
    let looks = [(&PHANTOM as &'static dyn AppStyle, [1.0, 1.0]), (&TOUCH, [0.0, 0.0]), (&APART, [5.0, 5.0]), (&JOINED, [1.0, 0.0])];
    for (style, [plain, headed]) in looks {
        for (name, card, gap) in [("settings-network", "service-card", plain), ("thieves-settings-themes", "themes-card", headed)] {
            let gaps = between(style, name, card);
            assert!(!gaps.is_empty() && gaps.iter().all(|g| (g - gap).abs() < 0.01), "{card}, {gap}: {gaps:?}");
        }
    }
}

/// How far the details pane reaches past the list's place, in under the status bar, on its way out.
fn under_the_bar(style: &'static dyn AppStyle) -> f32 {
    let mut rt = shown(main_window(scene(MAIN, "thieves-details"), style));
    let foot = |rt: &Runtime<_>, key: &str| {
        let at = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
        at[1] + at[3]
    };
    let stood = foot(&rt, "list");
    rt.update(|s, _| s.table.clear_selection());
    rt.frame(1.0 / 120.0);
    rt.frame(1.0 / 20.0);
    rt.frame(1.0 / 120.0);
    assert!((stood + 1.0..foot(&rt, "body") - 1.0).contains(&foot(&rt, "list")), "it's on its way");
    foot(&rt, "pane-slot") - foot(&rt, "body")
}

/// The room over the status bar is only that: how far the pane goes in under the bar is its motion's to say.
#[test]
fn the_pane_goes_as_far_under_the_bar_as_its_motion_says() {
    static ROOM: Altered = Altered(|b| b.spacing.foot = 10.0);
    static UNDER: Altered = Altered(|b| b.pane_motion.under = 20.0);
    for (style, under) in [(&PHANTOM as &'static dyn AppStyle, 0.0), (&ROOM, 0.0), (&UNDER, 20.0)] {
        let goes = under_the_bar(style);
        assert!((goes - under).abs() < 0.6, "{goes}, not {under}");
    }
}

/// A column is no narrower than its title in the look's own letters, its padding and, where it sorts, the mark; a
/// `min` for its content that's more stays.
#[test]
fn a_column_is_no_narrower_than_its_header() {
    const MARK: f32 = 16.0;
    let ui = Look::build(&ThemeHalf::defaults(&PHANTOM)).ui;
    let title = ui.header_width("Priority") - MARK;
    let column = || TableColumn::new("priority", "Priority");
    for (column, least) in [(column(), title), (column().sortable(), title + MARK), (column().min(200.0).sortable(), 200.0)] {
        assert_eq!([0.0, 500.0].map(|w| ui.titled(column.clone()).clamp(w)), [least.ceil(), 500.0]);
    }
}

/// A dialog's list of paths clips no further in than what the look draws past the buttons in it, and stays in its place.
#[test]
fn a_list_of_buttons_clips_past_what_the_look_draws_round_them() {
    static WIDE: Altered = Altered(|b| b.spacing.button_margin = Sides { left: 20.0, top: 9.0, right: 11.0, bottom: 14.0 });
    let place = |style, key: &str| {
        let rt = shown(main_window(scene(MAIN, "clash"), style));
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect
    };
    let past = |style: &'static dyn AppStyle| {
        let ([x, y, w, h], [bx, by, bw, bh]) = (place(style, "clash-files"), place(style, "clash-reveal-0"));
        [y - by, x + w - bx - bw, y + h - by - bh]
    };
    let [a, b] = [past(&PHANTOM), past(&WIDE)];
    let more = [b[0] - a[0], b[1] - a[1], b[2] - a[2], place(&WIDE, "clash-files")[0] - place(&PHANTOM, "clash-files")[0]];
    assert_eq!(more, [-3.0, 3.0, 8.0, -12.0], "over them, at their right, under them, and at the list's left");
    assert_eq!(place(&PHANTOM, "clash-reveal-0"), place(&WIDE, "clash-reveal-0"));
}

/// Every line between groups is drawn by the look: each is told of, and is as the kit laid it out until the look draws it.
#[test]
fn the_look_draws_the_lines_between_groups() {
    static MARKED: Altered = Altered(|b| {
        let own = crate::style::phantom::built(true).blocks.backdrop;
        let draw = own.draw.clone();
        let draw = move |ui: &Ui, d: &BackdropData, el: El| match d.backing {
            Backing::Rule => el.fill(rune::Color::BLACK),
            _ => draw(ui, d, el),
        };
        b.blocks.backdrop = Backdrop { draw: Rc::new(draw), ..own };
    });
    /// Where each line whose key `is` one is, and its color.
    fn lines<W: 'static>(rt: Runtime<W>, is: fn(&str) -> bool) -> Vec<([f32; 4], rune::Color)> {
        let elements = shown(rt).elements();
        elements.into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(is)).map(|e| (e.rect, e.fill)).collect()
    }
    let main = |name, is| [&PHANTOM as &'static dyn AppStyle, &MARKED].map(|style| lines(main_window(scene(MAIN, name), style), is));
    let settings =
        |name, is| [&PHANTOM as &'static dyn AppStyle, &MARKED].map(|style| lines(settings_window(scene(SETTINGS, name), style), is));
    let between = [
        ("a menu's groups", main("row-menu", |key| key.starts_with("sep"))),
        ("the notices and their heading", main("thieves-notices", |key| key == "notices-head-rule")),
        ("a card's rows", settings("settings-network", |key| key.starts_with("service-card-rule-"))),
        ("a sheet's body and its buttons", settings("settings-customize-different-icons", |key| key == "body-rule")),
    ];
    for (what, [phantoms, marked]) in between {
        assert!(!phantoms.is_empty() && phantoms.iter().all(|(_, fill)| *fill != rune::Color::BLACK), "{what}: {phantoms:?}");
        assert!(marked.iter().all(|(_, fill)| *fill == rune::Color::BLACK), "{what}: {marked:?}");
        assert!(phantoms.iter().map(|line| line.0).eq(marked.iter().map(|line| line.0)), "{what}: in the same places");
    }
}

/// A theme's editor with one look in both halves is that look's card, whether it draws a line between rows or leaves room.
#[test]
fn one_look_in_both_halves_is_that_looks_card() {
    thread_local!(static CARDS: Cell<usize> = const { Cell::new(0) });
    /// Its Light is as its Dark.
    fn dark(b: &mut Built) {
        *b = crate::style::phantom::built(true);
        let draw = b.blocks.backdrop.draw.clone();
        b.blocks.backdrop.draw = Rc::new(move |ui: &Ui, d: &BackdropData, el: El| {
            if (d.key, d.backing) == ("halves-card", Backing::Card) {
                CARDS.set(CARDS.get() + 1);
            }
            draw(ui, d, el)
        });
    }
    static LINED: Altered = Altered(dark);
    static APART: Altered = Altered(|b| {
        dark(b);
        b.spacing.card_rows = CardRows::Gap(5.0);
    });
    for style in [&LINED, &APART] {
        CARDS.set(0);
        shown(settings_window(scene(SETTINGS, "settings-customize-different-icons"), style));
        assert!(CARDS.get() > 0);
    }
    // Two styles whose pages are the same color by chance aren't one look: neither has the other's rows on its card.
    CARDS.set(0);
    let [lined, apart] = [&LINED, &APART].map(|style| Look::build(&ThemeHalf::defaults(style)).ui);
    let halves = |looks| lined.halves_card(vec![(rune::el(), false), (rune::el(), false)], looks);
    halves([&lined, &apart]);
    halves([&apart, &lined]);
    assert_eq!(CARDS.get(), 0);
    halves([&lined, &lined]);
    assert_eq!(CARDS.get(), 1);
}

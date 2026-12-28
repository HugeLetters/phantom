//! What a style's lengths say (#1552): each is only the room it names. What the kit draws there, and how rows lie, a
//! style says by itself.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Align, El, Runtime};

use super::grounds::{main_window, settings_window};
use super::settle;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::phantom::PHANTOM;
use crate::style::setting::{Setting, Values};
use crate::style::{Built, CardRows, Look, Sides, Style, ThemeHalf};
use crate::ui::{Backdrop, BackdropData, Backing, Ground, TableColumn, TextSlot, Ui};

/// Phantom, but for what it changes.
pub(super) struct Altered(pub fn(&mut Built));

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
fn header_lines(style: &'static dyn Style) -> [usize; 2] {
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
        b.blocks.backdrop = Backdrop { header_lines: false, ..crate::style::phantom::built(true).blocks.backdrop };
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
    for (style, reach) in [(&PHANTOM as &'static dyn Style, [0.0; 2]), (&PANEL, [4.0, 0.0]), (&DIALOG, [0.0, 9.0])] {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        assert_eq!([Ground::Panel, Ground::Secondary].map(|ground| ui.on(ground).list_reach()), reach);
    }
}

/// How much lies between a card's rows, each two of them.
fn between(style: &'static dyn Style, name: &str, card: &str) -> Vec<f32> {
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
    let looks = [(&PHANTOM as &'static dyn Style, [1.0, 1.0]), (&TOUCH, [0.0, 0.0]), (&APART, [5.0, 5.0]), (&JOINED, [1.0, 0.0])];
    for (style, [plain, headed]) in looks {
        for (name, card, gap) in [("settings-network", "service-card", plain), ("thieves-settings-themes", "themes-card", headed)] {
            let gaps = between(style, name, card);
            assert!(!gaps.is_empty() && gaps.iter().all(|g| (g - gap).abs() < 0.01), "{card}, {gap}: {gaps:?}");
        }
    }
}

/// How far the details pane reaches past the list's place, in under the status bar, on its way out.
fn under_the_bar(style: &'static dyn Style) -> f32 {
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
    for (style, under) in [(&PHANTOM as &'static dyn Style, 0.0), (&ROOM, 0.0), (&UNDER, 20.0)] {
        let goes = under_the_bar(style);
        assert!((goes - under).abs() < 0.6, "{goes}, not {under}");
    }
}

/// A column is as wide as its title takes in the look's own letters; with the sort mark, where the look keeps it whole.
#[test]
fn a_column_is_as_wide_as_its_title_takes() {
    static WHOLE: Altered = Altered(|b| b.blocks.text = TextSlot { whole_titles: true, ..crate::style::phantom::built(true).blocks.text });
    const MARK: f32 = 16.0;
    for (style, marks) in [(&PHANTOM as &'static dyn Style, [0.0, 0.0]), (&WHOLE, [MARK, 0.0])] {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        let title = ui.header_width("Priority") - MARK;
        for (align, mark) in [Align::Start, Align::End].into_iter().zip(marks) {
            let column = TableColumn::new("priority", "Priority").align(align);
            assert_eq!([10.0, 500.0].map(|own| ui.column_width(&column, own)), [(title + mark).ceil(), 500.0], "{align:?}, {mark}");
        }
        // The narrowest column, sorted by.
        let mut rt = shown(main_window(scene(MAIN, "thieves-details"), style));
        rt.set_viewport((1300.0, 700.0), 1.0);
        rt.update(|s, _| s.table.set_sort("peers", rune_kit::SortDir::Descending));
        let rt = shown(rt);
        let elements = rt.elements();
        let peers = elements.iter().find(|e| !e.exiting && e.path.contains("table/header/peers") && e.text.is_some()).expect("Peers");
        assert_eq!(peers.text_cut, marks == [0.0; 2], "{:?}", peers.rect);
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
    let past = |style: &'static dyn Style| {
        let ([x, y, w, h], [bx, by, bw, bh]) = (place(style, "clash-files"), place(style, "clash-reveal-0"));
        [y - by, x + w - bx - bw, y + h - by - bh]
    };
    let [a, b] = [past(&PHANTOM), past(&WIDE)];
    let more = [b[0] - a[0], b[1] - a[1], b[2] - a[2], place(&WIDE, "clash-files")[0] - place(&PHANTOM, "clash-files")[0]];
    assert_eq!(more, [-3.0, 3.0, 8.0, -12.0], "over them, at their right, under them, and at the list's left");
    assert_eq!(place(&PHANTOM, "clash-reveal-0"), place(&WIDE, "clash-reveal-0"));
}

/// A menu's separators are drawn by the look: each is told of, and is as the kit laid it out until the look draws it.
#[test]
fn the_look_draws_a_menus_separators() {
    thread_local!(static TOLD: Cell<usize> = const { Cell::new(0) });
    static MARKED: Altered = Altered(|b| {
        let own = crate::style::phantom::built(true).blocks.backdrop;
        let draw = own.draw.clone();
        let draw = move |ui: &Ui, d: &BackdropData, el: El| {
            if d.backing != Backing::Rule {
                return draw(ui, d, el);
            }
            TOLD.set(TOLD.get() + 1);
            el.fill(rune::Color::BLACK)
        };
        b.blocks.backdrop = Backdrop { draw: Rc::new(draw), ..own };
    });
    let separators = |style: &'static dyn Style| -> Vec<_> {
        let rt = shown(main_window(scene(MAIN, "row-menu"), style));
        let all = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "separator" && e.path.contains("/sep"));
        all.map(|e| (e.rect, e.fill)).collect()
    };
    let (phantoms, marked) = (separators(&PHANTOM), separators(&MARKED));
    assert!(phantoms.len() > 1 && TOLD.get() >= marked.len(), "{phantoms:?}, told of {}", TOLD.get());
    assert!(marked.iter().all(|(_, fill)| *fill == rune::Color::BLACK) && phantoms.iter().all(|(_, fill)| *fill != rune::Color::BLACK));
    assert!(phantoms.iter().map(|s| s.0).eq(marked.iter().map(|s| s.0)), "in the same places");
}

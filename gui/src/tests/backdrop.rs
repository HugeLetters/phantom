//! The Backdrop slot (design/ui-kit.md §2, part 1): both windows draw every background through it, a
//! style that draws around an element moves nothing, and a panel covers its box.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use rune::{El, Env, Runtime, el};

use super::grounds::{main_window, settings_window};
use super::settle;
use super::wired::every_style;
use crate::model::settings::SettingsWindow;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::jose::JOSE;
use crate::style::setting::{Setting, Values};
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Built, CardRows, Look, Sides, Style, ThemeHalf, phantom::PHANTOM};
use crate::ui::{Backdrop, BackdropData, Backing, Ground, PanelPlace, Ui, WindowPlace};

thread_local! {
    /// Each background [`Rimmed`] drew: its key, what for, and its ground.
    static DRAWN: RefCell<Vec<(String, Backing, Ground)>> = const { RefCell::new(Vec::new()) };
}

/// How far past an element [`Rimmed`] draws.
const RIM: f32 = 6.0;

/// Phantom with a rim behind and around every element that has a background.
struct Rimmed;

static RIMMED: Rimmed = Rimmed;

fn rim(ui: &Ui, d: &BackdropData, el_: El) -> El {
    DRAWN.with(|b| b.borrow_mut().push((d.key.to_owned(), d.backing, ui.ground())));
    let rim = el().pin(Some(-RIM), Some(-RIM), Some(-RIM), Some(-RIM)).paint_order(-1).fill(rune::Color::BLACK).inert();
    el_.fill(ui.tokens().c.bg_base).child(rim)
}

impl AppStyle for Rimmed {}

impl Style for Rimmed {
    fn id(&self) -> &'static str {
        "rimmed"
    }
    fn name(&self) -> &'static str {
        "Rimmed"
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let mut built = PHANTOM.build(settings, parent);
        built.blocks.backdrop = Backdrop { draw: std::rc::Rc::new(rim), ..built.blocks.backdrop };
        built
    }
}

fn scene<W>(scenes: &[Scene<W>], name: &str) -> fn(&mut W) {
    scenes.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("the scene {name}")).1
}

/// The backgrounds `rt` drew, by key.
fn drawn<W: 'static>(rt: &mut Runtime<W>) -> BTreeMap<String, (Backing, Ground)> {
    DRAWN.with(|b| b.borrow_mut().clear());
    rt.frame(0.0);
    settle(rt);
    DRAWN.with(|b| b.borrow().iter().map(|(key, backing, ground)| (key.clone(), (*backing, *ground))).collect())
}

/// Every keyed element's place.
fn places<W: 'static>(rt: &mut Runtime<W>) -> Vec<(String, [f32; 4])> {
    rt.frame(0.0);
    settle(rt);
    rt.elements().into_iter().filter(|e| e.key.is_some() && !e.exiting).map(|e| (e.path, e.rect)).collect()
}

#[test]
fn both_windows_draw_their_backgrounds_through_the_slot() {
    let of = |all: &BTreeMap<String, (Backing, Ground)>, key: &str| *all.get(key).unwrap_or_else(|| panic!("{key} in {all:?}"));
    let main = drawn(&mut main_window(scene(MAIN, "thieves-details"), &RIMMED));
    assert_eq!(of(&main, "app"), (Backing::Window(WindowPlace::Main), Ground::Main));
    assert_eq!(of(&main, "list"), (Backing::Panel(PanelPlace::Above), Ground::Panel));
    assert_eq!(of(&main, "details"), (Backing::Panel(PanelPlace::Below), Ground::Panel));
    assert_eq!(of(&main, "status-bar"), (Backing::Panel(PanelPlace::Foot), Ground::Panel));
    let settings = drawn(&mut settings_window(scene(SETTINGS, "thieves-settings-appearance"), &RIMMED));
    assert_eq!(of(&settings, "settings-sheet"), (Backing::Window(WindowPlace::Settings), Ground::Main));
    for card in ["themes-card", "app-icon-card", "zoom-card"] {
        assert_eq!(of(&settings, card), (Backing::Card, Ground::Panel));
        assert_eq!(of(&settings, &format!("{card}-0")), (Backing::Row, Ground::Panel));
    }
}

/// A background goes by what those in its element have left it (Phantom Thieves' stars, by the panes that cover them), so it
/// comes after them.
#[test]
fn a_background_is_drawn_after_those_in_it() {
    let order = || DRAWN.with(|b| b.borrow_mut().drain(..).map(|(key, ..)| key).collect::<Vec<_>>());
    order();
    main_window(scene(MAIN, "thieves-details"), &RIMMED).frame(0.0);
    let main = order();
    settings_window(scene(SETTINGS, "thieves-settings-appearance"), &RIMMED).frame(0.0);
    let settings = order();
    for (keys, outer, within) in [
        (&main, "app", &["list", "details", "status-bar"][..]),
        (&settings, "settings-sheet", &["themes-card"]),
        (&settings, "themes-card", &["themes-card-0"]),
    ] {
        // The first view alone: the next one's come after it.
        let at = |key: &str| keys.iter().position(|k| k == key).unwrap_or_else(|| panic!("{key} in {keys:?}"));
        assert!(within.iter().all(|key| at(key) < at(outer)), "{outer}: {keys:?}");
    }
}

#[test]
fn a_style_drawing_around_its_backgrounds_moves_nothing() {
    for name in ["thieves-details", "thieves-lost"] {
        let [phantom, rimmed] =
            [&PHANTOM as &'static dyn AppStyle, &RIMMED].map(|style| places(&mut main_window(scene(MAIN, name), style)));
        assert_eq!(phantom, rimmed, "{name}");
    }
    for name in ["thieves-settings-appearance", "settings-network"] {
        let [phantom, rimmed] =
            [&PHANTOM as &'static dyn AppStyle, &RIMMED].map(|style| places(&mut settings_window(scene(SETTINGS, name), style)));
        assert_eq!(phantom, rimmed, "{name}");
    }
}

/// A panel on a window that counts its presses.
struct Window {
    ui: Ui,
    place: PanelPlace,
    bleeds: bool,
    presses: Cell<u32>,
}

const AT: (f32, f32) = (40.0, 40.0);
const SIZE: (f32, f32) = (200.0, 120.0);

fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
    let panel = s.ui.panel("panel", s.place, s.bleeds, |_| el().size(SIZE.0, SIZE.1));
    let panel = el().absolute(AT.0, AT.1).w(SIZE.0).child(panel);
    el().key("root").w_full().h_full().on_press(|s: &mut Window| s.presses.set(s.presses.get() + 1)).child(panel)
}

#[test]
fn in_every_style_a_panel_covers_its_box_and_takes_no_pointer() {
    for style in every_style().chain([&RIMMED as &'static dyn AppStyle]) {
        for (place, bleeds) in [PanelPlace::Above, PanelPlace::Below].into_iter().flat_map(|place| [(place, false), (place, true)]) {
            let at = format!("{}, {place:?}, bleeds {bleeds}", style.id());
            let ui = Look::build(&ThemeHalf::defaults(style)).ui;
            let round = ui.tokens().radius.md.ceil();
            let window = Window { ui, place, bleeds, presses: Cell::new(0) };
            let mut rt = Runtime::new(window, view, (280.0, 200.0), Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            settle(&mut rt);
            let pixels = rt.capture_subtree_pixels("root").expect("the window draws on the CPU");
            let opaque = |x: f32, y: f32| pixels.rgba()[(y as usize * pixels.size().0 as usize + x as usize) * 4 + 3] == 255;
            let (right, bottom) = (AT.0 + SIZE.0, AT.1 + SIZE.1);
            // Persona 3 Reload's lists lie open on the window, and their details let a little of it through (#12). Jose's shop has
            // its night behind smoke (#1324).
            let open = crate::style::reload::BOTH.iter().any(|both| both.id() == style.id()) || style.id() == JOSE.id();
            let mut y = if open { bottom } else { AT.1 };
            while y < bottom {
                // The corners may be cut.
                let inset = if y < AT.1 + round || y >= bottom - round { round } else { 0.0 };
                let mut x = AT.0 + inset;
                while x < right - inset {
                    assert!(opaque(x, y), "{at}: the window shows through at {x}, {y}");
                    x += 1.0;
                }
                y += 1.0;
            }
            // On it, and where a rim or a shadow would be: the window's.
            let middle = (AT.0 + SIZE.0 / 2.0, AT.1 + SIZE.1 / 2.0);
            let points = [middle, (AT.0 - 4.0, middle.1), (right + 4.0, middle.1), (middle.0, AT.1 - 4.0), (middle.0, bottom + 4.0)];
            for (n, (x, y)) in points.into_iter().enumerate() {
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(0.1);
                assert_eq!(rt.state.presses.get(), n as u32 + 1, "{at}: a press at {x}, {y} is the window's");
            }
        }
    }
}

/// Phantom with a room between a card's rows and under the toolbar, and a taller divider.
struct Roomy;

static ROOMY: Roomy = Roomy;

const CARD_GAP: f32 = 9.0;
const DIVIDER: f32 = 20.0;
const UNDER_TOOLBAR: f32 = 4.0;

impl AppStyle for Roomy {}

impl Style for Roomy {
    fn id(&self) -> &'static str {
        "roomy"
    }
    fn name(&self) -> &'static str {
        "Roomy"
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let mut built = PHANTOM.build(settings, parent);
        built.spacing.card_rows = CardRows::Gap(CARD_GAP);
        built.spacing.divider = DIVIDER;
        built.spacing.under_toolbar = UNDER_TOOLBAR;
        built
    }
}

/// A style's room between a card's rows is between each two of them, and nothing else moves in a row.
#[test]
fn a_styles_card_gap_sets_its_rows_apart() {
    let rows = |style: &'static dyn AppStyle| -> Vec<[f32; 4]> {
        let mut rt = settings_window(scene(SETTINGS, "settings-network"), style);
        rt.frame(0.0);
        settle(&mut rt);
        let elements = rt.elements();
        let card = elements.iter().position(|e| e.key.as_deref() == Some("service-card") && !e.exiting).expect("the card");
        // Its rows are as wide as it, taller than its padding.
        let mut rows: Vec<_> =
            elements.iter().filter(|e| e.parent == Some(card) && !e.exiting && e.rect[3] > 20.0).map(|e| e.rect).collect();
        rows.sort_by(|a, b| a[1].total_cmp(&b[1]));
        rows
    };
    let (touching, apart) = (rows(&PHANTOM), rows(&ROOMY));
    assert!(touching.len() > 1 && touching.len() == apart.len(), "{touching:?} {apart:?}");
    let gaps = |rows: &[[f32; 4]]| -> Vec<f32> { rows.windows(2).map(|w| w[1][1] - w[0][1] - w[0][3]).collect() };
    assert!(gaps(&touching).iter().all(|g| (g - 1.0).abs() < 0.01), "a hairline between them: {:?}", gaps(&touching));
    assert!(gaps(&apart).iter().all(|g| (g - CARD_GAP).abs() < 0.01), "{:?}", gaps(&apart));
    for (a, b) in touching.iter().zip(&apart) {
        assert_eq!((a[0], a[2], a[3]), (b[0], b[2], b[3]));
    }
}

/// In a theme's editor with another style in each half, a row's look draws the row's background, and nothing in the
/// row lies over it: a fill as wide as the row would hide the frame of a plate (#1503).
#[test]
fn nothing_covers_a_rows_background_in_a_themes_editor() {
    for (half, side) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        let mut s = SettingsWindow::detached();
        scene(SETTINGS, "settings-appearance")(&mut s);
        s.looks.borrow_mut().set(half, ThemeHalf::defaults(&THIEVES));
        crate::model::settings::themes::edit_active(&mut s);
        let mut rt = Runtime::new(s, crate::views::settings::view, crate::SETTINGS_SIZE, Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(crate::settings_poll);
        rt.frame(0.0);
        settle(&mut rt);
        let elements = rt.elements();
        let card = elements.iter().position(|e| e.key.as_deref() == Some(&format!("edit-card-{side}")) && !e.exiting).expect("the card");
        let rows: Vec<_> = (0..elements.len()).filter(|i| elements[*i].parent == Some(card) && elements[*i].rect[3] > 20.0).collect();
        assert!(rows.len() >= 3, "{side}: its heading, Style and Power saving, of {}", rows.len());
        for row in rows {
            let inside = |mut i: usize| {
                while let Some(up) = elements[i].parent {
                    if up == row {
                        return true;
                    }
                    i = up;
                }
                false
            };
            for (i, e) in elements.iter().enumerate() {
                let covers = e.fill.a > 0.0 && e.rect[2] > elements[row].rect[2] / 2.0;
                assert!(!(covers && inside(i)), "{side}: {} lies over its row's background", e.path);
            }
        }
    }
}

/// Phantom whose rows under a head step in.
struct Hanging;

static HANGING: Hanging = Hanging;

const UNDER: Sides = Sides { left: 30.0, top: 6.0, right: 10.0, bottom: 4.0 };

impl AppStyle for Hanging {}

impl Style for Hanging {
    fn id(&self) -> &'static str {
        "hanging"
    }
    fn name(&self) -> &'static str {
        "Hanging"
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let mut built = RIMMED.build(settings, parent);
        built.spacing.card_rows = CardRows::Gap(CARD_GAP);
        built.spacing.under_head = Some(UNDER);
        built
    }
}

/// The rows under a head row step in and touch, and are told their places. The head, a card of one row and rows that are
/// equals are as without.
#[test]
fn only_the_rows_under_a_head_step_in() {
    let mut rt = settings_window(scene(SETTINGS, "thieves-settings-themes"), &HANGING);
    let told = drawn(&mut rt);
    let backing = |key: &str| told.get(key).unwrap_or_else(|| panic!("{key}")).0;
    assert_eq!(backing("themes-card-0"), Backing::Row);
    for (i, first, last) in [(1, true, false), (2, false, false), (3, false, true)] {
        assert_eq!(backing(&format!("themes-card-{i}")), Backing::UnderHead { first, last });
    }
    assert_eq!(backing("app-icon-card-0"), Backing::Row);
    // Each line's box, and its row's.
    let elements = rt.elements();
    let rows: Vec<_> = ["look_preset", "preset-0", "preset-1", "preset-2"]
        .map(|key| {
            let line = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
            (line.rect, elements[line.parent.expect("a row")].rect)
        })
        .to_vec();
    let head = rows[0].0;
    for (i, pair) in rows.windows(2).enumerate() {
        assert_eq!(pair[0].1[1] + pair[0].1[3], pair[1].1[1], "rows {i} and {} touch", i + 1);
        let line = pair[1].0;
        assert_eq!((line[0], line[2]), (head[0] + UNDER.left, head[2] - UNDER.left - UNDER.right));
        let (over, under) = (if i == 0 { UNDER.top } else { 0.0 }, if i == 2 { UNDER.bottom } else { 0.0 });
        assert_eq!((pair[1].1[3], line[1] - pair[1].1[1]), (line[3] + over + under, over));
    }
    let [equals, without] =
        [&HANGING as &'static dyn AppStyle, &ROOMY].map(|style| places(&mut settings_window(scene(SETTINGS, "settings-network"), style)));
    assert_eq!(equals, without, "rows that are equals");
}

/// The pane is laid out with the style's divider: the list, the divider and the pane fill the body, which starts
/// the style's room under the toolbar.
#[test]
fn a_styles_divider_is_the_one_the_pane_leaves_room_for() {
    let mut rt = main_window(scene(MAIN, "thieves-details"), &ROOMY);
    rt.frame(0.0);
    settle(&mut rt);
    // What the first layout measured, the next build lays out with.
    settle(&mut rt);
    let rect =
        |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key}")).rect;
    let (body, list, divider, pane) = (rect("body"), rect("list"), rect("divider"), rect("details"));
    assert_eq!(divider[3], DIVIDER);
    assert!((list[3] + divider[3] + pane[3] - body[3]).abs() < 0.5, "{list:?} {divider:?} {pane:?} in {body:?}");
    let toolbar = rect("toolbar");
    assert_eq!((toolbar[1] + toolbar[3] + UNDER_TOOLBAR, body[1]), (list[1], list[1]), "the room under the toolbar");
    assert!(list[3] >= crate::model::layout::LIST_MIN - 0.01, "the list keeps its least: {list:?}");
}

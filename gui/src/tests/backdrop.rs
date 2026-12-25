//! The Backdrop slot (design/ui-kit.md §2, part 1): both windows draw every background through it, a
//! style that draws around an element moves nothing, and a panel covers its box.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use rune::{El, Env, Runtime, el};

use super::grounds::{main_window, settings_window};
use super::settle;
use super::wired::every_style;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::setting::{Setting, Values};
use crate::style::{Built, Look, Style, ThemeHalf, phantom::PHANTOM};
use crate::ui::{BackdropData, Backing, Ground, Ui, WindowPlace};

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

impl Style for Rimmed {
    fn id(&self) -> &'static str {
        "rimmed"
    }
    fn name(&self) -> &'static str {
        "Rimmed"
    }
    fn parent(&self) -> Option<&'static dyn Style> {
        Some(&PHANTOM)
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values) -> Built {
        let mut built = PHANTOM.build(settings);
        built.blocks.backdrop = Some(std::rc::Rc::new(rim));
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
    assert_eq!(of(&main, "list"), (Backing::Panel, Ground::Panel));
    assert_eq!(of(&main, "details"), (Backing::Panel, Ground::Panel));
    let settings = drawn(&mut settings_window(scene(SETTINGS, "thieves-settings-appearance"), &RIMMED));
    assert_eq!(of(&settings, "settings-sheet"), (Backing::Window(WindowPlace::Settings), Ground::Main));
    for card in ["themes-card", "app-icon-card", "zoom-card"] {
        assert_eq!(of(&settings, card), (Backing::Card, Ground::Panel));
        assert_eq!(of(&settings, &format!("{card}-0")), (Backing::Row, Ground::Panel));
    }
}

#[test]
fn a_style_drawing_around_its_backgrounds_moves_nothing() {
    for name in ["thieves-details", "thieves-lost"] {
        let [phantom, rimmed] = [&PHANTOM as &'static dyn Style, &RIMMED].map(|style| places(&mut main_window(scene(MAIN, name), style)));
        assert_eq!(phantom, rimmed, "{name}");
    }
    for name in ["thieves-settings-appearance", "settings-network"] {
        let [phantom, rimmed] =
            [&PHANTOM as &'static dyn Style, &RIMMED].map(|style| places(&mut settings_window(scene(SETTINGS, name), style)));
        assert_eq!(phantom, rimmed, "{name}");
    }
}

/// A panel on a window that counts its presses.
struct Window {
    ui: Ui,
    bleeds: bool,
    presses: Cell<u32>,
}

const AT: (f32, f32) = (40.0, 40.0);
const SIZE: (f32, f32) = (200.0, 120.0);

fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
    let panel = s.ui.panel("panel", s.bleeds, |_| el().size(SIZE.0, SIZE.1));
    let panel = el().absolute(AT.0, AT.1).w(SIZE.0).child(panel);
    el().key("root").w_full().h_full().on_press(|s: &mut Window| s.presses.set(s.presses.get() + 1)).child(panel)
}

#[test]
fn in_every_style_a_panel_covers_its_box_and_takes_no_pointer() {
    for style in every_style().chain([&RIMMED as &'static dyn Style]) {
        for bleeds in [false, true] {
            let at = format!("{}, bleeds {bleeds}", style.id());
            let ui = Look::build(&ThemeHalf::defaults(style)).ui;
            let round = ui.tokens().radius.md.ceil();
            let window = Window { ui, bleeds, presses: Cell::new(0) };
            let mut rt = Runtime::new(window, view, (280.0, 200.0), Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            settle(&mut rt);
            let pixels = rt.capture_subtree_pixels("root").expect("the window draws on the CPU");
            let opaque = |x: f32, y: f32| pixels.rgba()[(y as usize * pixels.size().0 as usize + x as usize) * 4 + 3] == 255;
            let (right, bottom) = (AT.0 + SIZE.0, AT.1 + SIZE.1);
            let mut y = AT.1;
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

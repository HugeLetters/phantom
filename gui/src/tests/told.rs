//! What a style isn't left to know by itself (#1552): the kit sees to it, or tells it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{Color, El, ElementInfo, el};

use super::grounds::{main_window, settings_window};
use super::lengths::{Altered, scene, shown};
use crate::model::Phantom;
use crate::scenes::{MAIN, SETTINGS};
use crate::style::phantom::PHANTOM;
use crate::style::setting::Values;
use crate::style::thieves::THIEVES;
use crate::style::{Built, Look, Style, ThemeHalf};
use crate::ui::warning::{WarningData, Warns};
use crate::ui::wiring::WIRED;
use crate::ui::{
    Backdrop, BackdropData, Backing, ButtonData, ButtonWiring, Float, Ground, HighlightData, HighlightWiring, PaletteParts, PictureData,
    ScrimData, Shape, Size, SpeedData, StatusData, StatusDot, Surface, Ui, Way,
};

/// A table row's own button and one in a line of text are no Tab stops, and a row's has a little room round it,
/// however a style's slot wires what it draws.
#[test]
fn a_style_neednt_know_which_buttons_take_no_focus() {
    static LEFT: Altered = Altered(|b| b.blocks.button = Rc::new(|_: &Ui, _: &ButtonData, _: &ButtonWiring| el().size(12.0, 12.0)));
    static ATTACHED: Altered =
        Altered(|b| b.blocks.button = Rc::new(|_: &Ui, _: &ButtonData, wiring: &ButtonWiring| wiring.attach(el().size(12.0, 12.0))));
    static KITS: Altered = Altered(|b| {
        let draw = |ui: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
            let button = rune_kit::Button::new("·").disabled(b.flags.disabled).on_press(wiring.on_press::<Phantom>());
            wiring.hand_over(button.build(ui.tokens()))
        };
        b.blocks.button = Rc::new(draw);
    });
    let looks: [(&str, &'static dyn Style); 4] = [("phantom", &PHANTOM), ("left", &LEFT), ("attached", &ATTACHED), ("a kit's", &KITS)];
    for (how, style) in looks {
        for (name, key) in [("demo", "toggle-button-"), ("folders-b", "folders-crumb-")] {
            let rt = shown(main_window(scene(MAIN, name), style));
            let elements = rt.elements();
            let wired = |key: &str| -> Vec<bool> {
                let wired = elements.iter().filter(|e| !e.exiting && e.test_id.as_deref() == Some(WIRED) && e.path.contains(key));
                wired.map(|e| e.focusable).collect()
            };
            let focusable = wired(key);
            assert!(!focusable.is_empty() && !focusable.contains(&true), "{how}: {key} {focusable:?}");
            if name == "demo" {
                assert_eq!(wired("add-file"), [true], "{how}: any other takes it");
            }
        }
        let rt = shown(main_window(scene(MAIN, "demo"), style));
        let toggles = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("toggle-button-")));
        assert!(toggles.map(|e| e.margin).all(|m| m == [1.0; 4]), "{how}");
    }
}

/// The key of the element `e` is right under.
fn under<'a>(elements: &'a [ElementInfo], e: &ElementInfo) -> Option<&'a str> {
    e.parent.and_then(|at| elements[at].key.as_deref())
}

/// A row's own button, a chip and a list's picture say how big they are, and the kit keys them: a style that draws only
/// boxes of those sizes has each where Phantom has it.
#[test]
fn a_style_is_told_the_sizes_a_place_keeps() {
    static BOXES: Altered = Altered(|b| {
        let button = |_: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
            let size = match (b.size, b.picture) {
                (Size::InRow(size), _) => size,
                (_, Some(picture)) => [picture.side; 2],
                _ => [40.0, 20.0],
            };
            wiring.attach(el().size(size[0], size[1]))
        };
        b.blocks.button = Rc::new(button);
        b.blocks.picture = Rc::new(|_: &Ui, d: &PictureData| el().size(d.side.unwrap_or(24.0), d.side.unwrap_or(24.0)));
    });
    let toggles = |style| {
        let rt = shown(main_window(scene(MAIN, "demo"), style));
        let toggles = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("toggle-button-")));
        toggles.map(|e| e.rect).collect::<Vec<_>>()
    };
    let sheet = |style| {
        let rt = shown(settings_window(scene(SETTINGS, "settings-icons"), style));
        let elements = rt.elements();
        let of = |is: &dyn Fn(&ElementInfo) -> bool| elements.iter().filter(|e| !e.exiting && is(e)).map(|e| e.rect).collect::<Vec<_>>();
        let chip = |e: &ElementInfo| {
            e.test_id.as_deref() == Some(WIRED) && under(&elements, e).is_some_and(|k| k.starts_with("icon-") && k.ends_with("-both"))
        };
        [of(&|e| e.key.as_deref() == Some("picture")), of(&chip), of(&|e| e.key.as_deref() == Some("app-icon-preview"))]
    };
    let (phantoms, boxes) = (toggles(&PHANTOM), toggles(&BOXES));
    assert!(phantoms.len() > 3 && phantoms == boxes, "{phantoms:?}, {boxes:?}");
    let ([pictures, chips, small], [own_pictures, own_chips, own_small]) = (sheet(&PHANTOM), sheet(&BOXES));
    assert!(pictures.len() > 8 && pictures == own_pictures, "{pictures:?}, {own_pictures:?}");
    assert!(chips.len() > 3 && chips == own_chips, "{chips:?}, {own_chips:?}");
    assert_eq!([small.len(), own_small.len()], [1, 1]);
}

/// The scrim covers the window, under its dialog, by the kit's own hand: a style only fills it.
#[test]
fn a_style_neednt_know_what_the_scrim_is_found_by() {
    static PLAIN: Altered = Altered(|b| {
        let scrim = |_: &Ui, _: &ScrimData| el().fill(Color::BLACK);
        b.blocks.surface = Surface { scrim: Rc::new(scrim), ..crate::style::phantom::built(true).blocks.surface };
    });
    for style in [&PHANTOM as &'static dyn Style, &PLAIN] {
        let rt = shown(main_window(scene(MAIN, "clash"), style));
        let elements = rt.elements();
        let at =
            |key: &str| elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let (scrim, dialog) = (at("modal-scrim"), at("clash-dialog"));
        assert!(scrim < dialog, "{}: under it", style.id());
        assert_eq!(elements[scrim].rect, [0.0, 0.0, 960.0, 600.0], "{}: over the window", style.id());
    }
}

thread_local!(static DOTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });

/// The status bar keeps the room the look's mark says it takes, and tells the mark its key.
#[test]
fn the_bar_makes_room_for_the_mark_a_style_draws() {
    fn wide(width: f32) -> StatusDot {
        let draw = move |_: &Ui, d: &StatusData| {
            DOTS.with(|dots| dots.borrow_mut().push(d.key.to_owned()));
            el().size(width, 7.0)
        };
        StatusDot { draw: Rc::new(draw), width }
    }
    static NARROW: Altered = Altered(|b| b.blocks.status_dot = wide(7.0));
    static WIDE: Altered = Altered(|b| b.blocks.status_dot = wide(67.0));
    // The narrowest bar that shows the totals beside its notice.
    let least = |style| {
        let mut rt = shown(main_window(scene(MAIN, "clashes"), style));
        let dot = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("status-dot")).expect("the dot").rect;
        let shows = |rt: &mut rune::Runtime<Phantom>, width: u16| {
            rt.set_viewport((f32::from(width), 600.0), 1.0);
            rt.frame(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("totals") && e.rect[2] > 0.0)
        };
        let least = (200..1200).find(|width| shows(&mut rt, *width)).expect("room for them");
        (least, dot[2])
    };
    let [phantom, narrow, wide] = [&PHANTOM as &'static dyn Style, &NARROW, &WIDE].map(least);
    assert_eq!((phantom, narrow.1), (narrow, 7.0));
    assert_eq!(wide, (narrow.0 + 60, 67.0));
    assert!(DOTS.with(|dots| dots.borrow().iter().all(|key| key == "status-dot")));
}

thread_local!(static TAIL: Cell<f32> = const { Cell::new(0.0) });

/// A popover's tail is where its opener says, in either look: none has a place of its own for it.
#[test]
fn a_popovers_tail_points_where_its_told() {
    fn moved(b: &mut Built, own: Backdrop) {
        let draw = own.draw.clone();
        let draw = move |ui: &Ui, d: &BackdropData, el: El| {
            let backing = match d.backing {
                Backing::Float(Float::Popover { tail: Some(at) }) => Backing::Float(Float::Popover { tail: Some(at + TAIL.get()) }),
                other => other,
            };
            draw(ui, &BackdropData { backing, ..*d }, el)
        };
        b.blocks.backdrop = Backdrop { draw: Rc::new(draw), ..own };
    }
    static PLAIN: Altered = Altered(|b| moved(b, crate::style::phantom::built(true).blocks.backdrop));
    static TORN: Altered = Altered(|b| moved(b, ThemeHalf::defaults(&THIEVES).build().blocks.backdrop));
    for (style, name) in [(&PLAIN as &'static dyn Style, "phantom"), (&TORN, "thieves")] {
        let picture = |by: f32| {
            TAIL.set(by);
            let mut rt = main_window(scene(MAIN, "notice-named-lone-open"), style);
            rt.set_system_reduced_motion(true);
            let mut rt = shown(rt);
            let image = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
            (image.size().0 as usize, image.rgba().to_vec())
        };
        let pictures = [0.0, 60.0, 120.0].map(picture);
        // The middle of the columns where two differ: halfway between their two tails.
        let between = |a: &(usize, Vec<u8>), b: &(usize, Vec<u8>)| {
            let differ = a.1.chunks(4).zip(b.1.chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i % a.0);
            let (from, to) = differ.fold((usize::MAX, 0), |(from, to), x| (from.min(x), to.max(x)));
            assert!(from < to, "{name}: nothing moved");
            (from + to) as f32 / 2.0
        };
        let [first, second] = [between(&pictures[0], &pictures[1]), between(&pictures[1], &pictures[2])];
        // A torn sheet's edge hides a little of a tail here and there.
        assert!((second - first - 60.0).abs() <= 6.0, "{name}: from {first} to {second}");
    }
}

/// Phantom Thieves stands on what the app hands in, and asks for it dark: what it doesn't set, and the cases its speed and
/// its warning sign leave to their parent, are that one's, whichever it is.
#[test]
fn a_style_builds_on_the_look_its_handed() {
    thread_local!(static ASKED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });
    fn parent(dark: bool) -> Built {
        ASKED.with_borrow_mut(|asked| asked.push(format!("dark: {dark}")));
        let mut built = crate::style::phantom::built(dark);
        built.app_icon = "the parent's";
        built.spacing.s1 = 3.0;
        built.blocks.speed = Rc::new(|_, d| {
            ASKED.with_borrow_mut(|asked| asked.push(format!("speed {}", d.words())));
            el()
        });
        built.blocks.warning_sign = Rc::new(|_, d| {
            ASKED.with_borrow_mut(|asked| asked.push(format!("sign {:?}", d.warns)));
            el()
        });
        built
    }
    let built = THIEVES.build(&Values::defaults(THIEVES.settings()), parent);
    assert_eq!(ASKED.take(), ["dark: true"]);
    assert_eq!((built.app_icon, built.spacing.s1), ("the parent's", 3.0));
    let ui = Look::build(&ThemeHalf::defaults(&THIEVES)).ui;
    let (speed, sign) = (built.blocks.speed, built.blocks.warning_sign);
    for (ground, value) in [(Ground::Panel, Some("1 MiB/s")), (Ground::Panel, None), (Ground::Chosen, Some("2 MiB/s"))] {
        speed(&ui.on(ground), &SpeedData { key: "1", way: Way::Down, value, finer: None });
    }
    for warns in [Warns::Status, Warns::Line, Warns::Notice] {
        sign(&ui, &WarningData { key: "sign", warns, size: 14.0 });
    }
    assert_eq!(ASKED.take(), ["speed –", "speed 2 MiB/s", "sign Line", "sign Notice"]);
}

/// A highlight's key and shape, and whether it's in a grid, vacant, and lit by the focus.
type Lit = (String, Shape, bool, bool, bool);

thread_local!(static LIT: RefCell<Vec<Lit>> = const { RefCell::new(Vec::new()) });

/// A highlight's slot is told what kind of a list it's in, and never which screen: the App icon list is a grid with a
/// place for one more, a menu's rows are lit by the focus, and the palette's aren't.
#[test]
fn a_style_is_told_what_kind_of_a_list_a_highlight_is_in() {
    static TOLD: Altered = Altered(|b| {
        b.blocks.highlight = Rc::new(|_: &Ui, h: &HighlightData, content: El, _: &HighlightWiring| {
            LIT.with_borrow_mut(|lit| lit.push((h.key.to_owned(), h.shape, h.index.is_none(), h.vacant, h.lit_by_focus)));
            content
        });
    });
    shown(settings_window(scene(SETTINGS, "settings-icons"), &TOLD));
    let (tiles, others): (Vec<_>, Vec<_>) = LIT.take().into_iter().partition(|(_, shape, grid, ..)| *shape == Shape::Row && *grid);
    assert!(tiles.iter().any(|(.., vacant, _)| !vacant) && others.iter().all(|(.., vacant, _)| !vacant), "{tiles:?}, {others:?}");
    let vacant: std::collections::BTreeSet<_> = tiles.iter().filter(|(.., vacant, _)| *vacant).map(|(key, ..)| key.as_str()).collect();
    assert_eq!(vacant.len(), 1, "{vacant:?}");
    for (name, by_focus) in [("row-menu", true), ("thieves-palette", false)] {
        shown(main_window(scene(MAIN, name), &TOLD));
        let items: Vec<_> = LIT.take().into_iter().filter(|(_, shape, ..)| *shape == Shape::Item).collect();
        assert!(!items.is_empty() && items.iter().all(|(.., lit)| *lit == by_focus), "{name}: {items:?}");
    }
}

/// The palette comes to a style in its parts, so one that moves them apart counts nothing in it: this one has the search
/// row under the rows.
#[test]
fn a_style_is_handed_the_palettes_parts() {
    thread_local!(static HEIGHTS: RefCell<Vec<Option<f32>>> = const { RefCell::new(Vec::new()) });
    static TURNED: Altered = Altered(|b| {
        let own = crate::style::phantom::built(true).blocks.backdrop;
        let draw = own.draw.clone();
        let draw = move |ui: &Ui, d: &BackdropData, el: El| {
            if d.backing != Backing::Float(Float::Palette) {
                return draw(ui, d, el);
            }
            let PaletteParts { frame, search, rows, height } = PaletteParts::of(el);
            HEIGHTS.with_borrow_mut(|heights| heights.push(height));
            frame.child(rows).child(search)
        };
        b.blocks.backdrop = Backdrop { draw: Rc::new(draw), ..own };
    });
    let rects = |style| {
        let elements = shown(main_window(scene(MAIN, "thieves-palette"), style)).elements();
        ["palette-panel", "palette-field", "rows"].map(|key| {
            let within = |e: &&ElementInfo| !e.exiting && e.key.as_deref() == Some(key) && e.path.contains("palette-panel");
            elements.iter().find(within).unwrap_or_else(|| panic!("no {key}")).rect
        })
    };
    let ([_, field, rows], [panel, turned_field, turned_rows]) = (rects(&PHANTOM), rects(&TURNED));
    assert!(field[1] < rows[1] && turned_field[1] > turned_rows[1], "{field:?} {rows:?}, {turned_field:?} {turned_rows:?}");
    let heights = HEIGHTS.take();
    assert_eq!((heights[0], *heights.last().expect("drawn")), (None, Some(panel[3])));
}

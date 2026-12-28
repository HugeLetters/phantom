//! What a style isn't left to know by itself (#1552): the kit sees to it, or tells it.

use std::rc::Rc;

use rune::{Color, ElementInfo, el};

use super::grounds::{main_window, settings_window};
use super::lengths::{Altered, scene, shown};
use crate::model::Phantom;
use crate::scenes::{MAIN, SETTINGS};
use crate::style::Style;
use crate::style::phantom::PHANTOM;
use crate::ui::wiring::WIRED;
use crate::ui::{ButtonData, ButtonWiring, PictureData, ScrimData, Size, Surface, Ui};

/// A table row's own button and one in a line of text are no Tab stops, and a row's has a little room round it,
/// however a style's slot wires what it draws.
#[test]
fn a_style_neednt_know_which_buttons_take_no_focus() {
    static LEFT: Altered = Altered(|b| b.blocks.button = Some(Rc::new(|_: &Ui, _: &ButtonData, _: &ButtonWiring| el().size(12.0, 12.0))));
    static ATTACHED: Altered =
        Altered(|b| b.blocks.button = Some(Rc::new(|_: &Ui, _: &ButtonData, wiring: &ButtonWiring| wiring.attach(el().size(12.0, 12.0)))));
    static KITS: Altered = Altered(|b| {
        let draw = |ui: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
            let button = rune_kit::Button::new("·").disabled(b.flags.disabled).on_press(wiring.on_press::<Phantom>());
            wiring.hand_over(button.build(ui.tokens()))
        };
        b.blocks.button = Some(Rc::new(draw));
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
        b.blocks.button = Some(Rc::new(button));
        b.blocks.picture = Some(Rc::new(|_: &Ui, d: &PictureData| el().size(d.side.unwrap_or(24.0), d.side.unwrap_or(24.0))));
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
        b.blocks.surface = Some(Surface { scrim: Rc::new(scrim), ..Surface::phantom() });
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

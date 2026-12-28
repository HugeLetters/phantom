//! What a style isn't left to know by itself (#1552): the kit sees to it, or tells it.

use std::rc::Rc;

use rune::el;

use super::grounds::main_window;
use super::lengths::{Altered, scene, shown};
use crate::model::Phantom;
use crate::scenes::MAIN;
use crate::style::Style;
use crate::style::phantom::PHANTOM;
use crate::ui::wiring::WIRED;
use crate::ui::{ButtonData, ButtonWiring, Ui};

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

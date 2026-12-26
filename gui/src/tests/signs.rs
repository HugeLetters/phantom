//! Signs in the app's words are icons (#1434): none is drawn as a letter, whatever font would have it, and what
//! a screen reader hears of them is as it was. Every scene is held to it in Phantom's look by
//! `tests::grounds`; here are the places they're in, in Phantom Thieves.

use rune::Runtime;

use super::grounds::{main_window, settings_window};
use super::*;
use crate::scenes::{MAIN, SETTINGS};
use crate::style::Style;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::THIEVES;

/// What `rt`'s window has as letters that's a sign.
fn written<S: 'static>(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).filter(|t| crate::ui::has_sign(t)).collect()
}

/// The names of `rt`'s elements for a screen reader that have a sign.
fn heard<S: 'static>(rt: &Runtime<S>) -> Vec<String> {
    let mut said: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.label).collect();
    said.retain(|t| crate::ui::has_sign(t));
    said.dedup();
    said
}

fn main_scene(name: &str, style: &'static dyn Style) -> Runtime<Phantom> {
    let (_, set) = MAIN.iter().find(|(scene, _)| *scene == name).expect("the scene");
    let mut rt = main_window(*set, style);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

#[test]
fn a_sign_is_an_icon_and_is_heard_as_it_was() {
    for style in [&PHANTOM as &'static dyn Style, &THIEVES] {
        for (scene, says) in
            [("demo", "↓ "), ("place-folders", ""), ("notices", ""), ("notice-rename-clash", " → "), ("palette-q-appe", "Appearance")]
        {
            let rt = main_scene(scene, style);
            assert_eq!(written(&rt), Vec::<String>::new(), "{scene} in {}", style.id());
            if !says.is_empty() {
                assert!(rt.elements().iter().any(|e| e.label.as_deref().is_some_and(|l| l.contains(says))), "{scene}: {:?}", heard(&rt));
            }
        }
        for name in ["settings-palette", "settings-icons"] {
            let (_, set) = SETTINGS.iter().find(|(scene, _)| *scene == name).expect("the scene");
            let mut rt = settings_window(*set, style);
            rt.frame(0.0);
            settle(&mut rt);
            assert_eq!(written(&rt), Vec::<String>::new(), "{name} in {}", style.id());
        }
    }
}

/// The totals take a line as tall as they did, and their words the same room but for the arrows.
#[test]
fn the_totals_are_heard_whole() {
    for style in [&PHANTOM as &'static dyn Style, &THIEVES] {
        let rt = main_scene("demo", style);
        let totals = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("totals")).expect("the totals");
        let said = totals.label.expect("a name");
        assert!(said.starts_with("↓ ") && said.contains(" · ↑ "), "{said:?}");
        assert_eq!(rt.elements().iter().filter(|e| e.path.starts_with(&totals.path) && e.key.as_deref() == Some("sign")).count(), 2);
    }
}

//! Signs in the app's words are icons (#1434): none is drawn as a letter, whatever font would have it, and what
//! a screen reader hears of them is as it was. Every scene is held to it in Phantom's look by
//! `tests::grounds`; here are the places they're in, in Phantom Thieves.

use rune::Runtime;

use super::grounds::{main_window, settings_window};
use super::*;
use crate::menu::{Menu, Open};
use crate::notice::Notice;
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

fn scene(name: &str) -> fn(&mut Phantom) {
    MAIN.iter().find(|(scene, _)| *scene == name).expect("the scene").1
}

/// A Rename's "old → new", the notices open on it.
fn renamed(s: &mut Phantom) {
    scene("demo")(s);
    let names = client::display::changed("Big Buck Bunny (2008)", "Big Buck Bunny");
    s.bar.tell(Notice::new("Renamed").with_names(names));
    s.bar.press();
}

/// Edit ▸ Undo of the band's menu, naming a change from one value to another: a menu item with a sign.
fn undo_in_menu(s: &mut Phantom) {
    scene("band-linux")(s);
    crate::changes::app_changed(s, crate::changes::Was::Icon(None, "App icon: Follow theme → Memento Mori".into()));
    s.menu = Menu::Open(Open::Main);
    s.screen.main_menu = crate::views::main_menu::Subs::at("Edit");
}

fn shown(set: fn(&mut Phantom), style: &'static dyn Style) -> Runtime<Phantom> {
    let mut rt = main_window(set, style);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// A place with a sign: its name, what sets it up, and what of its sign is heard ("": not named).
type Place = (&'static str, fn(&mut Phantom), &'static str);

#[test]
fn a_sign_is_an_icon_and_is_heard_as_it_was() {
    for style in [&PHANTOM as &'static dyn Style, &THIEVES] {
        let places: [Place; 5] = [
            ("the totals", scene("demo"), "↓ "),
            ("the folder browser", scene("place-folders"), ""),
            ("a rename's notice", renamed, " → "),
            ("a menu item", undo_in_menu, " → "),
            ("the palette", scene("palette-q-appe"), ""),
        ];
        for (place, set, says) in places {
            let rt = shown(set, style);
            assert_eq!(written(&rt), Vec::<String>::new(), "{place} in {}", style.id());
            assert!(says.is_empty() || heard(&rt).iter().any(|l| l.contains(says)), "{place} in {}: {:?}", style.id(), heard(&rt));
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
        let rt = shown(scene("demo"), style);
        let totals = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("totals")).expect("the totals");
        let said = totals.label.expect("a name");
        assert!(said.starts_with("↓ ") && said.contains(" · ↑ "), "{said:?}");
        assert_eq!(rt.elements().iter().filter(|e| e.path.starts_with(&totals.path) && e.key.as_deref() == Some("sign")).count(), 2);
    }
}

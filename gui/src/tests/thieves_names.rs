//! Phantom Thieves' Names setting ([SPEC: Names](../../../design/persona5/SPEC.md#names)): the letters, widths
//! and cuts of each choice, and what keeps its letters whatever it says.

use rune::Runtime;

use super::thieves_text::miscut;
use super::wired::in_style_with;
use super::*;
use crate::model::Phantom;
use crate::style::setting::{Value, Values};
use crate::style::theme::Appearance;
use crate::style::thieves::{NAMES, THIEVES};
use crate::style::{Look, Style, ThemeHalf};
use crate::ui::{Cut, Ground, Role, Ui};

const CHOICES: [&str; 3] = ["ransom", "inverted", "plain"];
const LONG: &str = "The Long Way Home (2011) Complete Series [1080p BluRay x265]";

fn half(names: &'static str) -> ThemeHalf {
    let mut settings = Values::defaults(THIEVES.settings());
    assert!(settings.set(NAMES, Value::Choice(names)));
    ThemeHalf { style: &THIEVES, settings }
}

fn ui(names: &'static str) -> Ui {
    Look::build(&half(names)).ui
}

/// The demo's long name, chosen, so the list and the details pane both show it.
fn shown(names: &'static str) -> Runtime<Phantom> {
    let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![torrent(1, LONG)]));
    rt.update(move |s, _| {
        for appearance in Appearance::BOTH {
            s.looks.borrow_mut().set(appearance, half(names));
        }
    });
    rt.set_viewport((960.0, 540.0), 2.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    rt
}

/// The runs of letters of [`LONG`] as the torrent's name: in the list and in the pane.
fn runs(rt: &Runtime<Phantom>) -> Vec<Vec<String>> {
    let elements = rt.elements();
    let under = |i: usize, at: usize| std::iter::successors(Some(i), |&p| elements[p].parent).any(|p| p == at);
    let mut all = Vec::new();
    // Its one file is named as it is, and is a file's name, not a torrent's.
    let named = |e: &rune::ElementInfo| !e.exiting && e.label.as_deref() == Some(LONG) && !e.path.contains("/files/");
    for (at, _) in elements.iter().enumerate().filter(|(_, e)| named(e)) {
        let inside = elements.iter().enumerate().filter(|&(i, _)| under(i, at));
        let runs: Vec<String> = inside.filter_map(|(_, e)| e.text.clone()).collect();
        if !runs.is_empty() {
            all.push(runs);
        }
    }
    all
}
#[test]
fn each_choice_sets_names_in_its_letters() {
    let [ransom, inverted, plain] = CHOICES.map(|names| {
        let rt = shown(names);
        let runs = runs(&rt);
        assert!(runs.len() == 2, "{names}: in the list and in the pane: {runs:?}");
        runs
    });
    // Both cut out one letter, on the same place, with a run before it and one after.
    for (ransom, inverted) in ransom.iter().zip(&inverted) {
        for runs in [ransom, inverted] {
            assert!(runs.len() == 3 && runs[1].chars().count() == 1, "{runs:?}");
        }
        assert_eq!((&ransom[0], &ransom[1]), (&inverted[0], &inverted[1]));
    }
    assert!(plain.iter().all(|runs| runs.len() == 1), "{plain:?}");
}

#[test]
fn a_names_width_and_cut_follow_its_choice() {
    // In the bundled faces, whatever the system has.
    crate::tests::app(MemoryService::new()).update(|_, tx| crate::style::add_fonts(tx));
    let name = "Big Buck Bunny (2008)";
    for (role, ground) in [(Role::Name, Ground::Panel), (Role::Title, Ground::Panel)] {
        let [ransom, inverted, plain] = CHOICES.map(|names| ui(names).on(ground).text(role, name).width());
        // The box's sides are all that the inverted letter adds to the plain face.
        assert!(plain < inverted && inverted < plain + 8.0 && inverted < ransom, "{role:?}: {ransom} {inverted} {plain}");
        for names in CHOICES {
            let base = ui(names);
            let ui = base.on(ground);
            for cut in [Cut::End, Cut::Middle] {
                let width = ui.text(role, LONG).cut(cut).room(200.0).width();
                assert!(width <= 200.0 && width > 180.0, "{names} {role:?} {cut:?}: {width}");
            }
            // A name that fits plain is cut in ransom letters, which are wider.
            assert_eq!(ui.text(role, name).cut(Cut::Middle).room(plain + 9.0).is_cut(), names == "ransom", "{names} {role:?}");
        }
    }
}

/// Titles that aren't a name's, headings, messages, column titles, figures and the app's state: the same in all three.
#[test]
fn what_is_no_name_keeps_its_letters() {
    let others = [
        (Role::Title, Ground::Secondary),
        (Role::Heading, Ground::Main),
        (Role::Message, Ground::Panel),
        (Role::Column, Ground::Panel),
        (Role::State, Ground::Main),
        (Role::Text, Ground::Panel),
    ];
    for (role, ground) in others {
        let [ransom, inverted, plain] = CHOICES.map(|names| ui(names).on(ground).text(role, "Connected").width());
        assert_eq!([inverted, plain], [ransom, ransom], "{role:?}");
    }
    let [ransom, inverted, plain] = CHOICES.map(|names| {
        let mut rt = shown(names);
        let place = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("connection")).expect("the state");
        let pixels = rt.capture_subtree_pixels(&place.path).expect("it draws on the CPU").rgba().to_vec();
        (place.rect[2], pixels)
    });
    assert!(ransom == inverted && ransom == plain, "\"Connected\" differs: {} {} {}", ransom.0, inverted.0, plain.0);
}

#[test]
fn a_name_is_cut_once_and_stays_in_its_place_in_every_choice() {
    for names in CHOICES {
        for width in [640.0, 960.0] {
            let mut rt = shown(names);
            rt.set_viewport((width, 420.0), 2.0);
            settle(&mut rt);
            let wrong = miscut(&rt);
            assert!(wrong.is_empty(), "{names} at {width}:\n{}", wrong.join("\n"));
        }
    }
}

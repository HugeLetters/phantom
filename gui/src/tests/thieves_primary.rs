//! Phantom Thieves' Primary color setting (#1690): a change to it reaches all that's drawn, what's kept between frames too.

use rune::Runtime;

use super::grounds::{main_window, settings_window};
use super::settle;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::ThemeHalf;
use crate::style::icon::ghost::GHOST;
use crate::style::setting::{Rgb, Value};
use crate::style::theme::{Appearance, Looks};
use crate::style::thieves::{THIEVES, palette};
use crate::windows::Shared;

const BLUE: Rgb = Rgb::Srgb([0x1e, 0x5b, 0xd8]);

fn paint(looks: &Shared<Looks>, primary: Option<Rgb>) {
    for half in Appearance::BOTH {
        let mut look = ThemeHalf::defaults(&THIEVES);
        assert!(look.settings.set(palette::KEY, Value::Color(primary)));
        looks.borrow_mut().set(half, look);
    }
}

/// How many pixels are plainly red, and how many plainly blue.
fn reds_and_blues<W: 'static>(rt: &mut Runtime<W>) -> [usize; 2] {
    settle(rt);
    settle(rt);
    let shot = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let much = |a: u8, b: u8, c: u8| 2 * usize::from(a) > 80 + 3 * usize::from(b.max(c));
    [0, 2].map(|i| shot.rgba().chunks(4).filter(|p| much(p[i], p[1], p[2 - i])).count())
}

fn turns_blue<W: 'static>(name: &str, scenes: &[Scene<W>], open: super::grounds::Open<W>, looks: fn(&W) -> &Shared<Looks>) {
    let (_, set) = scenes.iter().find(|(scene, _)| *scene == name).expect("the scene");
    let mut rt = open(*set, &THIEVES);
    rt.update(|s, _| paint(looks(s), None));
    let [was, blue] = reds_and_blues(&mut rt);
    assert!(was > 5000 && blue == 0, "{name}: {was} red pixels and {blue} blue ones by default");
    rt.update(|s, _| paint(looks(s), Some(BLUE)));
    let [red, blue] = reds_and_blues(&mut rt);
    // What's left red warns ([`a_new_primary_leaves_what_is_wrong_red`]), a small part of what was.
    assert!(red * 10 < was && blue > 5000, "{name}: {red} of {was} red pixels and {blue} blue ones once it's blue");
}

#[test]
fn a_new_primary_reaches_all_that_is_drawn() {
    turns_blue("thieves-details", MAIN, main_window, |s| &s.looks);
    turns_blue("thieves-notices", MAIN, main_window, |s| &s.looks);
    turns_blue("thieves-settings-themes", SETTINGS, settings_window, |s| &s.looks);
}

/// What warns doesn't follow: a failed torrent's bar and words are as red with a blue primary.
#[test]
fn a_new_primary_leaves_what_is_wrong_red() {
    let (_, set) = MAIN.iter().find(|(scene, _)| *scene == "states").expect("the scene");
    let mut rt = main_window(*set, &THIEVES);
    rt.update(|s, _| paint(&s.looks, Some(BLUE)));
    let [red, _] = reds_and_blues(&mut rt);
    assert!(red > 200, "{red} red pixels beside the failed torrent once the primary is blue");
}
#[test]
fn the_ghosts_icon_follows_it_on_follow_theme() {
    crate::style::BEGUN_LISTED.set(true);
    // Shows on the black tile as it is.
    let yellow = Rgb::Srgb([0xff, 0xd4, 0x00]);
    let looks = Shared::new(std::cell::RefCell::new(Looks::default()));
    paint(&looks, Some(yellow));
    let of = |half| GHOST.colors(looks.borrow().shown(half), half).expect("its colors");
    assert_eq!(of(Appearance::Light).tile, yellow);
    assert_eq!(of(Appearance::Dark).ghost, yellow);
}

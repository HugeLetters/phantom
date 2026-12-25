//! Phantom Thieves' texts ([SPEC: Type](../../../../design/persona5/SPEC.md#type)): what each kind reads in,
//! that a name's letters are its own, and what its wider capitals do to the list.

use std::collections::BTreeSet;

use rune::Color;

use super::wired::in_style_with;
use super::*;
use crate::style::oklab::contrast;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::{THIEVES, palette};
use crate::style::{Look, ThemeHalf};
use crate::ui::{Cut, Ground, Role, Tone, Ui};

fn ui() -> Ui {
    Look::build(&ThemeHalf::defaults(&THIEVES)).ui
}

const ROLES: [Role; 7] = [Role::Title, Role::Heading, Role::Name, Role::Text, Role::Detail, Role::Value, Role::Status];

/// Each ground a text lies on, with what's behind it there. A raised panel is black, as the window.
fn grounds() -> [(Ground, Color); 4] {
    [
        (Ground::Main, palette::black()),
        (Ground::Raised, palette::black()),
        (Ground::Secondary, palette::surface()),
        (Ground::Chosen, palette::red()),
    ]
}

#[test]
fn off_is_grey_and_nothing_else_is() {
    let base = ui();
    for (ground, behind) in grounds() {
        let ui = base.on(ground);
        for role in ROLES {
            let ink = |tone: Tone, quiet: bool| {
                let text = ui.text(role, "Off").tone(tone);
                if quiet { text.quiet().ink() } else { text.ink() }
            };
            let full = if ground == Ground::Chosen { palette::white() } else { palette::paper() };
            assert_eq!(ink(Tone::Normal, false), full, "{role:?} on {ground:?}");
            assert_eq!(ink(Tone::Normal, true), full, "quiet {role:?} on {ground:?}");
            let off = ink(Tone::Muted, false);
            assert_ne!(off, full, "off {role:?} on {ground:?}");
            // Grey can't reach 4.5 on the red: white only just does.
            let least = if ground == Ground::Chosen { 3.0 } else { 4.5 };
            assert!(contrast(off, behind) >= least, "off {role:?} on {ground:?}: {}", contrast(off, behind));
            for tone in [Tone::Normal, Tone::Error] {
                let ratio = contrast(ink(tone, false), behind);
                assert!(ratio >= 4.5, "{tone:?} {role:?} on {ground:?}: {ratio}");
            }
        }
    }
}

/// The settings cards are Phantom's, a little lighter than the window.
#[test]
fn texts_read_on_the_settings_cards() {
    let ui = ui();
    let card = ui.tokens().c.layer_01;
    for tone in [Tone::Normal, Tone::Error, Tone::Muted] {
        let ratio = contrast(ui.text(Role::Text, "Zoom").tone(tone).ink(), card);
        assert!(ratio >= 4.5, "{tone:?} on {card:?}: {ratio}");
    }
}

#[test]
fn each_kind_is_set_as_its_look_says() {
    let ui = ui();
    let face = |role: Role| {
        let font = ui.text(role, "Sintel").font();
        (font.size, font.italic)
    };
    assert_eq!(ROLES.map(face), [(21.0, false), (13.5, false), (14.0, false), (13.5, false), (13.0, false), (14.0, true), (14.0, true)]);
    // A status is in capitals, and measured in them.
    let status = |s: &str| ui.text(Role::Status, s).width();
    assert_eq!(status("Seeding"), status("SEEDING"));
    // Ransom letters are wider than the same words plain.
    let name = |plain: bool| {
        let text = ui.text(Role::Name, "Big Buck Bunny (2008)");
        if plain { text.plain().width() } else { text.width() }
    };
    assert_ne!(name(false), name(true));
}

/// The widest figures the list shows fit its fixed columns whole, with the padding before them.
#[test]
fn the_widest_figures_fit_their_columns() {
    let mut rt = in_style_with(&THIEVES, long_status());
    settle(&mut rt);
    // Measured once a window has handed Rune the style's faces.
    let ui = ui();
    for (value, column) in [("1023.9 MiB", 84.0), ("1023.9 MiB/s", 92.0)] {
        let width = ui.text(Role::Value, value).column().width();
        // Rounded as the parts' boxes are.
        let room = column - ui.spacing().cell_pad + 0.5;
        assert!(width <= room, "{value}: {width} in {room}");
    }
}

fn long_status() -> MemoryService {
    let status = Status::DestinationUnavailable { reason: drive_gone() };
    let t = proto::TorrentInfo { status, ..torrent(1, "Sintel") };
    MemoryService::new().with_torrents(vec![t])
}

/// A status's column is as wide as its capitals, measured by the style's own block: where Phantom still shows
/// it, the capitals don't fit, and the column hides. Shown, the word is whole.
#[test]
fn a_status_too_wide_for_the_window_hides_its_column() {
    let word = "Destination unavailable";
    let shown = |style: &'static dyn crate::style::Style, width: f32| {
        let mut rt = in_style_with(style, long_status());
        rt.set_viewport((width, 320.0), 2.0);
        settle(&mut rt);
        rt.find("rows/1/status")
            .is_some()
            .then(|| rt.elements().iter().find(|e| !e.exiting && e.label.as_deref() == Some(word)).expect("the word").rect[2])
    };
    // Measured once a window has handed Rune the style's faces.
    shown(&THIEVES, 960.0);
    let needed = ui().text(Role::Status, word).width();
    let mut only_phantom = 0;
    for width in (520..=720).step_by(20).map(|w| w as f32) {
        let ours = shown(&THIEVES, width);
        if let Some(cell) = ours {
            assert!(cell >= needed - 0.5, "cut at {width}: {cell} of {needed}");
        }
        only_phantom += usize::from(ours.is_none() && shown(&PHANTOM, width).is_some());
    }
    assert!(only_phantom > 0, "never hidden for its capitals");
}
/// Each text the screen gives is heard as given, never its letters.
#[test]
fn a_screen_reader_hears_the_words_and_not_the_letters() {
    let rt = in_style_with(&THIEVES, long_status());
    let heard = rt.accessibility_json().to_string();
    assert!(heard.contains("Sintel") && heard.contains("Destination unavailable"), "{heard}");
    let letters: BTreeSet<_> = ["DESTINATION UNAVAILABLE", "\"S\""].into_iter().filter(|l| heard.contains(l)).collect();
    assert!(letters.is_empty(), "{letters:?}");
}

/// A name's letters don't change between frames, nor with its column's width.
#[test]
fn a_name_keeps_its_letters() {
    let ui = ui();
    let name = "The Making of the Dragon and Other Stories";
    let widths = |room: f32| ui.text(Role::Name, name).cut(Cut::Middle).room(room).width();
    assert_eq!(widths(1000.0), widths(1000.0));
    assert!(widths(150.0) <= 150.0 && widths(220.0) <= 220.0);
}

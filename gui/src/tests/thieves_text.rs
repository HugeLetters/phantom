//! Phantom Thieves' texts ([SPEC: Type](../../../../design/persona5/SPEC.md#type)): what each kind reads in,
//! that a name's letters are its own, and what its wider capitals do to the list.

use std::collections::BTreeSet;

use rune::{Color, Runtime};

use super::asleep::Asleep;
use super::grounds::{main_window, settings_window};
use super::wired::in_style_with;
use super::*;
use crate::model::Phantom;
use crate::style::oklab::contrast;
use crate::style::phantom::PHANTOM;
use crate::style::theme::Appearance;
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

fn in_thieves(s: &mut Phantom) {
    for half in Appearance::BOTH {
        s.looks.borrow_mut().set(half, ThemeHalf::defaults(&THIEVES));
    }
}

/// The end of `path`, for a message.
fn tail(path: &str) -> &str {
    &path[path.char_indices().rev().nth(80).map_or(0, |(at, _)| at)..]
}

/// What `rt` shows cut wrongly: a path or a text already cut that its box cuts again, inside a folder's
/// name or its "…"; and a text that runs out of its cell, or out of the element it's in.
fn miscut<S: 'static>(rt: &Runtime<S>) -> Vec<String> {
    let elements = rt.elements();
    let texts = elements.iter().filter(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref().is_some_and(|t| !t.trim().is_empty()));
    let mut wrong = Vec::new();
    for e in texts {
        let text = e.text.as_deref().unwrap_or_default();
        if e.text_cut && (text.contains('/') || text.contains('…')) {
            wrong.push(format!("{text:?} is cut again: {}", tail(&e.path)));
        }
        let above = || std::iter::successors(e.parent, |&at| elements[at].parent).map(|at| &elements[at]);
        // What a button, a switch, a choice of two or a text field draws past itself is its own.
        if above().any(|p| p.test_id.as_deref() == Some(crate::ui::wiring::WIRED)) {
            continue;
        }
        if e.path.contains("/buttons/") || e.path.contains("-switch/") || e.path.contains("-field/") || e.path.contains("/toolbar/") {
            continue;
        }
        let right = |[x, _, w, _]: [f32; 4]| x + w;
        if let Some(over) = above().take(6).map(|p| right(e.rect) - right(p.rect)).find(|&over| over > 0.6) {
            wrong.push(format!("{text:?} runs {over} out of its place: {}", tail(&e.path)));
        }
    }
    wrong
}

/// Every text that's cut is cut once and inside its place, at the least window and at wider ones: names,
/// files, folders, paths, dialogs' headings.
#[test]
fn a_cut_text_stays_in_its_place() {
    let kinds = ["thieves-", "folders-", "place-", "clash", "files-long", "long-name", "resume-asks", "moves"];
    let scenes: Vec<_> = crate::scenes::MAIN.iter().filter(|(name, _)| kinds.iter().any(|kind| name.starts_with(kind))).collect();
    let mut wrong = Vec::new();
    for (name, set) in scenes {
        let mut rt = main_window(*set, &PHANTOM);
        rt.update(|s, _| in_thieves(s));
        for size in [(640.0, 320.0), (720.0, 600.0), (960.0, 600.0)] {
            rt.set_viewport(size, 2.0);
            settle(&mut rt);
            settle(&mut rt);
            wrong.extend(miscut(&rt).into_iter().map(|what| format!("{name} at {}: {what}", size.0)));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Settings' too: its headings, its theme names, its App icons' names.
#[test]
fn a_cut_text_stays_in_its_place_in_settings() {
    let wrong = super::grounds::wrong_in(crate::scenes::SETTINGS, settings_window, &THIEVES, |scene, rt, wrong| {
        wrong.extend(miscut(rt).into_iter().map(|what| format!("{scene}: {what}")));
    });
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), Vec::from_iter(wrong).join("\n"));
}

/// In the one-line header the path is cut once, by its own rule, to what the name and the size leave, with the
/// pane's padding after it.
#[test]
fn a_path_in_the_one_line_header_is_cut_once_and_keeps_the_padding() {
    let named = torrent(1, "Big Buck Bunny (2008) Remastered");
    let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![named]));
    rt.set_viewport((640.0, 320.0), 2.0);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    let elements = rt.elements();
    let keyed = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let (path, pane) = (keyed("details-location"), keyed("details"));
    let shown = path.text.as_deref().expect("a path");
    assert!(shown.contains('…') && !path.text_cut, "{shown}");
    let after = pane.rect[0] + pane.rect[2] - path.rect[0] - path.rect[2];
    assert!(after >= ui().spacing().s5 - 0.5, "{after} after it");
}

const LONG: &str = "The Long Way Home (2011) Complete Series [1080p BluRay x265]";

/// The runs of letters of each text read as [`LONG`]: its right end and that of its box, and whether it's cut.
fn long_names<S: 'static>(rt: &Runtime<S>) -> Vec<(f32, f32, bool)> {
    let elements = rt.elements();
    let named = elements.iter().enumerate().filter(|(_, e)| !e.exiting && e.label.as_deref() == Some(LONG) && e.text.is_none());
    named
        .map(|(at, name)| {
            let runs =
                elements.iter().filter(|e| e.text.is_some() && std::iter::successors(e.parent, |&p| elements[p].parent).any(|p| p == at));
            let runs: Vec<_> = runs.collect();
            let right = runs.iter().map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max);
            let cut = runs.iter().any(|e| e.text_cut || e.text.as_deref().is_some_and(|t| t.contains('…')));
            (right, elements[name.parent.expect("a place")].rect[0] + elements[name.parent.expect("a place")].rect[2], cut)
        })
        .collect()
}

/// Two torrents of one name are each cut to their row, and the window then sleeps.
#[test]
fn two_torrents_of_one_name_are_cut_alike_and_settle() {
    let named = |id| proto::TorrentInfo { status: Status::Paused, download_bytes_per_sec: 0, ..torrent(id, LONG) };
    let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![named(1), named(2)]));
    rt.set_viewport((640.0, 320.0), 2.0);
    let mut window = Asleep::new(rt, 2.0, |s| &s.screen.locals);
    let names = long_names(&window.rt);
    assert!(names.len() == 2 && names.iter().all(|&(right, end, cut)| cut && right <= end + 0.5), "{names:?}");
    assert_eq!(window.pass(1.0), 0, "asleep");
}

/// One name in two places of different widths, neither known: each is cut to its own, from the first frame,
/// and nothing goes on asking for frames.
#[test]
fn one_name_in_two_places_is_cut_to_each() {
    for cut in [Cut::End, Cut::Middle] {
        let view = |(ui, cut): &(Ui, Cut), _: &mut rune::Cx<(Ui, Cut)>| {
            let place = |w: f32| rune::row().w(w).child(ui.text(Role::Name, LONG).cut(*cut).build());
            rune::col().items_start().children([place(150.0), place(260.0), place(600.0)])
        };
        let mut rt = Runtime::new((ui(), cut), view, (900.0, 600.0), rune::Env { system_dark: true, scale: 1.0 });
        for frame in 0..4 {
            let asks = rt.frame(FRAME);
            let names = long_names(&rt);
            for (&(right, _, is_cut), (place, needs)) in names.iter().zip([(150.0, true), (260.0, true), (600.0, false)]) {
                assert!(right <= place + 0.5 && is_cut == needs, "{cut:?}, frame {frame}: {right} in {place}, cut: {is_cut}");
                assert!(!needs || right > place - 20.0, "{cut:?}, frame {frame}: {right} in {place} leaves room");
            }
            assert_eq!(names.len(), 3);
            assert!(frame < 2 || !asks, "{cut:?}: frame {frame} asks for another");
        }
    }
}

/// A list's first frames, before its columns are laid out, show no name past its column.
#[test]
fn a_long_name_is_cut_from_the_first_frame() {
    let mut s = Phantom::new(Box::new(MemoryService::new().with_torrents(vec![torrent(1, LONG)])));
    in_thieves(&mut s);
    let mut rt = Runtime::new(s, crate::views::view, (640.0, 320.0), rune::Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(poll);
    let mut seen = 0;
    for frame in 0..6 {
        rt.frame(if frame == 0 { 0.0 } else { FRAME });
        for (right, end, cut) in long_names(&rt) {
            assert!(cut && right <= end + 0.5, "frame {frame}: {right} in {end}, cut: {cut}");
            seen += 1;
        }
    }
    assert!(seen >= 4, "shown in {seen} frames");
}

/// A heading whose room isn't known wraps between its words, as high as its lines.
#[test]
fn a_heading_wraps_in_its_place() {
    let view = |ui: &Ui, _: &mut rune::Cx<Ui>| {
        let heading = |key: &str, w: f32| rune::col().w(w).child(ui.text(Role::Heading, LONG).cut(Cut::Wrap).build().key(key.to_owned()));
        rune::col().items_start().children([heading("narrow", 200.0), heading("wide", 800.0)])
    };
    let mut rt = Runtime::new(ui(), view, (900.0, 600.0), rune::Env { system_dark: true, scale: 1.0 });
    rt.frame(FRAME);
    let height = |key: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).expect("the heading").rect[3];
    let line = ui().text(Role::Heading, LONG).height();
    assert_eq!(height("wide"), line);
    assert!(height("narrow") >= 2.0 * line, "{}", height("narrow"));
    assert_eq!(miscut(&rt), Vec::<String>::new());
}

/// Only a figure in a column reaches into the padding before it: the Info tab's values start in one line.
#[test]
fn the_info_tabs_values_start_in_one_line() {
    let (_, set) = crate::scenes::MAIN.iter().find(|(name, _)| *name == "thieves-info-tab").expect("the scene");
    let mut rt = main_window(*set, &PHANTOM);
    rt.update(|s, _| in_thieves(s));
    settle(&mut rt);
    let elements = rt.elements();
    let left = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("a line").rect[0];
    assert_eq!(["info-uploaded", "info-ratio", "info-hash"].map(left), [left("info-hash"); 3]);
}

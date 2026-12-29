//! Phantom Thieves' texts ([SPEC: Type](../../../design/persona5/SPEC.md#type)): what each kind reads in,
//! that a name's letters are its own, and what its wider capitals do to the list.

use std::collections::BTreeSet;

use rune::{Color, Family, Runtime, TextStyle};

use super::asleep::Asleep;
use super::grounds::{main_window, settings_window};
use super::wired::in_style_with;
use super::*;
use crate::model::Phantom;
use crate::scenes::Scene;
use crate::style::oklab::{contrast, encode};
use crate::style::phantom::PHANTOM;
use crate::style::setting::Rgb;
use crate::style::theme::Appearance;
use crate::style::thieves::{THIEVES, fonts, palette::Palette};
use crate::style::{Look, ThemeHalf};
use crate::ui::{Cut, Ground, Role, Tone, Ui};

fn ui() -> Ui {
    Look::build(&ThemeHalf::defaults(&THIEVES)).ui
}

const ROLES: [Role; 7] = [Role::Title, Role::Heading, Role::Name, Role::Text, Role::Detail, Role::Value, Role::Status];

/// Each ground a text lies on, with what's behind it there. A raised panel is black, as the window.
fn grounds() -> [(Ground, Color); 6] {
    [
        (Ground::Main, Palette::default().black),
        (Ground::Panel, Palette::default().black),
        (Ground::Raised, Palette::default().black),
        (Ground::Slip, Palette::default().paper),
        (Ground::Secondary, Palette::default().surface),
        (Ground::Chosen, Palette::default().primary),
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
            let full = match ground {
                Ground::Chosen => Palette::default().white,
                Ground::Slip => Palette::default().black,
                _ => Palette::default().paper,
            };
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
    let shown = |style: &'static dyn crate::style::AppStyle, width: f32| {
        let mut rt = in_style_with(style, long_status());
        rt.set_viewport((width, 320.0), 2.0);
        settle(&mut rt);
        rt.find("1/status")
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
pub(super) fn miscut<S: 'static>(rt: &Runtime<S>) -> Vec<String> {
    let elements = rt.elements();
    let texts = elements.iter().filter(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref().is_some_and(|t| !t.trim().is_empty()));
    let mut wrong = Vec::new();
    for e in texts {
        let text = e.text.as_deref().unwrap_or_default();
        // A field's prefix, a folder, is cut by its box alone, once, at its end.
        let prefix = e.path.contains("/prefix/") && !text.contains('…');
        if e.text_cut && !prefix && (text.contains('/') || text.contains('…')) {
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

/// Each text `rt` shows too faint on what's really behind it, and each with the bare poster in its box. Not
/// judged: a text in a grey of what's off, meant to be faint; one with something open over it, which dims or
/// covers it; one whose ink isn't in the picture.
fn unread<S: 'static>(rt: &mut Runtime<S>) -> Vec<String> {
    // What floats comes by the clock, which `settle` doesn't move: the page shows through it till it's there.
    super::wait(rt, 0.3);
    let picture = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let width = picture.size().0 as usize;
    let near = |a: [u8; 3], b: [u8; 3], by: u8| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by);
    let bytes = |c: Color| [c.r, c.g, c.b].map(|v| (encode(v.clamp(0.0, 1.0)) * 255.0).round() as u8);
    let poster =
        [Palette::default().poster, Palette::default().poster_shade, Palette::default().shard, Palette::default().bare_shard].map(bytes);
    let greys = [
        Palette::default().paper,
        Palette::default().black,
        Palette::default().primary,
        Palette::default().primary_deep,
        Palette::default().white,
    ];
    let off = [
        Palette::default().off_text,
        Palette::default().off_text_on_surface,
        Palette::default().off_on_primary,
        Palette::default().unknown_number,
    ];
    let pal = Palette::default();
    let hint = pal.grey(Palette::default().primary).mix(pal.grey(Palette::default().paper), 0.25);
    let off =
        greys.map(|c| pal.grey(c)).into_iter().chain(off).chain([hint]).chain(Palette::default().off_words).map(bytes).collect::<Vec<_>>();
    // The style's red on its off-white, and the other way round: 4.3, as approved.
    let pair = [Palette::default().primary, Palette::default().paper].map(bytes);
    let elements = rt.elements();
    let on_page = |path: &str| path.starts_with("kit-root/app/") || path.starts_with("kit-root/settings-sheet/");
    let over: Vec<_> =
        elements.iter().filter(|e| !e.exiting && e.path.starts_with("kit-root/") && !on_page(&format!("{}/", e.path))).collect();
    let mut wrong = Vec::new();
    for e in &elements {
        let Some(ink) = e.text_color.filter(|c| !e.exiting && c.a > 0.99) else { continue };
        let Some(text) = e.text.as_deref().filter(|t| !t.trim().is_empty()) else { continue };
        let ink = bytes(ink);
        let [x, y, w, h] = e.visible;
        let holds =
            |[left, top, wide, high]: [f32; 4]| (left..left + wide).contains(&(x + w / 2.0)) && (top..top + high).contains(&(y + h / 2.0));
        // A field that's open over the name it changes covers it.
        let renamed = |o: &rune::ElementInfo| o.path.contains("rename") && !e.path.contains("rename") && holds(o.rect);
        if off.contains(&ink) || on_page(&e.path) && over.iter().any(|o| holds(o.rect)) || elements.iter().any(renamed) {
            continue;
        }
        // A sign alone (⌫) fills its box, and its level lines' soft edges are the longest runs in it: look beside it too.
        let beside = if text.chars().count() == 1 { 4.0 } else { 0.0 };
        let (left, right) = ((x - beside).max(0.0).ceil() as usize, ((x + w + beside) as usize).min(width));
        let (top, foot) = (y.ceil() as usize, ((y + h) as usize).min(picture.size().1 as usize));
        if left >= right {
            continue;
        }
        // Each color in the box, with how many points have it in runs too long for a letter's soft edge, and
        // the bare poster in runs too long for a letter's edge that happens to have its color, and in more than
        // one row, as a level shape's soft edge may have it too.
        let mut counts = std::collections::HashMap::<[u8; 3], usize>::new();
        let (mut written, mut bare, mut bare_rows) = (0, 0, std::collections::BTreeSet::new());
        for y in top..foot {
            let row = &picture.rgba()[(y * width + left) * 4..(y * width + right) * 4];
            for run in row.as_chunks::<4>().0.chunk_by(|a, b| a == b) {
                let color = [run[0][0], run[0][1], run[0][2]];
                if near(color, ink, 24) {
                    written += run.len();
                } else if run.len() >= 3 {
                    *counts.entry(color).or_default() += run.len();
                    if run.len() >= 8 && poster.iter().any(|c| near(color, *c, 2)) {
                        bare += run.len();
                        bare_rows.insert(y);
                    }
                }
            }
        }
        let Some((behind, _)) = counts.into_iter().max_by_key(|(_, n)| *n).filter(|_| written >= 3) else { continue };
        let ratio = contrast(Rgb::Srgb(ink).color(), Rgb::Srgb(behind).color());
        let approved = pair.iter().any(|c| near(*c, ink, 2)) && pair.iter().any(|c| near(*c, behind, 2));
        if ratio < 4.5 && !approved {
            wrong.push(format!("{text:?} is {ratio:.1}, {ink:?} on {behind:?}: {}", tail(&e.path)));
        }
        // A slip lies tilted: the upright box round its words reaches past its corners.
        let mut above = Some(e);
        let tilted = std::iter::from_fn(|| {
            let at = above?;
            above = at.parent.map(|i| &elements[i]);
            Some(at)
        })
        .any(|at| at.trace_name == Some(Ground::Slip.mark()));
        if bare_rows.len() > 1 && !tilted {
            wrong.push(format!("{text:?} has {bare} points of bare poster in its box: {}", tail(&e.path)));
        }
    }
    wrong
}

/// The scenes [`every_text_reads_on_what_is_behind_it`] looks at besides the style's own ("thieves"): a few of
/// each surface, as drawing every scene takes over a minute.
const LOOKED_AT: &[&str] = &[
    "states",
    "few-rows",
    "unavailable",
    "error",
    "pane-error",
    "info-limit",
    "files-long-path",
    "too-big",
    "columns-menu",
    "main-menu-torrent",
    "row-menu-why",
    "rename-file",
    "place-menu",
    "folders-a",
    "clash-many",
    "add-note",
    "add-refused",
    "add-failed-two",
    "palette-empty",
    "copy-status",
    "notices",
    "notice-sentence-paths",
    "records-unreadable",
    "connecting",
    "outdated",
    "reach-notice",
    "settings-folder-gone",
    "settings-long-path",
    "settings-network-reach-local-network",
    "settings-refused",
    "settings-no-default",
    "settings-presets",
    "settings-replace",
    "settings-palette",
    "settings-theme-menu",
    "settings-icons",
    "settings-icon-row-mixed",
    "settings-customize-picker",
];

fn looked_at<W>(scenes: &'static [Scene<W>]) -> &'static [Scene<W>] {
    let some = scenes.iter().filter(|(name, _)| name.contains("thieves") || LOOKED_AT.contains(name));
    some.map(|(name, set)| (*name, *set)).collect::<Vec<_>>().leak()
}

/// The texts `rt` shows in Phantom's own face or one of its greys.
fn phantoms<S: 'static>(rt: &mut Runtime<S>) -> Vec<String> {
    let ui = crate::style::Look::phantom(true).ui;
    let k = ui.tokens();
    let greys = [k.c.text_weak, k.c.text_muted, k.c.text_faint];
    let elements = rt.elements();
    let shown = elements.iter().filter(|e| !e.exiting && e.text.as_deref().is_some_and(|t| !t.trim().is_empty()));
    // The status bar's count, which has no look of the style yet.
    let shown = shown.filter(|e| e.key.as_deref() != Some("notice-count-text"));
    let own = |e: &&rune::ElementInfo| {
        let style = e.text_style.as_ref().expect("a text's style");
        // Rune names the face of a text's first letter. A Mac key's sign is Inter's whatever it's set in, as the style's
        // faces have none: such a text's width tells what the rest of it is in.
        let text = e.text.as_deref().unwrap_or_default();
        let rounded = TextStyle::new(style.size, style.weight).family(Family::Named(fonts::ROUNDED));
        let as_rounded = || (rune::text::measure(text, &[], rounded, None).0 - e.text_size.expect("measured")[0]).abs() < 0.1;
        let key = text.starts_with(['⌘', '⇧', '⌥', '⌃', '⌫']) && as_rounded();
        (!key && style.family.as_deref().is_none_or(|family| family == "Inter")) || e.text_color.is_some_and(|ink| greys.contains(&ink))
    };
    shown.filter(own).map(|e| format!("{:?}: {}", e.text.as_deref().unwrap_or_default(), tail(&e.path))).collect()
}

/// Every text is in the style's own faces and inks: a sentence straight on the window or on a plate too.
#[test]
fn no_text_is_in_phantoms_face_or_greys() {
    let mut wrong = super::grounds::wrong_in(looked_at(crate::scenes::MAIN), main_window, &THIEVES, |scene, rt, wrong| {
        wrong.extend(phantoms(rt).into_iter().map(|what| format!("{scene}: {what}")));
    });
    wrong.extend(super::grounds::wrong_in(looked_at(crate::scenes::SETTINGS), settings_window, &THIEVES, |scene, rt, wrong| {
        wrong.extend(phantoms(rt).into_iter().map(|what| format!("{scene}: {what}")));
    }));
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), Vec::from_iter(wrong).join("\n"));
}

/// Every text reads on what's drawn behind it, and none lies on the poster's red, its off-white or its stars.
#[test]
fn every_text_reads_on_what_is_behind_it() {
    let (main, settings) = (looked_at(crate::scenes::MAIN), looked_at(crate::scenes::SETTINGS));
    let names: BTreeSet<_> = main.iter().map(|s| s.0).chain(settings.iter().map(|s| s.0)).collect();
    assert!(LOOKED_AT.iter().all(|name| names.contains(name)), "every scene named is there");
    let mut wrong = super::grounds::wrong_in(main, main_window, &THIEVES, |scene, rt, wrong| {
        wrong.extend(unread(rt).into_iter().map(|what| format!("{scene}: {what}")));
    });
    wrong.extend(super::grounds::wrong_in(settings, settings_window, &THIEVES, |scene, rt, wrong| {
        wrong.extend(unread(rt).into_iter().map(|what| format!("{scene}: {what}")));
    }));
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), Vec::from_iter(wrong).join("\n"));
}

/// A plate is a panel's title's alone: a large name there has none, nor has one typed over.
#[test]
fn only_a_panels_title_lies_on_a_plate() {
    type Shows = fn(&Ui) -> crate::ui::Text<'_>;
    fn view((ui, text): &(Ui, Shows), _: &mut rune::Cx<(Ui, Shows)>) -> rune::El {
        let text = text(&ui.on(Ground::Panel)).build().absolute(40.0, 20.0);
        rune::el().key("root").w_full().h_full().fill(Palette::default().black).child(text)
    }
    let plated = |text: Shows| {
        let mut rt = Runtime::new((ui(), text), view, (300.0, 60.0), rune::Env { system_dark: true, scale: 1.0 });
        settle(&mut rt);
        let image = rt.capture_subtree_pixels("root").expect("it draws on the CPU");
        // Left of its first letter, at the middle of its line.
        let at = (31 * image.size().0 as usize + 34) * 4;
        image.rgba()[at] > 200
    };
    assert!(plated(|ui| ui.text(Role::Title, "Sintel")));
    assert!(!plated(|ui| ui.text(Role::Title, "Sintel").plain()));
    assert!(!plated(|ui| ui.text(Role::Name, "Sintel").large()));
}

/// Only a text that says it's small is set so: a quiet one on a float is as large as any.
#[test]
fn a_small_text_says_so() {
    let raised = ui().on(Ground::Raised).into_owned();
    let size = |text: crate::ui::Text| text.font().size;
    assert_eq!([size(raised.text(Role::Detail, "a").quiet()), size(raised.text(Role::Detail, "a").small())], [13.0, 12.0]);
}

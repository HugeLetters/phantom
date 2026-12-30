//! Every tooltip (#351) is one look, Phantom's, drawn by Rune: the card Settings and the main
//! window show on hover, in Dark and Light, whole (wrapped, never cut).

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::model::Phantom;
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::service::MemoryService;
use crate::style::oklab::{self, over};
use crate::style::{AppStyle, Look, phantom::PHANTOM, thieves::THIEVES};
use rune::Runtime;
use rune::render::{Instance, KIND_GLYPH, KIND_RECT};

use super::grounds::{Open, main_window, settings_window, wrong_in};
use super::window::tears;
use super::{app_in, wait};

const PATH: &str = "Tears of Steel (2012) Open Movie Project by the Blender Foundation, the 4K Remastered Edition, \
    in a folder with a name long enough that no single line of a small tooltip could ever hold it whole.mkv";

const LOOKS: [&dyn AppStyle; 2] = [&PHANTOM, &THIEVES];

/// The tooltip's card, as drawn, once the pointer has rested on `key`: its text, its box (points)
/// and its rectangle.
fn card_on<S: 'static>(rt: &mut Runtime<S>, key: &str) -> (String, [f32; 4], Instance) {
    let (text, tip, card, _) = card_over(rt, key);
    (text, tip, card)
}

/// [`card_on`], and the fill of the pane the card is drawn over (the last rectangle under its
/// centre, drawn before it).
fn card_over<S: 'static>(rt: &mut Runtime<S>, key: &str) -> (String, [f32; 4], Instance, [f32; 4]) {
    let at = super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    wait(rt, 0.1);
    wait(rt, 0.9);
    let (text, tip) = rt.help_tooltip().map(|(t, r)| (t.to_owned(), r)).unwrap_or_else(|| panic!("{key}: no tooltip"));
    let scale = 2.0;
    let card = rt
        .instances
        .iter()
        .rev()
        .find(|i| i.params[1] == KIND_RECT && (i.rect[0] - tip[0] * scale).abs() < 1.0 && (i.rect[1] - tip[1] * scale).abs() < 1.0)
        .copied()
        .unwrap_or_else(|| panic!("{key}: no card at {tip:?}"));
    let (cx, cy) = (card.rect[0] + card.rect[2] / 2.0, card.rect[1] + card.rect[3] / 2.0);
    let at = rt.instances.iter().position(|i| i.rect == card.rect && i.fill == card.fill).expect("the card");
    let behind = rt.instances[..at]
        .iter()
        .rev()
        .find(|i| {
            i.params[1] == KIND_RECT
                && i.fill[3] == 1.0
                && i.rect[0] <= cx
                && cx <= i.rect[0] + i.rect[2]
                && i.rect[1] <= cy
                && cy <= i.rect[1] + i.rect[3]
        })
        .map_or(card.fill, |i| i.fill);
    rt.pointer_move(1.0, 1.0);
    wait(rt, 0.3);
    (text, tip, card, behind)
}

fn main_cards(dark: bool) -> Vec<(String, [f32; 4], Instance)> {
    let mut rt = app_in(tears(PATH), dark);
    super::tap(&mut rt, "rows/1");
    super::settle(&mut rt);
    rt.set_viewport((700.0, 700.0), 2.0);
    wait(&mut rt, 0.2);
    ["add-file", "details-name", "details-location"].into_iter().map(|k| card_on(&mut rt, k)).collect()
}

/// One look: every tooltip's card has the same fill, edge and corners, and the edge shows in both
/// Appearances (opaque, a point wide), unlike Rune's own hairline of translucent white.
#[test]
fn every_tooltip_is_one_look_with_a_visible_edge_in_both_appearances() {
    let mut seen = Vec::new();
    for dark in [true, false] {
        let cards = main_cards(dark);
        let mut settings = super::settings::appearance_tab();
        let settings_card = card_on(&mut settings.settings, "active-light");
        for (text, _, card) in cards.iter().chain([&settings_card]) {
            assert_eq!(card.border[3], 1.0, "dark {dark}: {text:?}: an opaque edge");
            assert!(card.params[0] >= 2.0, "dark {dark}: {text:?}: at least a point wide: {}", card.params[0]);
        }
        let first = cards[0].2;
        for (text, _, card) in &cards {
            assert_eq!((card.fill, card.border, card.radii), (first.fill, first.border, first.radii), "dark {dark}: {text:?}");
        }
        seen.push(first);
    }
    assert_ne!(seen[0].fill, seen[1].fill, "Dark and Light each have their own");
}

/// A tooltip is as wide as its text needs, up to the window's width less its margins: a short
/// tooltip hugs its text, a long path is one line in a 1400-wide window, and wraps (whole, inside
/// the window, as wide as it leaves) in a 480-wide one. Measured against the text as drawn and the
/// window, not in points: a shortcut's label is longer off the Mac ("Ctrl+Shift+A" for "⇧⌘A", #522).
#[test]
fn a_tooltip_is_as_wide_as_its_text_up_to_the_window() {
    for dark in [true, false] {
        let mut rt = app_in(tears(PATH), dark);
        super::tap(&mut rt, "rows/1");
        super::settle(&mut rt);
        let on = |rt: &mut Runtime<Phantom>, width: f32, key| {
            rt.set_viewport((width, 700.0), 2.0);
            wait(rt, 0.3);
            let (text, tip, card, ink) = text_in_card(rt, key);
            // The space either side of the text: as wide as its text needs, the two are the padding.
            let (left, right) = (ink[0] - tip[0], tip[0] + tip[2] - ink[1]);
            assert!(tip[0] >= 0.0 && tip[0] + tip[2] <= width, "{key} at {width}: inside the window: {tip:?}");
            (text, tip, card, left, right)
        };
        let (short, short_box, _, left, right) = on(&mut rt, 960.0, "add-file");
        assert!(short.contains("Add"), "{short:?}");
        // Within 3 points: where the card falls on the pixel grid moves the glyphs' ink by a couple.
        assert!((right - left).abs() < 3.0, "as wide as its text: {left} before it, {right} after it: {short:?} {short_box:?}");
        let (text, wide, _, left, right) = on(&mut rt, 1400.0, "details-location");
        assert!(text.contains(PATH), "whole, not cut: {text:?}");
        assert!(wide[3] < short_box[3] * 1.5, "one line at 1400: {wide:?} against {short_box:?}");
        assert!((right - left).abs() < 2.0, "as wide as its line: {left} before it, {right} after it: {wide:?}");
        let (text, narrow, _, left, right) = on(&mut rt, 480.0, "details-location");
        assert!(text.contains(PATH), "whole, not cut: {text:?}");
        assert!(narrow[3] > short_box[3] * 1.5, "wrapped at 480: {narrow:?}");
        // Wrapped where the window ends, not where a note would (`Spacing::note`, 320): its widest line
        // takes most of what the window leaves, a word at most short of it.
        assert!(narrow[2] > 0.8 * 480.0, "as wide as the window leaves: {narrow:?}");
        assert!(right - left < 0.2 * 480.0, "its widest line, {left} before it, {right} after it: {narrow:?}");
    }
}

/// [`card_on`], and the left and right ends (points) of the text drawn on the card: its glyphs,
/// drawn after it and inside it.
fn text_in_card(rt: &mut Runtime<Phantom>, key: &str) -> (String, [f32; 4], Instance, [f32; 2]) {
    let at = super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    wait(rt, 0.1);
    wait(rt, 0.9);
    let (text, tip) = rt.help_tooltip().map(|(t, r)| (t.to_owned(), r)).unwrap_or_else(|| panic!("{key}: no tooltip"));
    let scale = 2.0;
    let on_card = |i: &&Instance| (i.rect[0] - tip[0] * scale).abs() < 1.0 && (i.rect[1] - tip[1] * scale).abs() < 1.0;
    let at = rt.instances.iter().rposition(|i| i.params[1] == KIND_RECT && on_card(&i)).unwrap_or_else(|| panic!("{key}: no card"));
    let card = rt.instances[at];
    let inside = |i: &Instance| {
        i.rect[0] >= card.rect[0]
            && i.rect[0] + i.rect[2] <= card.rect[0] + card.rect[2]
            && i.rect[1] >= card.rect[1]
            && i.rect[1] + i.rect[3] <= card.rect[1] + card.rect[3]
    };
    let glyphs: Vec<&Instance> = rt.instances[at + 1..].iter().filter(|i| i.params[1] == KIND_GLYPH && inside(i)).collect();
    assert!(!glyphs.is_empty(), "{key}: its text is drawn on its card");
    let x0 = glyphs.iter().map(|g| g.rect[0]).fold(f32::INFINITY, f32::min);
    let x1 = glyphs.iter().map(|g| g.rect[0] + g.rect[2]).fold(f32::NEG_INFINITY, f32::max);
    rt.pointer_move(1.0, 1.0);
    wait(rt, 0.3);
    (text, tip, card, [x0 / scale, x1 / scale])
}

/// WCAG's contrast ratio of two opaque colors, as Rune holds them (linear).
fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
    let lum = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
    (hi + 0.05) / (lo + 0.05)
}

/// In Dark a tooltip's edge is fainter than the notices popover's, yet still shows: at least 2:1
/// against its own fill and 1.5:1 against the pane behind it (the page, as the list sits on it).
#[test]
fn in_dark_a_tooltips_edge_is_fainter_than_the_notices_popovers_but_shows() {
    let service = MemoryService::new().with_torrents(vec![super::torrent(0, "A"), super::torrent(1, "B")]).trash_refusing("A");
    let mut rt = app_in(service, true);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let id = rt.state.bar.entries().last().expect("a notice").id;
    super::generated::show_notice(&mut rt, id);
    settle_popover(&mut rt);
    let panel = super::generated::rect_of(&rt, "notices-panel").expect("the panel");
    let popover = rt
        .instances
        .iter()
        .rev()
        .find(|i| i.params[1] == KIND_RECT && (i.rect[0] - panel[0] * 2.0).abs() < 1.0 && (i.rect[1] - panel[1] * 2.0).abs() < 1.0)
        .copied()
        .expect("the panel's card");
    // The panel is the page's own color in Dark.
    let page = popover.fill;
    let wanted = contrast(popover.border, page);
    assert!(wanted > 1.2, "the popover's edge shows: {wanted}");
    let mut tip = app_in(tears(PATH), true);
    let (_, _, card, pane) = card_over(&mut tip, "add-file");
    let (own, behind) = (contrast(card.border, card.fill), contrast(card.border, pane));
    assert!(own < wanted && behind < wanted, "fainter than the popover's {wanted}: {own}, {behind}");
    assert!(own >= 2.0, "against its fill: {own}");
    assert!(behind >= 1.5, "against the pane behind: {behind}");
}

/// The keys a tooltip lists (the palette's magnifier) read on their own box, at least 4.5:1, and the box shows on
/// the tooltip, in Phantom's Dark and Light.
#[test]
fn a_tooltips_keys_read_on_their_box_and_the_box_shows() {
    for dark in [true, false] {
        let look = Look::phantom(dark).ui.help_look();
        let cap = over(look.key.fill, look.fill);
        let (read, shows) = (oklab::contrast(look.key.ink, cap), oklab::contrast(cap, look.fill));
        assert!(read >= 4.5, "dark {dark}: the keys on their box: {read}");
        assert!(shows >= 1.1, "dark {dark}: the box on the tooltip: {shows}");
    }
}

fn settle_popover(rt: &mut Runtime<Phantom>) {
    wait(rt, 0.6);
}

/// What a window shows of each element, all within it: the words, and whether they're whole (neither cut nor clipped).
fn shown(elements: &[rune::ElementInfo]) -> Vec<(String, bool)> {
    let mut shown: Vec<(String, bool)> = elements
        .iter()
        .map(|e| (e.text.clone().unwrap_or_default(), !e.text_cut && (e.text.is_none() || e.visible[2] >= e.rect[2] - 0.5)))
        .collect();
    for i in (0..elements.len()).rev() {
        let Some(up) = elements[i].parent else { continue };
        let (words, whole) = shown[i].clone();
        shown[up].0.insert_str(0, &words);
        shown[up].1 &= whole;
    }
    shown
}

/// Each tooltip of a window that says only what's on screen whole where it's shown, in `wrong`; how many say all of a
/// text that's cut, in `cut`.
fn repeats<S: 'static>(scene: &str, rt: &Runtime<S>, cut: &AtomicUsize, wrong: &mut BTreeSet<String>) {
    let elements = rt.elements();
    let shown = shown(&elements);
    let plain = |words: &str| words.split_whitespace().collect::<String>().to_lowercase();
    for (i, (words, whole)) in shown.iter().enumerate().filter(|(_, (words, _))| !words.trim().is_empty()) {
        let mut at = Some(i);
        while let Some(e) = at.map(|at| &elements[at]) {
            // What Rune shows of it under the pointer: none of one that waits for its text to be cut.
            let help = e.help.as_deref().filter(|_| !e.exiting && e.visible[2] > 0.0);
            if let Some(help) = help.filter(|help| plain(help) == plain(words)) {
                if *whole {
                    wrong.insert(format!("{scene}: {help:?} on {}", e.path));
                } else {
                    cut.fetch_add(1, Ordering::Relaxed);
                }
            }
            at = e.parent;
        }
    }
}

/// [`repeats`] nothing whole in any of `scenes`, in either look, and how many tooltips say what's cut in each.
fn hold<W: 'static>(scenes: &'static [Scene<W>], open: Open<W>) -> [usize; 2] {
    LOOKS.map(|style| {
        let cut = AtomicUsize::new(0);
        let wrong = wrong_in(scenes, open, style, |scene, rt, wrong| repeats(scene, rt, &cut, wrong));
        assert!(wrong.is_empty(), "{} {}:\n{}", style.id(), wrong.len(), Vec::from_iter(wrong).join("\n"));
        cut.into_inner()
    })
}

/// A tooltip that only repeats a text shows only while the text is cut (gui/GUIDELINES.md): none in any scene, in
/// either look, says what's whole on screen there, and those of cut texts are there.
#[test]
fn no_tooltip_of_the_main_window_repeats_a_text_that_is_whole() {
    let cut = hold(MAIN, main_window);
    assert!(cut.iter().all(|&cut| cut > 0), "{cut:?}");
}

/// Settings' neither.
#[test]
fn no_tooltip_of_settings_repeats_a_text_that_is_whole() {
    hold(SETTINGS, settings_window);
}

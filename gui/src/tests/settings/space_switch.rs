//! The color popup's `sRGB | P3` switch (#1077), wherever the popup is: a Look Preset's editor and
//! the App icon's Customize sheet, in each half and joined.

use std::rc::Rc;
use std::sync::Arc;

use proptest::prelude::*;
use proptest::test_runner::Config;
use rune::{Key, KeyEvent, Mods};

use super::super::{Desk, generated::rect_of};
use super::{customize, manifest};
use crate::model::settings::{AppIcon, Side, shown_color};
use crate::theme::icon::Tint;
use crate::theme::oklab::{Gamut, Okhsl};
use crate::theme::preset::{Appearance, Looks};
use crate::theme::setting::{Rgb, Space, Value};

const TILE: &str = "tile";
const SIDES: [Side; 3] = [Side::Both, Side::Only(Appearance::Light), Side::Only(Appearance::Dark)];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Customize,
    Editor,
}

/// A popup: where it is, and which swatch it's open beside.
#[derive(Clone, Copy, Debug)]
struct Popup {
    place: Place,
    side: Side,
}

#[derive(Clone, Debug)]
enum Step {
    /// The switch flipped to the other space this many times, no render taken in between.
    Flip(usize),
    /// A hex typed over the field's, with Return or left in it.
    Type([u8; 3], bool),
    /// The square, then the bar, pressed at a fraction of it, or dragged to it.
    Pick {
        square: (f32, f32),
        bar: f32,
        drag: bool,
    },
    /// The popup closed and opened again.
    Reopen,
    Undo,
    /// Original (Customize) or Follow / Reset (the editor) pressed: the color is no longer set by hand.
    Unset,
}

/// What a popup's parts show.
#[derive(Debug, PartialEq)]
struct Shown {
    at: Okhsl,
    space: Space,
    text: String,
}

impl Popup {
    fn key(self, part: &str) -> String {
        let setting = match self.place {
            Place::Customize => "customize-tile",
            Place::Editor => "edit-accent",
        };
        format!("{setting}-{}{part}", self.side.key())
    }

    fn press(self, d: &mut Desk, key: &str) {
        match self.place {
            Place::Customize => customize::press(d, key),
            Place::Editor => super::press(d, key),
        }
    }

    /// Its sheet, with the popup open; the icons are drawn for real.
    fn open(self) -> Desk {
        let mut d = match self.place {
            Place::Customize => customize::tab(960.0).0,
            Place::Editor => super::colors_sheet(960.0),
        };
        let icon = &mut d.settings.state.app_icon;
        icon.load_images(Rc::new(rune::ImageCache::new(Arc::new(|| {}))));
        if self.place == Place::Customize {
            self.press(&mut d, "app-icon-customize");
        }
        if self.place == Place::Editor && d.settings.find(&self.key("-swatch")).is_none() {
            let toggle = if self.side == Side::Both { "edit-accent-join" } else { "edit-accent-split" };
            self.press(&mut d, toggle);
        }
        self.press(&mut d, &self.key("-swatch"));
        d
    }

    fn shown(self, d: &Desk) -> Option<Shown> {
        let sheet = d.settings.state.sheet.as_ref()?;
        match self.place {
            Place::Customize => {
                let p = sheet.customize()?.picker.as_ref()?;
                Some(Shown { at: p.at, space: p.space, text: p.field.text.clone() })
            }
            Place::Editor => {
                let editor = sheet.editor()?;
                let p = editor.picker.as_ref()?;
                Some(Shown { at: p.at, space: p.space, text: editor.color(self.side, "accent")?.text.text.clone() })
            }
        }
    }

    /// The color held in each of its halves.
    fn colors(self, d: &Desk) -> Vec<Rgb> {
        let s = &d.settings.state;
        let of = |half| match self.place {
            Place::Customize => crate::model::settings::customize::shown(s, "phantom", half, TILE),
            Place::Editor => shown_color(s.looks.borrow().preset(), Side::Only(half), "accent"),
        };
        self.side.appearances().iter().map(|&half| of(half).expect("a color")).collect()
    }

    /// Whether the color is set by hand: not Original, not Follow.
    fn by_hand(self, d: &Desk) -> bool {
        let half = self.side.appearances()[0];
        match self.place {
            Place::Customize => matches!(d.settings.state.app_icon.tint("phantom", half, TILE), Tint::Color(_)),
            Place::Editor => matches!(d.main.state.looks.borrow().preset().get(half).settings.get("accent"), Some(Value::Color(Some(_)))),
        }
    }

    /// Does `step`; the color that's to show after it, where the step says, and the text.
    fn step(self, d: &mut Desk, step: &Step) -> Option<(Rgb, String)> {
        let was = self.shown(d).expect("the popup is open");
        let hand = self.by_hand(d);
        match step {
            Step::Flip(times) => {
                let before = self.colors(d)[0];
                let mut space = was.space;
                for _ in 0..*times {
                    space = if space == Space::Srgb { Space::P3 } else { Space::Srgb };
                    let name = if space == Space::Srgb { "srgb" } else { "p3" };
                    d.settings.state.app_icon.hold_renders = false;
                    d.settings.state.app_icon.poll_drawn();
                    self.press(d, &self.key(&format!("-space-{name}")));
                }
                if !hand {
                    // Original or Follow stays so (#1080): the switch only says how it's written.
                    assert!(!self.by_hand(d), "a flip set {before:?} by hand");
                    return Some((before, before.hex_in(space)));
                }
                let text = was.text.to_lowercase();
                Some((Rgb::parse(&text, space).expect("the field holds a hex"), text))
            }
            Step::Type([r, g, b], enter) => {
                let text = format!("#{r:02x}{g:02x}{b:02x}");
                self.press(d, &self.key(""));
                d.settings.key(super::select_all());
                d.settings.paste(&text);
                d.settle();
                if !enter {
                    return None;
                }
                d.settings.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
                d.settle();
                Some((Rgb::parse(&text, was.space).unwrap(), text))
            }
            Step::Pick { square: (x, y), bar, drag } => {
                for (part, to) in [("-square", (*x, *y)), ("-bar", (0.5, *bar))] {
                    let r = rect_of(&d.settings, &self.key(part)).expect("it's shown");
                    let to = (r[0] + 1.0 + (r[2] - 2.0) * to.0, r[1] + 1.0 + (r[3] - 2.0) * to.1);
                    let from = if *drag { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) } else { to };
                    d.settings.pointer_down(from.0, from.1);
                    if *drag {
                        d.settings.pointer_move(to.0, to.1);
                    }
                    d.settings.pointer_up(to.0, to.1);
                    d.settle();
                }
                let rgb = self.colors(d)[0];
                assert_eq!(self.shown(d).map(|s| s.space), Some(rgb.space()), "a pick sets the switch");
                Some((rgb, rgb.hex_in(rgb.space())))
            }
            Step::Reopen => {
                let before = self.colors(d)[0];
                let kept = Rgb::parse(&was.text, was.space) == Some(before);
                // Not set by hand, and nothing typed: the field shows the color in the switch's space.
                let untyped = !hand && was.text == before.hex_in(was.space);
                match self.place {
                    Place::Customize => d.settings.update(|s, _| crate::model::settings::customize::close_picker(s)),
                    Place::Editor => d.settings.update(|s, _| crate::model::settings::close_picker(s)),
                }
                d.settle();
                let rgb = self.colors(d)[0];
                // A hex left in the field is applied, in the space it was typed in.
                let left = Rgb::parse(&was.text, was.space).unwrap_or(before);
                assert!(rgb == before || (!kept && rgb == left), "closing it: {before:?} is {rgb:?}, {was:?}");
                assert!(!untyped || (rgb == before && !self.by_hand(d)), "closing it untouched set {before:?} by hand: {rgb:?}, {was:?}");
                self.press(d, &self.key("-swatch"));
                Some((rgb, rgb.hex_in(rgb.space())))
            }
            Step::Unset => {
                // A joined row whose halves' own colors differ splits when both follow, closing its
                // popup (the editor's rule: a row is joined where its colors are the same); the
                // test below holds that.
                if hand && !(self.place == Place::Editor && self.side == Side::Both) {
                    let name = if self.place == Place::Customize { "-original" } else { "-follow" };
                    self.press(d, &self.key(name));
                }
                None
            }
            Step::Undo => {
                d.settings.key(super::cmd('z'));
                d.settle();
                // Undoing the join that set the row up leaves it split: join it again.
                if self.shown(d).is_none() && self.side == Side::Both && d.settings.find(&self.key("-swatch")).is_none() {
                    self.press(d, "edit-accent-join");
                }
                if self.shown(d).is_none() {
                    self.press(d, &self.key("-swatch"));
                }
                None
            }
        }
    }

    /// Every view of the color agrees with the one held: the swatch, the popup's field and marker,
    /// and, for the icon's, its pictures and the drawing the Dock gets.
    fn agrees(self, d: &mut Desk, after: &str) {
        let colors = self.colors(d);
        let rgb = colors[0];
        assert!(colors.iter().all(|&c| c == rgb), "both halves, {after}: {colors:?}");
        let swatch = d.settings.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(&self.key("-swatch")));
        assert_eq!(swatch.map(|e| e.fill), Some(rgb.color()), "the swatch, {after}");
        let shown = self.shown(d).expect("the popup is open");
        let read = Rgb::parse(&shown.text, shown.space);
        assert!(read == Some(rgb) || shown.text == rgb.hex_in(shown.space), "the field, {after}: {shown:?}, {rgb:?}");
        let at = shown.at.rgb(Gamut::P3);
        let near = at.p3_bytes().iter().zip(rgb.p3_bytes()).all(|(a, b)| a.abs_diff(b) <= 2);
        assert!(near, "the marker, {after}: {at:?}, {rgb:?}");
        let s = &mut d.settings.state;
        customize::settle(&mut s.app_icon);
        // As the icon drawn from the same settings by an app that's done nothing else.
        let looks = s.looks.borrow();
        let mut fresh = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {}).with_tints(s.app_icon.tints.clone());
        fresh.load_images(Rc::new(rune::ImageCache::new(Arc::new(|| {}))));
        fresh.redraw(&looks);
        for half in Appearance::BOTH {
            assert_eq!(s.app_icon.drawing("phantom", half), fresh.drawing("phantom", half), "the drawing in {half:?}, {after}");
            if fresh.drawing("phantom", half).is_none() {
                continue;
            }
            // A cache for each half: nothing is shared.
            let mut alone = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
            alone.load_images(Rc::new(rune::ImageCache::new(Arc::new(|| {}))));
            alone.set_tint("phantom", half, TILE, s.app_icon.tint("phantom", half, TILE));
            alone.redraw(&looks);
            customize::settle(&mut alone);
            let pixels = |icon: &AppIcon| {
                let image = icon.image_in("phantom", half).expect("drawn").pixels().clone();
                (image.gamut(), image.to_rgba())
            };
            assert!(pixels(&s.app_icon) == pixels(&alone), "the picture in {half:?}, {after}: {rgb:?}");
        }
    }
}

fn hex() -> impl Strategy<Value = [u8; 3]> {
    prop_oneof![
        any::<[u8; 3]>(),
        // Past sRGB read as P3; in it, but not the same after a round trip through its bytes; gray.
        Just([0xff, 0x66, 0x0d]),
        Just([0x35, 0x09, 0x93]),
        any::<u8>().prop_map(|c| [c; 3]),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let unit = || 0.0f32..1.0;
    prop_oneof![
        4 => (1usize..7).prop_map(Step::Flip),
        2 => (hex(), any::<bool>()).prop_map(|(hex, enter)| Step::Type(hex, enter)),
        2 => ((unit(), unit()), unit(), any::<bool>()).prop_map(|(square, bar, drag)| Step::Pick { square, bar, drag }),
        1 => Just(Step::Reopen),
        1 => Just(Step::Undo),
        1 => Just(Step::Unset),
    ]
}

fn popup() -> impl Strategy<Value = Popup> {
    (prop_oneof![Just(Place::Customize), Just(Place::Editor)], 0..SIDES.len()).prop_map(|(place, side)| Popup { place, side: SIDES[side] })
}

proptest! {
    #![proptest_config(Config { cases: 12, ..Config::default() })]

    /// After any flips of the switch, hexes typed, picks and undos, every view of the color agrees;
    /// a flip reads the field's text in the other space and leaves it, so flipping there and back
    /// ends where it began.
    #[test]
    fn every_view_of_the_color_agrees_however_the_switch_is_flipped(popup in popup(), steps in prop::collection::vec(step(), 1..8)) {
        let mut d = popup.open();
        for (i, step) in steps.iter().enumerate() {
            let after = format!("step {i}, {step:?}");
            if let Some((rgb, text)) = popup.step(&mut d, step) {
                prop_assert_eq!(popup.colors(&d)[0], rgb, "{}", after);
                prop_assert_eq!(popup.shown(&d).map(|s| s.text), Some(text), "{}", after);
                popup.agrees(&mut d, &after);
            }
        }
        // Back to a color that's applied, then there and back.
        popup.step(&mut d, &Step::Flip(2));
        let was = (popup.colors(&d), popup.shown(&d).map(|s| (s.space, s.text)));
        for times in [2, 4] {
            popup.step(&mut d, &Step::Flip(times));
            prop_assert_eq!((popup.colors(&d), popup.shown(&d).map(|s| (s.space, s.text))), was.clone());
            popup.agrees(&mut d, "there and back");
        }
    }
}

/// The report (#1077): a P3 orange's icons went red as the switch was flipped there and back, since
/// the same hex in sRGB shared its picture.
#[test]
fn the_icons_keep_their_color_as_the_switch_is_flipped() {
    for side in SIDES {
        let popup = Popup { place: Place::Customize, side };
        let mut d = popup.open();
        popup.step(&mut d, &Step::Type([0xff, 0x66, 0x0d], true));
        for flip in 0..6 {
            popup.step(&mut d, &Step::Flip(1));
            popup.agrees(&mut d, &format!("flip {flip} on {side:?}"));
        }
        assert!(matches!(d.settings.state.app_icon.tint("phantom", side.appearances()[0], TILE), Tint::Color(Rgb::Srgb(_))));
    }
}

/// A hex typed with the switch on P3 and left in the field is P3's as the popup closes.
#[test]
fn a_hex_left_as_the_popup_closes_is_read_in_the_switchs_space() {
    for place in [Place::Customize, Place::Editor] {
        let popup = Popup { place, side: Side::Only(Appearance::Light) };
        let mut d = popup.open();
        for step in [Step::Flip(1), Step::Type([0xff, 0x66, 0x0d], false), Step::Reopen] {
            popup.step(&mut d, &step);
        }
        assert_eq!(popup.colors(&d), [Rgb::DisplayP3([0xff, 0x66, 0x0d])], "in {place:?}");
    }
}

/// A hex in P3's space whose color sRGB holds, its nearest sRGB bytes' P3 ones a byte off it: the
/// text stays through flips and Return, and so does the color.
#[test]
fn a_hex_that_rounds_stays_through_flips() {
    let hex = [0x35, 0x09, 0x93];
    assert_ne!(Rgb::p3(hex).p3_bytes(), hex, "it rounds");
    for place in [Place::Customize, Place::Editor] {
        let popup = Popup { place, side: Side::Only(Appearance::Light) };
        let mut d = popup.open();
        popup.step(&mut d, &Step::Type(hex, true));
        popup.step(&mut d, &Step::Flip(1));
        let mut read = Vec::new();
        for step in [Step::Flip(1), Step::Flip(1), Step::Type(hex, true), Step::Flip(1), Step::Flip(1)] {
            read.push((popup.step(&mut d, &step), popup.colors(&d)[0], popup.shown(&d).map(|s| s.text)));
        }
        for (want, color, text) in read {
            assert_eq!(want, Some((color, text.expect("open"))), "in {place:?}");
        }
    }
}

/// A flip of the switch on a color that's Original or Follow (#1080) only changes the space its hex
/// is written in: the color stays so, no step of Undo; a hex typed then is read in that space, and
/// closing the popup untouched leaves it so.
#[test]
fn a_flip_on_original_or_follow_sets_nothing_by_hand() {
    for place in [Place::Customize, Place::Editor] {
        for side in SIDES {
            let popup = Popup { place, side };
            let mut d = popup.open();
            let color = popup.colors(&d)[0];
            assert!(!popup.by_hand(&d), "{place:?} starts so");
            for flip in 1..=3 {
                popup.step(&mut d, &Step::Flip(1));
                let shown = popup.shown(&d).expect("open");
                let want = if flip % 2 == 1 { Space::P3 } else { Space::Srgb };
                assert_eq!((shown.space, shown.text.as_str()), (want, color.hex_in(want).as_str()), "{place:?} {side:?}");
                assert_eq!(popup.colors(&d)[0], color);
                assert!(!popup.by_hand(&d), "flip {flip} in {place:?} {side:?}");
                popup.agrees(&mut d, "flipped");
            }
            // Closed without typing or picking, on P3.
            popup.step(&mut d, &Step::Flip(1));
            popup.step(&mut d, &Step::Reopen);
            assert!(!popup.by_hand(&d), "closed untouched in {place:?} {side:?}");
            assert_eq!(popup.colors(&d)[0], color);
            // A hex typed after a flip is read in the switch's space.
            let mut d = popup.open();
            popup.step(&mut d, &Step::Flip(1));
            popup.step(&mut d, &Step::Type([0xff, 0x66, 0x0d], true));
            assert!(popup.by_hand(&d));
            assert_eq!(popup.colors(&d)[0], Rgb::DisplayP3([0xff, 0x66, 0x0d]), "in {place:?} {side:?}");
        }
    }
}

/// #1084: Follow pressed on a joined row of the editor whose halves' own colors differ (Light's and
/// Dark's Accent) splits the row by the editor's rule, so its popup closes; any other popup stays.
#[test]
fn follow_splits_a_joined_row_whose_halves_differ_and_nothing_else_closes_the_popup() {
    for place in [Place::Customize, Place::Editor] {
        for side in SIDES {
            let popup = Popup { place, side };
            let mut d = popup.open();
            popup.step(&mut d, &Step::Type([0, 0, 0], true));
            assert!(popup.by_hand(&d), "typed, in {place:?} {side:?}");
            assert!(popup.shown(&d).is_some(), "open after typing in {place:?} {side:?}");
            let name = if place == Place::Customize { "-original" } else { "-follow" };
            popup.press(&mut d, &popup.key(name));
            assert!(!popup.by_hand(&d), "unset, in {place:?} {side:?}");
            let splits = place == Place::Editor && side == Side::Both;
            assert_eq!(popup.shown(&d).is_none(), splits, "the popup in {place:?} {side:?}");
            if splits {
                assert!(d.settings.find(&popup.key("-swatch")).is_none(), "the row is split");
            }
        }
    }
}

/// #1084's second find, at more cases: a flip that sets nothing leaves the join that set the editor's
/// joined row up as the only step, so Undo splits the row; the popup is opened again joined.
#[test]
fn undo_after_a_flip_on_a_joined_row_leaves_a_popup_to_go_on_with() {
    let popup = Popup { place: Place::Editor, side: Side::Both };
    let mut d = popup.open();
    for step in [Step::Flip(1), Step::Undo] {
        popup.step(&mut d, &step);
    }
    assert!(popup.shown(&d).is_some());
}

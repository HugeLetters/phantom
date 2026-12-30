//! The App icon's Customize sheet (#417): Phantom's icon with a Tile color per half.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use rune::{Key, KeyEvent, Mods};

use super::super::{Desk, Which, focus_path, wait};
use super::{appearance_tab, file_id, manifest, scroll_to};
use crate::model::settings::customize::{can_follow, shown};
use crate::model::settings::{AppIcon, IconChange, Side};
use crate::platform::app_icon::Icons;
use crate::style::icon::ghost::{self, GHOST};
use crate::style::icon::{IconSettings, Tint};
use crate::style::setting::Rgb;
use crate::style::theme::{Appearance, Looks, Theme};
use crate::style::thieves::palette::Palette;

const TILE: &str = "tile";

/// The Appearance tab at `width`, the App icon following the style (Phantom's), each change to
/// the icons' settings recorded as it's kept.
pub(super) fn tab(width: f32) -> (Desk, Rc<RefCell<Vec<IconSettings>>>) {
    let mut d = appearance_tab();
    let kept = Rc::new(RefCell::new(Vec::new()));
    let keep = kept.clone();
    d.settings.state.app_icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), move |change| {
        if let IconChange::Tints(tints) = change {
            keep.borrow_mut().push(tints.clone());
        }
    });
    d.settings.set_viewport((width, 900.0), 2.0);
    d.settle();
    (d, kept)
}

/// The sheet open at `width`.
fn sheet(width: f32) -> (Desk, Rc<RefCell<Vec<IconSettings>>>) {
    let (mut d, kept) = tab(width);
    press(&mut d, "app-icon-edit");
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_some()), "it opens");
    (d, kept)
}

/// Presses `key`; an open picker that `key` isn't in is closed first, as a press outside it does.
/// The Tile row starts joined (both halves Original), so a press on a half's own swatch splits it
/// first; `customize-tile-both-…` and `customize-tile-split` are pressed as they are.
pub(super) fn press(d: &mut Desk, key: &str) {
    let open = d.settings.state.sheet.as_ref().and_then(|s| s.customize()).and_then(|c| c.picker.as_ref()).map(|p| (p.key, p.half));
    if let Some((setting, side)) = open
        && !key.starts_with(&format!("customize-{setting}-{}", side.key()))
    {
        crate::model::settings::customize::close_picker(&mut d.settings.state);
        d.settle();
    }
    if ["customize-tile-light", "customize-tile-dark"].iter().any(|half| key.starts_with(half))
        && d.settings.find("customize-tile-split").is_some()
    {
        super::press(d, "customize-tile-split");
    }
    super::press(d, key);
}

fn tint(d: &Desk, half: Appearance) -> Tint {
    d.settings.state.app_icon.tint("phantom", half, TILE)
}

fn picker_open(d: &Desk) -> bool {
    d.settings.state.sheet.as_ref().and_then(|s| s.customize()).is_some_and(|c| c.picker.is_some())
}

fn key(d: &mut Desk, key: Key) {
    d.settings.key(KeyEvent { key, mods: Mods::default() });
    d.settle();
}

/// Whether the button keyed `key` takes presses: something in it takes the focus.
fn enabled(d: &Desk, key: &str) -> bool {
    let elements = d.settings.elements();
    let button = elements.iter().position(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key:?}"));
    elements.iter().any(|e| (e.parent == Some(button) || e.key.as_deref() == Some(key)) && e.focusable)
}

fn element(d: &Desk, key: &str) -> rune::ElementInfo {
    d.settings.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// A row's Join or Split is offered only while the same icon is in both halves, and the row starts
/// joined (one swatch for both) where its two colors agree.
#[test]
fn a_row_offers_join_or_split_only_with_the_same_icon_in_both_halves() {
    let (mut d, _) = sheet(960.0);
    assert!(d.settings.find("customize-tile-both-swatch").is_some(), "the colors agree: one swatch for both");
    assert!(d.settings.find("customize-tile-light-swatch").is_none());
    assert!(d.settings.find("customize-tile-split").is_some(), "Split while it's joined");
    assert!(d.settings.find("customize-tile-join").is_none());
    press(&mut d, "customize-tile-split");
    assert!(d.settings.find("customize-tile-join").is_some(), "Join while it's split");
    assert!(d.settings.find("customize-tile-split").is_none());
    assert!(d.settings.find("customize-tile-light-swatch").is_some() && d.settings.find("customize-tile-dark-swatch").is_some());
    press(&mut d, "customize-cancel");

    // Another icon in each half: every row split, no button, and nothing in Light, whose icon has no Tile.
    d.settings.state.app_icon.choice = Some(Icons::Pair { dark: "phantom".into(), light: "full-moon".into() });
    d.settle();
    press(&mut d, "app-icon-edit");
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_some()), "it opens on Phantom's");
    assert!(d.settings.find("customize-tile-light-swatch").is_none() && d.settings.find("customize-tile-dark-swatch").is_some());
    assert!(d.settings.find("customize-tile-both-swatch").is_none());
    assert!(d.settings.find("customize-tile-split").is_none() && d.settings.find("customize-tile-join").is_none(), "no Join or Split");
}

/// A joined row's one swatch sets both halves' tints, one step of Undo.
#[test]
fn a_joined_row_sets_both_tints() {
    let (mut d, _) = sheet(960.0);
    press(&mut d, "customize-tile-both-swatch");
    assert!(picker_open(&d));
    let (x, y) = d.settings.find("customize-tile-both-square").expect("its square");
    d.settings.pointer_down(x, y);
    d.settings.pointer_up(x, y);
    d.settle();
    let Tint::Color(rgb) = tint(&d, Appearance::Light) else { panic!("set by hand: {:?}", tint(&d, Appearance::Light)) };
    assert_eq!(tint(&d, Appearance::Dark), Tint::Color(rgb), "Dark too");
    assert!(d.settings.find("customize-tile-both-swatch").is_some(), "still one swatch");
    press(&mut d, "customize-tile-both-original");
    assert_eq!((tint(&d, Appearance::Light), tint(&d, Appearance::Dark)), (Tint::Original, Tint::Original), "its buttons set both");
}

/// Split keeps what's set in each half: separate values stay split after Done, and the row opens
/// split the next time.
#[test]
fn split_then_done_keeps_separate_values() {
    let (mut d, kept) = sheet(960.0);
    press(&mut d, "customize-tile-split");
    press(&mut d, "customize-tile-light-swatch");
    let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
    d.settings.pointer_down(x, y);
    d.settings.pointer_up(x, y);
    d.settle();
    let Tint::Color(rgb) = tint(&d, Appearance::Light) else { panic!("set by hand") };
    assert_eq!(tint(&d, Appearance::Dark), Tint::Original, "Dark alone stays");
    press(&mut d, "customize-done");
    d.settle();
    assert_eq!((tint(&d, Appearance::Light), tint(&d, Appearance::Dark)), (Tint::Color(rgb), Tint::Original));
    assert_eq!(kept.borrow().len(), 1, "kept by Done");
    press(&mut d, "app-icon-edit");
    assert!(d.settings.find("customize-tile-join").is_some(), "the colors differ: it opens split");
}

/// A split row that's set to the other half's color stays split (the editor's rule), and a Join on
/// colors that differ copies Light's into Dark: a change ⌘Z takes back.
#[test]
fn join_copies_lights_color_into_dark() {
    let (mut d, _) = tab(960.0);
    d.settings.state.app_icon.set_tint("phantom", Appearance::Light, TILE, Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])));
    d.settings.state.app_icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Color(Rgb::Srgb([0x69, 0x33, 0xc2])));
    d.settle();
    press(&mut d, "app-icon-edit");
    assert!(d.settings.find("customize-tile-join").is_some(), "the colors differ: split");
    press(&mut d, "customize-tile-join");
    assert_eq!(tint(&d, Appearance::Dark), Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])), "Light's color wins");
    assert!(d.settings.find("customize-tile-both-swatch").is_some(), "one swatch");
    d.settings.key(super::cmd('z'));
    d.settle();
    assert_eq!(tint(&d, Appearance::Dark), Tint::Color(Rgb::Srgb([0x69, 0x33, 0xc2])), "one ⌘Z takes the Join back");
    // Equal again by hand, in the split row: it stays split.
    press(&mut d, "customize-tile-dark-swatch");
    d.settings.key(super::select_all());
    d.settings.paste("#3f7ed0");
    key(&mut d, Key::Enter);
    assert_eq!(tint(&d, Appearance::Dark), tint(&d, Appearance::Light));
    assert!(d.settings.find("customize-tile-dark-swatch").is_some(), "split by what was set in one column");
}

/// A Join is discarded like any other change unless Done keeps it: Escape puts back what the
/// sheet opened on, leaving no step.
#[test]
fn escape_discards_a_join() {
    let (mut d, kept) = tab(960.0);
    d.settings.state.app_icon.set_tint("phantom", Appearance::Light, TILE, Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])));
    d.settle();
    let opened = d.settings.state.app_icon.tints.clone();
    kept.borrow_mut().clear();
    press(&mut d, "app-icon-edit");
    press(&mut d, "customize-tile-join");
    assert_eq!(tint(&d, Appearance::Dark), tint(&d, Appearance::Light), "joined");
    key(&mut d, Key::Escape);
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_none()), "Escape closed it");
    assert_eq!(d.settings.state.app_icon.tints, opened, "put back");
    assert_eq!(tint(&d, Appearance::Dark), Tint::Original);
    assert!(kept.borrow().is_empty(), "nothing kept");
    assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "no step");
}

/// Edit… is on the App icon's row only while the icon shown has settings of its own:
/// Phantom's, following the style or chosen, in either half, or another's; not an image added.
#[test]
fn customize_shows_only_for_an_icon_with_settings() {
    let (mut d, _) = tab(960.0);
    let mut icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {}).with_added(vec![file_id(0)]);
    icon.load();
    icon.poll();
    d.settings.state.app_icon = icon;
    let shown = |d: &mut Desk, choice: Option<Icons>| {
        d.settings.state.app_icon.choice = choice;
        d.settle();
        d.settings.find("app-icon-edit").is_some()
    };
    assert!(shown(&mut d, None), "following the theme, Phantom's");
    assert!(shown(&mut d, Some(Icons::One { icon: "phantom".into() })), "Phantom's chosen");
    assert!(shown(&mut d, Some(Icons::Pair { dark: "phantom".into(), light: "full-moon".into() })), "Phantom's in Dark");
    assert!(shown(&mut d, Some(Icons::One { icon: "full-moon".into() })), "another with settings");
    assert!(!shown(&mut d, Some(Icons::One { icon: file_id(0) })), "an image added");
}

/// The preview of a tile past sRGB is drawn wide (#1029): rendered from the drawing's P3 bytes and
/// shown as Display P3 pixels; an sRGB tile's stays sRGB's.
#[test]
fn a_p3_tiles_preview_is_drawn_as_display_p3() {
    let mut icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
    icon.load_images(Rc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let looks = Looks::default();
    icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Color(Rgb::DisplayP3([0xff, 0x66, 0x0d])));
    icon.set_tint("phantom", Appearance::Light, TILE, Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])));
    icon.redraw(&looks);
    settle(&mut icon);
    let gamut = |half| icon.image_in("phantom", half).expect("drawn").pixels().gamut();
    assert_eq!(gamut(Appearance::Dark), rune::ColorGamut::DisplayP3, "a P3 tile");
    assert_eq!(gamut(Appearance::Light), rune::ColorGamut::Srgb, "an sRGB tile");
    let drawing = |half| icon.drawing_in("phantom", half).expect("its drawing");
    assert_eq!(Appearance::BOTH.map(|half| drawing(half).gamut()), Appearance::BOTH.map(gamut), "and their drawings");
    assert_eq!(drawing(Appearance::Dark).image().wait().ok(), Some([256, 256]), "a full square");
}

/// The icons' pictures are decoded at the size the tiles draw them at, at most (a 1024 px picture
/// with mips is 5.6 MB, 14 of them 75 MB: #478), never smaller than the largest tile needs, and
/// keep the gamut they have at full size (the shipped ones are all sRGB; an added image's: see
/// `an_added_p3_image_stays_p3_at_tile_size`).
#[test]
fn the_tiles_pictures_are_decoded_at_the_size_they_are_drawn_at() {
    let cache = Rc::new(rune::ImageCache::new(Arc::new(|| {})));
    let mut icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
    icon.load_images(cache.clone());
    let manifest = manifest();
    for shipped in manifest.icons() {
        let image = icon.image(&shipped.id).expect("a picture");
        // 64 pt, at the largest zoom (200%), on a 2x display.
        assert_eq!(image.wait().ok(), Some([256, 256]), "{} is decoded at 256 px", shipped.id);
        let full = cache.load(shipped.bytes.clone());
        full.wait().expect("the full picture");
        assert_eq!(image.pixels().gamut(), full.pixels().gamut(), "{} keeps its gamut", shipped.id);
    }
}

/// A fresh install's icon is Original in both halves: nothing is drawn, the row and tiles show the
/// shipped picture itself, and nothing is kept. A tile color draws it (resvg) and shows that.
#[test]
fn the_default_is_original_and_draws_the_shipped_icon() {
    let mut icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
    icon.load_images(Rc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let looks = Looks::default();
    icon.redraw(&looks);
    for half in Appearance::BOTH {
        assert_eq!(icon.tint("phantom", half, TILE), Tint::Original);
        assert_eq!(icon.drawing("phantom", half), None, "nothing drawn in {half:?}");
        assert_eq!(icon.image_in("phantom", half).map(|i| i.id()), icon.image("phantom").map(|i| i.id()), "the shipped picture");
    }
    assert!(icon.tints.is_empty(), "nothing kept");
    icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])));
    icon.redraw(&looks);
    settle(&mut icon);
    let drawn = icon.image_in("phantom", Appearance::Dark).expect("drawn").clone();
    assert_ne!(Some(drawn.id()), icon.image("phantom").map(|i| i.id()), "Dark shows the tinted icon");
    assert_eq!(drawn.wait().ok(), Some([256, 256]), "rendered at the size the tiles need");
    assert_eq!(icon.image_in("phantom", Appearance::Light).map(|i| i.id()), icon.image("phantom").map(|i| i.id()), "Light as shipped");
    // The same inputs again render nothing new; another look's Accent, followed, does.
    icon.redraw(&looks);
    assert_eq!(icon.image_in("phantom", Appearance::Dark).map(|i| i.id()), Some(drawn.id()), "kept while the same");
}

/// What each half shows as a picture of its own, Light then Dark, as Linux's dock draws it: the
/// shipped picture for the default icon, an icon's own image, the default customized as its
/// drawing; nothing while an image the choice names is still being read.
#[test]
fn each_half_shows_the_shipped_picture_an_image_or_a_drawing() {
    use crate::platform::dock_icon::Shown;
    let looks = Looks::default();
    let mut icon = AppIcon::new(Some(manifest()), None, looks.app_icons(), |_| {});
    icon.redraw(&looks);
    assert_eq!(icon.shown(), Some([Shown::Shipped, Shown::Shipped]));

    icon.choice = Some(Icons::Pair { dark: "dark-hour".into(), light: "full-moon".into() });
    let ids = icon.shown().map(|halves| halves.map(|h| if let Shown::Image(i) = h { i.id.clone() } else { format!("{h:?}") }));
    assert_eq!(ids, Some(["full-moon".to_owned(), "dark-hour".to_owned()]));

    icon.choice = None;
    icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0])));
    icon.redraw(&looks);
    let svg = icon.drawing("phantom", Appearance::Dark).expect("drawn");
    assert_eq!(icon.shown(), Some([Shown::Shipped, Shown::Drawn(svg)]));

    let mut icon = AppIcon::new(Some(manifest()), Some(Icons::One { icon: file_id(0) }), looks.app_icons(), |_| {});
    icon.hold_loads();
    icon.load();
    assert_eq!(icon.shown(), None, "the image isn't read yet");
    icon.release_loads();
    assert_eq!(icon.poll(), [crate::model::settings::Arrival::Loaded]);
    assert!(matches!(icon.shown(), Some([Shown::Image(a), Shown::Image(b)]) if a.id == file_id(0) && b.id == file_id(0)));
}

/// A drag in the picker sets the Tile by hand in that half alone: the swatch shows it with the
/// accent ring's word on hover, the icon is drawn with it, and it's kept as `"#rrggbb"`.
#[test]
fn a_pick_sets_the_tile_by_hand_and_it_sticks() {
    let (mut d, kept) = sheet(960.0);
    press(&mut d, "customize-tile-light-swatch");
    assert!(picker_open(&d), "the swatch opens the picker");
    let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
    d.settings.pointer_down(x, y);
    d.settings.pointer_up(x, y);
    d.settle();
    let Tint::Color(rgb) = tint(&d, Appearance::Light) else { panic!("set by hand: {:?}", tint(&d, Appearance::Light)) };
    assert_eq!(tint(&d, Appearance::Dark), Tint::Original, "Dark untouched");
    assert!(d.settings.state.app_icon.drawing("phantom", Appearance::Light).is_some_and(|svg| svg.contains("stop-color")), "drawn");
    assert!(kept.borrow().is_empty(), "shown, not kept, while the sheet is open");
    key(&mut d, Key::Escape);
    assert!(!picker_open(&d), "Escape closes the picker");
    assert_eq!(element(&d, "customize-tile-light-swatch").help.as_deref(), Some(format!("{} · set by hand", rgb.text()).as_str()));
    // Typed in the hex field, Return sets it too.
    press(&mut d, "customize-tile-dark-swatch");
    d.settings.key(super::select_all());
    d.settings.paste("#6933c2");
    key(&mut d, Key::Enter);
    assert_eq!(tint(&d, Appearance::Dark), Tint::Color(Rgb::Srgb([0x69, 0x33, 0xc2])), "the hex typed");
    press(&mut d, "customize-done");
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_none()), "Done closes it");
    assert_eq!(tint(&d, Appearance::Light), Tint::Color(rgb), "and keeps what was set");
    d.settle();
    let kept = kept.borrow();
    assert_eq!(kept.len(), 1, "kept once, by Done");
    assert_eq!(
        serde_json::to_value(&kept[0]).unwrap(),
        serde_json::json!({"phantom": {"light": {"tile": {"srgb": rgb.srgb()}}, "dark": {"tile": {"srgb": [0x69, 0x33, 0xc2]}}}})
    );
}

/// The Tile's picker is the style colors' (#1029): on a wide-color screen it's P3's with the
/// `sRGB | P3` switch, a pick of a color only P3 has is stored as P3 and flips the switch, the same
/// hex typed is read in the switch's space; the icon is drawn keeping P3. On an sRGB screen it
/// has no switch and stores sRGB.
#[test]
fn the_tile_picker_reaches_p3_on_a_wide_screen() {
    use crate::style::oklab::Gamut;
    use crate::style::setting::Space;
    let (mut d, _) = sheet(960.0);
    let switch = |d: &Desk| d.settings.find("customize-tile-light-space").is_some();
    press(&mut d, "customize-tile-light-swatch");
    assert!(switch(&d), "the switch is there on a wide-color screen");
    // Full saturation at a red hue is past sRGB: a P3 color, its P3 hex in the field.
    let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
    d.settings.pointer_down(x - 150.0, y - 60.0);
    d.settings.pointer_up(x - 150.0, y - 60.0);
    d.settle();
    let (bx, by) = d.settings.find("customize-tile-light-bar").expect("its bar");
    d.settings.pointer_down(bx, by - 80.0);
    d.settings.pointer_up(bx, by - 80.0);
    d.settle();
    let Tint::Color(picked) = tint(&d, Appearance::Light) else { panic!("set by hand") };
    assert!(matches!(picked, Rgb::DisplayP3(_)), "a color only P3 has is stored as P3: {picked:?}");
    let picker = |d: &Desk| {
        d.settings
            .state
            .sheet
            .as_ref()
            .and_then(|s| s.customize())
            .and_then(|c| c.picker.as_ref().map(|p| (p.gamut, p.space, p.field.text.clone())))
    };
    assert_eq!(picker(&d), Some((Gamut::P3, Space::P3, picked.hex_in(Space::P3))), "the switch on P3, its hex");
    assert!(
        d.settings.state.app_icon.drawing("phantom", Appearance::Light).is_some_and(|svg| svg.contains("color(display-p3")),
        "drawn keeping P3"
    );
    // The same text, flipped, is sRGB's: the color changes, the text doesn't.
    let text = picked.hex_in(Space::P3);
    press(&mut d, "customize-tile-light-space-srgb");
    assert_eq!(tint(&d, Appearance::Light), Tint::Color(Rgb::parse(&text, Space::Srgb).unwrap()));
    assert_eq!(picker(&d).map(|p| p.2), Some(text.clone()), "the text stays");
    assert!(
        d.settings.state.app_icon.drawing("phantom", Appearance::Light).is_some_and(|svg| !svg.contains("display-p3")),
        "an sRGB tile is drawn as before"
    );
    // On an sRGB screen: no switch, sRGB.
    d.settings.update(|s, _| {
        crate::model::settings::to_screen(s, Gamut::Srgb);
    });
    d.settle();
    assert!(!switch(&d), "no switch on an sRGB screen");
    assert_eq!(picker(&d).map(|p| (p.0, p.1)), Some((Gamut::Srgb, Space::Srgb)));
}

/// Arrows in a segmented choice pick the option beside it and keep the focus on the switch, as
/// Tone's and the tab bars' do (#1338): Left or Right on the `sRGB | P3` switch flips it and
/// the Hex field doesn't take the focus.
#[test]
fn an_arrow_on_the_space_switch_keeps_the_focus_on_it() {
    use crate::style::setting::Space;
    let (mut d, _) = sheet(960.0);
    press(&mut d, "customize-tile-light-swatch");
    // A press on the switch's current side picks nothing and leaves it focused.
    press(&mut d, "customize-tile-light-space-srgb");
    let focus = |d: &Desk| focus_path(&d.settings).unwrap_or_default();
    assert!(focus(&d).contains("customize-tile-light-space-srgb"), "the switch is focused: {}", focus(&d));
    let space = |d: &Desk| d.settings.state.sheet.as_ref().and_then(|s| s.customize()).and_then(|c| c.picker.as_ref()).map(|p| p.space);
    for (key, to, on) in [(Key::Right, Space::P3, "p3"), (Key::Left, Space::Srgb, "srgb")] {
        d.settings.key(KeyEvent { key, mods: Mods::default() });
        d.settle();
        assert_eq!(space(&d), Some(to), "the arrow picks the option beside it");
        assert!(focus(&d).contains(&format!("customize-tile-light-space-{on}")), "the focus stays on the switch: {}", focus(&d));
    }
}

/// The dock shows the tints kept: a pick in Customize, Escape and Cancel leave it as it was, Done
/// gives it the drawing, and a launch with the tints saved gives it the drawing at once.
#[test]
fn the_dock_shows_the_tints_kept_by_done() {
    use crate::platform::dock_icon::Shown;
    let dock =
        |icon: &AppIcon| icon.shown().map(|halves| halves.map(|h| if let Shown::Drawn(svg) = h { Some(svg.to_owned()) } else { None }));
    let pick = |d: &mut Desk| {
        press(d, "customize-tile-light-swatch");
        let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
        d.settings.pointer_down(x, y);
        d.settings.pointer_up(x, y);
        d.settle();
        assert!(d.settings.state.app_icon.drawing("phantom", Appearance::Light).is_some(), "the sheet shows the pick");
    };
    let (mut d, _) = sheet(960.0);
    let shipped = Some([None, None]);
    assert_eq!(dock(&d.settings.state.app_icon), shipped);
    pick(&mut d);
    assert_eq!(dock(&d.settings.state.app_icon), shipped, "a live pick");
    key(&mut d, Key::Escape);
    key(&mut d, Key::Escape);
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_none()), "Escape closed it");
    assert_eq!(dock(&d.settings.state.app_icon), shipped, "Escape");
    press(&mut d, "app-icon-edit");
    pick(&mut d);
    press(&mut d, "customize-cancel");
    assert_eq!(dock(&d.settings.state.app_icon), shipped, "Cancel");
    press(&mut d, "app-icon-edit");
    pick(&mut d);
    let svg = d.settings.state.app_icon.drawing("phantom", Appearance::Light).map(str::to_owned);
    press(&mut d, "customize-done");
    assert_eq!(dock(&d.settings.state.app_icon), Some([svg.clone(), None]), "Done");
    let looks = Looks::default();
    let mut launched = AppIcon::new(Some(manifest()), None, looks.app_icons(), |_| {}).with_tints(d.settings.state.app_icon.tints.clone());
    launched.redraw(&looks);
    assert_eq!(dock(&launched), Some([svg, None]), "a launch with the tints saved");
}

/// The picker's Original and Follow the look: each sets its half, the one in use off.
#[test]
fn original_and_follow_theme() {
    let (mut d, _) = sheet(960.0);
    press(&mut d, "customize-tile-dark-swatch");
    assert!(!enabled(&d, "customize-tile-dark-original"), "Original is in use");
    press(&mut d, "customize-tile-dark-follow");
    assert_eq!(tint(&d, Appearance::Dark), Tint::Follow);
    let background = d.main.state.looks.borrow().shown(Appearance::Dark).resolved.color("background").unwrap();
    assert_eq!(element(&d, "customize-tile-dark-swatch").fill, background.color(), "the swatch shows the look's Background");
    assert!(!enabled(&d, "customize-tile-dark-follow"), "in use");
    press(&mut d, "customize-tile-dark-original");
    assert_eq!(tint(&d, Appearance::Dark), Tint::Original);
    assert_eq!(d.settings.state.app_icon.drawing("phantom", Appearance::Dark), None, "the shipped picture again");
    // Cancel puts back what the sheet opened on.
    press(&mut d, "customize-tile-light-swatch");
    press(&mut d, "customize-tile-light-follow");
    press(&mut d, "customize-cancel");
    assert_eq!(tint(&d, Appearance::Light), Tint::Original, "Cancel");
}

/// Each half follows the style it shows, here Light Phantom's and Dark Phantom Thieves', in the
/// swatch and in the drawing.
#[test]
fn each_half_follows_the_style_it_shows() {
    crate::style::BEGUN_LISTED.set(true);
    let (mut d, _) = tab(960.0);
    let thieves = crate::style::ThemeHalf::defaults(&crate::style::thieves::THIEVES);
    let theme = Theme { dark: thieves, ..Theme::fresh() };
    *d.main.state.looks.borrow_mut() = Looks::new(theme, |_: &Theme| {});
    let s = &mut d.settings.state;
    let looks = s.looks.clone();
    for half in Appearance::BOTH {
        assert!(can_follow(s, "phantom", half), "{half:?} has colors to follow");
        s.app_icon.set_tint("phantom", half, TILE, Tint::Follow);
    }
    s.app_icon.redraw(&looks.borrow());
    let [light, dark] = Appearance::BOTH.map(|half| {
        let colors = GHOST.colors(looks.borrow().shown(half), half).expect("its style gives some");
        assert_eq!(shown(s, "phantom", half, TILE), Some(colors.tile), "the swatch in {half:?}");
        let svg = s.app_icon.drawing("phantom", half).expect("drawn");
        assert!(svg.contains(&format!(r#"fill="{0}" stroke="{0}""#, colors.ghost.hex())), "the ghost in {half:?}");
        assert_eq!(svg.matches(&format!(r#"fill="{}"/>"#, colors.eyes.hex())).count(), 2, "the eyes in {half:?}");
        colors
    });
    assert_ne!(light, dark);
}

/// Phantom Thieves' two icons differ, though its look is the same in both halves: a red tile with an
/// off-white ghost and black eyes in Light, a black tile with a red ghost and off-white eyes in Dark.
#[test]
fn phantom_thieves_colors_each_halfs_icon() {
    crate::style::BEGUN_LISTED.set(true);
    let look = crate::style::Look::build(&crate::style::ThemeHalf::defaults(&crate::style::thieves::THIEVES));
    let [red, black, paper] = [Palette::default().primary, Palette::default().black, Palette::default().paper].map(Rgb::of);
    for (half, tile, ghost, eyes) in [(Appearance::Light, red, paper, black), (Appearance::Dark, black, red, paper)] {
        assert_eq!(GHOST.colors(&look, half), Some(ghost::Colors { tile, ghost, eyes }), "{half:?}");
    }
}

/// Follow theme shows Phantom Thieves' own icon, the pair Phantom Thief: in each half the icon of the style that half
/// shows, in the row, the sheet's tile and what the Dock gets. It has a color of its own (#1701), so Edit… is
/// there, as for the ghost; an icon picked by hand stays.
#[test]
fn follow_theme_shows_phantom_thieves_own_icon_in_the_halves_it_shows() {
    use crate::platform::dock_icon::Shown;
    crate::style::BEGUN_LISTED.set(true);
    let (mut d, _) = tab(960.0);
    let thieves = || crate::style::ThemeHalf::defaults(&crate::style::thieves::THIEVES);
    let phantom = |dark| crate::style::ThemeHalf::phantom(dark);
    let (deep, red) = ("phantom-thief-alt", "phantom-thief");
    // Light's style and Dark's, and what Dark and Light then show.
    let cases = [
        (thieves(), thieves(), [deep, red]),
        (thieves(), phantom(true), ["phantom", red]),
        (phantom(false), thieves(), [deep, "phantom"]),
        (phantom(false), phantom(true), ["phantom", "phantom"]),
    ];
    for (light, dark, shows) in cases {
        for (half, look) in [(Appearance::Light, light), (Appearance::Dark, dark)] {
            d.main.state.looks.borrow_mut().set(half, look);
        }
        let icons = d.main.state.looks.borrow().app_icons();
        d.settings.state.app_icon.follow(icons);
        d.settle();
        let icon = &d.settings.state.app_icon;
        assert_eq!(icon.sides(), Some(shows.map(str::to_owned)));
        assert_eq!([true, false].map(|dark| icon.style_icon(dark).expect("the style's")), shows, "Follow theme's tile");
        let dock = icon.shown().expect("read").map(|half| match half {
            Shown::Image(image) => image.id.clone(),
            _ => "phantom".to_owned(),
        });
        assert_eq!(dock, [shows[1], shows[0]], "the Dock's Light, then Dark");
        assert!(d.settings.find("app-icon-edit").is_some(), "Edit… with {shows:?}");
    }

    for half in Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(half, thieves());
    }
    let pair = manifest().pairs().iter().find(|p| p.name == "Phantom Thief").expect("shipped").icons();
    assert_eq!(d.main.state.looks.borrow().app_icons(), pair);
    d.settings.state.app_icon.choice = Some(Icons::One { icon: "phantom".into() });
    assert_eq!(d.settings.state.app_icon.sides(), Some(["phantom", "phantom"].map(str::to_owned)), "picked by hand");
}

/// With the Dark look a style's that gives the icon no colors, Dark's Follow the look is off and says why on hover;
/// Light's stays on. A Follow kept for that half draws the icon's own colors.
#[test]
fn follow_is_off_with_why_on_a_half_of_another_style() {
    let (mut d, _) = tab(960.0);
    let sample = crate::style::ThemeHalf::defaults(crate::style::find("sample").unwrap());
    let theme = Theme { dark: sample, ..Theme::fresh() };
    *d.main.state.looks.borrow_mut() = Looks::new(theme, |_: &Theme| {});
    d.settings.state.app_icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Follow);
    d.settings.state.app_icon.redraw(&d.main.state.looks.borrow());
    assert_eq!(d.settings.state.app_icon.drawing("phantom", Appearance::Dark), None, "nothing to follow: Original");
    d.settle();
    press(&mut d, "app-icon-edit");
    press(&mut d, "customize-tile-dark-swatch");
    assert!(!enabled(&d, "customize-tile-dark-follow"), "off in Dark");
    let at = super::super::generated::rect_of(&d.settings, "customize-tile-dark-follow").expect("the button");
    d.settings.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    wait(&mut d.settings, 0.1);
    wait(&mut d.settings, 0.9);
    let tip = d.settings.help_tooltip().map(|(t, _)| t.to_owned());
    assert_eq!(tip.as_deref(), Some("Your Dark theme\u{2019}s style has no colors for this icon"), "why, on hover");
    key(&mut d, Key::Escape);
    press(&mut d, "customize-tile-light-swatch");
    assert!(enabled(&d, "customize-tile-light-follow"), "on in Light");
    assert_eq!(element(&d, "customize-tile-light-follow").help, None, "nothing to say");
}

/// With Full Keyboard Access off, Tab reaches each swatch, Cancel and Done, and in the picker its
/// square, bar, field and buttons; Space on a swatch opens its picker; Escape closes the picker
/// first, then cancels the sheet; Return presses Done. VoiceOver names the swatches by half.
#[test]
fn the_keyboard_reaches_and_presses_everything() {
    let (mut d, _) = sheet(960.0);
    d.settings.set_full_keyboard_access(false);
    let keyed = |path: String| path.split('/').rev().find(|p| p.starts_with("customize-")).map(str::to_owned).unwrap_or(path);
    let round = |d: &mut Desk, n: usize| -> Vec<String> {
        (0..n)
            .map(|_| {
                key(d, Key::Tab);
                keyed(focus_path(&d.settings).unwrap_or_default())
            })
            .collect()
    };
    // Joined, the one swatch and its Split; Space on Split splits the row.
    let mut stops = round(&mut d, 4);
    let first = stops.iter().position(|k| k == "customize-tile-both-swatch").unwrap_or_else(|| panic!("{stops:?}"));
    stops.rotate_left(first);
    assert_eq!(stops, ["customize-tile-both-swatch", "customize-tile-split", "customize-cancel", "customize-done"]);
    while keyed(focus_path(&d.settings).unwrap_or_default()) != "customize-tile-split" {
        key(&mut d, Key::Tab);
    }
    key(&mut d, Key::Text(" ".into()));
    assert!(d.settings.find("customize-tile-join").is_some(), "Space presses Split");
    let mut stops = round(&mut d, 5);
    let first = stops.iter().position(|k| k == "customize-tile-light-swatch").unwrap_or_else(|| panic!("{stops:?}"));
    stops.rotate_left(first);
    assert_eq!(
        stops,
        ["customize-tile-light-swatch", "customize-tile-dark-swatch", "customize-tile-join", "customize-cancel", "customize-done"]
    );
    // To Dark's swatch, and Space.
    while keyed(focus_path(&d.settings).unwrap_or_default()) != "customize-tile-dark-swatch" {
        key(&mut d, Key::Tab);
    }
    key(&mut d, Key::Text(" ".into()));
    assert!(picker_open(&d), "Space opens the picker");
    let mut stops = round(&mut d, 5);
    let first = stops.iter().position(|k| k == "customize-tile-dark-square").unwrap_or_else(|| panic!("{stops:?}"));
    stops.rotate_left(first);
    assert_eq!(
        stops,
        [
            "customize-tile-dark-square",
            "customize-tile-dark-bar",
            "customize-tile-dark",
            "customize-tile-dark-space-srgb",
            "customize-tile-dark-follow"
        ]
    );
    while keyed(focus_path(&d.settings).unwrap_or_default()) != "customize-tile-dark-follow" {
        key(&mut d, Key::Tab);
    }
    key(&mut d, Key::Text(" ".into()));
    assert_eq!(tint(&d, Appearance::Dark), Tint::Follow, "Space presses Follow theme");
    key(&mut d, Key::Escape);
    assert!(!picker_open(&d), "Escape closes the picker first");
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_some()), "the sheet stays");
    assert_eq!(element(&d, "customize-tile-dark-swatch").label.as_deref(), Some("Dark Tile"));
    key(&mut d, Key::Enter);
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_none()), "Return presses Done");
    assert_eq!(tint(&d, Appearance::Dark), Tint::Follow, "kept");
    press(&mut d, "app-icon-edit");
    key(&mut d, Key::Escape);
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_none()), "Escape cancels it");
}

/// Nothing in the sheet or its picker is cut, at the widest and at the 640 pt minimum, and the
/// picker holds its buttons, in either half.
#[test]
fn nothing_is_cut_at_960_and_640() {
    for width in [960.0, 640.0] {
        for half in ["light", "dark"] {
            let (mut d, _) = sheet(width);
            press(&mut d, &format!("customize-tile-{half}-swatch"));
            scroll_to(&mut d.settings, "customize-tile");
            for e in d.settings.elements().into_iter().filter(|e| !e.exiting && e.text.is_some()) {
                assert!(!e.text_cut, "at {width} pt {:?} is cut: {:?}", e.text, e.rect);
            }
            let popup = element(&d, &format!("customize-tile-{half}-popup")).rect;
            assert!(popup[0] >= 0.0 && popup[0] + popup[2] <= width + 0.5, "at {width} pt the picker {popup:?} is inside");
            super::popup_holds_its_parts(&d, &format!("customize-tile-{half}-popup"), width);
            for part in ["original", "follow"] {
                let r = element(&d, &format!("customize-tile-{half}-{part}")).rect;
                let inside = r[0] >= popup[0] - 0.5 && r[0] + r[2] <= popup[0] + popup[2] + 0.5;
                assert!(inside, "at {width} pt {half}'s {part} {r:?} is in the picker {popup:?}");
            }
        }
    }
}

/// The Customize sheet's steps are Original and Follow the look on the Light Tile.
fn the_customize_sheet() -> super::SheetKind {
    super::SheetKind {
        before: |d| {
            press(d, "preset-1-edit");
            press(d, "edit-tone-join");
            press(d, "edit-done");
        },
        before_value: |d| format!("{:?}", super::night_tone(d)),
        open: |d| press(d, "app-icon-edit"),
        step: |d, i| {
            if !picker_open(d) {
                press(d, "customize-tile-light-swatch");
            }
            press(d, if i % 2 == 0 { "customize-tile-light-follow" } else { "customize-tile-light-original" });
        },
        done: |d| press(d, "customize-done"),
        value: |d| format!("{:?}", d.settings.state.app_icon.tints),
        key: "customize-done",
    }
}

/// Customize follows a sheet's undo rules (#87): ⌘Z takes only its own steps and it stays open;
/// Done makes the visit one step, which one ⌘Z in the main window takes back.
#[test]
fn the_customize_sheets_undo_follows_a_sheets_rules() {
    super::a_sheets_undo_follows_the_rules(the_customize_sheet());
}

/// A drag in the square is one step, Cancel leaves none, and Edit ▸ Undo names the visit.
#[test]
fn a_drag_is_one_step_and_cancel_leaves_none() {
    let (mut d, _) = sheet(960.0);
    press(&mut d, "customize-tile-light-swatch");
    let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
    d.settings.pointer_down(x, y);
    d.settings.pointer_move(x + 8.0, y + 8.0);
    d.settings.pointer_move(x + 16.0, y + 4.0);
    d.settings.pointer_up(x + 16.0, y + 4.0);
    d.settle();
    assert!(matches!(tint(&d, Appearance::Light), Tint::Color(_)));
    d.settings.key(super::cmd('z'));
    d.settle();
    assert_eq!(tint(&d, Appearance::Light), Tint::Original, "one ⌘Z takes the whole drag");
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.customize().is_some()), "the sheet stays open");
    // Cancel: put back, none of its steps left.
    press(&mut d, "customize-tile-dark-swatch");
    press(&mut d, "customize-tile-dark-follow");
    press(&mut d, "customize-cancel");
    d.settle();
    assert_eq!(tint(&d, Appearance::Dark), Tint::Original);
    assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "no step");
    // Done after a change: named.
    press(&mut d, "app-icon-edit");
    press(&mut d, "customize-tile-dark-swatch");
    press(&mut d, "customize-tile-dark-follow");
    press(&mut d, "customize-done");
    d.settle();
    assert_eq!(crate::changes::menu_title(&d.main.state), "Undo App Icon Colors Change");
    d.settings.key(super::cmd('z'));
    d.settle();
    assert_eq!(tint(&d, Appearance::Dark), Tint::Original, "one ⌘Z takes the visit");
}

/// The icon Tile's picker at the 640x320 minimum, in either half.
#[test]
fn the_tile_picker_fits_the_minimum_window() {
    for half in ["light", "dark"] {
        super::minimum_window_holds_the_popup(|y| {
            let (mut d, _) = sheet(640.0);
            d.settings.set_viewport((640.0, 320.0), 2.0);
            d.settle();
            press(&mut d, "customize-tile-split");
            super::press_at(&mut d, &format!("customize-tile-{half}-swatch"), y);
            (d, format!("customize-tile-{half}-popup"))
        });
    }
}

/// The sheet at `width` by `height` in Phantom Thieves, its Tile split.
fn thieves_sheet(width: f32, height: f32) -> Desk {
    let (mut d, _) = tab(width);
    let thieves = crate::style::begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    for half in Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(half, crate::style::ThemeHalf::defaults(thieves));
    }
    // The ghost, picked by hand.
    d.settings.state.app_icon.choice = Some(Icons::One { icon: "phantom".into() });
    d.settings.set_viewport((width, height), 2.0);
    d.settle();
    press(&mut d, "app-icon-edit");
    d.settings.update(|s, _| crate::model::settings::customize::split(s, TILE));
    d.settle();
    d
}

/// The middle of the element keyed `key`.
fn middle(d: &Desk, key: &str) -> (f32, f32) {
    let r = element(d, key).rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// Phantom Thieves' swatch is a card larger than Phantom's, with copies and a tag round it: the whole card takes
/// the press, and the picker opens clear of all of it, on whichever side it opens.
#[test]
fn phantom_thieves_picker_opens_clear_of_its_swatchs_card() {
    // The card's middle to the picker's box: the tag reaches 23 points, the sheet's rim and shadow 9 past its box.
    const CLEAR: f32 = 31.0;
    let mut sides = [false; 2];
    for (width, height) in [(1440.0, 900.0), (960.0, 600.0), (760.0, 620.0), (640.0, 600.0), (640.0, 320.0)] {
        for half in ["light", "dark"] {
            let mut d = thieves_sheet(width, height);
            let swatch = format!("customize-tile-{half}-swatch");
            scroll_to(&mut d.settings, &swatch);
            // By the card's corner, past where Phantom's swatch ends.
            let (x, y) = middle(&d, &swatch);
            d.settings.pointer_down(x - 14.0, y - 14.0);
            d.settings.pointer_up(x - 14.0, y - 14.0);
            d.settle();
            assert!(picker_open(&d), "{width}x{height} {half}: the card's corner opens the picker");
            d.wait(1.0);
            let (x, y) = middle(&d, &swatch);
            let [px, py, pw, ph] = element(&d, &format!("customize-tile-{half}-popup")).rect;
            let (right, left) = (px - x, x - (px + pw));
            let off = right.max(left).max(py - y).max(y - (py + ph));
            // No room beside, below or above Dark's there: it takes the window's middle, over it, as in Phantom.
            if (width, height, half) == (640.0, 320.0, "dark") {
                assert_eq!(px, (width - pw) / 2.0, "in the middle");
                continue;
            }
            assert!(off >= CLEAR - 0.5, "{width}x{height} {half}: the picker {:?} by {x}, {y}", [px, py, pw, ph]);
            sides[0] |= right >= CLEAR - 0.5;
            sides[1] |= left >= CLEAR - 0.5;
        }
    }
    assert_eq!(sides, [true; 2], "opened on either side");
}

/// A color is exact in the window of Phantom Thieves' card, one set by hand is told from one that isn't by more than
/// its color, and each field of the picker shows the keyboard.
#[test]
fn phantom_thieves_swatch_is_the_exact_color_and_its_picker_shows_the_keyboard() {
    let mut d = thieves_sheet(960.0, 900.0);
    let swatch = "customize-tile-dark-swatch";
    let shot = |d: &mut Desk, key: &str| d.settings.capture_subtree_pixels(key).expect("drawn on the CPU").rgba().to_vec();
    let color = element(&d, swatch).label.expect("named");
    assert_eq!(color, "Dark Tile");
    d.wait(1.0);
    let theme = shot(&mut d, swatch);
    d.settings.update(|s, _| s.app_icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Color(Rgb::Srgb([0x3f, 0x7e, 0xd0]))));
    d.wait(1.0);
    let by_hand = shot(&mut d, swatch);
    let exact = by_hand.chunks(4).filter(|p| p[..] == [0x3f, 0x7e, 0xd0, 0xff]).count();
    assert!(exact > 1200, "the window is that blue and nothing else: {exact} pixels of it");
    // Told apart where the window isn't: the tag over the corner.
    let others = theme.chunks(4).zip(by_hand.chunks(4)).filter(|(a, b)| a != b && b[..] != [0x3f, 0x7e, 0xd0, 0xff]).count();
    assert!(others > 100, "set by hand shows past its color: {others} pixels");

    press(&mut d, swatch);
    d.wait(1.0);
    // The cyan right of each field, in the popup's points (2 pixels each): the square ends at 316, the bar lies from
    // 332 to 348, and both end at 180.
    let cyan = |d: &mut Desk, field: &str, [from, to]: [u32; 2]| {
        d.front(Which::Settings);
        d.settings.update(|_, tx| tx.focus(format!("customize-tile-dark-{field}"), true));
        d.wait(1.0);
        let shot = d.settings.capture_subtree_pixels("customize-tile-dark-popup").expect("drawn on the CPU");
        let count = shot.with_rgba(|w, _, rgba| {
            let right = |(i, p): &(u32, &[u8])| (from * 2..to * 2).contains(&(i % w)) && i / w < 190 * 2 && p[0] < 0x70;
            (0..).zip(rgba.chunks(4)).filter(|at| right(at) && at.1[1] > 0xc8 && at.1[2] > 0xd8).count()
        });
        count.expect("its pixels")
    };
    let [square, bar] = [[317, 326], [349, 360]];
    let (on, off) = (cyan(&mut d, "square", square), cyan(&mut d, "bar", square));
    assert!(on > off + 200, "the square has a cyan copy with the keyboard: {on}, without it {off}");
    let (on, off) = (cyan(&mut d, "bar", bar), cyan(&mut d, "square", bar));
    assert!(on > off + 200, "the bar has a cyan copy with the keyboard: {on}, without it {off}");
}

/// Every render done and shown.
pub(super) fn settle(icon: &mut AppIcon) {
    while icon.rendering() {
        for image in icon.drawn_images() {
            let _ = image.wait();
        }
        icon.poll_drawn();
    }
}

/// An icon drawn in Dark with a cache, its renders held until released, and the looks.
fn held_icon() -> (AppIcon, Looks, Rc<rune::ImageCache>) {
    let looks = Looks::default();
    let cache = Rc::new(rune::ImageCache::new(Arc::new(|| {})));
    let mut icon = AppIcon::new(Some(manifest()), None, looks.app_icons(), |_| {});
    icon.load_images(cache.clone());
    (icon, looks, cache)
}

fn color(icon: &mut AppIcon, looks: &Looks, at: u8) {
    icon.set_tint("phantom", Appearance::Dark, TILE, Tint::Color(Rgb::Srgb([at, 0x7e, 0xd0])));
    icon.redraw(looks);
}

/// A tile color changed shows the picture it had until the new one is rendered, never an empty
/// tile (white): the swap is the render finishing.
#[test]
fn a_color_change_keeps_the_last_picture_until_the_new_one_is_ready() {
    let (mut icon, looks, cache) = held_icon();
    color(&mut icon, &looks, 0x10);
    settle(&mut icon);
    let first = icon.image_in("phantom", Appearance::Dark).expect("drawn").id();

    icon.hold_renders = true;
    color(&mut icon, &looks, 0x90);
    for image in icon.drawn_images() {
        let _ = image.wait();
    }
    assert_eq!(
        icon.image_in("phantom", Appearance::Dark).map(|i| i.id()),
        Some(first),
        "the render is done but not taken: the old picture"
    );
    icon.hold_renders = false;
    settle(&mut icon);
    let second = cache.svg(icon.drawing("phantom", Appearance::Dark).expect("drawn").as_bytes().to_vec(), 128.0, 2.0).id();
    assert_ne!(first, second);
    assert_eq!(icon.image_in("phantom", Appearance::Dark).map(|i| i.id()), Some(second), "then the new one");
}

/// A burst of changes (a color dragged) renders the first, which was already running, and the
/// last: the thirty between are never rendered.
#[test]
fn a_burst_of_color_changes_renders_only_the_last() {
    let (mut icon, looks, cache) = held_icon();
    icon.hold_renders = true;
    for at in 0..30 {
        color(&mut icon, &looks, at * 8);
    }
    assert_eq!(icon.started.get(), 1, "one running, the rest wait");
    icon.hold_renders = false;
    settle(&mut icon);
    assert_eq!(icon.started.get(), 2, "the running one, then the latest");
    let last = cache.svg(icon.drawing("phantom", Appearance::Dark).expect("drawn").as_bytes().to_vec(), 128.0, 2.0).id();
    assert_eq!(icon.image_in("phantom", Appearance::Dark).map(|i| i.id()), Some(last), "what shows is the last color");
}

/// Both halves' Tile set by hand, in the open sheet.
fn color_both(d: &mut Desk) {
    press(d, "customize-tile-both-swatch");
    press(d, "customize-tile-both-follow");
}

/// Restore Defaults: one button with the same icon in both halves, resetting both to Original;
/// greyed at the defaults; one step of Undo.
#[test]
fn restore_defaults_sets_the_icons_settings_back_in_one_step() {
    let (mut d, _) = sheet(960.0);
    assert!(!enabled(&d, "customize-restore"), "greyed at the defaults");
    color_both(&mut d);
    assert_eq!((tint(&d, Appearance::Light), tint(&d, Appearance::Dark)), (Tint::Follow, Tint::Follow));
    assert!(enabled(&d, "customize-restore"));
    press(&mut d, "customize-restore");
    assert_eq!((tint(&d, Appearance::Light), tint(&d, Appearance::Dark)), (Tint::Original, Tint::Original), "back to Original");
    assert!(!enabled(&d, "customize-restore"), "greyed again");
    d.settings.key(super::cmd('z'));
    d.settle();
    assert_eq!((tint(&d, Appearance::Light), tint(&d, Appearance::Dark)), (Tint::Follow, Tint::Follow), "one ⌘Z takes it back");
}

/// Done keeps a restore, Cancel puts back what the sheet opened on.
#[test]
fn restoring_is_kept_by_done_and_dropped_by_cancel() {
    for done in [true, false] {
        let (mut d, kept) = sheet(960.0);
        color_both(&mut d);
        press(&mut d, "customize-done");
        let before = kept.borrow().len();
        press(&mut d, "app-icon-edit");
        press(&mut d, "customize-restore");
        assert_eq!(kept.borrow().len(), before, "nothing kept while the sheet is open");
        press(&mut d, if done { "customize-done" } else { "customize-cancel" });
        let want = if done { Tint::Original } else { Tint::Follow };
        assert_eq!(tint(&d, Appearance::Light), want, "done: {done}");
    }
}

/// With another icon in each half the button is a pull-down of Light, Dark and Both, each greyed
/// where its half is at the defaults; each half's icon goes back to its own.
#[test]
fn restore_defaults_pulls_down_light_dark_and_both_for_two_icons() {
    for (pick, light, dark) in [(0, true, false), (1, false, true), (2, true, true)] {
        let (mut d, _) = tab(960.0);
        d.settings.state.app_icon.choice = Some(Icons::Pair { dark: "phantom".into(), light: "phantom-thief".into() });
        d.settle();
        press(&mut d, "app-icon-edit");
        for (cell, to) in [("primary-light", "original"), ("tile-dark", "follow")] {
            press(&mut d, &format!("customize-{cell}-swatch"));
            press(&mut d, &format!("customize-{cell}-{to}"));
        }
        press(&mut d, "customize-restore");
        let (x, y) = {
            let e = d.settings.elements();
            let item = e.iter().filter(|e| !e.exiting && e.role.starts_with("menuitem")).nth(pick).expect("the entry");
            (item.rect[0] + item.rect[2] / 2.0, item.rect[1] + item.rect[3] / 2.0)
        };
        d.settings.pointer_down(x, y);
        d.settings.pointer_up(x, y);
        d.settle();
        let primary = d.settings.state.app_icon.tint("phantom-thief", Appearance::Light, "primary");
        assert_eq!((primary == Tint::Follow, tint(&d, Appearance::Dark) == Tint::Original), (light, dark), "entry {pick}");
    }
}

/// The pull-down greys the half with nothing to restore.
#[test]
fn the_pull_downs_entries_are_greyed_where_there_is_nothing_to_restore() {
    let (mut d, _) = tab(960.0);
    d.settings.state.app_icon.choice = Some(Icons::Pair { dark: "phantom".into(), light: "full-moon".into() });
    d.settle();
    press(&mut d, "app-icon-edit");
    assert!(!enabled(&d, "customize-restore"), "nothing to restore");
    press(&mut d, "customize-tile-dark-swatch");
    press(&mut d, "customize-tile-dark-follow");
    press(&mut d, "customize-restore");
    let on: Vec<bool> =
        d.settings.elements().iter().filter(|e| !e.exiting && e.role.starts_with("menuitem")).map(|e| e.focusable).collect();
    assert_eq!(on, [false, true, true], "only Dark and Both");
}

/// Customize's Restore Defaults is in the palette over its sheet, only where there's something to restore.
#[test]
fn the_palette_offers_restore_defaults_over_customize_where_there_is_something_to_restore() {
    use crate::commands::{Command, OnSheet};
    use crate::model::palette::{self, Kind};
    let restore = |d: &Desk| -> Vec<Command> {
        palette::entries(&d.settings.state)
            .into_iter()
            .filter_map(|e| if let Kind::Action(c @ Command::Sheet(OnSheet::Restore(_))) = e.kind { Some(c) } else { None })
            .collect()
    };
    let (mut d, _) = sheet(960.0);
    assert!(restore(&d).is_empty(), "nothing to restore");
    color_both(&mut d);
    assert_eq!(restore(&d), [Command::Sheet(OnSheet::Restore(Side::Both))], "one icon in both halves: one entry");
}

/// The picker's hex field shows a whole code on a wide-color screen and on an sRGB one, whose picker has no switch
/// beside it: buttons that leave it no room go on a row of their own, and Phantom's stay beside it.
#[test]
fn the_pickers_field_shows_a_whole_code() {
    use super::super::grounds::settings_window;
    use crate::style::thieves::THIEVES;
    use crate::style::{AppStyle, phantom::PHANTOM};
    let cases: [(&'static dyn AppStyle, &str, bool); 4] = [
        (&PHANTOM, "settings-customize-p3-picker", true),
        (&PHANTOM, "settings-customize-p3-picker-srgb-screen", false),
        (&THIEVES, "settings-customize-p3-picker", true),
        (&THIEVES, "settings-customize-p3-picker-srgb-screen", true),
    ];
    for (style, name, below) in cases {
        let at = format!("{} in {name}", style.name());
        let (_, set) = crate::scenes::SETTINGS.iter().find(|(scene, _)| *scene == name).expect("the scene");
        let mut rt = settings_window(*set, style);
        wait(&mut rt, 1.0);
        let elements = rt.elements();
        let code = elements.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with('#') && t.len() == 7));
        let code = code.unwrap_or_else(|| panic!("{at}: no code"));
        let needs = code.text_size.expect("measured")[0];
        assert!(code.visible[2] >= needs - 0.5, "{at}: {} of {needs} shown", code.visible[2]);
        let button = super::super::generated::rect_of(&rt, "customize-tile-light-original").expect("Original");
        assert_eq!(button[1] >= code.rect[1] + code.rect[3], below, "{at}: Original at {button:?}, the code at {:?}", code.rect);
    }
}

/// Settings showing these icons, Edit… open: in Phantom Thieves with this primary, or in Phantom's own look.
fn icons_sheet(light: &str, dark: &str, thieves: Option<Option<Rgb>>) -> (Desk, Rc<RefCell<Vec<IconSettings>>>) {
    crate::style::BEGUN_LISTED.set(true);
    let (mut d, kept) = tab(960.0);
    if let Some(primary) = thieves {
        paint(&mut d, primary);
    }
    d.settings.state.app_icon.choice = Some(Icons::Pair { dark: dark.into(), light: light.into() });
    d.settings.state.app_icon.redraw(&d.main.state.looks.borrow());
    d.settle();
    press(&mut d, "app-icon-edit");
    (d, kept)
}

/// Phantom Thieves in both halves, with this primary.
fn paint(d: &mut Desk, primary: Option<Rgb>) {
    let mut half = crate::style::ThemeHalf::defaults(&crate::style::thieves::THIEVES);
    let key = crate::style::thieves::palette::KEY;
    assert!(half.settings.set(key, crate::style::setting::Value::Color(primary)));
    *d.main.state.looks.borrow_mut() = Looks::new(Theme { light: half.clone(), dark: half }, |_: &Theme| {});
    d.settings.state.app_icon.redraw(&d.main.state.looks.borrow());
    d.settle();
}

/// A hex typed in the open picker.
fn type_hex(d: &mut Desk, hex: &str) {
    d.settings.key(super::select_all());
    d.settings.paste(hex);
    key(d, Key::Enter);
}

const BLUE: Rgb = Rgb::Srgb([0x1e, 0x5b, 0xd8]);

/// The Persona 5 icons follow Phantom Thieves' Primary color by default, in the sheet and the Dock; each half's column
/// sets its own icon's.
#[test]
fn persona_5s_icons_follow_phantom_thieves_primary_color() {
    use crate::platform::dock_icon::Shown;
    let (mut d, _) = icons_sheet("phantom-thief", "phantom-thief-alt", Some(None));
    let swatches = |d: &Desk| {
        [("phantom-thief", Appearance::Light), ("phantom-thief-alt", Appearance::Dark)]
            .map(|(id, half)| shown(&d.settings.state, id, half, "primary"))
    };
    assert_eq!(swatches(&d), [Some(Rgb::of(Palette::default().primary)); 2]);
    let icon = &d.settings.state.app_icon;
    assert!(matches!(icon.shown(), Some([Shown::Image(a), Shown::Image(b)]) if a.id == "phantom-thief" && b.id == "phantom-thief-alt"));

    paint(&mut d, Some(BLUE));
    assert_eq!(swatches(&d), [Some(BLUE); 2]);
    assert_eq!(element(&d, "customize-primary-light-swatch").help.as_deref(), Some("#1e5bd8 · follows theme"));
    let icon = &d.settings.state.app_icon;
    let svg = |id: &str, half| icon.drawing(id, half).unwrap_or_else(|| panic!("{id} is drawn"));
    let [light, dark] = [svg("phantom-thief", Appearance::Light), svg("phantom-thief-alt", Appearance::Dark)];
    assert!(light.contains("fill=\"#1e5bd8\"") && light != dark);
    assert_eq!(icon.shown(), Some([Shown::Drawn(light), Shown::Drawn(dark)]), "the Dock");
    assert!(icon.tints.is_empty(), "nothing is kept for a default");

    press(&mut d, "customize-primary-light-swatch");
    press(&mut d, "customize-primary-light-original");
    let icon = &d.settings.state.app_icon;
    assert_eq!(icon.drawing("phantom-thief", Appearance::Light), None, "its own red");
    assert!(icon.drawing("phantom-thief-alt", Appearance::Dark).is_some(), "the other icon follows still");
}

/// The Persona 3 icons follow Full Moon's and Dark Hour's Primary color by default, in the sheet and the Dock, and so does the
/// styles' own icon on Follow theme; each is the shipped picture until a color is picked.
#[test]
fn persona_3s_icons_follow_their_styles_primary_color() {
    use crate::platform::dock_icon::Shown;
    use crate::style::reload::{DARK_HOUR, FULL_MOON, PRIMARY};
    let (mut d, _) = icons_sheet("full-moon", "dark-hour", None);
    let paint = |d: &mut Desk, primary: Option<Rgb>| {
        let [light, dark] = [&FULL_MOON, &DARK_HOUR].map(|style| {
            let mut half = crate::style::ThemeHalf::defaults(style);
            assert!(half.settings.set(PRIMARY, crate::style::setting::Value::Color(primary)));
            half
        });
        *d.main.state.looks.borrow_mut() = Looks::new(Theme { light, dark }, |_: &Theme| {});
        let icons = d.main.state.looks.borrow().app_icons();
        d.settings.state.app_icon.follow(icons);
        d.settings.state.app_icon.redraw(&d.main.state.looks.borrow());
        d.settle();
    };
    for choice in [d.settings.state.app_icon.choice.clone(), None] {
        d.settings.state.app_icon.choice = choice;
        paint(&mut d, None);
        let icon = &d.settings.state.app_icon;
        assert!(matches!(icon.shown(), Some([Shown::Image(a), Shown::Image(b)]) if a.id == "full-moon" && b.id == "dark-hour"));

        paint(&mut d, Some(BLUE));
        assert_eq!(element(&d, "customize-primary-light-swatch").help.as_deref(), Some("#1e5bd8 · follows theme"));
        let icon = &d.settings.state.app_icon;
        let svg = |id: &str, half| icon.drawing(id, half).unwrap_or_else(|| panic!("{id} is drawn"));
        let [light, dark] = [svg("full-moon", Appearance::Light), svg("dark-hour", Appearance::Dark)];
        assert_eq!(icon.shown(), Some([Shown::Drawn(light), Shown::Drawn(dark)]), "the Dock");
        assert!(icon.tints.is_empty(), "nothing is kept for a default");
    }
}

/// In Phantom's look, which gives them nothing, they're the shipped pictures and Follow theme is off, with why; a color by
/// hand still works.
#[test]
fn persona_5s_icons_keep_their_red_in_phantoms_look() {
    let (mut d, _) = icons_sheet("phantom-thief", "phantom-thief-alt", None);
    let swatch = element(&d, "customize-primary-light-swatch");
    assert_eq!(swatch.fill, Rgb::Srgb([0xe6, 0, 0x12]).color());
    let why = "Your Light theme\u{2019}s style has no colors for this icon";
    assert_eq!(swatch.help.as_deref(), Some(format!("Original · {why}").as_str()));
    assert_eq!(d.settings.state.app_icon.drawing("phantom-thief", Appearance::Light), None);
    press(&mut d, "customize-primary-light-swatch");
    assert!(!enabled(&d, "customize-primary-light-follow"));
    assert_eq!(element(&d, "customize-primary-light-follow").help.as_deref(), Some(why));
    type_hex(&mut d, "#1e5bd8");
    let icon = &d.settings.state.app_icon;
    assert_eq!(icon.tint("phantom-thief", Appearance::Light, "primary"), Tint::Color(BLUE));
    assert!(icon.drawing("phantom-thief", Appearance::Light).is_some());
    assert_eq!(icon.tints.keys().collect::<Vec<_>>(), ["phantom-thief"], "no other icon's");
}

/// With another icon in each half, each column sets its own half's icon: a row for each setting either has, split with no
/// Join, and empty in the half whose icon hasn't got it. Undo takes back either icon's change, and Cancel both.
#[test]
fn each_column_edits_its_own_halfs_icon() {
    let cells = |d: &Desk| {
        ["tile-light", "tile-dark", "primary-light", "primary-dark"].map(|c| d.settings.find(&format!("customize-{c}-swatch")).is_some())
    };
    let (d, _) = icons_sheet("phantom-thief", "phantom-thief-alt", None);
    assert_eq!(cells(&d), [false, false, true, true], "one setting, its colors equal, and still split");
    assert!(d.settings.find("customize-primary-join").is_none());

    let (mut d, kept) = icons_sheet("phantom", "phantom-thief-alt", None);
    assert_eq!(cells(&d), [true, false, false, true]);
    let held = |d: &Desk| {
        let icon = &d.settings.state.app_icon;
        [icon.tint("phantom", Appearance::Light, "tile"), icon.tint("phantom-thief-alt", Appearance::Dark, "primary")]
    };
    let untouched = held(&d);
    assert_eq!(untouched, [Tint::Original, Tint::Follow]);
    for cell in ["customize-tile-light-swatch", "customize-primary-dark-swatch"] {
        press(&mut d, cell);
        type_hex(&mut d, "#1e5bd8");
    }
    assert_eq!(held(&d), [Tint::Color(BLUE); 2]);
    key(&mut d, Key::Escape);
    d.settings.key(super::cmd('z'));
    d.settle();
    assert_eq!(held(&d), [Tint::Color(BLUE), Tint::Follow], "the last change is back");
    press(&mut d, "customize-primary-dark-swatch");
    type_hex(&mut d, "#1e5bd8");
    press(&mut d, "customize-cancel");
    assert_eq!(held(&d), untouched);
    assert!(kept.borrow().is_empty(), "nothing kept");
}

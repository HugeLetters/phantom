use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::*;

/// The manifest that ships.
const SHIPPED: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../design/icons/app/app-icons.json"));

/// The shipped manifest, with each icon's "bytes" its file name, unless `unreadable` names it.
fn manifest_without(unreadable: &[&str]) -> Option<Manifest> {
    Manifest::parse(SHIPPED, |file| match file.to_str() {
        Some(name) if !unreadable.contains(&name) => Ok(name.as_bytes().to_vec()),
        _ => Err(io::ErrorKind::NotFound.into()),
    })
}

fn manifest() -> Manifest {
    manifest_without(&[]).expect("app-icons.json parses")
}

fn one(id: &str) -> Option<Icons> {
    Some(Icons::One { icon: id.into() })
}

fn pair(dark: &str, light: &str) -> Option<Icons> {
    Some(Icons::Pair { dark: dark.into(), light: light.into() })
}

/// The choice as `gui.json` holds it, read as the app reads it.
fn stored(value: serde_json::Value) -> Option<Icons> {
    serde_json::from_value(value).ok()
}

/// The ids `resolve` shows when dark and when light, following `style` without a choice.
fn shown(choice: &Option<Icons>, manifest: &Manifest, style: &Option<Icons>) -> [String; 2] {
    let style = style.clone().expect("a theme's icons");
    [true, false].map(|dark| resolve(choice.as_ref(), manifest, &style, dark).id.clone())
}

/// Phantom's own, as Follow style shows it.
fn phantoms() -> Option<Icons> {
    one("phantom")
}

fn ids(dark: &str, light: &str) -> [String; 2] {
    [dark.into(), light.into()]
}

/// Each style's own App icon ships: `crate::style`'s tests.
#[test]
fn the_shipped_manifest_reads_every_icon() {
    let m = Manifest::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/icons/app")).expect("loads");
    assert_eq!(m.icons.len(), 14, "every .icns read");
    assert!(m.icons.iter().all(|icon| !icon.bytes.is_empty()));
    assert_eq!(m.default().id, "phantom");
}

#[test]
fn an_unreadable_icon_isnt_offered() {
    let m = manifest_without(&["dark-hour.icns"]).expect("still loads");
    assert!(m.icon("dark-hour").is_none());
    let p5 = pair("calling-card", "black-mask");
    assert_eq!(shown(&one("dark-hour"), &m, &p5), ids("calling-card", "black-mask"), "the choice falls back to the theme");
    assert_eq!(shown(&None, &m, &pair("dark-hour", "full-moon")), ids("phantom", "phantom"), "the theme's pair would show half");
    assert!(manifest_without(&["phantom.icns"]).is_none(), "the default must be there");
}

#[test]
fn follow_theme_shows_the_looks_own_and_phantoms_is_the_default() {
    let m = manifest();
    assert_eq!(shown(&None, &m, &phantoms()), ids("phantom", "phantom"));
    assert!(m.is_default(resolve(None, &m, &phantoms().unwrap(), true)), "touches nothing");
    assert!(
        m.is_default(resolve(one("phantom").as_ref(), &m, &pair("calling-card", "black-mask").unwrap(), true)),
        "the default chosen on its own too"
    );
    assert_eq!(shown(&None, &m, &pair("dark-hour", "full-moon")), ids("dark-hour", "full-moon"), "each Appearance's look's");
}

#[test]
fn one_icon_shows_in_both_appearances() {
    assert_eq!(shown(&one("calling-card"), &manifest(), &phantoms()), ids("calling-card", "calling-card"));
}

#[test]
fn a_pair_swaps_with_the_appearance() {
    let m = manifest();
    assert_eq!(shown(&pair("sea-of-souls-dark-hour", "sea-of-souls"), &m, &phantoms()), ids("sea-of-souls-dark-hour", "sea-of-souls"));
    assert_eq!(shown(&pair("dark-hour", "phantom"), &m, &phantoms()), ids("dark-hour", "phantom"), "a custom pair with the default");
}

/// A half naming an icon there isn't (an image moved or removed) follows the style, never the
/// other half's icon; so does a half chosen to follow it (#87).
#[test]
fn an_unknown_icon_means_that_half_follows_the_style() {
    let m = manifest();
    let style = || pair("calling-card", "black-mask");
    assert_eq!(shown(&one("gone"), &m, &style()), ids("calling-card", "black-mask"));
    assert_eq!(shown(&pair("dark-hour", "gone"), &m, &style()), ids("dark-hour", "black-mask"), "the Light half follows");
    assert_eq!(shown(&pair(FOLLOW, "full-moon"), &m, &style()), ids("calling-card", "full-moon"), "the Dark half follows");
}

#[test]
fn a_stored_choice_reads_back_and_anything_else_is_follow_theme() {
    assert_eq!(stored(json!({ "icon": "dark-hour" })), one("dark-hour"));
    assert_eq!(stored(json!({ "dark": "calling-card", "light": "black-mask" })), pair("calling-card", "black-mask"));
    for choice in [one("dark-hour"), pair("calling-card", "black-mask")] {
        assert_eq!(stored(serde_json::to_value(&choice).unwrap()), choice);
    }
    for odd in [
        json!(null),
        json!(3),
        json!("theme"),
        json!("dark-hour"),
        json!({}),
        json!({ "dark": "dark-hour" }),
        json!({ "icon": 1 }),
        json!({ "icon": "a", "dark": "b", "light": "c" }),
    ] {
        assert_eq!(stored(odd.clone()), None, "{odd}");
    }
}

#[test]
fn the_bundle_is_written_once_and_reset_only_when_phantom_wrote_it() {
    let m = manifest();
    let icon = m.icon("dark-hour").map(|icon| icon.id.as_str());
    let ours = Written { id: "dark-hour".into(), fingerprint: 7 };
    assert_eq!(bundle_step(icon, None, None), BundleStep::Set("dark-hour"), "a fresh install");
    assert_eq!(bundle_step(icon, Some(7), Some(&ours)), BundleStep::Leave, "still in place");
    assert_eq!(bundle_step(icon, Some(8), Some(&ours)), BundleStep::Set("dark-hour"), "replaced since");
    let other = Written { id: "full-moon".into(), fingerprint: 7 };
    assert_eq!(bundle_step(icon, Some(7), Some(&other)), BundleStep::Set("dark-hour"), "the other side of a pair");
    assert_eq!(bundle_step(None, Some(7), Some(&ours)), BundleStep::Reset);
    assert_eq!(bundle_step(None, Some(8), Some(&ours)), BundleStep::Leave, "the user's own Finder icon");
    assert_eq!(bundle_step(None, Some(8), None), BundleStep::Leave);
    assert_eq!(bundle_step(None, None, Some(&ours)), BundleStep::Leave, "the install replaced the bundle");
}

/// A drawing is remembered by a hash of it: the same drawing is left, a changed color is written,
/// and going back to the bundle's own resets only what Phantom wrote.
#[test]
fn a_drawing_is_written_again_only_when_it_changes() {
    let (green, blue) = (drawn_bundle_id("<svg fill=\"green\"/>"), drawn_bundle_id("<svg fill=\"blue\"/>"));
    assert_ne!(green, blue);
    assert_eq!(green, drawn_bundle_id("<svg fill=\"green\"/>"), "the same drawing, the same id");
    assert!(green.starts_with("drawn:") && !manifest().everyone().any(|icon| icon.id == green));
    let ours = Written { id: green.clone(), fingerprint: 7 };
    assert_eq!(bundle_step(Some(&green), Some(7), Some(&ours)), BundleStep::Leave, "unchanged");
    assert_eq!(bundle_step(Some(&blue), Some(7), Some(&ours)), BundleStep::Set(&blue), "a changed color");
    assert_eq!(bundle_step(Some(&green), Some(8), Some(&ours)), BundleStep::Set(&green), "replaced since");
    assert_eq!(bundle_step(Some("dark-hour"), Some(7), Some(&ours)), BundleStep::Set("dark-hour"), "a picked icon after a drawing");
    assert_eq!(bundle_step(None, Some(7), Some(&ours)), BundleStep::Reset, "the stock icon again");
    assert_eq!(bundle_step(None, Some(8), Some(&ours)), BundleStep::Leave, "the user's own");
}

#[test]
fn a_bundle_icon_has_a_picture_at_each_size_at_1x_and_2x() {
    for points in [16, 32, 128, 256, 512] {
        let scales: Vec<u32> = BUNDLE_PICTURES.iter().filter(|(p, _)| *p == points).map(|(_, px)| px / points).collect();
        assert_eq!(scales, [1, 2], "{points} pt");
    }
    assert_eq!(BUNDLE_PICTURES.len(), 10);
}

#[test]
fn fingerprints_are_stable() {
    assert_eq!(fingerprint(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fingerprint(b"a"), 0xaf63_dc4c_8601_ec8c);
}

#[test]
fn only_an_executable_in_a_bundle_has_one() {
    assert_eq!(bundle_of(Path::new("/A/Phantom.app/Contents/MacOS/Phantom")), Some(PathBuf::from("/A/Phantom.app")));
    assert_eq!(bundle_of(Path::new("/repo/target/debug/phantom-gui")), None);
    assert_eq!(bundle_of(Path::new("/A/Phantom/Contents/MacOS/Phantom")), None);
}

/// A bundle reads its Resources; a bare executable with the icons beside it (Linux's tarball and
/// install) reads those, whatever tree it was built in; one without, the source tree's.
#[test]
fn the_icons_are_looked_up_beside_the_executable_before_the_source_tree() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/icons/app");
    let app = Path::new("/A/Phantom.app/Contents/MacOS/Phantom");
    assert_eq!(manifest_dir_of(Some(app)), Path::new("/A/Phantom.app/Contents/Resources"));

    let unpacked = tempfile::tempdir().unwrap();
    let exe = unpacked.path().join("phantom-gui");
    assert_eq!(manifest_dir_of(Some(&exe)), source, "no icons beside it yet");
    let beside = unpacked.path().join(ICONS_BESIDE);
    std::fs::create_dir(&beside).unwrap();
    assert_eq!(manifest_dir_of(Some(&exe)), source, "a folder without the manifest isn't the icons");
    std::fs::write(beside.join("app-icons.json"), "{}").unwrap();
    assert_eq!(manifest_dir_of(Some(&exe)), beside);
    assert_eq!(manifest_dir_of(None), source);
}

/// Linux's install and tarball put the App icons where [`manifest_dir_of`] looks for them.
#[test]
fn the_linux_scripts_ship_the_icons_beside_the_executables() {
    let install = include_str!("../../../../scripts/install-linux.sh");
    let package = include_str!("../../../../scripts/package-linux.sh");
    assert!(install.contains(&format!("\ncp design/icons/app/* \"$stage/{ICONS_BESIDE}/\"\n")));
    assert!(package.contains(&format!("\ncp design/icons/app/* \"$stage/$NAME/{ICONS_BESIDE}/\"\n")));
}

/// The Persona 5 icons' names in the picker, and its two Phantom Thief pairs: the deep reds' is the plain one.
#[test]
fn the_phantom_thief_icons_and_pairs_are_named_as_they_ship() {
    let m = manifest();
    let name = |id: &str| m.icon(id).expect("shipped").name.as_str();
    assert_eq!(
        ["phantom-thief", "phantom-thief-alt", "phantom-thief-alt-2", "black-mask"].map(name),
        ["Phantom Thief", "Phantom Thief (Dark)", "Phantom Thief (Dark 2)", "Calling Card (Light)"]
    );
    let pairs: Vec<_> = m.pairs().iter().filter(|p| p.light == "phantom-thief").map(|p| (p.name.as_str(), p.dark.as_str())).collect();
    assert_eq!(pairs, [("Phantom Thief", "phantom-thief-alt"), ("Phantom Thief (Alt)", "phantom-thief-alt-2")]);
}

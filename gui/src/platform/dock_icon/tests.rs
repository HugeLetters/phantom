use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use super::*;
use crate::platform::app_icon::{Manifest, manifest_dir};

fn cache() -> rune::ImageCache {
    rune::ImageCache::new(Arc::new(|| {}))
}

fn manifest() -> Manifest {
    Manifest::load(&manifest_dir()).expect("the shipped icons")
}

fn image(manifest: &Manifest, id: &str) -> Picture {
    Picture::of(Shown::Image(manifest.icon(id).expect("a shipped icon")))
}

/// What the files under `home` show: each PNG's size and pixels, decoded again, by its size.
fn pngs(home: &Path) -> Vec<(u32, [u32; 2], Vec<u8>)> {
    let cache = cache();
    PNG_SIZES
        .iter()
        .filter_map(|&size| {
            let bytes = std::fs::read(desktop_entry::png_file(home, size)).ok()?;
            let image = cache.load(bytes);
            let dims = image.wait().expect("a PNG");
            Some((size, dims, image.to_rgba().unwrap().2))
        })
        .collect()
}

fn stamps(home: &Path) -> Vec<SystemTime> {
    PNG_SIZES.iter().map(|&size| std::fs::metadata(desktop_entry::png_file(home, size)).unwrap().modified().unwrap()).collect()
}

/// A chosen icon is drawn at each size under hicolor, and the default SVG goes so it shows; the
/// same again touches nothing; another rewrites them; the default puts the SVG back alone.
#[test]
fn a_chosen_icon_is_written_at_each_size_and_only_when_it_changed() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (m, cache) = (manifest(), cache());
    std::fs::create_dir_all(desktop_entry::icon_file(home).parent().unwrap()).unwrap();
    std::fs::write(desktop_entry::icon_file(home), desktop_entry::ICON).unwrap();

    assert_eq!(write(home, &image(&m, "full-moon"), &cache).unwrap(), Wrote::Written);
    let moon = pngs(home);
    assert_eq!(moon.iter().map(|(size, dims, _)| (*size, *dims)).collect::<Vec<_>>(), [(256, [256, 256]), (512, [512, 512])]);
    assert!(!desktop_entry::icon_file(home).exists(), "the SVG would show over the PNGs");
    assert_eq!(
        desktop_entry::png_file(home, 512),
        home.join("icons/hicolor/512x512/apps/io.github.hugeletters.phantom.png"),
        "the name the menu entry's Icon= is"
    );

    let before = stamps(home);
    assert_eq!(write(home, &image(&m, "full-moon"), &cache).unwrap(), Wrote::Nothing);
    assert_eq!(stamps(home), before, "the same icon: neither PNG touched");

    assert_eq!(write(home, &image(&m, "dark-hour"), &cache).unwrap(), Wrote::Written);
    assert_ne!(pngs(home), moon);

    assert_eq!(write(home, &Picture::Shipped, &cache).unwrap(), Wrote::Written);
    assert!(pngs(home).is_empty(), "no PNG left over the default");
    assert_eq!(std::fs::read(desktop_entry::icon_file(home)).unwrap(), desktop_entry::ICON);
    let names: Vec<_> =
        std::fs::read_dir(desktop_entry::png_file(home, 512).parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(names.is_empty(), "no staged file left behind: {names:?}");
}

/// A customized icon is its SVG drawn; an added image smaller than the dock asks for, or not
/// square, is scaled up to fit and centered.
#[test]
fn a_drawn_icon_and_a_small_image_fill_the_square() {
    let home = tempfile::tempdir().unwrap();
    let cache = cache();
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##;
    write(home.path(), &Picture::Drawn(svg.into()), &cache).unwrap();
    for (_, _, rgba) in pngs(home.path()) {
        assert!(rgba.chunks(4).all(|p| p == [255, 0, 0, 255]), "red all over");
    }

    // 20 × 10 opaque blue: 512 × 256 in the middle, transparent above and below.
    let wide = cache.rgba(20, 10, [0u8, 0, 255, 255].repeat(200));
    wide.wait().unwrap();
    let (w, h, rgba) = wide.to_rgba().unwrap();
    let square = fit(w, h, &rgba, 512);
    let at = |x: usize, y: usize| &square[(y * 512 + x) * 4..][..4];
    assert_eq!(at(256, 10), [0, 0, 0, 0]);
    assert_eq!(at(256, 256), [0, 0, 255, 255]);
    assert_eq!(at(0, 128), [0, 0, 255, 255]);
    assert_eq!(at(511, 383), [0, 0, 255, 255]);
    assert_eq!(at(256, 400), [0, 0, 0, 0]);
}

/// What the dock asks to write as the App icon and the Appearance change: nothing until both are
/// known, a pair's half for the Appearance, the other half when it flips, nothing for the same.
#[test]
fn the_dock_writes_the_half_the_appearance_shows() {
    let m = manifest();
    let asked = Rc::new(RefCell::new(Vec::<Picture>::new()));
    let seen = asked.clone();
    let mut dock = Dock::new(move |p| seen.borrow_mut().push(p));
    let (moon, hour) = (Shown::Image(m.icon("full-moon").unwrap()), Shown::Image(m.icon("dark-hour").unwrap()));

    dock.offer(moon, hour);
    assert!(asked.borrow().is_empty(), "the Appearance isn't known yet");
    dock.appearance(true);
    assert_eq!(*asked.borrow(), [Picture::of(hour)]);
    dock.appearance(true);
    dock.offer(moon, hour);
    assert_eq!(asked.borrow().len(), 1, "nothing changed");

    dock.appearance(false);
    assert_eq!(asked.borrow().last(), Some(&Picture::of(moon)), "a flip writes the other half");
    dock.offer(moon, Shown::Shipped);
    assert_eq!(asked.borrow().len(), 2, "the half not shown changed: nothing to write yet");
    dock.appearance(true);
    assert_eq!(asked.borrow().last(), Some(&Picture::Shipped));

    let svg = "<svg/>";
    dock.offer(moon, Shown::Drawn(svg));
    assert_eq!(asked.borrow().last(), Some(&Picture::Drawn(svg.into())), "a customized icon");
}

/// A theme flip, end to end through the writer: the files hold the other half's icon.
#[test]
fn a_theme_flip_rewrites_the_files() {
    let home = tempfile::tempdir().unwrap();
    let m = manifest();
    let cache = Rc::new(cache());
    let (at, drawer) = (home.path().to_owned(), cache.clone());
    let mut dock = Dock::new(move |p| {
        write(&at, &p, &drawer).unwrap();
    });
    dock.offer(Shown::Image(m.icon("full-moon").unwrap()), Shown::Image(m.icon("dark-hour").unwrap()));
    dock.appearance(false);
    let light = pngs(home.path());
    write(home.path(), &image(&m, "full-moon"), &cache).unwrap();
    assert_eq!(pngs(home.path()), light, "Light shows Full Moon");
    dock.appearance(true);
    assert_ne!(pngs(home.path()), light);
    assert_eq!(write(home.path(), &image(&m, "dark-hour"), &cache).unwrap(), Wrote::Nothing, "Dark shows Dark Hour");
}

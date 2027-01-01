use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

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

const EXE: &str = "/opt/phantom/phantom-gui";

/// The icon the menu entry under `home` names.
fn named(home: &Path) -> String {
    let entry = std::fs::read_to_string(desktop_entry::desktop_file(home)).unwrap();
    entry.lines().find_map(|l| l.strip_prefix("Icon=")).unwrap().to_owned()
}

/// What the icon the entry names shows: each PNG's size and pixels, decoded again, by its size.
fn pngs(home: &Path) -> Vec<(u32, [u32; 2], Vec<u8>)> {
    pngs_of(home, &named(home))
}

fn pngs_of(home: &Path, name: &str) -> Vec<(u32, [u32; 2], Vec<u8>)> {
    let cache = cache();
    PNG_SIZES
        .iter()
        .filter_map(|&size| {
            let bytes = std::fs::read(desktop_entry::png_file(home, size, name)).ok()?;
            let image = cache.load(bytes);
            let dims = image.wait().expect("a PNG");
            Some((size, dims, image.to_rgba().unwrap().2))
        })
        .collect()
}

fn stamps(home: &Path) -> Vec<SystemTime> {
    let name = named(home);
    PNG_SIZES.iter().map(|&size| std::fs::metadata(desktop_entry::png_file(home, size, &name)).unwrap().modified().unwrap()).collect()
}

/// Every file in the icon theme under `home`, by its folder: `256x256/apps/<name>.png`.
fn icon_files(home: &Path) -> Vec<String> {
    let hicolor = home.join("icons/hicolor");
    let mut out = vec![];
    for size in std::fs::read_dir(&hicolor).unwrap() {
        let size = size.unwrap().path();
        for file in std::fs::read_dir(size.join("apps")).unwrap() {
            out.push(file.unwrap().path().strip_prefix(&hicolor).unwrap().display().to_string().replace('\\', "/"));
        }
    }
    out.sort();
    out
}

/// A chosen icon is drawn at each size under hicolor, under a name of its own that the menu entry
/// now gives; the same again touches nothing; another is another name; the default is the SVG
/// again. The files of the icons before stay until a cleanup, which leaves the named one alone.
#[test]
fn each_icon_is_written_under_a_name_of_its_own_and_the_ones_before_cleaned_up() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (m, cache) = (manifest(), cache());
    desktop_entry::write(home, Path::new(EXE)).unwrap();
    let shipped = desktop_entry::default_icon();
    assert_eq!(named(home), shipped);

    let (moon, wrote) = write(home, &image(&m, "full-moon"), &cache).unwrap();
    assert_eq!(wrote, Wrote::Written);
    assert_eq!(named(home), moon, "the entry names the new icon");
    assert!(moon.starts_with("io.github.hugeletters.phantom-") && moon != shipped, "{moon}");
    let moon_pngs = pngs(home);
    assert_eq!(moon_pngs.iter().map(|(size, dims, _)| (*size, *dims)).collect::<Vec<_>>(), [(256, [256, 256]), (512, [512, 512])]);
    let moon_files = [format!("256x256/apps/{moon}.png"), format!("512x512/apps/{moon}.png")];
    let shipped_file = format!("scalable/apps/{shipped}.svg");
    assert_eq!(icon_files(home), [moon_files[0].clone(), moon_files[1].clone(), shipped_file.clone()], "the default SVG kept");
    assert_eq!(clean(home, &moon).unwrap(), Wrote::Written);
    assert_eq!(icon_files(home), moon_files, "the default SVG gone");
    let entry = std::fs::read_to_string(desktop_entry::desktop_file(home)).unwrap();
    assert_eq!(entry, desktop_entry::entry(Path::new(EXE), &moon).unwrap(), "only Icon= changed");

    let before = stamps(home);
    assert_eq!(write(home, &image(&m, "full-moon"), &cache).unwrap(), (moon.clone(), Wrote::Nothing));
    assert_eq!(stamps(home), before, "the same icon: neither PNG touched");

    let (hour, wrote) = write(home, &image(&m, "dark-hour"), &cache).unwrap();
    assert_eq!(wrote, Wrote::Written);
    assert_ne!(hour, moon);
    assert_eq!(named(home), hour);
    assert_ne!(pngs(home), moon_pngs);
    let hour_files = [format!("256x256/apps/{hour}.png"), format!("512x512/apps/{hour}.png")];
    assert_eq!(icon_files(home).len(), 4, "Full Moon's kept until the cleanup");

    assert_eq!(write(home, &Picture::Shipped, &cache).unwrap(), (shipped.clone(), Wrote::Written));
    assert_eq!(named(home), shipped);
    assert_eq!(clean(home, &shipped).unwrap(), Wrote::Written);
    assert_eq!(icon_files(home), [shipped_file], "no PNG left over, nor a staged file");
    assert_eq!(clean(home, &shipped).unwrap(), Wrote::Nothing);
    assert!(hour_files.iter().all(|f| !home.join("icons/hicolor").join(f).exists()));
    assert_eq!(std::fs::read(desktop_entry::svg_file(home, &shipped)).unwrap(), desktop_entry::ICON);
}

/// A customized icon is its SVG drawn; an added image smaller than the dock asks for, or not
/// square, is scaled up to fit and centered.
#[test]
fn a_drawn_icon_and_a_small_image_fill_the_square() {
    let home = tempfile::tempdir().unwrap();
    let cache = cache();
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##;
    let (name, _) = write(home.path(), &Picture::Drawn(svg.into()), &cache).unwrap();
    for (_, _, rgba) in pngs_of(home.path(), &name) {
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

/// A style flip, end to end through the writer: the files hold the other half's icon.
#[test]
fn a_style_flip_rewrites_the_files() {
    let home = tempfile::tempdir().unwrap();
    desktop_entry::write(home.path(), Path::new(EXE)).unwrap();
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
    assert_eq!(write(home.path(), &image(&m, "dark-hour"), &cache).unwrap().1, Wrote::Nothing, "Dark shows Dark Hour");
}

/// The writer writes the newest picture asked for, and cleans up for it once none is asked for in
/// the settle time; one that stops before then leaves the cleanup to the next launch.
#[test]
fn the_writer_cleans_up_once_no_picture_is_asked_for() {
    let (a, b) = (Picture::Drawn("a".into()), Picture::Drawn("b".into()));
    let name = |p: &Picture| format!("{p:?}");

    // Both asked for before the writer looks: only the newest is written, then cleaned up for.
    let (ask, asked) = std::sync::mpsc::channel();
    let (tell, told) = std::sync::mpsc::channel();
    ask.send(a.clone()).unwrap();
    ask.send(b.clone()).unwrap();
    let writer = std::thread::spawn(move || {
        let (wrote, cleaned) = (tell.clone(), tell);
        serve(
            &asked,
            Duration::ZERO,
            |p| {
                wrote.send(format!("write {}", name(p))).unwrap();
                Some(name(p))
            },
            |n| cleaned.send(format!("clean {n}")).unwrap(),
        );
    });
    let wait = || told.recv_timeout(Duration::from_secs(10)).expect("the writer's next step");
    assert_eq!([wait(), wait()], [format!("write {}", name(&b)), format!("clean {}", name(&b))]);
    drop(ask);
    writer.join().unwrap();
    assert_eq!(told.try_recv().ok(), None, "nothing more once nothing can ask");

    // Ended while waiting to clean up: nothing cleaned.
    let (ask, asked) = std::sync::mpsc::channel();
    ask.send(a.clone()).unwrap();
    drop(ask);
    let (mut written, mut cleaned) = (vec![], vec![]);
    serve(
        &asked,
        Duration::from_secs(3600),
        |p| {
            written.push(name(p));
            Some(name(p))
        },
        |n| cleaned.push(n.to_owned()),
    );
    assert_eq!((written, cleaned), (vec![name(&a)], vec![]));
}

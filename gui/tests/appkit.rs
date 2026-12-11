//! The App icon's AppKit side (`gui/src/platform/app_icon/appkit.rs`), on the main thread as
//! AppKit expects: `harness = false`, so `main` runs each test in order. Each touches only an
//! empty `.app` in a temp dir.

// Without a harness the module's own `#[test]`s (cfg(test) is still on) are left out, so their
// imports go unused.
#[cfg(target_os = "macos")]
#[allow(dead_code, unused_imports)]
#[path = "../src/platform/app_icon/mod.rs"]
mod app_icon;

// What `appkit` keeps `gui.json` with, as the app has it.
#[cfg(target_os = "macos")]
#[allow(dead_code, unused_imports)]
#[path = "../src/settings"]
mod settings {
    pub mod file;

    /// The app's own repairs a damaged `gui.json` before a change (`gui/src/settings.rs`); these
    /// tests keep only into a file of their own making.
    pub fn repair_file(_: &std::path::Path) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
#[allow(dead_code, unused_imports)]
#[path = "../src/platform/menu_bar/appkit.rs"]
mod menu_bar;

#[cfg(target_os = "macos")]
#[allow(dead_code, unused_imports)]
#[path = "../src/platform/player.rs"]
mod player;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    assert!(objc2::MainThreadMarker::new().is_some(), "not on the main thread");
    let tests: [(&str, fn()); 15] = [
        (
            "a_drawing_written_off_the_main_thread_is_saved_by_the_main_thread",
            macos::a_drawing_written_off_the_main_thread_is_saved_by_the_main_thread,
        ),
        (
            "a_drawing_is_written_off_the_main_thread_and_remembered_by_its_hash",
            macos::a_drawing_is_written_off_the_main_thread_and_remembered_by_its_hash,
        ),
        ("a_drawn_bundle_icon_has_a_p3_picture_at_each_size", macos::a_drawn_bundle_icon_has_a_p3_picture_at_each_size),
        ("only_the_newest_write_goes_ahead", macos::only_the_newest_write_goes_ahead),
        ("the_dock_shows_a_drawing_where_the_tints_draw_one", macos::the_dock_shows_a_drawing_where_the_tints_draw_one),
        ("a_drawing_becomes_a_1024_px_png", macos::a_drawing_becomes_a_1024_px_png),
        ("the_dock_takes_a_drawing_at_512_pt", macos::the_dock_takes_a_drawing_at_512_pt),
        ("a_p3_drawing_becomes_a_display_p3_png", macos::a_p3_drawing_becomes_a_display_p3_png),
        ("a_shown_key_is_no_key_of_the_menu", macos::a_shown_key_is_no_key_of_the_menu),
        ("the_standard_items_are_worded_greyed_and_left_out", macos::the_standard_items_are_worded_greyed_and_left_out),
        ("phantom_writes_the_bundle_icon_once_and_resets_only_its_own", macos::phantom_writes_the_bundle_icon_once_and_resets_only_its_own),
        ("the_users_own_finder_icon_survives_a_reset", macos::the_users_own_finder_icon_survives_a_reset),
        ("a_folder_has_no_player", macos::a_folder_has_no_player),
        ("a_player_that_isnt_there_says_so", macos::a_player_that_isnt_there_says_so),
        ("an_app_declares_http_in_its_info_plist", macos::an_app_declares_http_in_its_info_plist),
    ];
    for (name, test) in tests {
        test();
        println!("test {name} ... ok");
    }
    println!("test result: ok. {} passed", tests.len());
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};

    use crate::app_icon::appkit::{image, save_pending, set_bundle_icon, update_bundle, update_bundle_drawn};
    use crate::app_icon::{Icon, WRITTEN, Written, custom_icon_data, drawn_bundle_id};

    fn icon(id: &str) -> Icon {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../design/icons/app/{id}.icns"));
        Icon { id: id.into(), name: id.into(), bytes: std::fs::read(path).unwrap() }
    }

    /// An empty `.app` in a temp dir, removed on drop.
    struct Bundle(PathBuf);

    impl Bundle {
        fn new(name: &str) -> Bundle {
            let dir = std::env::temp_dir().join(format!("phantom-app-icon-{}-{name}", std::process::id()));
            let app = dir.join("Phantom.app");
            std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            Bundle(app)
        }

        fn has_custom_icon(&self) -> bool {
            custom_icon_data(&self.0).exists()
        }
    }

    impl Drop for Bundle {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    fn manifest() -> crate::app_icon::Manifest {
        crate::app_icon::Manifest::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/icons/app")).unwrap()
    }

    /// The Dock shows a half's drawing (the tints kept draw its icon) over the icon the choice
    /// resolves to; else that icon, the default one being the bundle's own.
    pub fn the_dock_shows_a_drawing_where_the_tints_draw_one() {
        use crate::app_icon::Icons;
        use crate::app_icon::appkit::{DockImage, dock_image};
        let manifest = manifest();
        let theme = Icons::One { icon: "phantom".into() };
        let drawn = [None, Some("<svg/>".to_owned())];
        assert_eq!(dock_image(&manifest, None, &theme, &drawn, true), DockImage::Drawn("<svg/>"), "Dark drawn");
        assert_eq!(dock_image(&manifest, None, &theme, &drawn, false), DockImage::Bundle, "Light as shipped");
        let moon = Icons::One { icon: "full-moon".into() };
        let none = [None, None];
        assert!(
            matches!(dock_image(&manifest, Some(&moon), &theme, &none, false), DockImage::Icon(icon) if icon.id == "full-moon"),
            "another icon"
        );
    }

    /// A drawing is drawn off the main thread into a PNG of 1024 px, which AppKit reads.
    pub fn a_drawing_becomes_a_1024_px_png() {
        use crate::app_icon::appkit::drawn_png;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024"><rect x="100" y="100" width="824" height="824" fill="#3f7ed0"/></svg>"##;
        let png =
            std::thread::spawn(move || drawn_png(svg, &rune::ImageCache::new(std::sync::Arc::new(|| {})))).join().unwrap().expect("drawn");
        let image = image(&png).expect("AppKit reads it");
        // A PNG without a resolution is read at 72 dpi: a point per pixel.
        let size = image.size();
        assert_eq!((size.width, size.height), (1024.0, 1024.0));
    }

    /// The Dock gets a drawing at 512 pt, not the 1024 pt a PNG without a resolution is read at,
    /// which AppKit draws at 2048 px (32 MB, #478): 1024 px at 2x, as sharp as the Dock ever
    /// shows it (a magnified tile is 128 pt, 256 px). Its pixels, and so its gamut, are untouched.
    pub fn the_dock_takes_a_drawing_at_512_pt() {
        use crate::app_icon::appkit::{dock_picture, drawn_png};
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024"><rect width="1024" height="1024" fill="color(display-p3 0 1 0)"/></svg>"##;
        let png =
            std::thread::spawn(move || drawn_png(svg, &rune::ImageCache::new(std::sync::Arc::new(|| {})))).join().unwrap().expect("drawn");
        let (plain, dock) = (image(&png).expect("AppKit reads it"), dock_picture(&png).expect("a picture for the Dock"));
        let size = dock.size();
        assert_eq!((size.width, size.height), (512.0, 512.0));
        let rep = |image: &objc2_app_kit::NSImage| {
            let reps = image.representations();
            let rep = reps.firstObject().expect("a representation");
            (rep.pixelsWide(), rep.pixelsHigh(), rep.colorSpaceName().to_string())
        };
        assert_eq!(rep(&dock), rep(&plain), "the same pixels and color space");
        assert_eq!((rep(&dock).0, rep(&dock).1), (1024, 1024));
    }

    /// A drawing that keeps Display P3 (`color(display-p3 …)`) is drawn as P3's bytes into a PNG
    /// tagged Display P3, which AppKit reads as P3 and the Dock shows as it is (#1029); an sRGB one
    /// stays untagged, as before.
    pub fn a_p3_drawing_becomes_a_display_p3_png() {
        use crate::app_icon::appkit::drawn_png;
        let drawing = |fill: &'static str| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024"><rect width="1024" height="1024" fill="{fill}"/></svg>"##
            );
            std::thread::spawn(move || drawn_png(&svg, &rune::ImageCache::new(std::sync::Arc::new(|| {})))).join().unwrap().expect("drawn")
        };
        // A chunk of the PNG by its type: the profile's is `iCCP` (its name is inside, compressed).
        let has = |png: &[u8], what: &[u8; 4]| {
            let mut at = 8;
            while at + 8 <= png.len() {
                if &png[at + 4..at + 8] == what {
                    return true;
                }
                at += 12 + u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            }
            false
        };
        let p3 = drawing("color(display-p3 0 1 0)");
        assert!(has(&p3, b"iCCP"), "tagged with a profile (Display P3, as sips reads it)");
        assert!(image(&p3).is_some(), "AppKit reads it");
        assert!(!has(&drawing("#3f7ed0"), b"iCCP"), "an sRGB drawing is untagged, as before");
    }

    pub fn phantom_writes_the_bundle_icon_once_and_resets_only_its_own() {
        let bundle = Bundle::new("reset");
        let gui_json = bundle.0.parent().unwrap().join("gui.json");
        let dark_hour = icon("dark-hour");
        let image = image(&dark_hour.bytes).expect("the .icns reads");

        update_bundle(&gui_json, &bundle.0, Some(&dark_hour), Some(&image));
        assert!(bundle.has_custom_icon());
        let written: Written = crate::settings::file::read_at(&gui_json, WRITTEN).expect("remembered");
        assert_eq!(written.id, "dark-hour");

        // The same icon again leaves the file alone.
        let before = std::fs::metadata(custom_icon_data(&bundle.0)).unwrap().modified().unwrap();
        update_bundle(&gui_json, &bundle.0, Some(&dark_hour), Some(&image));
        assert_eq!(std::fs::metadata(custom_icon_data(&bundle.0)).unwrap().modified().unwrap(), before);

        update_bundle(&gui_json, &bundle.0, None, None);
        assert!(!bundle.has_custom_icon());
        assert!(!bundle.0.join("Icon\r").exists());
        assert!(crate::settings::file::read_at::<Written>(&gui_json, WRITTEN).is_none());
    }

    /// A drawing's SVG: a tile of one color.
    fn tile(fill: &str) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024"><rect width="1024" height="1024" fill="{fill}"/></svg>"##
        )
    }

    /// A Customize… drawing reaches the bundle (#1039), written from a thread other than the main
    /// one and remembered by a hash of the drawing: the same drawing isn't written again, a
    /// changed color is, and the stock icon again removes it.
    pub fn a_drawing_is_written_off_the_main_thread_and_remembered_by_its_hash() {
        let bundle = Bundle::new("drawn");
        let gui_json = bundle.0.parent().unwrap().join("gui.json");
        let write = |svg: String| {
            let (gui_json, app) = (gui_json.clone(), bundle.0.clone());
            std::thread::spawn(move || update_bundle_drawn(&gui_json, &app, &svg)).join().unwrap();
            save_pending();
        };
        let modified = || std::fs::metadata(custom_icon_data(&bundle.0)).unwrap().modified().unwrap();
        let remembered = || crate::settings::file::read_at::<Written>(&gui_json, WRITTEN).expect("remembered");

        let green = tile("color(display-p3 0 1 0)");
        write(green.clone());
        assert!(bundle.has_custom_icon());
        let first = remembered();
        assert_eq!(first.id, drawn_bundle_id(&green));

        let before = modified();
        write(green.clone());
        assert_eq!(modified(), before, "the same drawing is left alone");
        assert_eq!(remembered(), first);

        write(tile("color(display-p3 1 0 0)"));
        assert_ne!(remembered().fingerprint, first.fingerprint, "a changed color is written");
        assert_eq!(remembered().id, drawn_bundle_id(&tile("color(display-p3 1 0 0)")));

        // Going back to the stock icon removes it, as it does a picked one.
        update_bundle(&gui_json, &bundle.0, None, None);
        assert!(!bundle.has_custom_icon());
        assert!(crate::settings::file::read_at::<Written>(&gui_json, WRITTEN).is_none());

        // The user's own Finder icon survives a drawing's reset.
        write(green);
        assert!(set_bundle_icon(&bundle.0, image(&icon("full-moon").bytes).as_deref()));
        update_bundle(&gui_json, &bundle.0, None, None);
        assert!(bundle.has_custom_icon(), "not Phantom's to remove");
    }

    /// `gui.json` is written from the main thread only: a drawing written on another thread leaves
    /// the file alone until the main thread saves what was reported, so no change there is lost to
    /// a read-modify-write racing with it, and a write in between counts the report as remembered.
    pub fn a_drawing_written_off_the_main_thread_is_saved_by_the_main_thread() {
        use crate::settings::file::{keep_at, read_at};
        let bundle = Bundle::new("race");
        let gui_json = bundle.0.parent().unwrap().join("gui.json");
        keep_at(&gui_json, "look_preset", Some(&1)).unwrap();
        let before = std::fs::read(&gui_json).unwrap();
        let (json, app) = (gui_json.clone(), bundle.0.clone());
        std::thread::spawn(move || {
            for fill in ["#3f7ed0", "#d03f3f", "#3fd05a"] {
                update_bundle_drawn(&json, &app, &tile(fill));
            }
        })
        .join()
        .unwrap();
        assert_eq!(std::fs::read(&gui_json).unwrap(), before, "the writer thread leaves gui.json alone");
        // Meanwhile the main thread changes a setting; its change and the report both land.
        keep_at(&gui_json, "look_preset", Some(&2)).unwrap();
        save_pending();
        assert_eq!(read_at::<i32>(&gui_json, "look_preset"), Some(2), "the change isn't lost");
        assert_eq!(read_at::<Written>(&gui_json, WRITTEN).expect("saved").id, drawn_bundle_id(&tile("#3fd05a")));

        // A pick before the report is saved still sees the drawing as Phantom's own, and resets it.
        let json = gui_json.clone();
        let app = bundle.0.clone();
        std::thread::spawn(move || update_bundle_drawn(&json, &app, &tile("#101010"))).join().unwrap();
        update_bundle(&gui_json, &bundle.0, None, None);
        assert!(!bundle.has_custom_icon(), "reset though the report wasn't saved yet");
        assert!(read_at::<Written>(&gui_json, WRITTEN).is_none());
    }

    /// The pictures of the `icns` a bundle's custom icon is stored as (its resource fork), by type,
    /// each with whether it has a color profile.
    fn stored_pictures(bundle: &Bundle) -> Vec<(String, bool)> {
        let fork = std::fs::read(custom_icon_data(&bundle.0)).unwrap();
        let start = fork.windows(4).position(|w| w == b"icns").expect("an icns");
        let total = u32::from_be_bytes(fork[start + 4..start + 8].try_into().unwrap()) as usize;
        let icns = &fork[start..start + total];
        let mut at = 8;
        let mut pictures = Vec::new();
        while at + 8 <= icns.len() {
            let len = u32::from_be_bytes(icns[at + 4..at + 8].try_into().unwrap()) as usize;
            let body = &icns[at + 8..at + len];
            if body.starts_with(b"\x89PNG") {
                let mut chunk = 8;
                let mut profile = false;
                while chunk + 8 <= body.len() {
                    profile |= &body[chunk + 4..chunk + 8] == b"iCCP";
                    chunk += 12 + u32::from_be_bytes(body[chunk..chunk + 4].try_into().unwrap()) as usize;
                }
                pictures.push((String::from_utf8_lossy(&icns[at..at + 4]).into_owned(), profile));
            }
            at += len;
        }
        pictures
    }

    /// A P3 drawing is given as a picture at each size, so what the bundle stores as PNGs stays
    /// Display P3 at every size (given one image, macOS stores everything under 1024 px as sRGB).
    pub fn a_drawn_bundle_icon_has_a_p3_picture_at_each_size() {
        let bundle = Bundle::new("p3");
        let gui_json = bundle.0.parent().unwrap().join("gui.json");
        update_bundle_drawn(&gui_json, &bundle.0, &tile("color(display-p3 1 0.4 0)"));
        let pictures = stored_pictures(&bundle);
        // ic07 to ic14: 128 px to 1024 px, 1x and 2x of each size from 16 pt up that macOS keeps as PNGs.
        let kinds: Vec<&str> = pictures.iter().map(|(kind, _)| kind.as_str()).collect();
        for kind in ["ic07", "ic08", "ic09", "ic10", "ic11", "ic12", "ic13", "ic14"] {
            assert!(kinds.contains(&kind), "{kind} is stored: {kinds:?}");
        }
        for (kind, profile) in &pictures {
            assert!(*profile, "{kind} lost its Display P3 profile: {pictures:?}");
        }
    }

    /// A write goes ahead only while it's the newest asked for: a pick made after a drawing was
    /// asked for makes the drawing's stale, and a write that's ahead excludes the others.
    pub fn only_the_newest_write_goes_ahead() {
        use crate::app_icon::appkit::{ahead, ask};
        let (first, second) = (ask(), ask());
        let mut ran = Vec::new();
        assert!(!ahead(first, || ran.push("first")), "the first is stale");
        assert!(ahead(second, || ran.push("second")));
        assert_eq!(ran, ["second"]);
        let third = ask();
        assert!(!ahead(second, || ran.push("again")), "a newer one was asked for");
        assert!(ahead(third, || ran.push("third")));
    }

    pub fn the_users_own_finder_icon_survives_a_reset() {
        let bundle = Bundle::new("users");
        let gui_json = bundle.0.parent().unwrap().join("gui.json");
        let dark_hour = icon("dark-hour");
        update_bundle(&gui_json, &bundle.0, Some(&dark_hour), image(&dark_hour.bytes).as_deref());
        // The user pastes their own icon in Finder.
        assert!(set_bundle_icon(&bundle.0, image(&icon("full-moon").bytes).as_deref()));
        update_bundle(&gui_json, &bundle.0, None, None);
        assert!(bundle.has_custom_icon());
    }

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem};
    use objc2_foundation::{NSPoint, NSString};

    /// A menu bar of its own, never shown: an app menu and `menus`, each item a title, its action
    /// and its key with the modifiers.
    type Row<'a> = (&'a str, objc2::runtime::Sel, &'a str, NSEventModifierFlags);
    fn menu_bar(menus: &[(&str, &[Row])]) -> Retained<NSMenu> {
        let mtm = MainThreadMarker::new().unwrap();
        let root = NSMenu::new(mtm);
        for (name, rows) in std::iter::once(&("", &[] as &[Row])).chain(menus) {
            let (top, menu) = (NSMenuItem::new(mtm), NSMenu::new(mtm));
            top.setTitle(&NSString::from_str(name));
            menu.setTitle(&NSString::from_str(name));
            for (title, action, key, mask) in *rows {
                // SAFETY: AppKit's initializer, on the main thread.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(title),
                        Some(*action),
                        &NSString::from_str(key),
                    )
                };
                item.setKeyEquivalentModifierMask(*mask);
                menu.addItem(&item);
            }
            top.setSubmenu(Some(&menu));
            root.addItem(&top);
        }
        NSApplication::sharedApplication(mtm).setMainMenu(Some(&root));
        root
    }

    fn key(chars: &str, flags: NSEventModifierFlags, code: u16) -> Retained<NSEvent> {
        let chars = NSString::from_str(chars);
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::new(0.0, 0.0), flags, 0.0, 0, None, &chars, &chars, false, code).unwrap()
    }

    /// A torrent of several files named as a video opens in Finder, and a file that isn't there in nothing.
    pub fn a_folder_has_no_player() {
        use crate::player::appkit::default_for;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Season.mkv");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(default_for(&folder), None);
        assert_eq!(default_for(&dir.path().join("gone.mkv")), None);
        // A text's default app is no player.
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "x").unwrap();
        assert_eq!(default_for(&text), None);
    }

    /// An app is a player to hand an http URL if its Info.plist lists `http` among its URL schemes.
    pub fn an_app_declares_http_in_its_info_plist() {
        use objc2_foundation::{NSBundle, NSURL};
        let dir = tempfile::tempdir().unwrap();
        let declares = |name: &str, plist: &str| {
            let contents = dir.path().join(name).join("Contents");
            std::fs::create_dir_all(&contents).unwrap();
            std::fs::write(
                contents.join("Info.plist"),
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
                 <key>CFBundleIdentifier</key><string>x.{name}</string>{plist}</dict></plist>"
                ),
            )
            .unwrap();
            let url = NSURL::from_directory_path(dir.path().join(name)).unwrap();
            crate::player::appkit::declares_http(&NSBundle::bundleWithURL(&url).unwrap())
        };
        let types = |schemes: &str| {
            format!("<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLSchemes</key><array>{schemes}</array></dict></array>")
        };
        assert!(declares("Vlc.app", &types("<string>smb</string><string>http</string>")));
        assert!(declares("Upper.app", &types("<string>HTTP</string>")));
        assert!(!declares("Iina.app", &types("<string>iina</string>")));
        assert!(!declares("Quick.app", ""));
        assert!(!declares("Odd.app", "<key>CFBundleURLTypes</key><string>http</string>"));
        assert!(!declares("Odder.app", "<key>CFBundleURLTypes</key><array><string>http</string></array>"));
    }

    /// So Open opens the file instead.
    pub fn a_player_that_isnt_there_says_so() {
        use crate::player::{Kind, Player, appkit::play};
        let dir = tempfile::tempdir().unwrap();
        let url = proto::StreamUrl::new("http://127.0.0.1:9/0/Film.mkv".into());
        for kind in [Kind::Iina, Kind::Http] {
            assert!(play(&Player { kind, app: dir.path().join("Gone.app"), command: Vec::new() }, &url).is_err(), "{kind:?}");
        }
    }

    /// A key the Torrent menu shows is its item's only while the menu is open: closed, a press is
    /// matched by nothing, whatever AppKit looks through.
    pub fn a_shown_key_is_no_key_of_the_menu() {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        let none = NSEventModifierFlags::empty();
        let root = menu_bar(&[("Torrent", &[("Remove", sel!(hide:), "", none)])]);
        let shown = || vec![crate::menu_bar::ShownKey { title: "Remove".into(), key: '\u{8}', cmd: true, shift: false }];
        let menu = root.itemAtIndex(1).unwrap().submenu().unwrap();
        let item = menu.itemAtIndex(0).unwrap();
        let press = key("\u{8}", NSEventModifierFlags::Command, 51);
        crate::menu_bar::arrange("Torrent", shown());
        assert!(!root.performKeyEquivalent(&press), "closed");
        // SAFETY: the menu's delegate, sent what AppKit sends it.
        unsafe {
            let delegate: Retained<AnyObject> = msg_send![&menu, delegate];
            let _: () = msg_send![&delegate, menuNeedsUpdate: &*menu];
            assert_eq!(item.keyEquivalent().to_string(), "\u{8}", "open");
            assert_eq!(item.keyEquivalentModifierMask(), NSEventModifierFlags::Command);
            let _: () = msg_send![&delegate, menuDidClose: &*menu];
        }
        assert!(!root.performKeyEquivalent(&press), "closed again");
        assert_eq!(item.keyEquivalent().to_string(), "");

        // With the file list focused the items show no key: opened, they have none and a press is
        // matched by nothing, the menu's ⌫ and ⌘⌫ included.
        crate::menu_bar::arrange("Torrent", Vec::new());
        // SAFETY: the menu's delegate, sent what AppKit sends it.
        unsafe {
            let delegate: Retained<AnyObject> = msg_send![&menu, delegate];
            let _: () = msg_send![&delegate, menuNeedsUpdate: &*menu];
            assert_eq!(item.keyEquivalent().to_string(), "", "open, no key");
            assert!(!root.performKeyEquivalent(&press), "open, no key: a press does nothing");
            let _: () = msg_send![&delegate, menuDidClose: &*menu];
        }
        crate::menu_bar::arrange("Torrent", shown());

        // Help's search looks through a menu that never opens: its keys go as Help closes.
        crate::menu_bar::watch_tracking();
        let post = |name: &str| {
            let name = NSString::from_str(name);
            // SAFETY: what AppKit posts as the menu bar is tracked.
            unsafe { objc2_foundation::NSNotificationCenter::defaultCenter().postNotificationName_object(&name, Some(&root)) };
        };
        post("NSMenuDidBeginTrackingNotification");
        assert!(crate::menu_bar::tracking());
        // SAFETY: the menu's delegate, sent what AppKit sends it.
        unsafe {
            let delegate: Retained<AnyObject> = msg_send![&menu, delegate];
            let _: () = msg_send![&delegate, menuNeedsUpdate: &*menu];
        }
        crate::menu_bar::arrange("Torrent", shown());
        assert_eq!(item.keyEquivalent().to_string(), "\u{8}", "an open menu keeps its keys");
        post("NSMenuDidEndTrackingNotification");
        assert!(!crate::menu_bar::tracking());
        assert_eq!(item.keyEquivalent().to_string(), "", "searched");
    }

    pub fn the_standard_items_are_worded_greyed_and_left_out() {
        let cmd = NSEventModifierFlags::Command;
        let root = menu_bar(&[
            ("Edit", &[("Undo", sel!(undo:), "z", cmd), ("Redo", sel!(redo:), "", cmd)]),
            ("Window", &[("Close", sel!(performClose:), "", cmd)]),
        ]);
        crate::menu_bar::standard("undo:", "Undo Remove of Album", false, true);
        crate::menu_bar::standard("redo:", "Redo", true, false);
        crate::menu_bar::arrange("Torrent", Vec::new());
        crate::menu_bar::arrange("Torrent", Vec::new());
        let tops: Vec<String> = (0..root.numberOfItems()).map(|i| root.itemAtIndex(i).unwrap().title().to_string()).collect();
        assert_eq!(tops, ["", "Edit", "Window", "Help"], "Help once");
        let at = |menu: isize, i| root.itemAtIndex(menu).unwrap().submenu().unwrap().itemAtIndex(i).unwrap();
        assert_eq!((at(1, 0).title().to_string(), at(1, 0).isHidden()), ("Undo Remove of Album".into(), false));
        assert!(at(1, 1).isHidden(), "Redo is left out");
        assert!(at(1, 1).allowsKeyEquivalentWhenHidden(), "its key isn't");
        assert!(at(2, 0).isHidden(), "File has Close Window");
        assert!(!crate::menu_bar::offered(Some(sel!(undo:))));
        assert!(crate::menu_bar::offered(Some(sel!(redo:))));
        assert!(crate::menu_bar::offered(Some(sel!(performZoom:))), "others as ever");
    }
}

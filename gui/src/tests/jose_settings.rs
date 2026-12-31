//! The sheets of Settings in Jose's shop (#1324): the dialogs' sign, hung under the window's own title band.

use rune::Runtime;

use super::grounds::settings_window;
use super::settle;
use crate::model::settings::SettingsWindow;
use crate::scenes::SETTINGS;
use crate::style::jose::JOSE;

/// The Settings scene `name` in the shop, in a window of `size`.
fn open(name: &str, size: (f32, f32)) -> Runtime<SettingsWindow> {
    let set = SETTINGS.iter().find(|(scene, _)| *scene == name).unwrap_or_else(|| panic!("the scene {name}")).1;
    let mut rt = settings_window(set, &JOSE);
    rt.set_viewport(size, 2.0);
    rt.frame(0.0);
    settle(&mut rt);
    // Till a sheet has swung to rest.
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn rect<W>(rt: &Runtime<W>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn")).rect
}

/// What Settings' own title band and the window's foot leave, with the sheet's rows and buttons in it.
#[test]
fn a_sheet_fits_the_smallest_window_under_its_title_band() {
    let size = crate::model::zoom::SETTINGS_MIN;
    for (scene, sheet, done) in [
        ("settings-jose-theme", "edit-sheet", "edit-done"),
        ("settings-jose-icons", "icons-sheet", "icons-done"),
        ("settings-jose-customize", "customize-sheet", "customize-done"),
    ] {
        let rt = open(scene, size);
        for key in [sheet, done] {
            let [x, y, w, h] = rect(&rt, key);
            assert!(x >= 0.0 && x + w <= size.0 && y >= crate::ui::HEADER - 0.5 && y + h <= size.1, "{key} at {x}, {y}, {w} × {h}");
        }
    }
}

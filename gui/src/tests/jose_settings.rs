//! Settings in Jose's shop (#1324): its sheets are the dialogs' sign, hung under the window's own title band; its swatches and its color
//! picker tell what they stand for.

use std::rc::Rc;

use kit::{PickerData, PickerField, PictureData, Pictured};
use rune::{Color, El, Env, Runtime};

use super::grounds::settings_window;
use super::settle;
use crate::model::settings::SettingsWindow;
use crate::scenes::SETTINGS;
use crate::style::jose::JOSE;
use crate::style::{Look, ThemeHalf};
use crate::ui::{Locals, Swatch, Ui};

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

struct Part {
    ui: Ui,
    locals: Locals,
    draws: Rc<dyn Fn(&Ui) -> El>,
}

/// Its middle, in a window twice as wide and high.
const AT: f32 = 40.0;

/// What `draws` looks like at rest in the shop, by how far from its middle.
fn drawn(draws: impl Fn(&Ui) -> El + 'static) -> impl Fn([f32; 2]) -> [u8; 3] {
    let view = |s: &Part, cx: &mut rune::Cx<Part>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals);
        ui.motion(cx);
        rune::row().key("root").size(2.0 * AT, 2.0 * AT).center().child((s.draws)(&ui))
    };
    let state = Part { ui: Look::build(&ThemeHalf::defaults(&JOSE)).ui, locals: Locals::default(), draws: Rc::new(draws) };
    let mut rt = Runtime::new(state, view, (2.0 * AT, 2.0 * AT), Env { system_dark: true, scale: 1.0 });
    rt.poll = Some(|s: &mut Part, now, tx| s.locals.poll(now, tx));
    super::wait(&mut rt, 0.5);
    let pixels = rt.capture_subtree_pixels("root").expect("it draws on the CPU").rgba().to_vec();
    move |[x, y]| {
        let i = ((AT + y) as usize * (2.0 * AT) as usize + (AT + x) as usize) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    }
}

/// Whether `seen` is `color`, all but.
fn is(seen: [u8; 3], color: u32) -> bool {
    let [_, r, g, b] = color.to_be_bytes();
    seen.iter().zip([r, g, b]).all(|(a, b)| a.abs_diff(b) <= 6)
}

/// A color set by hand has a lemon star at its swatch's corner, and one that isn't has none.
#[test]
fn a_color_set_by_hand_has_a_star() {
    let swatch = |by_hand: bool| {
        drawn(move |ui| {
            let shows = Pictured::Color(Swatch { color: Color::srgb(0x3366cc), by_hand, dark: false });
            let data = PictureData { key: "swatch", shows, side: Some(22.0), active: false, pressed: false, focused: false, open: false };
            (ui.blocks().picture)(ui, &data)
        })
    };
    let [set, not] = [true, false].map(swatch);
    let star = [7.0, 7.0];
    assert!(is(set([0.0; 2]), 0x3366cc) && is(not([0.0; 2]), 0x3366cc), "the color itself: {:?}", set([0.0; 2]));
    assert!(is(set(star), 0xfbf25a) && !is(not(star), 0xfbf25a), "{:?}, {:?}", set(star), not(star));
}

/// On the picker's square and on its bar the mark is filled with the picked color, whatever the field has there.
#[test]
fn the_pickers_marks_show_the_picked_color() {
    for (field, size) in [(PickerField::Square, (60.0, 40.0)), (PickerField::Bar, (16.0, 40.0))] {
        let seen = drawn(move |ui| {
            let at = (size.0 / 2.0, size.1 / 2.0);
            let data = PickerData { key: "field", field, size, at, color: Color::srgb(0x3366cc), focused: false };
            (ui.blocks().picker)(ui, &data, rune::el().size(size.0, size.1).fill(Color::BLACK))
        });
        assert!(is(seen([0.0; 2]), 0x3366cc), "{:?}", seen([0.0; 2]));
        assert!(is(seen([0.0, 14.0]), 0x000000), "the field round it: {:?}", seen([0.0, 14.0]));
    }
}

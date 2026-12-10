//! The traffic lights are centred vertically in their window's title band, in both windows and at
//! every zoom (#1031): y = (band × zoom − 14) / 2, the band scaling with the zoom and the lights not.

use crate::model::zoom::{MAIN_MIN, SETTINGS_MIN, Zoom};
use crate::theme::Spacing;
use crate::ui::{HEADER, titlebar};

/// The room from the window's left edge to its lights, which no zoom scales.
const LIGHTS_INSET: f32 = 7.0;

const LIGHT: f32 = rune::Chrome::TRAFFIC_LIGHT;

/// The window's band in view points: the main window's toolbar, Settings' header.
fn bands() -> [(&'static str, f32, (f32, f32)); 2] {
    [("main", Spacing::phantom().toolbar, MAIN_MIN), ("settings", HEADER, SETTINGS_MIN)]
}

fn lights(band: f32, zoom: f32) -> (f32, f32) {
    titlebar(band, zoom).traffic_lights_origin().expect("the lights are placed")
}

#[test]
fn the_lights_are_centred_in_each_windows_band_at_100_percent() {
    let at = |name: &str| bands().into_iter().find(|b| b.0 == name).map(|b| lights(b.1, 1.0)).expect("a window");
    assert_eq!(at("main"), (LIGHTS_INSET, 13.0), "the main window's 40 pt band: the lights' middle at 20 pt");
    assert_eq!(at("settings"), (LIGHTS_INSET, 17.0), "Settings' 48 pt band: the lights' middle at 24 pt");
}

#[test]
fn the_lights_stay_centred_as_the_band_scales_with_the_zoom() {
    for (window, band, _) in bands() {
        let zoom = Zoom::try_from(150).expect("a step").factor();
        let (x, y) = lights(band, zoom);
        assert_eq!(x, LIGHTS_INSET, "{window}: the inset doesn't scale");
        assert_eq!(titlebar(band, zoom).height(), band * 1.5, "{window}: the band is 1.5 times as tall");
        assert_eq!(y + LIGHT / 2.0, band * 1.5 / 2.0, "{window}: the lights' middle is the band's at 150%");
    }
}

#[test]
fn the_lights_follow_the_zoom_a_window_can_show_at_its_minimum_size() {
    let top = Zoom::try_from(200).expect("a step");
    for (window, band, min) in bands() {
        // A window at its minimum shows no zoom above 100%; one twice as large shows 200%.
        for (size, shown) in [(min, 1.0), ((min.0 * 2.0, min.1 * 2.0), 2.0)] {
            let zoom = top.shown(size, min);
            assert_eq!(zoom, shown, "{window} at {size:?}");
            let (_, y) = lights(band, zoom);
            assert_eq!(2.0 * y + LIGHT, band * zoom, "{window}: centred at {zoom}");
        }
    }
}

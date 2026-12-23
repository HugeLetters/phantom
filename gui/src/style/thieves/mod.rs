//! Persona 5: Phantom Thieves ([design/persona5/SPEC.md](../../../../design/persona5/SPEC.md)),
//! begun: its button, the first block a style builds itself ([ADR 0016]), its text field, its switch
//! and checkbox, its Highlight (rows, items, tabs, segments), and a band tall enough for the button to
//! swell and tilt in. Everything else is still Phantom's, its parent, in the Tone its own Tone says. In every build,
//! listed in Settings under its own name while it's begun, so the work shows as it goes (tests meet it
//! only through [`super::begun`]).
//!
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

mod button;
pub(crate) mod field;
pub mod fonts;
mod highlight;
mod shapes;
mod tabs;
mod toggle;

#[cfg(test)]
pub use button::idle;
#[cfg(test)]
pub use shapes::{Leaned, inflate};

use std::rc::Rc;

use rune::Color;

use super::setting::{Choice, Kind, Resolved, Setting, Show, Value, Values};
use super::{Built, Spacing, Style, phantom};
use crate::ui::BlockOverrides;

/// A color greyed for a part that's off, one grey for every part: its lightness kept but pulled
/// toward the middle, its hue gone but for a slight lean to red, which keeps it from looking green
/// beside the red strike.
fn grey(c: Color) -> Color {
    let [l, _, _, a] = c.to_oklab();
    Color::from_oklab([0.47 + (l - 0.5) * 0.6, 0.002, 0.0006, a])
}

pub struct Thieves;

pub static THIEVES: Thieves = Thieves;

static SETTINGS: [Setting; 1] = [Setting::new(
    phantom::TONE,
    "Tone",
    Kind::Choice {
        choices: &[Choice { id: "light", label: "Light" }, Choice { id: "dark", label: "Dark" }],
        default: "dark",
        show: Show::Segments,
    },
)];

impl Style for Thieves {
    fn id(&self) -> &'static str {
        "phantom-thieves"
    }

    fn name(&self) -> &'static str {
        "Persona 5: Phantom Thieves"
    }

    fn parent(&self) -> Option<&'static dyn Style> {
        Some(&phantom::PHANTOM)
    }

    fn settings(&self) -> &'static [Setting] {
        &SETTINGS
    }

    fn build(&self, settings: &Values) -> Built {
        let dark = settings.get(phantom::TONE) != Some(Value::Choice("light"));
        let half = phantom::theme_half(dark);
        let parent = phantom::PHANTOM.build(&half.settings);
        Built {
            blocks: BlockOverrides {
                button: Some(Rc::new(button::slab)),
                field: Some(Rc::new(field::slab)),
                toggle: Some(Rc::new(toggle::toggle)),
                highlight: Some(Rc::new(highlight::highlight)),
                tab_bar: Some(Rc::new(tabs::tab_bar)),
                ..Default::default()
            },
            // What sits on the red band reads in paper, as the design's selected rows and tabs do.
            colors: crate::style::Colors { on_chosen: Some(rune::color::hex("#f4f2ec").expect("a hex color")), ..parent.colors },
            // Room in the band for a hovered button, swollen and tilted, below the window's top; its
            // field's text 12 points into its slab; and
            // room past each list's edges, the window's margin, for the band's wedge and the shards
            // that reach past them (SPEC: List).
            spacing: Spacing {
                toolbar: button::BAND,
                list_bleed: parent.spacing.margin,
                field_text: field::TEXT,
                field_margin: field::MARGIN,
                ..parent.spacing
            },
            screens: Default::default(),
            resolved: Resolved::default(),
            ..parent
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_off_grey_leans_red_and_keeps_its_order_of_lightness() {
        let [paper, red, black] = ["#f4f2ec", "#e60012", "#0b0b0b"].map(|s| rune::color::hex(s).expect("a hex color"));
        for c in [paper, red, black] {
            let [_, a, b, alpha] = grey(c).to_oklab();
            assert!(a > 0.001 && a < 0.004, "{c:?} leans {a} to red: a little, not a hue");
            assert!(b.abs() < 1e-3, "{c:?} leans {b} to yellow or blue");
            assert!((alpha - 1.0).abs() < 1e-3, "{c:?} loses its opacity");
        }
        let [lp, lr, lb] = [paper, red, black].map(|c| grey(c).to_oklab()[0]);
        assert!(lp > lr && lr > lb, "paper {lp}, red {lr}, black {lb}: still light to dark");
    }
}

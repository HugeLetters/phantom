//! Persona 5: Phantom Thieves ([design/persona5/SPEC.md](../../../../design/persona5/SPEC.md)),
//! begun: its button, the first block a style builds itself ([ADR 0016]), its text field, its switch
//! and checkbox, its Highlight (rows, items, tabs, segments), its progress bars, and a band tall enough for the
//! button to swell and tilt in. Everything else is still Phantom's, its parent, in the Tone its own Tone says. In every build,
//! listed in Settings under its own name while it's begun, so the work shows as it goes (tests meet it
//! only through [`super::begun`]).
//!
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

mod button;
pub(crate) mod field;
pub mod fonts;
mod highlight;
mod palette;
mod progress;
mod shapes;
mod tabs;
mod toggle;

#[cfg(test)]
pub use button::idle;
#[cfg(test)]
pub use progress::SHUTTER;
#[cfg(test)]
pub use shapes::{Leaned, inflate};

use std::rc::Rc;

use super::setting::{Choice, Kind, Resolved, Setting, Show, Value, Values};
use super::{Built, Spacing, Style, phantom};
use crate::ui::BlockOverrides;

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
                progress_bar: Some(Rc::new(progress::bar)),
                tab_bar: Some(Rc::new(tabs::tab_bar)),
                ..Default::default()
            },
            // What sits on the red band reads in paper, as the design's selected rows and tabs do.
            colors: crate::style::Colors { on_chosen: Some((palette::paper(), palette::red())), ..parent.colors },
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

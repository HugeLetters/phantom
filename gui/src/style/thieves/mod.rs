//! Phantom Thieves as this app has it: the look (the crate `thieves`, which knows nothing of the app), with what's Phantom's own
//! in it ([ADR 0016]): the ghost for its status mark, and the colors it gives the App icons.
//!
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

use kit::style::setting::{Rgb, Setting, Values};
use kit::style::{Built, Parent, Style};

use ::thieves as look;
use look::palette::Palette;

use super::AppStyle;
use super::icon::IconColors;
use super::icon::ghost::{self as ghost_icon, GHOST};
use super::icon::persona5;
use super::theme::Appearance;

// The look's own items, by the paths this app's tests have for them.
#[cfg(test)]
pub use ::thieves::*;

mod empty_ghost;
mod ghost;

pub struct Thieves;

pub static THIEVES: Thieves = Thieves;

impl Style for Thieves {
    fn id(&self) -> &'static str {
        look::THIEVES.id()
    }

    fn name(&self) -> &'static str {
        look::THIEVES.name()
    }

    fn settings(&self) -> &'static [Setting] {
        look::THIEVES.settings()
    }

    fn fonts(&self) -> &'static [&'static [u8]] {
        look::THIEVES.fonts()
    }

    fn build(&self, settings: &Values, parent: Parent) -> Built {
        let mut built = look::THIEVES.build(settings, parent);
        built.blocks.mark = ghost::block(Palette::from_settings(settings), built.blocks.mark);
        match look::option("PHANTOM_EMPTY").as_str() {
            "none" => built.blocks.nothing = None,
            "letters" => {}
            _ => {
                let pal = Palette::from_settings(settings);
                built.blocks.nothing = Some(std::rc::Rc::new(move |ui, d| empty_ghost::draw(pal, ui, d)));
            }
        }
        built
    }
}

impl AppStyle for Thieves {
    /// The Phantom Thief pair: in deep reds in Dark, on the brighter red in Light.
    fn app_icon(&self, _: &Values, half: Appearance) -> &'static str {
        match half {
            Appearance::Light => "phantom-thief",
            Appearance::Dark => "phantom-thief-alt",
        }
    }

    fn icon_colors(&self, icons: &mut IconColors) {
        for icon in &persona5::ICONS {
            icons.register(icon, |look| persona5::Colors { primary: Rgb::of(Palette::from_resolved(look.settings).primary) });
        }
        // In Light an off-white ghost with black eyes on a red tile, in Dark a red ghost with off-white eyes on a black one.
        icons.register(&GHOST, |look| {
            let pal = Palette::from_resolved(look.settings);
            let [tile, ghost, eyes] = match look.half {
                Appearance::Light => [pal.primary, pal.on_primary, pal.against(pal.on_primary)],
                Appearance::Dark => [pal.black, pal.primary_on_black, pal.ink_on(pal.primary_on_black)],
            }
            .map(Rgb::of);
            ghost_icon::Colors { tile, ghost, eyes }
        });
    }
}

//! Phantom Thieves as this app has it: the look (the crate `thieves`, which knows nothing of the app), with what's Phantom's own
//! in it ([ADR 0016]): the ghost for its status mark, and the colors it gives the ghost's App icon.
//!
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

use kit::style::setting::{Resolved, Rgb, Setting, Values};
use kit::style::{Built, Parent, Style};

use ::thieves as look;

use super::AppStyle;
use super::icon::GhostColors;
use super::theme::Appearance;

// The look's own items, by the paths this app's tests have for them.
#[cfg(test)]
pub use ::thieves::*;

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
        built.blocks.status_dot = ghost::block();
        built
    }
}

impl AppStyle for Thieves {
    /// In Light an off-white ghost with black eyes on a red tile, in Dark a red ghost with off-white
    /// eyes on a black one.
    fn icon_ghost(&self, _: &Resolved, half: Appearance) -> Option<GhostColors> {
        use look::palette::{black, paper, red};
        let [tile, ghost, eyes] = match half {
            Appearance::Light => [red(), paper(), black()],
            Appearance::Dark => [black(), red(), paper()],
        }
        .map(Rgb::of);
        Some(GhostColors { tile, ghost, eyes })
    }
}

//! What a style is ([ADR 0004], [ADR 0016]): given its settings and the look it builds on ([`Parent`]), a
//! [`Style`] builds a whole look of its own ([`Built`]), each part its own or left as the parent has it, so a
//! partial style still draws everything. The parent is the app's to hand in, and so are the list of styles, how
//! the one shown is chosen and kept, and whatever else that app asks of a style.
//!
//! [ADR 0004]: ../../../docs/adr/0004-themes-override-building-blocks.md
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

mod colors;
pub mod oklab;
pub mod setting;
pub mod spacing;

use rune_kit::Kit;

use crate::{Blocks, Grounds, Pace};
pub use colors::Colors;
use setting::{Choice, Kind, Resolved, Setting, Show, Value, Values};
pub use spacing::{CardRows, Sides, Spacing};

/// A style, with its assets in its own folder.
pub trait Style: Sync {
    /// Its name where the app keeps the choice; never changes.
    fn id(&self) -> &'static str;
    /// What a person knows it by.
    fn name(&self) -> &'static str;
    /// What a person can set, which the app's settings screen shows.
    fn settings(&self) -> &'static [Setting];
    /// Its look with `settings`, which hold a value of its kind for each of
    /// [`settings`](Self::settings). The blocks it draws are closures, which keep
    /// whatever they need of these settings and of what the style resolves from them.
    ///
    /// It builds on `parent`: what it doesn't set, it leaves as it is there (`..parent(true)`), and a slot that
    /// draws some of its cases as the parent does keeps the parent's slot and calls it.
    fn build(&self, settings: &Values, parent: Parent) -> Built;
    /// The font files it bundles, for its text styles to name. With none, its text is in the faces Rune and the system
    /// have.
    fn fonts(&self) -> &'static [&'static [u8]] {
        &[]
    }
}

/// The look a style builds on, whole, light or dark as the style asks. It comes from the app, so a style names no
/// other. One that extends a style it knows calls that one's [`Style::build`] with the parent it was given.
pub type Parent = fn(dark: bool) -> Built;

/// What a style builds from its settings: a whole look.
pub struct Built {
    /// Every color, font, radius and timing its blocks draw with.
    pub tokens: Kit,
    /// The colors its blocks draw that `tokens` has no field for.
    pub colors: Colors,
    /// What it draws with on a dialog, a popover and a chosen row, where that isn't `tokens` and `colors`.
    pub grounds: Grounds,
    /// The room between and around things, and the fixed heights.
    pub spacing: Spacing,
    pub blocks: Blocks,
    /// Whether the style moves, or follows the Mac's Reduce Motion.
    pub motion: Motion,
    /// When its endless motion stands still to save power.
    pub power_saving: PowerSaving,
    /// How the details pane comes and goes.
    pub pane_motion: PaneMotion,
    /// How a torrent's row comes to the list and leaves it; `None` has it there at once, and Rune fade it out.
    pub row_motion: Option<RowMotion>,
    /// The shaders whose picture its blocks have Rune keep ([`Ui::shaders_ready`](crate::Ui::shaders_ready)).
    pub shaders: Vec<&'static Shader>,
    /// What its color settings come to, and its warnings about its settings, for the settings screen.
    pub resolved: Resolved,
}

/// A style's shader, its source put together as it's first drawn.
pub type Shader = std::sync::LazyLock<rune::ShaderSpec>;

/// Whether a style's motion plays: always, never, or as the Mac's Reduce Motion says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// Moves unless the Mac reduces motion: Rune's own behaviour.
    #[default]
    Follow,
    /// Moves even when the Mac reduces motion.
    On,
    /// Everything lands at once, whatever the Mac says.
    Off,
}

impl Motion {
    /// The key of [`Motion::SETTING`].
    pub const KEY: &str = "motion";

    /// The setting of a style that offers the choice, the same in each: Follow Reduce Motion by default, On, Off.
    /// [`Motion::chosen`] reads its value.
    pub const SETTING: Setting = Setting::new(
        Motion::KEY,
        "Motion",
        Kind::Choice {
            choices: &[
                Choice { id: "follow", label: "Follow Reduce Motion" },
                Choice { id: "on", label: "On" },
                Choice { id: "off", label: "Off" },
            ],
            default: "follow",
            show: Show::Dropdown,
        },
    )
    .with_keywords(&["theme", "appearance", "animation", "animations", "reduce", "accessibility", "transitions"]);

    /// What [`Motion::SETTING`]'s value says; Follow, the default, is what an unset or unknown value means.
    pub fn chosen(value: Option<Value>) -> Motion {
        match value {
            Some(Value::Choice("on")) => Motion::On,
            Some(Value::Choice("off")) => Motion::Off,
            _ => Motion::Follow,
        }
    }

    /// The reduced motion state a window draws with, given the Mac's own.
    pub fn reduced(self, system: bool) -> bool {
        match self {
            Motion::Follow => system,
            Motion::On => false,
            Motion::Off => true,
        }
    }
}

/// How the details pane comes and goes. Both ways it's one piece with the divider, and the list's foot rides on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneMotion {
    /// Up from the status bar.
    pub enter: Pace,
    /// Back down.
    pub leave: Pace,
    /// How far it's turned about its lower left corner while it's all the way down, in radians; it straightens as it
    /// comes up. 0 keeps it straight.
    pub lean: f32,
    /// How far it reaches in under the status bar's top edge on its way, for a style whose edge there isn't straight.
    /// 0: it's cut off right at the bar.
    pub under: f32,
}

/// How a list's row comes as it's added and leaves as it's removed: it goes sideways, from the right and back there,
/// and the rows below move with it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowMotion {
    /// How far to the right it comes from and leaves to, in points.
    pub far: f32,
    /// As far as the list is wide at least, so it comes from out of sight.
    pub out_of_sight: bool,
    /// How many seconds it takes to come. It slows down as it lands.
    pub enter: f64,
    /// How far past its place it goes before it lands, as the overshoot of a back ease: 1.7 is a tenth of the way, 0 none.
    pub past: f32,
    /// How many seconds it takes to leave. It sets off slowly.
    pub leave: f64,
    /// How many seconds the rows below take to make room as it comes, and to close its gap once it's gone.
    pub room: f64,
}

/// How the system is powered, for a style that saves power ([`PowerSaving`]). What a system doesn't say is `false`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerState {
    /// It has a battery and runs on it: the charger isn't connected.
    pub on_battery: bool,
    /// Its own power saving is on.
    pub saving: bool,
}

/// When what never stops in a style stands still to save power (its background, a bar's stripes, a button's drift).
/// Short reactions keep moving. In every style it also stands while the app isn't in front ([`crate::Ui::runs`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PowerSaving {
    /// While the charger isn't connected, or while the system's own power saving is on.
    #[default]
    OnBattery,
    Always,
    /// Not even while the system saves power itself.
    Never,
}

impl PowerSaving {
    /// The key of [`PowerSaving::SETTING`].
    pub const KEY: &str = "power-saving";

    /// The setting of a style that offers the choice, the same in each: On battery by default, Always, Never.
    /// [`PowerSaving::chosen`] reads its value.
    pub const SETTING: Setting = Setting::new(
        PowerSaving::KEY,
        "Power saving",
        Kind::Choice {
            choices: &[
                Choice { id: "on-battery", label: "On battery" },
                Choice { id: "always", label: "Always" },
                Choice { id: "never", label: "Never" },
            ],
            default: "on-battery",
            show: Show::Dropdown,
        },
    )
    .with_keywords(&["battery", "low power", "motion", "animation"]);

    /// What [`PowerSaving::SETTING`]'s value says; On battery, the default, is what an unset or unknown value means.
    pub fn chosen(value: Option<Value>) -> PowerSaving {
        match value {
            Some(Value::Choice("always")) => PowerSaving::Always,
            Some(Value::Choice("never")) => PowerSaving::Never,
            _ => PowerSaving::OnBattery,
        }
    }

    pub fn saves(self, power: PowerState) -> bool {
        match self {
            PowerSaving::OnBattery => power.on_battery || power.saving,
            PowerSaving::Always => true,
            PowerSaving::Never => false,
        }
    }
}

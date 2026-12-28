//! Styles ([ADR 0004], [ADR 0011]): what a style is ([`Style`]), the look it resolves to
//! ([`Look`]), the current theme with its two resolved looks (`theme`), and the saved Look
//! Themes (`saved`).
//!
//! Given a style half's settings and the look it builds on ([`Parent`]), a style builds a whole look of
//! its own ([`Built`]): tokens, blocks, screens and App icon, each its own or left as the parent has it, so
//! a partial style still draws everything. The parent is the app's to hand in ([`ThemeHalf::build`]):
//! Phantom. A style declares nothing about the Appearance; which style half each Appearance shows is the theme's.
//!
//! Styles are built in: [`styles`] lists them, and `gui.json` names them by [`Style::id`].
//!
//! [ADR 0004]: ../../../docs/adr/0004-styles-override-building-blocks.md
//! [ADR 0011]: ../../../docs/adr/0011-look-themes.md

mod colors;
pub mod icon;
pub(crate) mod oklab;
pub mod phantom;
pub mod saved;
pub mod setting;
mod spacing;
#[cfg(all(debug_assertions, not(test)))]
pub mod standin;
pub mod theme;
pub mod thieves;

use std::fmt;
use std::rc::Rc;

use proto::TorrentInfo;
use rune::El;
use rune_kit::Kit;

use crate::model::Phantom;
use crate::ui::{Blocks, Grounds, Pace, Tokens, Ui};
pub use colors::Colors;
use icon::GhostColors;
use setting::{Resolved, Setting, Values};
pub use spacing::{CardRows, Sides, Spacing};
use theme::Appearance;

/// A style: built into the app, with its assets in its own folder.
pub trait Style: Sync {
    /// Its name in `gui.json`; never changes.
    fn id(&self) -> &'static str;
    /// What Settings calls it.
    fn name(&self) -> &'static str;
    /// What a person can set, which the generic settings screen shows.
    fn settings(&self) -> &'static [Setting];
    /// Its look with `settings`, which hold a value of its kind for each of
    /// [`settings`](Self::settings). The blocks and screens it draws are closures, which keep
    /// whatever they need of these settings and of what the style resolves from them.
    ///
    /// It builds on `parent`: what it doesn't set, it leaves as it is there (`..parent(true)`), and a slot that
    /// draws some of its cases as the parent does keeps the parent's slot and calls it.
    fn build(&self, settings: &Values, parent: Parent) -> Built;
    /// The App icons it draws from settings of their own (#417); most draw none.
    fn icons(&self) -> &'static [icon::StyleIcon] {
        &[]
    }
    /// The colors it gives Phantom's ghost where that icon follows the theme (#1484), in the icon
    /// of the `half` it's shown in, `resolved` being what its settings come to. With none, the
    /// ghost can't follow it there.
    fn icon_ghost(&self, _resolved: &Resolved, _half: Appearance) -> Option<GhostColors> {
        None
    }
    /// The font files it bundles, for its text styles to name. With none, its text is in the faces Rune and the system
    /// have.
    fn fonts(&self) -> &'static [&'static [u8]] {
        &[]
    }
}

/// The look a style builds on, whole, light or dark as the style asks. It comes from the app, so a style names no
/// other. One that extends a style it knows calls that one's [`Style::build`] with the parent it was given.
pub type Parent = fn(dark: bool) -> Built;

/// What a style builds from a style half's settings: a whole look.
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
    /// A style lays out a screen of its own only as a last resort.
    pub screens: Screens,
    /// The id of its App icon in the icons' manifest, which "Follow theme" shows.
    pub app_icon: &'static str,
    /// Whether the style moves, or follows the Mac's Reduce Motion.
    pub motion: Motion,
    /// When its endless motion stands still to save power.
    pub power_saving: PowerSaving,
    /// How the details pane comes and goes.
    pub pane_motion: PaneMotion,
    /// How a torrent's row comes to the list and leaves it; `None` has it there at once, and Rune fade it out.
    pub row_motion: Option<RowMotion>,
    /// What its color settings come to, and its warnings about its settings, for Settings.
    pub resolved: Resolved,
}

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
/// Short reactions keep moving. In every style it also stands while Phantom isn't the app in front ([`Ui::runs`]).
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
    pub fn saves(self, power: PowerState) -> bool {
        match self {
            PowerSaving::OnBattery => power.on_battery || power.saving,
            PowerSaving::Always => true,
            PowerSaving::Never => false,
        }
    }
}

/// The details pane of the torrent shown. It takes the app: its files' table reaches its state
/// and handlers through it, and the shape the window leaves it (its header's lines, its width).
pub type DetailsScreen = Rc<dyn Fn(&Phantom, &Ui, &TorrentInfo, crate::views::PaneShape) -> El>;

/// The command palette (#33), while it's open: what it draws goes into the overlays' layer. Its
/// third argument is the window's size, when known.
pub type PaletteScreen = Rc<dyn Fn(&Phantom, &Ui, Option<(f32, f32)>, &mut Vec<El>)>;

/// The screens a style may lay out itself, built like its blocks. One of its own shows the same data, or less,
/// never something else.
#[derive(Clone)]
pub struct Screens {
    pub details: DetailsScreen,
    pub palette: PaletteScreen,
}

impl Screens {
    /// The screens as `views` lays them out.
    fn phantom() -> Screens {
        Screens { details: Rc::new(crate::views::details_pane), palette: Rc::new(crate::views::palette::overlay) }
    }
}

/// A style with its settings, as one Appearance shows it.
#[derive(Clone)]
pub struct ThemeHalf {
    pub style: &'static dyn Style,
    /// Values for `style`'s settings.
    pub settings: Values,
}

impl PartialEq for ThemeHalf {
    fn eq(&self, other: &Self) -> bool {
        self.style.id() == other.style.id() && self.settings == other.settings
    }
}

impl fmt::Debug for ThemeHalf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let settings: Vec<_> = self.settings.iter().map(|(s, v)| (s.key, v)).collect();
        f.debug_struct("ThemeLook").field("theme", &self.style.id()).field("settings", &settings).finish()
    }
}

impl ThemeHalf {
    /// Its style's look with its settings, on Phantom's: every style's parent in this app.
    pub fn build(&self) -> Built {
        self.style.build(&self.settings, phantom::built)
    }

    /// What its style works its settings out to be, for Settings: each color, and the warnings.
    pub fn resolved(&self) -> Resolved {
        self.build().resolved
    }

    /// `style` at its defaults.
    #[cfg(test)]
    pub fn defaults(style: &'static dyn Style) -> ThemeHalf {
        ThemeHalf { style, settings: Values::defaults(style.settings()) }
    }
}

/// A style half resolved: what the views draw with.
pub struct Look {
    /// The id of the style it's of.
    pub style: &'static str,
    pub ui: Ui,
    pub screens: Screens,
    /// As [`Built::app_icon`].
    pub app_icon: &'static str,
    /// As [`Built::resolved`].
    pub resolved: Resolved,
}

impl Look {
    /// `look` as its style builds it.
    pub fn build(look: &ThemeHalf) -> Look {
        let built = look.build();
        let ui = Ui::new(
            Tokens { kit: built.tokens, colors: built.colors },
            built.grounds,
            built.spacing,
            built.blocks,
            (built.motion, built.power_saving, built.pane_motion, built.row_motion),
        );
        Look { style: look.style.id(), ui, screens: built.screens, app_icon: built.app_icon, resolved: built.resolved }
    }
}

/// Every style there is.
pub fn styles() -> &'static [&'static dyn Style] {
    // Phantom Thieves, begun (#1012), in every build: the work in progress shows as it goes.
    #[cfg(all(not(test), not(debug_assertions)))]
    static STYLES: [&dyn Style; 2] = [&phantom::PHANTOM, &thieves::THIEVES];
    // A second style to see the editor's two lists with (#87), in debug builds only.
    #[cfg(all(not(test), debug_assertions))]
    static STYLES: [&dyn Style; 3] = [&phantom::PHANTOM, &standin::STAND_IN, &thieves::THIEVES];
    // A second style, so tests meet a look that isn't Phantom's.
    #[cfg(test)]
    static STYLES: [&dyn Style; 2] = [&phantom::PHANTOM, &tests::SAMPLE];
    #[cfg(test)]
    if BEGUN_LISTED.get() {
        static ALL: [&dyn Style; 3] = [&phantom::PHANTOM, &tests::SAMPLE, &thieves::THIEVES];
        return &ALL;
    }
    &STYLES
}

#[cfg(test)]
thread_local! {
    /// [`styles`] lists [`begun`]'s too, on this thread, as the builds people run do.
    pub static BEGUN_LISTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The styles begun but not whole (#1012): every build lists them in [`styles`], tests don't,
/// since their generated Settings steps read a button's label as one text, and a style's name
/// must fit Settings' Style dropdown. What every style must pass, they pass too.
#[cfg(test)]
pub fn begun() -> &'static [&'static dyn Style] {
    static BEGUN: [&dyn Style; 1] = [&thieves::THIEVES];
    &BEGUN
}

/// Hands every style's faces ([`Style::fonts`]) to Rune's text engine, once, whichever window draws first: Rune keeps
/// them for the process, and hands them to every window. A file Rune can't read is left out, and its names fall back
/// to the system's.
pub fn add_fonts(tx: &mut rune::Tx) {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.replace(true) {
        return;
    }
    let every = styles().iter();
    #[cfg(test)]
    let every = every.chain(begun());
    for file in every.flat_map(|style| style.fonts()) {
        tx.add_font(*file);
    }
}

/// The style `gui.json` names `id`.
pub fn find(id: &str) -> Option<&'static dyn Style> {
    styles().iter().copied().find(|style| style.id() == id)
}

#[cfg(test)]
pub(crate) mod tests;

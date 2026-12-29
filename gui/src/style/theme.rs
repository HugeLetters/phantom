//! The current theme ([ADR 0011]): the style half the Light Appearance shows and the one the
//! Dark Appearance shows, kept in `gui.json` under [`SETTING`], and the two looks resolved from
//! it ([`Looks`]), of which the window draws the one for the system's Appearance.
//!
//! `gui.json` holds each half as its style's id and its settings by key:
//! `{"light": {"theme": "phantom", "settings": {"tone": "light"}}, "dark": {…}}`. Reading it
//! ([`Theme::read`]) repairs each half from what a fresh install has for that half, and
//! names what it reset: a half naming no style there is comes back as a fresh install's half; a
//! setting of the wrong kind, or missing, as a fresh install's half has it (its style's default
//! when that half is another style's); a setting its style doesn't have is dropped.
//!
//! [ADR 0011]: ../../../docs/adr/0011-look-presets.md

use std::path::Path;
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::{Look, ThemeHalf, find};
use crate::platform::app_icon::Icons;
use crate::settings::file;
use crate::style::setting::{Resolved, Values};

/// The key of the current theme in `gui.json`.
pub const SETTING: &str = "look_preset";

/// Light or Dark, as the system sets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

impl Appearance {
    pub const BOTH: [Appearance; 2] = [Appearance::Light, Appearance::Dark];

    /// The Appearance whose system flag says `dark`.
    pub fn of(dark: bool) -> Appearance {
        if dark { Appearance::Dark } else { Appearance::Light }
    }

    /// Its key in `gui.json` and in the names of what's reset.
    pub fn key(self) -> &'static str {
        match self {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }
}

/// What the app shows in each Appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub light: ThemeHalf,
    pub dark: ThemeHalf,
}

impl Theme {
    /// A fresh install's: Phantom, its Tone Light in Light and Dark in Dark.
    pub fn fresh() -> Theme {
        Theme { light: ThemeHalf::phantom(false), dark: ThemeHalf::phantom(true) }
    }

    pub fn get(&self, appearance: Appearance) -> &ThemeHalf {
        match appearance {
            Appearance::Light => &self.light,
            Appearance::Dark => &self.dark,
        }
    }

    pub fn get_mut(&mut self, appearance: Appearance) -> &mut ThemeHalf {
        match appearance {
            Appearance::Light => &mut self.light,
            Appearance::Dark => &mut self.dark,
        }
    }

    /// What its halves' settings come to, Light's first ([`ThemeHalf::resolved`]). A half's look has its own:
    /// [`Look::resolved`].
    pub fn resolved(&self) -> [Resolved; 2] {
        [self.light.resolved(), self.dark.resolved()]
    }

    /// As `gui.json` keeps it.
    pub fn stored(&self) -> Stored {
        let half = |look: &ThemeHalf| StoredHalf { style: look.style.id().to_owned(), settings: look.settings.json() };
        Stored { light: half(&self.light), dark: half(&self.dark) }
    }

    /// The theme `stored` holds, each half repaired from a fresh install's, and the names of
    /// what was reset: `theme.<half>` for a half naming no style there is,
    /// `theme.<half>.<key>` for a setting.
    pub fn read(stored: &Stored) -> (Theme, Vec<String>) {
        Theme::read_as(stored, SETTING)
    }

    /// [`read`](Self::read), naming what's reset under `prefix`: `<prefix>.<half>[.<key>]`.
    pub fn read_as(stored: &Stored, prefix: &str) -> (Theme, Vec<String>) {
        let fresh = Theme::fresh();
        let mut theme = fresh.clone();
        let mut reset = Vec::new();
        for appearance in Appearance::BOTH {
            let half = match appearance {
                Appearance::Light => &stored.light,
                Appearance::Dark => &stored.dark,
            };
            let name = format!("{prefix}.{}", appearance.key());
            let Some(style) = find(&half.style) else {
                reset.push(name);
                continue;
            };
            // What a fresh install has for this half, where it's the same style.
            let base = match fresh.get(appearance) {
                look if look.style.id() == style.id() => look.settings.clone(),
                _ => Values::defaults(style.settings()),
            };
            let (settings, bad) = Values::read(&base, &half.settings);
            reset.extend(bad.into_iter().map(|key| format!("{name}.{key}")));
            *theme.get_mut(appearance) = ThemeHalf { style, settings };
        }
        (theme, reset)
    }
}

/// What a person calls what `name`, one of [`Theme::read`]'s, names, worded by
/// [`client::display::settings::style_reset`]: a setting by the label of the first style with that key, else
/// the key; a half by its style. `None` for a name that isn't one.
pub fn reset_label(name: &str) -> Option<String> {
    match name.strip_prefix(SETTING) {
        Some(rest) => half_label(rest.strip_prefix('.')?),
        None => super::saved::reset_label(name),
    }
}

/// [`reset_label`] as the status bar's line has it: the same, but a saved theme isn't named.
pub fn reset_line(name: &str) -> Option<String> {
    match name.strip_prefix(SETTING) {
        Some(rest) => half_label(rest.strip_prefix('.')?),
        None => super::saved::reset_line(name),
    }
}

/// What a person calls `<half>[.<key>]` of a theme: "Tone in Light", "Style in Dark".
pub(super) fn half_label(name: &str) -> Option<String> {
    let mut parts = name.splitn(2, '.');
    let half = parts.next()?;
    let appearance = Appearance::BOTH.into_iter().find(|a| a.key() == half)?;
    let setting = parts.next().map(|key| super::styles().iter().flat_map(|t| t.settings()).find(|s| s.key == key).map_or(key, |s| s.label));
    Some(client::display::settings::style_reset(setting, appearance.label()))
}

/// The current theme as `gui.json` holds it, before its styles and settings are checked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub light: StoredHalf,
    pub dark: StoredHalf,
}

impl Default for Stored {
    /// A fresh install's.
    fn default() -> Stored {
        Theme::fresh().stored()
    }
}

/// One half: a style's id and its settings by key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StoredHalf {
    /// Stored as `"theme"`: the key keeps its name, so no setup resets.
    #[serde(rename = "theme")]
    pub style: String,
    #[serde(default)]
    pub settings: Map<String, Json>,
}

/// The current theme and the look each Appearance shows. A change rebuilds only the look of
/// the half it changes, and is kept through `keep`. A preview (a saved theme being edited) is
/// shown over it while it's set, and is never kept.
pub struct Looks {
    theme: Theme,
    light: Rc<Look>,
    dark: Rc<Look>,
    keep: Box<dyn FnMut(&Theme)>,
    /// The theme as it was last kept, which [`Self::release`] compares with.
    kept: Theme,
    /// How many sheets are open over the looks: while any is, a change is shown but not kept.
    held: usize,
    preview: Option<Preview>,
}

/// A theme shown over the active one, and its two looks.
struct Preview {
    theme: Theme,
    light: Rc<Look>,
    dark: Rc<Look>,
}

impl Looks {
    /// The current theme the `gui.json` at `path` keeps, repaired ([`Theme::read`]; a
    /// fresh install's when there's none), each change kept there.
    pub fn kept_in(path: &Path) -> Looks {
        let path = path.to_owned();
        Looks::new(Self::read_at(&path), move |theme| file::keep_logged_at(&path, SETTING, Some(&theme.stored())))
    }

    /// As [`Self::kept_in`], and a change kept nowhere.
    pub fn read_in(path: &Path) -> Looks {
        Looks::new(Self::read_at(path), |_| {})
    }

    fn read_at(path: &Path) -> Theme {
        let stored: Stored = file::read_at(path, SETTING).unwrap_or_default();
        Theme::read(&stored).0
    }

    /// `theme`'s looks, with `keep` to keep each change.
    pub fn new(theme: Theme, keep: impl FnMut(&Theme) + 'static) -> Looks {
        let light = Rc::new(Look::build(&theme.light));
        let dark = Rc::new(Look::build(&theme.dark));
        Looks { kept: theme.clone(), theme, light, dark, keep: Box::new(keep), held: 0, preview: None }
    }

    /// A sheet opens over the looks: what it changes is shown, and kept only once [`Self::release`]
    /// ends the last sheet open (its Done); a sheet that's cancelled or never closed keeps nothing.
    pub fn hold(&mut self) {
        self.held += 1;
    }

    /// A sheet closed. With none left open, the theme is kept if it isn't what was kept last.
    pub fn release(&mut self) {
        self.held = self.held.saturating_sub(1);
        if self.held == 0 && self.theme != self.kept {
            self.kept = self.theme.clone();
            (self.keep)(&self.theme);
        }
    }

    /// Shows `theme` over the active one, or, `None`, the active one again: only the look of a half it changes
    /// is built. Nothing is kept.
    pub fn preview(&mut self, theme: Option<&Theme>) {
        let shown = self.preview.take();
        self.preview = theme.map(|theme| {
            let look = |half: &ThemeHalf, was: Option<(&ThemeHalf, &Rc<Look>)>| match was {
                Some((was, look)) if was == half => look.clone(),
                _ => Rc::new(Look::build(half)),
            };
            Preview {
                light: look(&theme.light, shown.as_ref().map(|p| (&p.theme.light, &p.light))),
                dark: look(&theme.dark, shown.as_ref().map(|p| (&p.theme.dark, &p.dark))),
                theme: theme.clone(),
            }
        });
    }

    /// The theme shown over the active one, if any.
    pub fn previewed(&self) -> Option<&Theme> {
        self.preview.as_ref().map(|p| &p.theme)
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The current theme's look in `appearance`, whatever is shown over it.
    pub fn active(&self, appearance: Appearance) -> &Look {
        match appearance {
            Appearance::Light => &self.light,
            Appearance::Dark => &self.dark,
        }
    }

    /// The look `appearance` shows: the preview's, while there's one.
    pub fn shown(&self, appearance: Appearance) -> &Rc<Look> {
        match (&self.preview, appearance) {
            (Some(preview), Appearance::Light) => &preview.light,
            (Some(preview), Appearance::Dark) => &preview.dark,
            (None, Appearance::Light) => &self.light,
            (None, Appearance::Dark) => &self.dark,
        }
    }

    /// Makes `look` what `appearance` shows: its look is rebuilt, the other half's isn't, and
    /// the theme is kept. The same look again changes nothing.
    pub fn set(&mut self, appearance: Appearance, look: ThemeHalf) {
        if *self.theme.get(appearance) == look {
            return;
        }
        let built = Rc::new(Look::build(&look));
        *self.theme.get_mut(appearance) = look;
        match appearance {
            Appearance::Light => self.light = built,
            Appearance::Dark => self.dark = built,
        }
        if self.held == 0 {
            self.kept = self.theme.clone();
            (self.keep)(&self.theme);
        }
    }

    /// The App icon "Follow theme" shows: the current theme's in each Appearance, one icon when they agree.
    pub fn app_icons(&self) -> Icons {
        let [light, dark] = Appearance::BOTH.map(|half| self.theme.get(half).app_icon(half));
        match (light, dark) {
            (light, dark) if light == dark => Icons::One { icon: light.to_owned() },
            (light, dark) => Icons::Pair { dark: dark.to_owned(), light: light.to_owned() },
        }
    }
}

impl Default for Looks {
    /// A fresh install's, kept nowhere: for tests and headless runs.
    fn default() -> Looks {
        Looks::new(Theme::fresh(), |_| {})
    }
}

//! The App icon (#257): its choice and the images added ([`AppIcon`]), drawn off the main thread by
//! its loader and render queue, its sheet's chips and pairs, and the names it's shown by.

use std::borrow::Cow;
use std::path::Path;
use std::rc::Rc;

use client::display;
use rune::{FileDialogOptions, Key, Tx};

use crate::platform::app_icon::loader::Loader;
use crate::platform::app_icon::wide::wide;
use crate::platform::app_icon::{FILE, FOLLOW, Icons, Manifest};
use crate::style::icon::square::{DRAWINGS, square};
use crate::style::icon::{IconSettings, Tint};
use crate::style::theme::Appearance;
use crate::style::theme::Looks;

use super::*;

/// The App icon's sheet: what the icon was when it opened, for the one undo step its Done keeps.
pub struct IconSheet {
    pub opened: Option<Icons>,
}

/// The App icon: what's chosen, what following the style shows, and what can be chosen. Choosing
/// applies it at once and keeps it in `gui.json`, and a style's icon that changes shows at once,
/// both through `show`.
pub struct AppIcon {
    /// What the picker offers; `None` when the icons can't be read, and there's nothing to pick.
    pub manifest: Option<Manifest>,
    /// `None` follows the style.
    pub choice: Option<Icons>,
    /// What following the style shows: the App icon of the look each Appearance shows.
    pub style: Icons,
    /// Each icon drawn, by id, once decoded; the picker names those not (yet) drawn.
    pub images: Vec<(String, rune::Image)>,
    /// What each shipped icon is drawn from, for a style that frames it itself.
    squares: Vec<(&'static str, Square)>,
    /// The image files added as icons of their own, by id ([`crate::platform::app_icon::FILE`]),
    /// in the order they were added; kept in `gui.json`.
    pub added: Vec<String>,
    /// What decodes them, an image added too; `None` where nothing is drawn (tests).
    cache: Option<Rc<rune::ImageCache>>,
    /// Reads the image files, off the main thread in the app ([`Self::load_in_background`]).
    loader: Loader,
    /// The image files kept (in the choice, or among those added) that aren't read yet: a half
    /// naming one shows the style's icon, and its tile is a placeholder, until it is.
    loading: Vec<String>,
    /// The image files just added, being read and checked: a tile once they are, refused else.
    adding: Vec<String>,
    /// The kept images that couldn't be read: their halves follow the style, as no step of the user's.
    gone: Vec<String>,
    /// Each icon family's settings ([`crate::style::icon`]), as `gui.json` keeps them.
    pub tints: IconSettings,
    /// How many sheets are open over the tints: while any is, a change is shown but not kept.
    tints_held: usize,
    /// The tints as they were last kept, which [`Self::release_tints`] compares with.
    tints_kept: IconSettings,
    /// The icons drawn from their settings, for the look each half shows ([`Self::redraw`]).
    drawn: Vec<Drawn>,
    /// A color is being dragged: only the icons the halves show are rendered, the others once it's let go.
    pub dragging: bool,
    /// The SVGs of the icons drawn from the tints last kept, by id and half: what the Dock shows
    /// ([`Self::shown`]), while a sheet shows picks not kept yet.
    drawn_kept: Vec<(&'static str, Appearance, String)>,
    /// Renders started, and whether [`Self::poll_drawn`] is held: for a test of what shows meanwhile.
    #[cfg(test)]
    pub(crate) started: std::cell::Cell<usize>,
    #[cfg(test)]
    pub(crate) hold_renders: bool,
    show: Box<dyn FnMut(IconChange<'_>)>,
}

/// An icon drawn from its settings in one half: the SVG it's drawn from now, and the image shown.
/// The image is the last render that finished, never one still being made: a new SVG keeps showing
/// the old image until its render is done, then swaps (no white tile in between). Renders don't
/// pile up while a color is dragged: at most one runs (resvg, in Rune's worker, which can't be
/// called off once begun), and `svg` waits for it, each newer one replacing the one waiting, so
/// the ones between are never rendered at all ([`Drawn::drive`], [`Drawn::promote`]). Rune
/// skips a render whose `Image` is dropped only while it waits in its queue (rune#2785): its
/// workers take several at once and run each to the end, so dropping stale renders isn't enough.
struct Drawn {
    id: &'static str,
    half: Appearance,
    /// What the icon is drawn from now.
    svg: String,
    /// The last finished render: what shows.
    image: Option<rune::Image>,
    /// Its drawing for a style that frames it itself, of the SVG last started.
    square: Option<Square>,
    /// The render running, of an SVG that may already be one behind `svg`.
    rendering: Option<rune::Image>,
    /// `rendering` is a drawing that keeps Display P3 ([`wide`]): its pixels are P3's, and so
    /// is the image shown once it's promoted.
    rendering_wide: bool,
    /// `svg` hasn't been started yet: it waits for `rendering`, or for a cache.
    queued: bool,
}

impl Drawn {
    fn new(id: &'static str, half: Appearance, svg: String) -> Self {
        Self { id, half, svg, image: None, square: None, rendering: None, rendering_wide: false, queued: true }
    }

    /// Starts rendering `svg` if it hasn't been and its last render is done. Whether it did.
    fn drive(&mut self, cache: Option<&Rc<rune::ImageCache>>) -> bool {
        let (true, None, Some(cache)) = (self.queued, &self.rendering, cache) else { return false };
        // A drawing that keeps P3 is drawn with its colors as P3's bytes, and its pixels
        // taken as P3's once rendered ([`promote`]).
        let wide = wide(&self.svg);
        self.rendering_wide = wide.is_some();
        // Marked: the same numbers in sRGB draw the same SVG, and the cache shares an image by
        // its bytes, which must not be tagged P3 for both.
        let drawn = wide.map_or_else(|| self.svg.clone(), |svg| svg + "<!-- Display P3 -->");
        self.rendering = Some(cache.svg(drawn.into_bytes(), DRAWN_PT, 2.0));
        self.square = Some(Square::new(self.svg.clone(), cache));
        self.queued = false;
        true
    }

    /// Shows the render that's finished, if one has (one that failed leaves the old image).
    /// Whether the image shown changed.
    fn promote(&mut self) -> bool {
        let Some(done) = self.rendering.take_if(|r| r.is_ready()) else { return false };
        if done.error().is_some() {
            return false;
        }
        // Once: the other half may share the image, and read again its P3 pixels come clipped.
        if self.rendering_wide
            && done.pixels().gamut() != rune::ColorGamut::DisplayP3
            && let Some((w, h, rgba)) = done.pixels().to_rgba()
        {
            done.pixels().set_gamut(w, h, rgba, rune::ColorGamut::DisplayP3);
        }
        self.image = Some(done);
        true
    }
}

/// An icon's drawing for a style that frames it itself ([`kit::Drawing`]): what a drawn icon, or a shipped one, is made from.
struct Square {
    /// The icon as the system shows it; [`square`] takes its form off only when it's rendered.
    svg: Cow<'static, str>,
    id: u64,
    cache: Rc<rune::ImageCache>,
}

impl Square {
    fn new(svg: impl Into<Cow<'static, str>>, cache: &Rc<rune::ImageCache>) -> Self {
        let svg = svg.into();
        Self { id: proto::fnv1a(svg.as_bytes()), svg, cache: cache.clone() }
    }
}

#[cfg(test)]
thread_local! {
    /// How many drawings a style asked for.
    pub static DRAWINGS_RENDERED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl kit::Drawing for Square {
    fn id(&self) -> u64 {
        self.id
    }

    fn image(&self) -> rune::Image {
        #[cfg(test)]
        DRAWINGS_RENDERED.with(|n| n.set(n.get() + 1));
        let svg = square(&self.svg);
        let image = self.cache.svg(wide(&svg).map_or(svg, |svg| svg + "<!-- Display P3 -->").into_bytes(), DRAWN_PT, 2.0);
        // A headless run shows it in its first frame.
        if cfg!(test) || rune::tooling::headless_run().is_some() {
            let _ = image.wait();
        }
        image
    }

    fn gamut(&self) -> rune::ColorGamut {
        if wide(&self.svg).is_some() { rune::ColorGamut::DisplayP3 } else { rune::ColorGamut::Srgb }
    }
}
/// How many icons are rendered at once: the one each half shows. A family's icons share their settings, so a color dragged
/// draws them all; those not shown wait for the drag to end ([`AppIcon::dragging`]).
const RENDERS: usize = 2;

/// How big a drawn icon is rendered: 128 pt at 2× (256 px), twice what the biggest tile of one
/// shows (the Customize sheet's, 64 pt), whatever it costs: the full 1024 px took 90 ms, this 5 ms.
/// The Dock and the bundle don't show it (they take the SVG, `AppIcon::shown`).
const DRAWN_PT: f32 = 128.0;

/// An icon's picture for the tiles, decoded at the size the biggest one is ever drawn at, not the
/// file's 1024 px: [`DRAWN_PT`] at 2x, 256 px, which is 64 pt at the largest zoom (200%) on a
/// 2x display, macOS's largest scale. A 1024 px picture with its mips held 5.6 MB each, 14 of
/// them 75 MB (#478). The downscale is Rune's linear-light area average, as its mips are, and a
/// P3 picture stays P3.
fn shown(cache: &rune::ImageCache, bytes: &[u8]) -> rune::Image {
    cache.load_scaled(bytes, DRAWN_PT, 2.0)
}

/// What reading an image file came to ([`AppIcon::poll`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Arrival {
    /// An image kept is read: its tile and the halves naming it show it.
    Loaded,
    /// An image kept can't be read: its tile is gone, and its half follows the style.
    Gone,
    /// An image just added is a tile now.
    Added,
    /// An image just added can't be an icon: why.
    Refused(String),
}

/// What changed about the App icon, for the Dock and the bundle.
pub enum IconChange<'a> {
    /// A new choice, to keep; `None` follows the style. `Style` and `Loaded` are only the
    /// Dock's and the bundle's, macOS's (the tests watch them).
    Chose(Option<&'a Icons>),
    /// What following the style shows.
    #[cfg(any(target_os = "macos", test))]
    Style(&'a Icons),
    /// The images added as icons, to keep.
    Added(&'a [String]),
    /// An added image has been read: the Dock and the bundle show it if they were waiting for it.
    #[cfg(any(target_os = "macos", test))]
    Loaded(&'a crate::platform::app_icon::Icon),
    /// The icons' own settings, to keep.
    Tints(&'a IconSettings),
}

impl AppIcon {
    /// `manifest`, with `choice` as kept and `style` what following the style shows, and `show` to
    /// show (and keep) each change. An image file the choice names is read by [`Self::load`].
    pub fn new(manifest: Option<Manifest>, choice: Option<Icons>, style: Icons, show: impl FnMut(IconChange<'_>) + 'static) -> Self {
        let mut icon = Self {
            manifest,
            choice,
            style,
            images: Vec::new(),
            squares: Vec::new(),
            added: Vec::new(),
            cache: None,
            loader: Loader::now(),
            loading: Vec::new(),
            adding: Vec::new(),
            gone: Vec::new(),
            tints: IconSettings::new(),
            tints_held: 0,
            tints_kept: IconSettings::new(),
            drawn: Vec::new(),
            dragging: false,
            drawn_kept: Vec::new(),
            #[cfg(test)]
            started: std::cell::Cell::new(0),
            #[cfg(test)]
            hold_renders: false,
            show: Box::new(show),
        };
        // A half whose icon isn't there (a shipped one that's gone) follows the style; an image
        // file's is known once it's read.
        if let (Some(choice), Some(manifest)) = (icon.choice.clone(), &icon.manifest) {
            let known = halves(Some(&choice)).map(|half| half.filter(|id| id.starts_with(FILE) || manifest.icon(id).is_some()));
            icon.choice = choice_of(known);
            for id in halves(icon.choice.as_ref()).into_iter().flatten().filter(|id| id.starts_with(FILE)) {
                // Both halves naming an image read it once.
                if !icon.loading.contains(&id) {
                    icon.loading.push(id);
                }
            }
        }
        icon
    }

    /// With the images added as icons `added`, as `gui.json` keeps them: tiles, placeholders until
    /// [`Self::load`] has read them.
    pub fn with_added(mut self, added: Vec<String>) -> Self {
        // Only image files: a shipped icon's id here is no image added.
        for id in added.into_iter().filter(|id| id.strip_prefix(FILE).is_some_and(|path| !path.is_empty())) {
            if !self.added.contains(&id) {
                self.added.push(id.clone());
            }
            if !self.loading.contains(&id) {
                self.loading.push(id);
            }
        }
        self
    }

    /// With the icons' own settings `tints`, as `gui.json` keeps them; drawn by [`Self::redraw`].
    pub fn with_tints(mut self, tints: IconSettings) -> Self {
        self.tints = crate::style::icon::stored(&tints);
        self.tints_kept = self.tints.clone();
        self
    }

    /// What the setting `key` of the icon family `family` holds in `half`.
    pub fn tint(&self, family: &str, half: Appearance, key: &str) -> Tint {
        crate::style::icon::tint(&self.tints, family, half, key)
    }

    /// The setting `key` of the icon family `family` holds `tint` in `half` from now on, kept; drawn once
    /// [`Self::redraw`] is told the looks.
    pub fn set_tint(&mut self, family: &str, half: Appearance, key: &str, tint: Tint) {
        if self.tint(family, half, key) == tint {
            return;
        }
        self.tints.entry(family.to_owned()).or_default().get_mut(half).insert(key.to_owned(), tint);
        self.tints = crate::style::icon::stored(&self.tints);
        self.keep_tints();
    }

    /// Tells `show` the tints, unless a sheet is open: that keeps them once it's done. What they
    /// draw is what the Dock shows from now on (redrawn by [`Self::redraw`] if they weren't yet).
    fn keep_tints(&mut self) {
        if self.tints_held == 0 {
            self.tints_kept = self.tints.clone();
            self.drawn_kept = self.drawn.iter().map(|d| (d.id, d.half, d.svg.clone())).collect();
            (self.show)(IconChange::Tints(&self.tints));
        }
    }

    /// The Customize sheet opens: what it sets is kept only once [`Self::release_tints`] ends it.
    pub fn hold_tints(&mut self) {
        self.tints_held += 1;
    }

    /// A sheet over the tints closed. With none left open, they're kept if they aren't what was
    /// kept last.
    pub fn release_tints(&mut self) {
        self.tints_held = self.tints_held.saturating_sub(1);
        if self.tints_held == 0 && self.tints != self.tints_kept {
            self.keep_tints();
        }
    }

    /// The icons' own settings are `tints` again (a Cancel), kept.
    pub fn put_tints(&mut self, tints: IconSettings) {
        if self.tints != tints {
            self.tints = tints;
            self.keep_tints();
        }
    }

    /// Draws each icon that has settings for the look each half of `looks` shows: one whose SVG is
    /// what it was keeps its image, so an icon is rendered again only when what it's drawn from
    /// changes, and then the image it had shows until the new one is done ([`Drawn`]); one its family
    /// has nothing to change in is the shipped picture, drawn by nobody.
    pub fn redraw(&mut self, looks: &Looks) {
        let mut drawn = Vec::new();
        for (id, half, svg) in Self::drawings(&self.tints, looks) {
            let before = self.drawn.iter().position(|d| d.id == id && d.half == half);
            let next = match before.map(|i| self.drawn.swap_remove(i)) {
                Some(d) if d.svg == svg => d,
                // The old image stays, and a render still running: this SVG waits for it.
                Some(d) => Drawn { svg, queued: true, ..d },
                None => Drawn::new(id, half, svg),
            };
            drawn.push(next);
        }
        self.drawn = drawn;
        self.start_renders();
        self.drawn_kept = if self.tints_kept == self.tints {
            self.drawn.iter().map(|d| (d.id, d.half, d.svg.clone())).collect()
        } else {
            Self::drawings(&self.tints_kept, looks)
        };
    }

    /// Starts the renders waiting, [`RENDERS`] at a time, the icons the halves show first, and alone while
    /// a color is dragged.
    fn start_renders(&mut self) {
        let sides = self.sides();
        let shown = |d: &Drawn| sides.as_ref().is_some_and(|[dark, light]| d.id == if d.half == Appearance::Dark { dark } else { light });
        let mut room = RENDERS.saturating_sub(self.drawn.iter().filter(|d| d.rendering.is_some()).count());
        for first in [true, false] {
            for d in self.drawn.iter_mut().filter(|d| shown(d) == first && (first || !self.dragging)) {
                if room == 0 {
                    return;
                }
                if d.drive(self.cache.as_ref()) {
                    room -= 1;
                    #[cfg(test)]
                    self.started.set(self.started.get() + 1);
                }
            }
        }
    }

    /// The SVG of each icon that `tints` draw, in each half, for the look `looks` shows there; none for one that's its
    /// shipped picture.
    fn drawings(tints: &IconSettings, looks: &Looks) -> Vec<(&'static str, Appearance, String)> {
        let mut drawn = Vec::new();
        for family in crate::style::icon::families() {
            for half in Appearance::BOTH {
                let values = tints.get(family.id()).map(|h| h.get(half).clone()).unwrap_or_default();
                for &icon in family.icons() {
                    if let Some(svg) = family.draw(icon, &values, looks.shown(half), half) {
                        drawn.push((icon, half, svg));
                    }
                }
            }
        }
        drawn
    }

    /// Takes the renders that have finished, once per frame: each shows from now on, and the SVG
    /// waiting behind it, the latest one, starts ([`Self::start_renders`]). Whether an image shown changed.
    pub fn poll_drawn(&mut self) -> bool {
        #[cfg(test)]
        if self.hold_renders {
            return false;
        }
        let mut changed = false;
        for d in &mut self.drawn {
            changed |= d.promote();
        }
        self.start_renders();
        changed
    }

    /// Whether any icon is still being rendered or waits to be.
    pub fn rendering(&self) -> bool {
        self.drawn.iter().any(|d| d.rendering.is_some() || d.queued)
    }

    /// The SVG the icon `id` is drawn from in `half`, if it's drawn from its settings.
    pub fn drawing(&self, id: &str, half: Appearance) -> Option<&str> {
        self.drawn.iter().find(|d| d.id == id && d.half == half).map(|d| d.svg.as_str())
    }

    /// The image of the icon `id` as `half` shows it: drawn from its settings, or its own.
    pub fn image_in(&self, id: &str, half: Appearance) -> Option<&rune::Image> {
        match self.drawn.iter().find(|d| d.id == id && d.half == half) {
            Some(drawn) => drawn.image.as_ref(),
            None => self.image(id),
        }
    }

    /// The drawing [`Self::image_in`] is made from; none for an image a person added.
    pub fn drawing_in(&self, id: &str, half: Appearance) -> Option<&dyn kit::Drawing> {
        let square = match self.drawn.iter().find(|d| d.id == id && d.half == half) {
            Some(drawn) => drawn.square.as_ref(),
            None => self.squares.iter().find(|(i, _)| *i == id).map(|(_, square)| square),
        };
        square.map(|square| square as &dyn kit::Drawing)
    }

    /// Every image drawn from settings, shown or being rendered: for a headless run to wait for.
    pub fn drawn_images(&self) -> impl Iterator<Item = &rune::Image> {
        self.drawn.iter().flat_map(|d| d.image.iter().chain(&d.rendering))
    }

    /// Reads the image files kept: what [`Self::poll`] then takes as they're read. One that can't
    /// be read is no tile, and its half follows the style.
    pub fn load(&mut self) {
        for id in self.loading.clone() {
            self.loader.request(id);
        }
    }

    /// Reads the image files on threads of their own from now on, `wake` telling the window one
    /// is ready: the window opens at once, whatever their size.
    pub fn load_in_background(&mut self, wake: rune::Waker) {
        self.loader = Loader::background(wake);
    }

    /// Holds the reading of the image files until the loader is released: for a test of what shows
    /// meanwhile.
    #[cfg(test)]
    pub fn hold_loads(&mut self) {
        self.loader = Loader::held();
    }

    #[cfg(test)]
    pub fn release_loads(&mut self) {
        self.loader.release();
    }

    /// Takes what's been read, as each image is: an icon the Dock and the app icon show from now
    /// on, a tile and an image to draw; what can't be one is refused if it was just added, else
    /// it's gone from the tiles and its half follows the style.
    pub fn poll(&mut self) -> Vec<Arrival> {
        let mut arrived = Vec::new();
        while let Some((id, read)) = self.loader.next() {
            let adding = self.adding.contains(&id);
            let wanted = adding || self.loading.contains(&id);
            self.adding.retain(|a| *a != id);
            self.loading.retain(|l| *l != id);
            // An image removed while it was read, or read twice, is no one's any more.
            if !wanted {
                continue;
            }
            match read {
                Ok(icon) => {
                    self.gone.retain(|g| *g != id);
                    if let Some(manifest) = &mut self.manifest {
                        manifest.add_file(icon.clone());
                    }
                    if let Some(cache) = &self.cache
                        && !self.images.iter().any(|(i, _)| *i == id)
                    {
                        self.images.push((id.clone(), shown(cache, &icon.bytes)));
                    }
                    #[cfg(any(target_os = "macos", test))]
                    (self.show)(IconChange::Loaded(&icon));
                    if !adding {
                        arrived.push(Arrival::Loaded);
                    }
                    if adding {
                        if !self.added.contains(&id) {
                            self.added.push(id);
                            (self.show)(IconChange::Added(&self.added));
                        }
                        arrived.push(Arrival::Added);
                    }
                }
                Err(why) if adding => arrived.push(Arrival::Refused(why)),
                Err(_) => {
                    arrived.push(Arrival::Gone);
                    self.gone.push(id.clone());
                    self.added.retain(|a| *a != id);
                    self.choice = choice_of(halves(self.choice.as_ref()).map(|half| half.filter(|h| *h != id)));
                }
            }
        }
        arrived
    }

    /// The icon the App icon sheet opened on, as it is now: without the kept images that couldn't
    /// be read since, whose halves follow the style without the user having changed anything.
    pub(super) fn opened_now(&self, opened: Option<Icons>) -> Option<Icons> {
        choice_of(halves(opened.as_ref()).map(|half| half.filter(|h| !self.gone.contains(h))))
    }

    /// The image `id` is no tile any more: a read of it still on its way applies nothing.
    fn forget(&mut self, id: &str) {
        self.added.retain(|added| added != id);
        self.loading.retain(|loading| loading != id);
    }

    /// The image file `id` names is asked for: read and checked off the main thread, then a tile
    /// ([`Self::poll`]).
    fn add(&mut self, id: String) {
        if self.manifest.as_ref().is_some_and(|m| m.icon(&id).is_some()) {
            // Read already (its tile removed since).
            if !self.added.contains(&id) {
                self.added.push(id);
                (self.show)(IconChange::Added(&self.added));
            }
            return;
        }
        if !self.adding.contains(&id) {
            self.adding.push(id.clone());
            self.loader.request(id);
        }
    }

    /// Follows the style's icon `style` from now on; shown at once when it's another.
    pub fn follow(&mut self, style: Icons) {
        if style != self.style {
            self.style = style;
            #[cfg(any(target_os = "macos", test))]
            (self.show)(IconChange::Style(&self.style));
        }
    }

    /// Decodes each icon to draw, off the main thread: the picker shows them as they come. The
    /// cache stays, for the images a well takes later.
    pub fn load_images(&mut self, cache: Rc<rune::ImageCache>) {
        if let Some(manifest) = &self.manifest {
            self.images = manifest.everyone().map(|icon| (icon.id.clone(), shown(&cache, &icon.bytes))).collect();
        }
        self.squares = DRAWINGS.map(|(id, svg)| (id, Square::new(svg, &cache))).into();
        self.cache = Some(cache);
        self.start_renders();
    }

    /// What an icon is called: its name, or an image file's before it's read, its file's.
    pub fn name(&self, id: &str) -> String {
        match self.manifest.as_ref().and_then(|m| m.icon(id)) {
            Some(icon) => icon.name.clone(),
            None if id.starts_with(FILE) => crate::platform::app_icon::image_name(id),
            None => id.to_owned(),
        }
    }

    pub fn image(&self, id: &str) -> Option<&rune::Image> {
        self.images.iter().find(|(i, _)| i == id).map(|(_, image)| image)
    }

    /// The id of the icon Follow style shows in the Appearance `dark` says: the style's, else the
    /// default's.
    pub fn style_icon(&self, dark: bool) -> Option<String> {
        let manifest = self.manifest.as_ref()?;
        Some(crate::platform::app_icon::resolve(None, manifest, &self.style, dark).id.clone())
    }

    /// The icon each Appearance shows now: `[dark, light]`.
    pub fn sides(&self) -> Option<[String; 2]> {
        let manifest = self.manifest.as_ref()?;
        Some([true, false].map(|dark| crate::platform::app_icon::resolve(self.choice.as_ref(), manifest, &self.style, dark).id.clone()))
    }

    /// What the Dock shows in each half, Light then Dark, as a picture of its own (Linux's dock,
    /// [`crate::platform::dock_icon`]; macOS's drawings, `appkit::drawn`): an icon drawn from the
    /// tints kept (not a sheet's picks until Done), an icon's own image, or the shipped picture of
    /// the default one. `None` while an image the choice names is still being read: until then
    /// its half shows the style's icon, which isn't worth writing.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    pub fn shown(&self) -> Option<[crate::platform::dock_icon::Shown<'_>; 2]> {
        use crate::platform::dock_icon::Shown;
        let manifest = self.manifest.as_ref()?;
        if halves(self.choice.as_ref()).iter().flatten().any(|id| self.loading.contains(id)) {
            return None;
        }
        Some([false, true].map(|dark| {
            let icon = crate::platform::app_icon::resolve(self.choice.as_ref(), manifest, &self.style, dark);
            let half = Appearance::of(dark);
            match self.drawn_kept.iter().find(|(id, h, _)| *id == icon.id && *h == half) {
                Some((_, _, svg)) => Shown::Drawn(svg),
                None if manifest.is_default(icon) => Shown::Shipped,
                None => Shown::Image(icon),
            }
        }))
    }
}

impl Default for AppIcon {
    /// Nothing to pick from, as without the icons, following a fresh install's look.
    fn default() -> Self {
        Self::new(None, None, crate::style::theme::Looks::default().app_icons(), |_| {})
    }
}

/// Shows and keeps `choice`; `None` follows the style. Another than chosen is a change to undo.
pub fn choose_icon(s: &mut SettingsWindow, choice: Option<Icons>) {
    follow_focus(s);
    if choice != s.app_icon.choice {
        let words = icon_change_words(&s.app_icon, s.app_icon.choice.as_ref(), choice.as_ref());
        let was = crate::changes::Was::Icon(s.app_icon.choice.clone(), words);
        app_changed(s, was);
    }
    show_icon(s, choice);
}

/// What Edit ▸ Undo calls a change of the App icon from `old` to `new`: "App icon: Dark Hour →
/// Memento Mori".
fn icon_change_words(icon: &AppIcon, old: Option<&Icons>, new: Option<&Icons>) -> String {
    display::settings::app_icon_change(&icon_full_name(icon, old), &icon_full_name(icon, new))
}

/// Shows and keeps `choice`, as an undo does.
pub(super) fn show_icon(s: &mut SettingsWindow, choice: Option<Icons>) {
    (s.app_icon.show)(IconChange::Chose(choice.as_ref()));
    s.app_icon.choice = choice;
}

/// How many characters of an icon's name [`icon_name`] shows when it names two.
const NAME_CHARS: usize = 24;

/// What the App icon `choice` is called: a designed pair's name; an icon's, when both halves show
/// it; else both, "Light · Dark" (the Light's first), each shortened in the middle when long.
/// "Follow theme" is a name like any other.
pub fn icon_name(icon: &AppIcon, choice: Option<&Icons>) -> String {
    named(icon, choice, NAME_CHARS)
}

/// [`icon_name`] with nothing shortened: what the row's caption says on hover.
pub fn icon_full_name(icon: &AppIcon, choice: Option<&Icons>) -> String {
    named(icon, choice, usize::MAX)
}

fn named(icon: &AppIcon, choice: Option<&Icons>, chars: usize) -> String {
    let manifest = icon.manifest.as_ref();
    let name = |id: &str| match id {
        FOLLOW => display::settings::follow_theme().to_owned(),
        id => icon.name(id),
    };
    match choice {
        None => display::settings::follow_theme().into(),
        Some(icons) if let Some(pair) = manifest.and_then(|m| m.pairs().iter().find(|p| p.icons() == *icons)) => pair.name.clone(),
        Some(Icons::One { icon }) => name(icon),
        Some(Icons::Pair { dark, light }) if dark == light => name(light),
        Some(Icons::Pair { dark, light }) => {
            let short = |id: &str| crate::ui::shorten_middle(&name(id), |t| t.chars().count() <= chars);
            display::settings::icon_pair(&short(light), &short(dark))
        }
    }
}

/// Takes the App icons that have been drawn, once per frame ([`AppIcon::poll_drawn`]). Whether an image shown changed.
pub fn poll_drawn_icons(s: &mut SettingsWindow) -> bool {
    s.app_icon.dragging = editor::dragging(s) || customize::dragging(s);
    s.app_icon.poll_drawn()
}

/// The App icon's Choose…: its sheet over Settings, unless it's open already.
pub fn choose_icons(s: &mut SettingsWindow) {
    follow_focus(s);
    if s.sheet.as_ref().is_some_and(|sheet| sheet.icons().is_none()) {
        open_over(s, |s| Over::Icons(IconSheet { opened: s.app_icon.choice.clone() }));
    }
}

/// Done in the App icon's sheet, Escape or ⌘W: it closes, keeping its picks as one step. At once,
/// and nothing later ([`crate::changes::session`]).
pub fn close_icons(s: &mut SettingsWindow) {
    let Some(sheet) = &mut s.sheet else { return };
    sheet.refused.retain(|r| r.row != Row::Image);
    let Some(Over::Icons(IconSheet { opened })) = sheet.take_over(|over| matches!(over, Over::Icons(_))) else { return };
    // What the visit changed is one step of Undo, as the editor's Done is, said at once: what the
    // sheet showed as it ended, so a ⌘Z that hasn't taken its step by now takes none
    // ([`crate::changes::session`]). The icon the sheet opened on is what it is now
    // ([`poll_icons`] takes an image that's gone out of it).
    let opened = s.app_icon.opened_now(opened);
    let into = (s.app_icon.choice != opened).then(|| {
        let words = icon_change_words(&s.app_icon, opened.as_ref(), s.app_icon.choice.as_ref());
        crate::changes::Was::Icon(opened, words)
    });
    sheet_closed(s, into);
}

/// Each half of the App icon `choice`, `[dark, light]`: an icon's id, or `None` following the
/// style.
pub fn halves(choice: Option<&Icons>) -> [Option<String>; 2] {
    let id = |id: &String| (id != FOLLOW).then(|| id.clone());
    match choice {
        None => [None, None],
        Some(Icons::One { icon }) => [id(icon), id(icon)],
        Some(Icons::Pair { dark, light }) => [id(dark), id(light)],
    }
}

/// The App icon choice with these halves, `[dark, light]`: both following the style is no
/// choice, the same in both one icon.
fn choice_of(halves: [Option<String>; 2]) -> Option<Icons> {
    let id = |half: Option<String>| half.unwrap_or_else(|| FOLLOW.to_owned());
    match halves {
        [None, None] => None,
        [dark, light] if dark == light => Some(Icons::One { icon: id(dark) }),
        [dark, light] => Some(Icons::Pair { dark: id(dark), light: id(light) }),
    }
}

/// The App icon sheet's tiles by their keys, in the order they're laid out: the Pairs, then the
/// Icons (Follow theme's, each icon's, each added image's, "Add image…").
pub fn icon_tiles(icon: &AppIcon) -> [Vec<String>; 2] {
    let pairs = icon.manifest.as_ref().map_or(0, |m| m.pairs().len());
    let pairs = (0..pairs).map(|i| format!("icon-pair-{i}")).collect();
    let mut icons = vec!["icon-follow".to_owned()];
    icons.extend(icon.manifest.iter().flat_map(|m| m.icons()).map(|one| format!("icon-{}", one.id)));
    icons.extend((0..icon.added.len()).map(|i| format!("icon-image-{i}")));
    icons.push("icon-add".to_owned());
    [pairs, icons]
}

/// The tile an arrow takes the focus to from the tile `from`, each section a grid of `columns`:
/// left and right along its line, up and down in its column, on into the next section, a shorter
/// line giving its last tile. `None` at an edge.
pub fn tile_beside(sections: &[Vec<String>; 2], columns: usize, from: &str, key: &Key) -> Option<String> {
    let columns = columns.max(1);
    let lines: Vec<&[String]> = sections.iter().flat_map(|s| s.chunks(columns)).collect();
    let (line, column) = lines.iter().enumerate().find_map(|(l, tiles)| Some((l, tiles.iter().position(|t| t == from)?)))?;
    let (line, column) = match key {
        Key::Left => (line, column.checked_sub(1)?),
        Key::Right => (line, column + 1),
        Key::Up => (line.checked_sub(1)?, column),
        Key::Down => (line + 1, column),
        _ => return None,
    };
    let tiles = lines.get(line)?;
    let column = if matches!(key, Key::Up | Key::Down) { column.min(tiles.len() - 1) } else { column };
    tiles.get(column).cloned()
}

/// The key of the tile of the icon in use: its pair's, else its row's, the first with a half of
/// it where the halves differ.
fn tile_in_use(icon: &AppIcon) -> String {
    let [pairs, icons] = icon_tiles(icon);
    if let Some(pair) = pairs.into_iter().enumerate().find_map(|(i, key)| pair_in_use(icon, i).then_some(key)) {
        return pair;
    }
    let ids = std::iter::once(None)
        .chain(icon.manifest.iter().flat_map(|m| m.icons()).map(|one| Some(one.id.as_str())))
        .chain(icon.added.iter().map(|id| Some(id.as_str())));
    let rows: Vec<_> = ids.zip(icons).collect();
    let halves = [Some(Appearance::Light), Some(Appearance::Dark)];
    let row = rows.iter().find(|(id, _)| chip_in_use(icon, *id, None));
    let row = row.or_else(|| rows.iter().find(|(id, _)| halves.iter().any(|h| chip_in_use(icon, *id, *h))));
    row.map_or_else(|| "icon-follow".to_owned(), |(_, key)| key.clone())
}

/// Gives the focus to the App icon sheet's tile of the icon in use, scrolled into view.
pub fn focus_icon_in_use(s: &mut SettingsWindow, tx: &mut Tx) {
    let tile = tile_in_use(&s.app_icon);
    tx.blur();
    tx.focus_when_shown(tile.clone(), true);
    tx.scroll_into_view(tile);
}

/// What a chip under an icon's tile (`id`; `None`, Follow style's) chooses: ◐ (`half` `None`) it in
/// both halves, ☀ in Light and ☾ in Dark, the other half as it is.
pub fn chip_choice(icon: &AppIcon, id: Option<&str>, half: Option<Appearance>) -> Option<Icons> {
    let mut halves = halves(icon.choice.as_ref());
    let id = id.map(str::to_owned);
    match half {
        None => halves = [id.clone(), id],
        Some(Appearance::Dark) => halves[0] = id,
        Some(Appearance::Light) => halves[1] = id,
    }
    choice_of(halves)
}

/// Whether a chip under an icon's tile (`id`; `None`, Follow style's) is in use: ◐ while both
/// halves are it, else ☀ while the Light half is and ☾ while the Dark half is.
pub fn chip_in_use(icon: &AppIcon, id: Option<&str>, half: Option<Appearance>) -> bool {
    let [dark, light] = halves(icon.choice.as_ref());
    let is = |h: &Option<String>| h.as_deref() == id;
    let both = is(&dark) && is(&light);
    match half {
        None => both,
        Some(Appearance::Light) => !both && is(&light),
        Some(Appearance::Dark) => !both && is(&dark),
    }
}

/// An icon's ◐, ☀ or ☾ chip (`id`; `None`, Follow style's): the App icon [`chip_choice`] gives, a
/// change ⌘Z takes back.
pub fn choose_chip(s: &mut SettingsWindow, id: Option<&str>, half: Option<Appearance>) {
    let choice = chip_choice(&s.app_icon, id, half);
    choose_icon(s, choice);
}

/// A designed pair's tile: both its icons, a change ⌘Z takes back.
pub fn choose_pair(s: &mut SettingsWindow, i: usize) {
    let Some(pair) = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(i)).cloned() else { return };
    choose_icon(s, Some(pair.icons()));
}

/// Whether the designed pair `i` is in use: both halves are its icons.
pub fn pair_in_use(icon: &AppIcon, i: usize) -> bool {
    let pair = icon.manifest.as_ref().and_then(|m| m.pairs().get(i));
    pair.is_some_and(|p| halves(icon.choice.as_ref()) == [Some(p.dark.clone()), Some(p.light.clone())])
}

/// "+ Add image…": a file dialog for an image, which becomes an icon of its own ([`add_image`]).
pub fn choose_image(s: &mut SettingsWindow, tx: &mut Tx) {
    follow_focus(s);
    let options = FileDialogOptions { title: display::settings::add_icon_image_title().into(), ..Default::default() }
        .filter("Images", &crate::ui::IMAGES);
    tx.open_file(options, move |s: &mut SettingsWindow, chosen, _| match chosen {
        Ok(Some(path)) => add_image(s, &path),
        Ok(None) => {}
        Err(e) => {
            if let Some(sheet) = &mut s.sheet {
                sheet.refuse(Row::Image, display::sentence(&display::settings::cant_ask_for_image(e)));
            }
        }
    });
}

/// The image file at `path` (chosen, or dropped on the sheet) becomes an icon of its own, a tile
/// after the others, kept; added already, nothing. One that can't be read: why, under the tiles.
pub fn add_image(s: &mut SettingsWindow, path: &Path) {
    follow_focus(s);
    let id = format!("{}{}", crate::platform::app_icon::FILE, path.display());
    if let Some(sheet) = &mut s.sheet {
        sheet.refused.retain(|r| r.row != Row::Image);
    }
    s.app_icon.add(id);
    poll_icons(s);
}

/// What the loader has read of the image files, taken: a tile for each image just added, a line
/// under the tiles for each that can't be one; whether there was any.
pub fn poll_icons(s: &mut SettingsWindow) -> bool {
    let arrived = s.app_icon.poll();
    let any = !arrived.is_empty();
    for arrival in arrived {
        if let (Arrival::Refused(why), Some(sheet)) = (arrival, &mut s.sheet) {
            sheet.refuse(Row::Image, display::sentence(&why));
        }
    }
    any
}

/// An added image's ×: its tile goes. A half showing it follows the style from then, never the
/// other half's icon: a change ⌘Z takes back (the tile stays gone).
pub fn remove_image(s: &mut SettingsWindow, id: &str) {
    follow_focus(s);
    s.app_icon.forget(id);
    let icon = &mut s.app_icon;
    (icon.show)(IconChange::Added(&icon.added));
    let choice = choice_of(halves(s.app_icon.choice.as_ref()).map(|half| half.filter(|h| h != id)));
    if choice != s.app_icon.choice {
        choose_icon(s, choice);
    }
}

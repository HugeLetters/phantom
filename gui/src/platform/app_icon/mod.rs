//! The App icon: which icon the user chose, which icon that means right now, and whether the
//! bundle's own icon needs changing. Everything here is pure; [`appkit`] shows the result in the
//! Dock and on the bundle (Finder, Spotlight, Launchpad, launchers), and on Linux `platform::dock_icon`
//! in the icon files the menu entry names (the dock and the app grid).
//!
//! The icons and their manifest come from `design/icons/app/` (see its README, "App icons"), which
//! `scripts/install-mac.sh` copies into the bundle's Resources, and Linux's scripts into `icons/`
//! beside the executables ([`manifest_dir_of`]). The manifest's `default` (Phantom)
//! is also the bundle's compiled icon, so choosing it touches nothing.
//!
//! The choice is stored in the GUI's `gui.json` in the data dir under `app_icon`, as
//! `{"icon": id}` or `{"dark": id, "light": id}` (a designed pair is stored just like a custom
//! one); without it the icon follows the theme: the App icon of the look each Appearance shows
//! (`crate::theme::preset::Looks::app_icons`). A half may follow it alone ([`FOLLOW`]). Anything
//! unreadable means Follow theme; a half naming an unknown icon follows it. An id starting `file:` is an image file a person added as an icon (#87),
//! `file:/Users/me/Pictures/moon.png`: read where it is, it shows while it can be read; those added
//! are kept in order under `app_icon_images`.
//! The manifest's `themes` table is the design's record of which icon suits which
//! theme; the app reads each theme's own from the theme.

#[cfg(target_os = "macos")]
pub mod appkit;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Shows what changed about the App icon where the system does: the Dock and the bundle on macOS
/// (the tints kept reach the Dock as the icon they draw, `dock_icon::follow`; the bundle shows the
/// icon's own picture). Nothing shows the App icon elsewhere yet: it's only kept.
#[cfg(target_os = "macos")]
pub fn show(change: crate::model::settings::IconChange<'_>) {
    use crate::model::settings::IconChange;
    match change {
        IconChange::Chose(choice) => appkit::choose(choice),
        IconChange::Theme(theme) => appkit::follow(theme),
        IconChange::Loaded(icon) => appkit::loaded(icon),
        IconChange::Added(_) | IconChange::Tints(_) => {}
    }
}

/// Nothing shows the App icon elsewhere yet: it's only kept.
#[cfg(not(target_os = "macos"))]
pub fn show(_: crate::model::settings::IconChange<'_>) {}

/// The key of the choice in `gui.json`.
pub const SETTING: &str = "app_icon";

pub mod loader;
pub mod wide;

/// The image file `id` names ([`FILE`]), read, and checked to decode as an image (a file's
/// extension says nothing); its name is the file's, without the extension. Any size: it reads the
/// whole file, so it's for a thread of its own ([`loader`]). One that can't be read: why.
pub fn read_image(id: &str) -> Result<Icon, String> {
    let path = id.strip_prefix(FILE).ok_or_else(|| format!("{id} isn't an image file"))?;
    let file = Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned());
    let bytes = std::fs::read(path).map_err(|e| format!("can't read {file}: {e}"))?;
    let bytes = scaled(bytes).ok_or_else(|| format!("{file} isn't an image"))?;
    Ok(Icon { id: id.to_owned(), name: image_name(id), bytes })
}

/// The longest side of an added image as it's kept, in pixels: enough for the Dock, the bundle's
/// icon and the tiles, so a photo's full size is never kept, nor decoded again.
#[cfg(target_os = "macos")]
pub const ICON_SIZE: u32 = 1024;

/// `bytes` decoded once and scaled to [`ICON_SIZE`] (a PNG); `None` if they aren't an image.
fn scaled(bytes: Vec<u8>) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    return appkit::scaled_png(&bytes, ICON_SIZE);
    #[cfg(not(target_os = "macos"))]
    return (!bytes.is_empty()).then_some(bytes);
}

/// What an added image is called before it's read, and after: its file's name without the
/// extension.
pub fn image_name(id: &str) -> String {
    let path = id.strip_prefix(FILE).unwrap_or(id);
    Path::new(path).file_stem().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// What the id of an image file added as an icon starts with, its path after it.
pub const FILE: &str = "file:";

/// What a half of the choice holds to follow the theme while the other half doesn't (#87):
/// `{"dark": "theme", "light": "full-moon"}`. Both halves following is no choice (`None`).
pub const FOLLOW: &str = "theme";

/// The key in `gui.json` of the images added as icons, by id, in the order they were added.
pub const ADDED: &str = "app_icon_images";

/// One icon, or a dark and a light one swapped with the Appearance: what the user chose (the
/// choice is `Option<Icons>`, `None` following the theme) and what following the theme shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Icons {
    One { icon: String },
    Pair { dark: String, light: String },
}

impl Icons {
    fn side(&self, dark: bool) -> &str {
        match self {
            Icons::One { icon } => icon,
            Icons::Pair { dark: d, light: l } => {
                if dark {
                    d
                } else {
                    l
                }
            }
        }
    }

    /// Whether the manifest has every icon this names, so a pair never shows half.
    fn known(&self, manifest: &Manifest) -> bool {
        [true, false].into_iter().all(|dark| manifest.icon(self.side(dark)).is_some())
    }
}

/// An icon that ships, with its `.icns` already read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub id: String,
    /// What the picker calls it: "Dark Hour".
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A designed pair, a dark icon and a light one made to go together, as the picker offers it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Pair {
    /// A short name of its own: "Memento Mori". Its icons' names are in its hover.
    pub name: String,
    pub dark: String,
    pub light: String,
}

impl Pair {
    pub fn icons(&self) -> Icons {
        Icons::Pair { dark: self.dark.clone(), light: self.light.clone() }
    }
}

/// `app-icons.json` with every icon's file read: the icons that can be shown. Its `pairs` are
/// for the picker.
#[derive(Debug)]
pub struct Manifest {
    icons: Vec<Icon>,
    /// The image files added as icons, read: their tiles are the sheet's own, after these.
    files: Vec<Icon>,
    /// Index into `icons` of the bundle's compiled icon.
    default: usize,
    /// The designed pairs whose icons can all be shown, in the picker's order.
    pairs: Vec<Pair>,
}

/// The file as written; [`Manifest::load`] turns it into a [`Manifest`].
#[derive(Deserialize)]
struct File {
    default: String,
    icons: Vec<FileIcon>,
    #[serde(default)]
    pairs: Vec<Pair>,
}

#[derive(Deserialize)]
struct FileIcon {
    id: String,
    /// The id, without one.
    name: Option<String>,
    /// An `.icns`, relative to the manifest.
    file: PathBuf,
}

impl Manifest {
    /// The manifest in `dir` and the icons it lists. An icon whose file can't be read isn't
    /// offered (logged), nor a pair with it; `None` when the manifest itself or the default
    /// icon can't be read.
    pub fn load(dir: &Path) -> Option<Manifest> {
        let json = std::fs::read_to_string(dir.join("app-icons.json"))
            .map_err(|e| eprintln!("phantom: can't read the app icons' manifest: {e}"))
            .ok()?;
        Manifest::parse(&json, |file| std::fs::read(dir.join(file)))
    }

    /// [`load`](Self::load), reading each icon's file with `read`.
    pub fn parse(json: &str, read: impl Fn(&Path) -> std::io::Result<Vec<u8>>) -> Option<Manifest> {
        let file: File = serde_json::from_str(json).map_err(|e| eprintln!("phantom: app-icons.json: {e}")).ok()?;
        let icons: Vec<Icon> = file
            .icons
            .into_iter()
            .filter_map(|icon| match read(&icon.file) {
                Ok(bytes) => Some(Icon { name: icon.name.unwrap_or_else(|| icon.id.clone()), id: icon.id, bytes }),
                Err(e) => {
                    eprintln!("phantom: app icon {} isn't offered: {}: {e}", icon.id, icon.file.display());
                    None
                }
            })
            .collect();
        let default = icons.iter().position(|icon| icon.id == file.default)?;
        let mut manifest = Manifest { icons, files: Vec::new(), default, pairs: Vec::new() };
        manifest.pairs = file.pairs.into_iter().filter(|pair| pair.icons().known(&manifest)).collect();
        Some(manifest)
    }

    /// Every icon that can be shown, in the picker's order.
    pub fn icons(&self) -> &[Icon] {
        &self.icons
    }

    pub fn pairs(&self) -> &[Pair] {
        &self.pairs
    }

    pub fn icon(&self, id: &str) -> Option<&Icon> {
        self.everyone().find(|icon| icon.id == id)
    }

    /// Every icon it can show: those it offers, then the image files a well took.
    pub fn everyone(&self) -> impl Iterator<Item = &Icon> {
        self.icons.iter().chain(&self.files)
    }

    /// An image file read ([`read_image`]), an icon of its own from now on; one with its id
    /// already is left as it is.
    pub fn add_file(&mut self, icon: Icon) {
        if self.icon(&icon.id).is_none() {
            self.files.push(icon);
        }
    }

    /// The bundle's compiled icon, which Phantom shows by touching nothing.
    pub fn default(&self) -> &Icon {
        &self.icons[self.default]
    }

    #[cfg(any(target_os = "macos", target_os = "linux", test))]
    pub fn is_default(&self, icon: &Icon) -> bool {
        std::ptr::eq(icon, self.default())
    }
}

/// The icon to show now, for the half `dark` says (the effective Appearance): the choice's for
/// it if the manifest has it, else `theme`'s (what each Appearance's look gives) if it has that,
/// else the default. A half that follows the theme ([`FOLLOW`]) or names an icon there isn't (an
/// image moved or removed) shows the theme's, never the other half's; the theme's own pair shows
/// whole or not at all.
pub fn resolve<'m>(choice: Option<&Icons>, manifest: &'m Manifest, theme: &Icons, dark: bool) -> &'m Icon {
    let side = |icons: &Icons| manifest.icon(icons.side(dark));
    let theme = Some(theme).filter(|theme| theme.known(manifest)).and_then(side);
    choice.and_then(side).or(theme).unwrap_or(manifest.default())
}

/// The bundle icon Phantom last wrote, kept in `gui.json` so a reset removes only Phantom's own:
/// a user's Finder icon has a different fingerprint and stays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub id: String,
    /// [`fingerprint`] of the custom icon's data as written.
    pub fingerprint: u64,
}

/// The key of [`Written`] in `gui.json`.
#[cfg(any(target_os = "macos", test))]
pub const WRITTEN: &str = "app_icon_written";

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq, Eq)]
pub enum BundleStep<'m> {
    /// Write the icon with this id: an [`Icon`]'s, or a drawing's ([`drawn_bundle_id`]).
    Set(&'m str),
    /// Remove the custom icon: Phantom wrote it and the choice is now the default.
    Reset,
    Leave,
}

/// What to do to the bundle's custom icon: `target` is the id of the icon to show, `None` for the
/// bundle's own. `current` is the [`fingerprint`] of the custom icon it has, `written` the last one
/// Phantom wrote. An icon still in place isn't written again.
#[cfg(any(target_os = "macos", test))]
pub fn bundle_step<'m>(target: Option<&'m str>, current: Option<u64>, written: Option<&Written>) -> BundleStep<'m> {
    let ours = current.is_some() && current == written.map(|w| w.fingerprint);
    match target {
        Some(id) if ours && written.is_some_and(|w| w.id == id) => BundleStep::Leave,
        Some(id) => BundleStep::Set(id),
        None if ours => BundleStep::Reset,
        None => BundleStep::Leave,
    }
}

/// The id [`Written`] keeps for the drawing `svg` (Customize…'s, [`appkit::drawn`]): a hash of the
/// drawing, so a changed color writes the bundle again and an unchanged one doesn't. No icon's id
/// starts so.
#[cfg(any(target_os = "macos", test))]
pub fn drawn_bundle_id(svg: &str) -> String {
    format!("drawn:{:016x}", fingerprint(svg.as_bytes()))
}

/// The pictures a bundle icon holds, as (points, pixels) of each: 16 to 512 pt at 1x and 2x.
/// One image of each is given, because a P3 image given as one size is stored as sRGB below
/// 1024 px, while one per size stays P3 (all but the 16 and 32 px non-Retina ones).
#[cfg(any(target_os = "macos", test))]
pub const BUNDLE_PICTURES: [(u32, u32); 10] =
    [(16, 16), (16, 32), (32, 32), (32, 64), (128, 128), (128, 256), (256, 256), (256, 512), (512, 512), (512, 1024)];

/// FNV-1a: stable across builds, which `std`'s hasher isn't promised to be.
#[cfg(any(target_os = "macos", test))]
pub fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Where the icons and their manifest are, for the running executable ([`manifest_dir_of`]).
pub fn manifest_dir() -> PathBuf {
    manifest_dir_of(std::env::current_exe().ok().as_deref())
}

/// Where the icons and their manifest are for the executable at `exe`: the bundle's Resources;
/// else `icons/` beside it when that has the manifest, as on Linux (the tarball,
/// `scripts/install-linux.sh`); else, run from the source tree, `design/icons/app`.
pub fn manifest_dir_of(exe: Option<&Path>) -> PathBuf {
    if let Some(bundle) = exe.and_then(bundle_of) {
        return bundle.join("Contents/Resources");
    }
    let beside = exe.and_then(Path::parent).map(|dir| dir.join(ICONS_BESIDE));
    beside
        .filter(|dir| dir.join("app-icons.json").is_file())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/icons/app"))
}

/// The folder beside a bare executable that holds `design/icons/app`'s files.
pub const ICONS_BESIDE: &str = "icons";

/// The `.app` an executable at `Contents/MacOS/<name>` is in.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent().filter(|d| d.ends_with("MacOS"))?.parent().filter(|d| d.ends_with("Contents"))?;
    contents.parent().filter(|app| app.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// Where a bundle's custom icon lives: the resource fork of the hidden `Icon\r` in its root.
#[cfg(target_os = "macos")]
pub fn custom_icon_data(bundle: &Path) -> PathBuf {
    bundle.join("Icon\r/..namedfork/rsrc")
}

#[cfg(test)]
mod tests;

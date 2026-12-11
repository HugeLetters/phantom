//! Linux: shows the App icon (`app_icon`) in the dock and the app grid through the icon files the
//! menu entry names (`desktop_entry`). An icon other than the shipped picture (another one
//! chosen, an added image, or the default one customized) is drawn into PNGs at [`PNG_SIZES`]
//! under `hicolor/<n>x<n>/apps/`; the shipped picture is the default SVG. Each picture's files
//! have a name of their own ([`desktop_entry::icon_name`]), which the entry's `Icon=` is set to:
//! GNOME Shell takes the entry's new icon a few seconds after it changes, where files changed
//! under the same name kept their old picture, or a cog, until the next login. The files of the
//! pictures before stay until no picture has been asked for in [`SETTLE`] ([`clean`]): the shell
//! shows the old name until it reads the entry again, and a cog if its files are gone by then.
//! A pair is drawn in the half the Appearance shows, again when it flips.
//!
//! The Settings window tells what each half shows ([`offer`]), the windows' views the Appearance
//! ([`appearance`]); a thread of its own draws and writes, leaving alone the files that already
//! hold what it would write, so a launch that finds them as they should be touches nothing.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use super::app_icon::Icon;
use crate::platform::desktop_entry::{self, PNG_SIZES, Wrote};

/// What the dock is to show, as the writer takes it.
#[derive(Clone, Debug)]
pub enum Picture {
    /// The shipped picture of the default icon, the menu entry's own SVG.
    Shipped,
    /// An icon's own image (an `.icns`, or an added image in any format Rune reads), by its id.
    Image { id: String, bytes: Arc<[u8]> },
    /// An icon drawn from its settings, the SVG.
    Drawn(String),
}

/// What a half shows, as the App icon has it ([`crate::model::settings::AppIcon::shown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown<'a> {
    Shipped,
    Image(&'a Icon),
    Drawn(&'a str),
}

impl Picture {
    /// Whether it's `shown`: an image by its id (an icon's image never changes once read).
    fn is(&self, shown: Shown<'_>) -> bool {
        match (self, shown) {
            (Picture::Shipped, Shown::Shipped) => true,
            (Picture::Image { id, .. }, Shown::Image(icon)) => *id == icon.id,
            (Picture::Drawn(svg), Shown::Drawn(other)) => svg == other,
            _ => false,
        }
    }

    fn of(shown: Shown<'_>) -> Picture {
        match shown {
            Shown::Shipped => Picture::Shipped,
            Shown::Image(icon) => Picture::Image { id: icon.id.clone(), bytes: icon.bytes.as_slice().into() },
            Shown::Drawn(svg) => Picture::Drawn(svg.to_owned()),
        }
    }
}

/// An image by its id, as [`Picture::is`].
impl PartialEq for Picture {
    fn eq(&self, other: &Picture) -> bool {
        match other {
            Picture::Shipped => self.is(Shown::Shipped),
            Picture::Image { id, .. } => matches!(self, Picture::Image { id: mine, .. } if mine == id),
            Picture::Drawn(svg) => self.is(Shown::Drawn(svg)),
        }
    }
}

/// Writes the icon files under `data_home` for `picture`, drawing it with `cache`, each only if
/// it doesn't hold what it would be written with already; has the desktop read the icons again
/// ([`refresh`]); then names them in the menu entry. Returns the picture's name, for [`clean`].
pub fn write(data_home: &Path, picture: &Picture, cache: &rune::ImageCache) -> io::Result<(String, Wrote)> {
    let (name, wrote) = match picture {
        Picture::Shipped => {
            let name = desktop_entry::default_icon();
            let wrote = desktop_entry::write_file(&desktop_entry::svg_file(data_home, &name), desktop_entry::ICON)?;
            (name, wrote)
        }
        Picture::Image { .. } | Picture::Drawn(_) => {
            let drawn = PNG_SIZES.map(|size| draw(picture, size, cache));
            let drawn = drawn.into_iter().collect::<Result<Vec<_>, _>>().map_err(io::Error::other)?;
            let name = desktop_entry::icon_name(&drawn.iter().map(Vec::as_slice).collect::<Vec<_>>());
            let mut wrote = Wrote::Nothing;
            for (size, rgba) in PNG_SIZES.into_iter().zip(&drawn) {
                wrote = wrote.and(write_png(&desktop_entry::png_file(data_home, size, &name), size, rgba)?);
            }
            (name, wrote)
        }
    };
    // The theme knows the new files before the entry names them.
    if wrote == Wrote::Written {
        refresh(data_home);
    }
    let wrote = wrote.and(desktop_entry::set_icon(data_home, &name)?);
    Ok((name, wrote))
}

/// Removes the icon files under `data_home` other than `name`'s, the one the entry names now.
pub fn clean(data_home: &Path, name: &str) -> io::Result<Wrote> {
    let wrote = desktop_entry::remove_icons_but(data_home, name)?;
    if wrote == Wrote::Written {
        refresh(data_home);
    }
    Ok(wrote)
}

/// How long the writer waits after a picture, with no newer one asked for, before it removes the
/// files of the ones before: GNOME Shell reads a changed menu entry up to about 5 s later (seen on
/// GNOME 50), and until then it shows the icon by its old name.
pub const SETTLE: Duration = Duration::from_secs(15);

/// The writer's loop: writes the newest picture `asked` for (`write` returns its name), and once
/// none is asked for in `settle`, cleans up for the last one written (`clean`). Ends when nothing
/// can ask any more, leaving a cleanup still waiting to the next launch's.
pub fn serve(asked: &Receiver<Picture>, settle: Duration, mut write: impl FnMut(&Picture) -> Option<String>, mut clean: impl FnMut(&str)) {
    let mut written: Option<String> = None;
    loop {
        let next = match &written {
            None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(_) => asked.recv_timeout(settle),
        };
        match next {
            Ok(mut picture) => {
                // Only the newest counts.
                while let Ok(newer) = asked.try_recv() {
                    picture = newer;
                }
                written = write(&picture).or(written);
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(name) = written.take() {
                    clean(&name);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// `picture` drawn `size` pixels square, RGBA: scaled to fit, centered, transparent around.
pub fn draw(picture: &Picture, size: u32, cache: &rune::ImageCache) -> Result<Vec<u8>, String> {
    let image = match picture {
        Picture::Shipped => cache.svg(desktop_entry::ICON, size as f32, 1.0),
        Picture::Image { bytes, .. } => cache.load_scaled(bytes.clone(), size as f32, 1.0),
        Picture::Drawn(svg) => cache.svg(svg.as_bytes().to_vec(), size as f32, 1.0),
    };
    image.wait().map_err(|e| e.0.clone())?;
    let (w, h, rgba) = image.to_rgba().ok_or("the icon can't be drawn")?;
    Ok(fit(w, h, &rgba, size))
}

/// Writes `rgba`, `size` pixels square, as a PNG at `path` (as Rune writes its stills) unless the
/// file there is that PNG already: beside it first, then renamed into place.
fn write_png(path: &Path, size: u32, rgba: &[u8]) -> io::Result<Wrote> {
    let staged = desktop_entry::staged(path)?;
    rune::render::write_png(&staged, size, size, rgba)?;
    if std::fs::read(path).is_ok_and(|now| std::fs::read(&staged).is_ok_and(|new| new == now)) {
        std::fs::remove_file(&staged)?;
        return Ok(Wrote::Nothing);
    }
    std::fs::rename(&staged, path)?;
    Ok(Wrote::Written)
}

/// `rgba`, `w` by `h`, scaled (bilinear) so its long side is `size` and centered on a transparent
/// square of `size`.
fn fit(w: u32, h: u32, rgba: &[u8], size: u32) -> Vec<u8> {
    if w == size && h == size {
        return rgba.to_vec();
    }
    let scale = size as f32 / w.max(h) as f32;
    let (sw, sh) = (((w as f32 * scale).round() as u32).clamp(1, size), ((h as f32 * scale).round() as u32).clamp(1, size));
    let (left, top) = ((size - sw) / 2, (size - sh) / 2);
    let mut out = vec![0u8; (size * size * 4) as usize];
    let at = |x: u32, y: u32| ((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize;
    for y in 0..sh {
        let fy = ((y as f32 + 0.5) / scale - 0.5).max(0.0);
        let (y0, ty) = (fy.floor() as u32, fy.fract());
        for x in 0..sw {
            let fx = ((x as f32 + 0.5) / scale - 0.5).max(0.0);
            let (x0, tx) = (fx.floor() as u32, fx.fract());
            let corners = [
                (at(x0, y0), (1.0 - tx) * (1.0 - ty)),
                (at(x0 + 1, y0), tx * (1.0 - ty)),
                (at(x0, y0 + 1), (1.0 - tx) * ty),
                (at(x0 + 1, y0 + 1), tx * ty),
            ];
            // Premultiplied, so a transparent neighbour's color doesn't bleed in.
            let alpha: f32 = corners.iter().map(|&(i, k)| rgba[i + 3] as f32 * k).sum();
            let o = (((top + y) * size + left + x) * 4) as usize;
            for c in 0..3 {
                let sum: f32 = corners.iter().map(|&(i, k)| rgba[i + c] as f32 * rgba[i + 3] as f32 * k).sum();
                out[o + c] = if alpha > 0.0 { (sum / alpha).round().clamp(0.0, 255.0) as u8 } else { 0 };
            }
            out[o + 3] = alpha.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Tells the desktop the icons under `data_home` changed: the hicolor folder's time is what GTK
/// checks to read its icons again (and to drop an `icon-theme.cache` older than it), and a cache
/// there is rebuilt by `gtk-update-icon-cache` where that's installed. Each step is best effort.
pub fn refresh(data_home: &Path) {
    let hicolor = data_home.join("icons/hicolor");
    if let Ok(dir) = std::fs::File::open(&hicolor) {
        let _ = dir.set_modified(std::time::SystemTime::now());
    }
    if hicolor.join("icon-theme.cache").exists() {
        let _ = std::process::Command::new("gtk-update-icon-cache")
            .args(["--quiet", "--force", "--ignore-theme-index"])
            .arg(&hicolor)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// What's shown and asked for, on the main thread.
pub struct Dock {
    /// What each half shows, Light then Dark; `None` until the Settings window says.
    halves: Option<[Picture; 2]>,
    /// The Appearance; `None` until a window draws.
    dark: Option<bool>,
    /// What was last handed to `write`.
    asked: Option<Picture>,
    write: Box<dyn FnMut(Picture)>,
}

impl Dock {
    /// `write` draws and writes a picture; the newest asked for is the one that counts.
    pub fn new(write: impl FnMut(Picture) + 'static) -> Dock {
        Dock { halves: None, dark: None, asked: None, write: Box::new(write) }
    }

    /// What each half shows now, Light then Dark.
    pub fn offer(&mut self, light: Shown<'_>, dark: Shown<'_>) {
        let same = self.halves.as_ref().is_some_and(|[l, d]| l.is(light) && d.is(dark));
        if !same {
            self.halves = Some([Picture::of(light), Picture::of(dark)]);
            self.ask();
        }
    }

    /// The Appearance a window draws in now.
    pub fn appearance(&mut self, dark: bool) {
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            self.ask();
        }
    }

    fn ask(&mut self) {
        let (Some(halves), Some(dark)) = (&self.halves, self.dark) else { return };
        let picture = &halves[usize::from(dark)];
        if self.asked.as_ref() == Some(picture) {
            return;
        }
        self.asked = Some(picture.clone());
        (self.write)(picture.clone());
    }
}

thread_local! {
    /// Main thread only; `None` where nothing is written ([`install`]).
    static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) };
}

/// From now on, what [`offer`] and [`appearance`] say is written under `data_home`, on a thread
/// of its own that writes the newest picture asked for ([`serve`]). Called once, on the main thread.
pub fn install(data_home: PathBuf) {
    let (to_writer, asked) = std::sync::mpsc::channel::<Picture>();
    let spawned = std::thread::Builder::new().name("phantom-dock-icon".into()).spawn(move || {
        let cache = rune::ImageCache::new(Arc::new(|| {}));
        let written = |picture: &Picture| match write(&data_home, picture, &cache) {
            Ok((name, _)) => Some(name),
            Err(e) => {
                eprintln!("phantom-gui: couldn't write the dock's icon: {e}");
                None
            }
        };
        let cleaned = |name: &str| {
            if let Err(e) = clean(&data_home, name) {
                eprintln!("phantom-gui: couldn't remove the dock's old icons: {e}");
            }
        };
        serve(&asked, SETTLE, written, cleaned);
    });
    if let Err(e) = spawned {
        return eprintln!("phantom-gui: couldn't start the dock icon's writer: {e}");
    }
    DOCK.set(Some(Dock::new(move |picture| {
        let _ = to_writer.send(picture);
    })));
}

/// What each half of the App icon shows now, Light then Dark: written if the Appearance's is new.
pub fn offer(light: Shown<'_>, dark: Shown<'_>) {
    DOCK.with_borrow_mut(|dock| dock.as_mut().map(|dock| dock.offer(light, dark)));
}

/// The Dock follows the App icon `icon` shows: on Linux through the icon files the menu entry
/// names ([`offer`]); on macOS the icon drawn from the tints kept, where it's drawn
/// (`appkit::drawn`), the rest of what it shows, the choice, being told as it changes.
pub fn follow(icon: &crate::model::settings::AppIcon) {
    #[cfg(target_os = "linux")]
    if let Some([light, dark]) = icon.shown() {
        offer(light, dark);
    }
    #[cfg(target_os = "macos")]
    if let Some(halves) = icon.shown() {
        let [light, dark] = halves.map(|half| if let Shown::Drawn(svg) = half { Some(svg) } else { None });
        super::app_icon::appkit::drawn(light, dark);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = icon;
}

/// The Appearance a window draws in: a pair's other half is written when it flips.
pub fn appearance(dark: bool) {
    DOCK.with_borrow_mut(|dock| dock.as_mut().map(|dock| dock.appearance(dark)));
}

#[cfg(test)]
mod tests;

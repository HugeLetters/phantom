//! A path shown as a value: [`Ui::path`], and the line that takes its place when it can't be reached.

use std::path::{Path, PathBuf};

use rune::{El, icon, row, text};

use super::{Icon, Tone, Ui};

/// How big the icon before a path is.
const ICON: f32 = 14.0;

impl Ui {
    /// `path`, the one way the app shows a path as a value: small, muted, regular weight, on one
    /// line, cut in the middle so the file's name and its folder stay ([`shorten_middle`](super::shorten_middle)),
    /// the whole path on hover. The text is keyed `key`, its line `{key}-line` (its width is `room`
    /// as laid out last, `None` before the first layout), the icon `{key}-icon`.
    ///
    /// The home folder is shown as `~`, by this block, where the platform has one. On Windows there's
    /// no `~`: the path is shown as it is.
    ///
    /// `changeable`: the path is a value a person can change (Settings' default folder), so a
    /// folder icon marks it; a path in a list or a notice has none.
    pub fn path(&self, key: &str, path: &Path, room: Option<f32>, changeable: bool) -> El {
        let whole = path.display().to_string();
        let mut shown = with_tilde(path, home().as_deref());
        if let Some(room) = room {
            let room = room - if changeable { ICON + self.spacing.s3 } else { 0.0 };
            shown = super::shorten_middle(&shown, |t| self.caption_fits(t, room));
        }
        let mark = changeable.then_some((Icon::Folder, self.k.c.text_muted));
        self.path_line(key, mark, self.caption(shown).key(key.to_owned()).help(whole))
    }

    /// The line of a path that can't be reached, in its place and as tall as it: the warning icon
    /// and `why`, the path on hover. A row with a path never grows when its folder goes.
    pub fn path_unreachable(&self, key: &str, why: String, path: &Path) -> El {
        let ink = self.tone_color(Tone::Warning);
        let why = text(why).font(self.k.ty.text_small).color(ink).key(key.to_owned()).help(path.display().to_string());
        self.path_line(key, Some((Icon::Warning, ink)), why)
    }

    /// The line of a path that isn't set, as tall as one that is: `what`, muted, no icon.
    pub fn path_none(&self, key: &str, what: &str) -> El {
        self.path_line(key, None, self.caption(what.to_owned()).key(key.to_owned()))
    }

    /// An icon (if any) and `words`, one line as tall as the others of its kind.
    fn path_line(&self, key: &str, mark: Option<(Icon, rune::Color)>, words: El) -> El {
        let height = rune::text::measure("Ag", &[], self.k.ty.text_small, None).1.max(ICON);
        let mut line = row().key(format!("{key}-line")).w_full().h(height).gap(self.spacing.s3).center_y();
        if let Some((glyph, color)) = mark {
            line = line.child(icon(self.icon(glyph), ICON).color(color).key(format!("{key}-icon")));
        }
        line.child(words.truncate().min_w(0.0).shrink())
    }
}

/// The user's home folder, where the platform has one to write as `~`: not Windows.
fn home() -> Option<PathBuf> {
    if cfg!(windows) { None } else { proto::platform::home() }
}

/// `path` with `home` as `~`: `~/Downloads` for `/Users/me/Downloads`; as it is when it's not under `home`.
pub(crate) fn with_tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::with_tilde;

    /// The home folder is `~`, only as a whole folder name, and only where there is one.
    #[test]
    fn the_home_folder_is_written_as_tilde() {
        let home = Some(Path::new("/Users/me"));
        assert_eq!(with_tilde(Path::new("/Users/me"), home), "~");
        assert_eq!(with_tilde(Path::new("/Users/me/Downloads/x"), home), "~/Downloads/x");
        assert_eq!(with_tilde(Path::new("/Users/mea/Downloads"), home), "/Users/mea/Downloads", "another folder that starts the same");
        assert_eq!(with_tilde(Path::new("/Volumes/Disk"), home), "/Volumes/Disk");
        assert_eq!(with_tilde(Path::new("/Users/me/Downloads"), None), "/Users/me/Downloads", "no home: as it is");
    }
}

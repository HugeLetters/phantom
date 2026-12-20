//! A path shown as a value: [`Ui::path`], and the line that takes its place when it can't be reached.

use std::path::{Component, Path, PathBuf};

use rune::{El, icon, row, text};

use super::{Icon, Tone, Ui};

/// How big the icon before a path is.
const ICON: f32 = 14.0;

impl Ui {
    /// `path`, the one way the app shows a path as a value: small, muted, regular weight, on one
    /// line, cut so the file's name and its folder stay ([`shorten_path`](super::shorten_path), as a dialog's values are),
    /// the whole path on hover. The text is keyed `key`, its line `{key}-line` (its width is `room`
    /// as laid out last, `None` before the first layout), the icon `{key}-icon`.
    ///
    /// The block writes where the path is, kept whole by the cut: the home folder as `~` (`~\\` on
    /// Windows), and a volume of the person's (`/Volumes/<Name>`, `/media/<me>/<Name>`,
    /// `/run/media/<me>/<Name>`) as its name after a drive glyph, keyed `{key}-drive`.
    ///
    /// `changeable`: the path is a value a person can change (Settings' default folder), so a
    /// folder icon marks it; a path in a list or a notice has none.
    ///
    /// [`path_of`](Self::path_of) shows one where its place sets the size, or shows less of it.
    pub fn path(&self, key: &str, path: &Path, room: Option<f32>, changeable: bool) -> El {
        let shown = self.path_of(key, path);
        let shown = if changeable { shown.changeable() } else { shown };
        match room {
            Some(room) => shown.room(room),
            None => shown,
        }
        .build()
    }

    /// [`Ui::path`] as a builder, for a path shown as its place shows text: in a table's cells, or
    /// below a folder the place already names.
    pub fn path_of<'a>(&'a self, key: &str, path: &'a Path) -> PathView<'a> {
        PathView { ui: self, key: key.to_owned(), path, whole: None, room: None, changeable: false, cell: false, note: None }
    }
    /// The line of a path that can't be reached, in its place and as tall as it: the warning icon
    /// and `why`, the path on hover. A row with a path never grows when its folder goes.
    pub fn path_unreachable(&self, key: &str, why: String, path: &Path) -> El {
        let ink = self.tone_color(Tone::Warning);
        let why = text(why).font(self.k.ty.text_small).color(ink).key(key.to_owned()).truncate().help(path.display().to_string());
        self.path_line(key, Some((Icon::Warning, ink)), why)
    }

    /// The line of a path that isn't set, as tall as one that is: `what`, muted, no icon.
    pub fn path_none(&self, key: &str, what: &str) -> El {
        self.path_line(key, None, self.caption(what.to_owned()).key(key.to_owned()).truncate())
    }

    /// An icon (if any) and `words`, one line as tall as the others of its kind.
    fn path_line(&self, key: &str, mark: Option<(Icon, rune::Color)>, words: El) -> El {
        self.path_line_in(key, self.k.ty.text_small, mark, words)
    }

    /// [`path_line`](Self::path_line) for words set in `font`.
    fn path_line_in(&self, key: &str, font: rune::TextStyle, mark: Option<(Icon, rune::Color)>, words: El) -> El {
        let height = rune::text::measure("Ag", &[], font, None).1.max(ICON);
        let mut line = row().key(format!("{key}-line")).w_full().h(height).gap(self.spacing.s3).center_y();
        if let Some((glyph, color)) = mark {
            line = line.child(icon(self.icon(glyph), ICON).color(color).key(format!("{key}-icon")));
        }
        line.child(words.min_w(0.0).shrink())
    }
}

/// How many characters a path in a sentence gets before its middle is cut.
pub const SENTENCE_PATH_CHARS: usize = 56;

/// A path as a sentence writes it (`client::display::Show`): as [`Ui::path`] writes one, `~` for home
/// and the middle cut keeping the file's name and its folder, in `chars` characters. A sentence is
/// worded where the app's state is, before any layout, so its room is a count of characters, not points.
pub fn in_sentence(path: &Path, home: Option<&Path>, chars: usize) -> String {
    let text = with_tilde(path, home);
    let place = usize::from(text.starts_with('~'));
    super::shorten_path_after(&text, place, |t| t.chars().count() <= chars)
}

/// [`in_sentence`] for this machine's home folder and [`SENTENCE_PATH_CHARS`]: what the app passes to
/// `client::display`'s sentences.
pub fn sentence_path(path: &Path) -> String {
    in_sentence(path, crate::platform::tilde_home().as_deref(), SENTENCE_PATH_CHARS)
}

/// A path to show, as [`Ui::path`] shows one: [`Ui::path_of`]'s builder.
pub struct PathView<'a> {
    ui: &'a Ui,
    key: String,
    path: &'a Path,
    whole: Option<PathBuf>,
    room: Option<f32>,
    changeable: bool,
    cell: bool,
    note: Option<String>,
}

impl PathView<'_> {
    /// Cut to fit `room` points, the icon's room too.
    pub fn room(mut self, room: f32) -> Self {
        self.room = Some(room);
        self
    }

    /// A value a person can change: a folder icon marks it.
    pub fn changeable(mut self) -> Self {
        self.changeable = true;
        self
    }

    /// The path shown is part of `whole`, the path on disk (a file below its torrent's folder), which
    /// the hover shows.
    pub fn whole(mut self, whole: PathBuf) -> Self {
        self.whole = Some(whole);
        self
    }

    /// In a table's cell: its font and ink, its row's height, where it's the row's own name.
    pub fn in_cell(mut self) -> Self {
        self.cell = true;
        self
    }

    /// A line the hover adds under the whole path (a placed file's original path).
    pub fn note(mut self, note: String) -> Self {
        self.note = Some(note);
        self
    }

    pub fn build(self) -> El {
        let ui = self.ui;
        let home = crate::platform::tilde_home();
        let whole = self.whole.as_deref().unwrap_or(self.path).display().to_string();
        let Shown { text: mut shown, drive, place } = shown(self.path, home.as_deref(), &crate::platform::volumes());
        let (font, ink) = if self.cell { (ui.cell_font(), ui.cell_ink()) } else { (ui.k.ty.text_small, ui.k.c.text_muted) };
        if let Some(room) = self.room {
            let icons = usize::from(self.changeable) as f32 * (ICON + ui.spacing.s3) + usize::from(drive) as f32 * (ICON + ui.spacing.s2);
            shown = super::shorten_path_after(&shown, place, |t| rune::text::measure(t, &[], font, None).0 <= room - icons);
        }
        let words = text(shown).font(font).color(ink).key(self.key.clone()).truncate_middle().help(whole);
        // In a cell, the whole cell shows the hover, as a table's text does.
        let words = if self.cell { words.w_full() } else { words };
        let words = match self.note {
            Some(note) => words.help_row(note),
            None => words,
        };
        // A volume: its drive glyph before its name, as the folder icon is before the path.
        let words = match drive {
            true => row()
                .gap(ui.spacing.s2)
                .center_y()
                .min_w(0.0)
                .shrink()
                .child(icon(ui.icon(Icon::Drive), ICON).color(ink).key(format!("{}-drive", self.key)))
                .child(words.min_w(0.0).shrink()),
            false => words,
        };
        let mark = self.changeable.then_some((Icon::Folder, ui.k.c.text_muted));
        ui.path_line_in(&self.key, font, mark, words)
    }
}

/// `path` with `home` as `~`: `~/Downloads` for `/Users/me/Downloads`, `~\\Downloads` for
/// `C:\\Users\\me\\Downloads`; as it is when it's not under `home`. Read as text, so a Windows path reads the
/// same wherever this runs.
pub(crate) fn with_tilde(path: &Path, home: Option<&Path>) -> String {
    let whole = path.display().to_string();
    let Some(home) = home.map(|h| h.display().to_string()) else { return whole };
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return whole;
    }
    match whole.strip_prefix(home) {
        Some("") => "~".into(),
        Some(rest) if rest.starts_with(['/', '\\']) => format!("~{rest}"),
        _ => whole,
    }
}

/// How a path reads: its text, whether a drive glyph comes before it, and how much of its start is its
/// place (`~`, a volume's name), which the cut keeps whole.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub text: String,
    pub drive: bool,
    pub place: usize,
}

/// `path` as it reads: the home folder as `~`; a volume of the person's (a folder in one of `volumes`,
/// where the system mounts them) as its name after a drive glyph.
pub(crate) fn shown(path: &Path, home: Option<&Path>, volumes: &[PathBuf]) -> Shown {
    let text = with_tilde(path, home);
    if text.starts_with('~') {
        return Shown { text, drive: false, place: 1 };
    }
    for root in volumes {
        let Ok(rest) = path.strip_prefix(root) else { continue };
        let mut parts = rest.components();
        let Some(Component::Normal(name)) = parts.next() else { continue };
        let rest = parts.as_path();
        let place = name.to_string_lossy().chars().count();
        let text = if rest.as_os_str().is_empty() {
            name.to_string_lossy().into_owned()
        } else {
            Path::new(name).join(rest).display().to_string()
        };
        return Shown { text, drive: true, place };
    }
    Shown { text, drive: false, place: 0 }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Shown, in_sentence, shown, with_tilde};

    fn read(text: &str, drive: bool, place: usize) -> Shown {
        Shown { text: text.to_owned(), drive, place }
    }

    /// A path in a sentence has `~` for home and a middle cut that keeps the file's name and its folder.
    #[test]
    fn a_path_in_a_sentence_has_the_tilde_and_a_middle_cut() {
        let home = Path::new("/Users/me");
        let short = Path::new("/Users/me/Downloads");
        assert_eq!(in_sentence(short, Some(home), 40), "~/Downloads");
        assert_eq!(in_sentence(Path::new("/srv/films"), Some(home), 40), "/srv/films");
        let long = Path::new("/Users/me/Torrents/Some very long folder name/Another quite long nested folder/Downloads/Finished");
        let cut = in_sentence(long, Some(home), 40);
        assert!(cut.starts_with("~/") && cut.contains('…') && cut.ends_with("/Downloads/Finished"), "{cut}");
        assert!(cut.chars().count() <= 40, "{cut}");
        let elsewhere = in_sentence(Path::new("/Volumes/Archive/Torrents/Some very long folder name/Another one/Finished"), Some(home), 40);
        assert!(
            elsewhere.starts_with("/Volumes/") && elsewhere.contains('…') && elsewhere.ends_with("/Another one/Finished"),
            "{elsewhere}"
        );
    }

    /// A volume of the person's reads as its name after a drive glyph; the cut keeps the name whole
    /// (#1250). Another user's mount, or the mount folder itself, is a path as it is.
    #[test]
    fn a_volume_reads_as_its_name_after_a_drive_glyph() {
        let mac = [PathBuf::from("/Volumes")];
        assert_eq!(shown(Path::new("/Volumes/Archive/Films"), None, &mac), read("Archive/Films", true, 7));
        assert_eq!(shown(Path::new("/Volumes/Archive"), None, &mac), read("Archive", true, 7));
        assert_eq!(shown(Path::new("/Volumes"), None, &mac), read("/Volumes", false, 0));
        let linux = [PathBuf::from("/media/me"), PathBuf::from("/run/media/me")];
        assert_eq!(shown(Path::new("/media/me/My Disk/Films"), None, &linux), read("My Disk/Films", true, 7));
        assert_eq!(shown(Path::new("/run/media/me/My Disk/Films"), None, &linux), read("My Disk/Films", true, 7));
        assert_eq!(shown(Path::new("/media/them/My Disk/Films"), None, &linux), read("/media/them/My Disk/Films", false, 0));
        let home = Some(Path::new("/home/me"));
        assert_eq!(shown(Path::new("/home/me/Films"), home, &linux), read("~/Films", false, 1));
        assert_eq!(shown(Path::new("/home/me"), home, &linux), read("~", false, 1));
    }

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

    /// Windows writes the home folder `~` too, with its own separator: `~\Downloads` (#1250).
    #[test]
    fn the_windows_home_folder_is_written_as_tilde() {
        let home = Some(Path::new(r"C:\Users\me"));
        assert_eq!(with_tilde(Path::new(r"C:\Users\me\Downloads\x"), home), r"~\Downloads\x");
        assert_eq!(with_tilde(Path::new(r"C:\Users\me"), home), "~");
        assert_eq!(with_tilde(Path::new(r"C:\Users\mea\Downloads"), home), r"C:\Users\mea\Downloads");
        assert_eq!(with_tilde(Path::new(r"D:\Films"), home), r"D:\Films");
    }
}

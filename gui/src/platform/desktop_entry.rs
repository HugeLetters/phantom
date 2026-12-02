//! Linux: Phantom's menu entry, the `<APP_ID>.desktop` file and its icon that put it in the
//! desktop's app grid and dock. The GUI writes them itself at launch ([`at_launch`]), pointing at
//! wherever its executable is, so an unpacked tarball needs no installer. A launch from the same
//! place finds them as it would write them and leaves them alone; one from elsewhere rewrites
//! them. `scripts/install-linux.sh` has the installed GUI write them ([`WRITE_FLAG`]), so this
//! file is the only source of their content.
//!
//! The entry says Phantom opens magnet links and .torrent files (`MimeType`, and `%u` in `Exec`:
//! one link or file per launch, see `launch_args`), so the desktop lists it among the apps for
//! them. It never makes itself their default: that stays what the user chose, in Settings ▸
//! Default Applications or "Open With".
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::io;
use std::path::{Path, PathBuf};

use super::instance::APP_ID;

/// The GUI's hidden flag: write the menu entry for this executable, then exit.
pub const WRITE_FLAG: &str = "--write-desktop-entry";

/// The default App icon (design/icons/README.md, "App icons"), as the icon theme's scalable one.
pub const ICON: &[u8] = include_bytes!("../../../design/icons/picks/phantom.svg");

/// Where the entry goes under the user's data home (`$XDG_DATA_HOME`, by default `~/.local/share`).
pub fn desktop_file(data_home: &Path) -> PathBuf {
    data_home.join("applications").join(format!("{APP_ID}.desktop"))
}

/// The name the entry's `Icon=` gives the picture whose files hold `content` (its parts in
/// order): the app id and 8 hex digits of a hash of it. GNOME Shell keeps what it read for an icon
/// name and doesn't read that name's files again when they change (it showed a cog once they were
/// replaced), so each picture has a name of its own, and a new picture reaches the dock as a new
/// name in the entry.
pub fn icon_name(content: &[&[u8]]) -> String {
    // FNV-1a, 64 bits folded to 32: the same on every build, unlike std's hasher.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in content.iter().flat_map(|part| part.iter()) {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{APP_ID}-{:08x}", (hash ^ (hash >> 32)) as u32)
}

/// The icon named `name` as an SVG, in the hicolor theme, which every desktop looks in: the
/// default App icon's.
pub fn svg_file(data_home: &Path, name: &str) -> PathBuf {
    icon_dir(data_home, "scalable").join(format!("{name}.svg"))
}

/// The icon named `name` at `size` pixels, a PNG: another App icon, or the default one
/// customized, drawn by `dock_icon`.
pub fn png_file(data_home: &Path, size: u32, name: &str) -> PathBuf {
    icon_dir(data_home, &format!("{size}x{size}")).join(format!("{name}.png"))
}

fn icon_dir(data_home: &Path, size: &str) -> PathBuf {
    data_home.join("icons/hicolor").join(size).join("apps")
}

/// The sizes [`png_file`] is drawn at: GNOME's dock and app grid ask for up to 256 px at 2×.
pub const PNG_SIZES: [u32; 2] = [256, 512];

/// The default App icon's name.
pub fn default_icon() -> String {
    icon_name(&[ICON])
}

/// The icon the entry names, if its files are there (its SVG, or a PNG at each size): a launch
/// keeps it, and the App icon's writer changes it.
fn named_icon(data_home: &Path) -> Option<String> {
    let entry = std::fs::read_to_string(desktop_file(data_home)).ok()?;
    let name = icon_of(&entry)?;
    let there = svg_file(data_home, name).is_file() || PNG_SIZES.iter().all(|&size| png_file(data_home, size, name).is_file());
    (is_icon_name(name) && there).then(|| name.to_owned())
}

/// The value of the entry's `Icon` key.
fn icon_of(entry: &str) -> Option<&str> {
    entry.lines().find_map(|line| line.strip_prefix("Icon="))
}

/// Whether `stem` is a name [`icon_name`] gives, or the app id alone (the name before those).
fn is_icon_name(stem: &str) -> bool {
    stem == APP_ID
        || stem
            .strip_prefix(APP_ID)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// Has the entry under `data_home` name the icon `name`, rewriting its `Icon=` line alone. No
/// entry, nothing written: the launch writes one.
pub fn set_icon(data_home: &Path, name: &str) -> io::Result<Wrote> {
    let path = desktop_file(data_home);
    let entry = match std::fs::read_to_string(&path) {
        Ok(entry) => entry,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Wrote::Nothing),
        Err(e) => return Err(e),
    };
    let lines: Vec<String> =
        entry.lines().map(|line| if line.starts_with("Icon=") { format!("Icon={name}") } else { line.to_owned() }).collect();
    let mut rewritten = lines.join("\n");
    if entry.ends_with('\n') {
        rewritten.push('\n');
    }
    write_file(&path, rewritten.as_bytes())
}

/// Removes Phantom's icon files under `data_home` other than those named `keep`: the pictures
/// shown before, by any name [`icon_name`] gives or the app id alone.
pub fn remove_icons_but(data_home: &Path, keep: &str) -> io::Result<Wrote> {
    let mut wrote = Wrote::Nothing;
    let dirs = std::iter::once("scalable".to_owned()).chain(PNG_SIZES.iter().map(|size| format!("{size}x{size}")));
    for dir in dirs {
        let dir = icon_dir(data_home, &dir);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in entries {
            let path = entry?.path();
            let ours = path.extension().is_some_and(|ext| ext == "svg" || ext == "png")
                && path.file_stem().and_then(|stem| stem.to_str()).is_some_and(|stem| is_icon_name(stem) && stem != keep);
            if ours {
                match std::fs::remove_file(&path) {
                    Ok(()) => wrote = Wrote::Written,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
    }
    Ok(wrote)
}

/// What the entry says it opens: magnet links and .torrent files.
const MIME_TYPES: &str = "x-scheme-handler/magnet;application/x-bittorrent;";

/// The entry for the GUI at `exe` with the icon named `icon`, or `None` when the path isn't
/// UTF-8, as a `.desktop` file must be.
pub fn entry(exe: &Path, icon: &str) -> Option<String> {
    let exe = exe.to_str()?;
    Some(format!(
        "[Desktop Entry]
Type=Application
Name=Phantom
GenericName=BitTorrent Client
Comment=Download and share files over BitTorrent
Exec={exec} %u
TryExec={try_exec}
Icon={icon}
Terminal=false
Categories=Network;FileTransfer;P2P;
Keywords=torrent;bittorrent;magnet;
MimeType={MIME_TYPES}
StartupNotify=true
StartupWMClass={APP_ID}
",
        exec = string(&exec_arg(exe)),
        try_exec = string(exe),
    ))
}

/// One argument of `Exec`, as the Desktop Entry spec says: `%` doubled so no field code is read
/// in it, and, when it holds a character the spec reserves (a space, a quote, `$`, ...), inside
/// double quotes with `"`, `` ` ``, `$` and `\` escaped by a backslash. Quoted only then: GLib's
/// `g_app_info_get_executable` takes `Exec` up to the first space, quotes and all.
fn exec_arg(arg: &str) -> String {
    const RESERVED: &[char] = &[' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`'];
    let doubled = arg.replace('%', "%%");
    if !doubled.contains(RESERVED) {
        return doubled;
    }
    let mut out = String::from("\"");
    for c in doubled.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// A string value as a `.desktop` file holds it: a backslash and the control characters it has
/// escapes for are written as those.
fn string(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

/// What [`write`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrote {
    /// Both files were already as they'd be written: nothing was touched.
    Nothing,
    /// One or both were missing or different, and are written now.
    Written,
}

impl Wrote {
    /// Written if either is.
    pub fn and(self, other: Wrote) -> Wrote {
        if self == Wrote::Written { self } else { other }
    }
}

/// Writes the entry for the GUI at `exe` and its icon under `data_home`, each only if it isn't
/// there as it would be written. A file is written beside its place and renamed into it, so the
/// desktop never reads half of one. The icon is the one the entry names already, while its files
/// are there; else the default SVG. Other icon files stay: the dock may still show them, and the
/// App icon's writer removes them once the desktop has had time to read the entry again
/// (`dock_icon`).
pub fn write(data_home: &Path, exe: &Path) -> io::Result<Wrote> {
    let utf8 = || io::Error::new(io::ErrorKind::InvalidInput, format!("{} isn't UTF-8", exe.display()));
    exe.to_str().ok_or_else(utf8)?;
    let (icon, wrote) = match named_icon(data_home) {
        Some(icon) => (icon, Wrote::Nothing),
        None => {
            let icon = default_icon();
            let wrote = write_file(&svg_file(data_home, &icon), ICON)?;
            (icon, wrote)
        }
    };
    let entry = entry(exe, &icon).ok_or_else(utf8)?;
    Ok(wrote.and(write_file(&desktop_file(data_home), entry.as_bytes())?))
}

/// Writes `bytes` at `path` unless it holds them already: beside it first, then renamed into place.
pub fn write_file(path: &Path, bytes: &[u8]) -> io::Result<Wrote> {
    if std::fs::read(path).is_ok_and(|now| now == bytes) {
        return Ok(Wrote::Nothing);
    }
    let staged = staged(path)?;
    std::fs::write(&staged, bytes)?;
    std::fs::rename(&staged, path)?;
    Ok(Wrote::Written)
}

/// Where a file to go at `path` is written first: beside it, hidden, its folder made.
pub fn staged(path: &Path) -> io::Result<PathBuf> {
    let dir = path.parent().expect("a file in a folder");
    std::fs::create_dir_all(dir)?;
    Ok(dir.join(format!(".{}.new", path.file_name().expect("a file name").to_string_lossy())))
}

/// The user's data home: `$XDG_DATA_HOME` when it's an absolute path, else `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    xdg.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
}

/// Writes the entry for the running executable.
fn write_for_this_exe() -> io::Result<Wrote> {
    let home = data_home().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "neither XDG_DATA_HOME nor HOME is set"))?;
    let exe = std::env::current_exe()?;
    // Linux names an executable deleted or replaced since it started "<path> (deleted)".
    if !exe.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} is gone", exe.display())));
    }
    let wrote = write(&home, &exe)?;
    if wrote == Wrote::Written {
        refresh_mime_cache(&home);
        super::dock_icon::refresh(&home);
    }
    Ok(wrote)
}

/// Has the desktop know the entry's `MimeType` now (`update-desktop-database` rewrites
/// `mimeinfo.cache` beside it), rather than at its next scan. The tool is optional (it comes with
/// `desktop-file-utils`) and a failure costs only that wait.
fn refresh_mime_cache(data_home: &Path) {
    let _ = std::process::Command::new("update-desktop-database")
        .arg(data_home.join("applications"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// At a GUI launch: the entry points here from now on. A failure only costs the menu entry, so
/// it's told on stderr and the app goes on.
#[cfg(target_os = "linux")]
pub fn at_launch() {
    if let Err(e) = write_for_this_exe() {
        eprintln!("phantom-gui: couldn't add Phantom to the app menu: {e}");
    }
}

/// [`WRITE_FLAG`]: writes the entry and returns the process's exit code.
#[cfg(target_os = "linux")]
pub fn write_and_exit() -> ! {
    match write_for_this_exe() {
        Ok(_) => std::process::exit(0),
        Err(e) => {
            eprintln!("phantom-gui: couldn't write the menu entry: {e}");
            std::process::exit(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of `key` in `entry`, as written.
    fn value<'a>(entry: &'a str, key: &str) -> &'a str {
        entry.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or_else(|| panic!("no {key} in {entry}"))
    }

    const EXE: &str = "/opt/phantom/phantom-gui";

    /// The window's app id names the entry and its X11 class, so the dock matches the window to
    /// the entry and shows the icon the entry names.
    #[test]
    fn the_entry_is_named_after_the_app_id() {
        let home = Path::new("/home/u/.local/share");
        assert_eq!(desktop_file(home), Path::new("/home/u/.local/share/applications/io.github.hugeletters.phantom.desktop"));
        let entry = entry(Path::new(EXE), "io.github.hugeletters.phantom-0123abcd").unwrap();
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert_eq!(value(&entry, "StartupWMClass"), APP_ID);
        assert_eq!(value(&entry, "Icon"), "io.github.hugeletters.phantom-0123abcd", "the icon theme's name, not a path");
        assert_eq!(value(&entry, "Exec"), "/opt/phantom/phantom-gui %u", "nothing to quote");
        assert_eq!(value(&entry, "TryExec"), "/opt/phantom/phantom-gui");
    }

    /// A folder with spaces and the characters the spec reserves stays one argument: quoted,
    /// escaped inside the quotes, `%` doubled; then, as every string value, backslashes doubled.
    /// `TryExec` is a plain string: only that last step.
    #[test]
    fn exec_quotes_the_path_and_escapes_what_the_spec_reserves() {
        let entry = entry(Path::new("/home/u/My Apps/50% \"off\" $x `y` a\\b/phantom-gui"), APP_ID).unwrap();
        assert_eq!(value(&entry, "Exec"), r#""/home/u/My Apps/50%% \\"off\\" \\$x \\`y\\` a\\\\b/phantom-gui" %u"#);
        assert_eq!(value(&entry, "TryExec"), r#"/home/u/My Apps/50% "off" $x `y` a\\b/phantom-gui"#);
        let entry = super::entry(Path::new("/opt/100%/phantom-gui"), APP_ID).unwrap();
        assert_eq!(value(&entry, "Exec"), "/opt/100%%/phantom-gui %u", "unquoted, `%` still doubled");
        let entry = super::entry(Path::new("/tmp/a\nb/phantom-gui"), APP_ID).unwrap();
        assert_eq!(value(&entry, "TryExec"), "/tmp/a\\nb/phantom-gui", "a line break can't end the line");
    }

    /// The desktop lists Phantom for magnet links and .torrent files, one link or file per launch
    /// (`%u`), and Phantom claims nothing: no default is set by what it writes.
    #[test]
    fn the_entry_is_offered_for_magnet_links_and_torrent_files_and_sets_no_default() {
        let entry = entry(Path::new(EXE), APP_ID).unwrap();
        assert_eq!(value(&entry, "MimeType"), "x-scheme-handler/magnet;application/x-bittorrent;");
        assert!(value(&entry, "Exec").ends_with(" %u"), "one link or file per launch");
        assert!(!entry.contains("%U") && !entry.contains("%f") && !entry.contains("%F"));
        // A default is `mimeapps.list`'s, which `xdg-mime default` writes: nothing is written there.
        let home = tempfile::tempdir().unwrap();
        write(home.path(), Path::new(EXE)).unwrap();
        let apps: Vec<_> = std::fs::read_dir(home.path().join("applications")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(apps, [desktop_file(home.path()).file_name().unwrap()], "no mimeapps.list beside the entry");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_isnt_utf8_has_no_entry() {
        use std::os::unix::ffi::OsStrExt;
        let exe = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff/phantom-gui"));
        assert_eq!(entry(exe, APP_ID), None);
        let home = tempfile::tempdir().unwrap();
        assert!(write(home.path(), exe).is_err());
        assert!(!desktop_file(home.path()).exists(), "nothing written");
    }

    /// Each picture has a name of its own: the same bytes the same name, other bytes another, and
    /// what the entry's `Icon` can be.
    #[test]
    fn an_icon_is_named_after_its_content() {
        let moon = icon_name(&[b"moon 256", b"moon 512"]);
        assert_eq!(moon, icon_name(&[b"moon 256", b"moon 512"]));
        assert_ne!(moon, icon_name(&[b"hour 256", b"hour 512"]));
        assert_ne!(moon, icon_name(&[b"moon 256", b"moon 513"]), "every part counts");
        let hex = moon.strip_prefix("io.github.hugeletters.phantom-").expect("the app id first");
        assert!(hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()), "{moon}");
        assert_eq!(default_icon(), icon_name(&[ICON]));
        assert_eq!(icon_name(&[b""]), "io.github.hugeletters.phantom-4fd0bfc1", "the same on every build");
    }

    /// A launch from where the entry points touches nothing; one from elsewhere points it there.
    #[test]
    fn the_entry_is_rewritten_only_when_the_executable_moved() {
        let home = tempfile::tempdir().unwrap();
        let (desktop, icon) = (desktop_file(home.path()), svg_file(home.path(), &default_icon()));
        let first = Path::new("/home/u/Downloads/phantom-0.1.0/phantom-gui");
        assert_eq!(write(home.path(), first).unwrap(), Wrote::Written);
        assert_eq!(std::fs::read_to_string(&desktop).unwrap(), entry(first, &default_icon()).unwrap());
        assert_eq!(std::fs::read(&icon).unwrap(), ICON);

        let stamps = || [&desktop, &icon].map(|p| std::fs::metadata(p).unwrap().modified().unwrap());
        let before = stamps();
        assert_eq!(write(home.path(), first).unwrap(), Wrote::Nothing);
        assert_eq!(stamps(), before, "the same place: neither file touched");

        let moved = Path::new("/home/u/Apps/Phantom/phantom-gui");
        assert_eq!(write(home.path(), moved).unwrap(), Wrote::Written);
        assert_eq!(value(&std::fs::read_to_string(&desktop).unwrap(), "Exec"), "/home/u/Apps/Phantom/phantom-gui %u");

        // A missing icon (or one changed by hand) is written again, the entry left as it is.
        std::fs::remove_file(&icon).unwrap();
        assert_eq!(write(home.path(), moved).unwrap(), Wrote::Written);
        assert_eq!(std::fs::read(&icon).unwrap(), ICON);
        let names: Vec<_> = std::fs::read_dir(desktop.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [desktop.file_name().unwrap()], "no staged file left behind");
    }

    /// Writes an empty file at `path`, its folder made.
    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
    }

    /// While the entry names an icon whose files are there, a launch keeps it: the chosen App icon
    /// stays, and nothing the dock may still show is removed. With its files gone, the default.
    #[test]
    fn a_launch_keeps_the_icon_the_entry_names() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let chosen = icon_name(&[b"full moon"]);
        write(home, Path::new(EXE)).unwrap();
        set_icon(home, &chosen).unwrap();
        for size in PNG_SIZES {
            touch(&png_file(home, size, &chosen));
        }
        let default = svg_file(home, &default_icon());

        assert_eq!(write(home, Path::new(EXE)).unwrap(), Wrote::Nothing);
        assert_eq!(value(&std::fs::read_to_string(desktop_file(home)).unwrap(), "Icon"), chosen);
        assert!(default.exists(), "the dock may still show it");

        // One of its PNGs gone: the default again, the other PNG left for the App icon's writer.
        std::fs::remove_file(png_file(home, 512, &chosen)).unwrap();
        std::fs::remove_file(&default).unwrap();
        assert_eq!(write(home, Path::new(EXE)).unwrap(), Wrote::Written);
        assert_eq!(value(&std::fs::read_to_string(desktop_file(home)).unwrap(), "Icon"), default_icon());
        assert!(default.exists() && png_file(home, 256, &chosen).exists());

        // An icon by a name Phantom doesn't give isn't kept.
        set_icon(home, "org.example.other").unwrap();
        touch(&svg_file(home, "org.example.other"));
        write(home, Path::new(EXE)).unwrap();
        assert_eq!(value(&std::fs::read_to_string(desktop_file(home)).unwrap(), "Icon"), default_icon());
    }

    /// The entry's `Icon` line alone is rewritten, and only when it names another icon; with no
    /// entry, nothing is written.
    #[test]
    fn set_icon_rewrites_the_icon_line_alone() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        assert_eq!(set_icon(home, "io.github.hugeletters.phantom-0123abcd").unwrap(), Wrote::Nothing);
        assert!(!desktop_file(home).exists());

        write(home, Path::new(EXE)).unwrap();
        assert_eq!(set_icon(home, "io.github.hugeletters.phantom-0123abcd").unwrap(), Wrote::Written);
        let entry = std::fs::read_to_string(desktop_file(home)).unwrap();
        assert_eq!(entry, super::entry(Path::new(EXE), "io.github.hugeletters.phantom-0123abcd").unwrap());
        assert_eq!(set_icon(home, "io.github.hugeletters.phantom-0123abcd").unwrap(), Wrote::Nothing);
    }

    /// Phantom's icon files other than the one kept go, by any name it gives; anything else in the
    /// icon theme stays.
    #[test]
    fn the_icons_not_kept_are_removed() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let keep = icon_name(&[b"kept"]);
        let others = [
            svg_file(home, APP_ID),
            svg_file(home, &default_icon()),
            png_file(home, 256, APP_ID),
            png_file(home, 512, &icon_name(&[b"before"])),
        ];
        let kept = [
            png_file(home, 256, &keep),
            png_file(home, 512, &keep),
            png_file(home, 256, "org.example.other"),
            png_file(home, 256, &format!("{APP_ID}-not-a-hash")),
            png_file(home, 256, &format!(".{APP_ID}-0123abcd.png.new")),
            home.join(format!("icons/hicolor/48x48/apps/{APP_ID}.png")),
        ];
        others.iter().chain(&kept).for_each(|p| touch(p));

        assert_eq!(remove_icons_but(home, &keep).unwrap(), Wrote::Written);
        for path in &others {
            assert!(!path.exists(), "{} left", path.display());
        }
        for path in &kept {
            assert!(path.exists(), "{} removed", path.display());
        }
        assert_eq!(remove_icons_but(home, &keep).unwrap(), Wrote::Nothing);
    }
}

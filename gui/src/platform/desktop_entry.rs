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

/// Where the entry and its icon go under the user's data home (`$XDG_DATA_HOME`, by default
/// `~/.local/share`). The icon is in the hicolor theme, which every desktop looks in, under the
/// app id the entry names it by.
pub fn desktop_file(data_home: &Path) -> PathBuf {
    data_home.join("applications").join(format!("{APP_ID}.desktop"))
}

pub fn icon_file(data_home: &Path) -> PathBuf {
    data_home.join("icons/hicolor/scalable/apps").join(format!("{APP_ID}.svg"))
}

/// The icon at `size` pixels, a PNG: there while another App icon is chosen or the default one is
/// customized, drawn by `dock_icon`, and [`icon_file`] gone so it shows instead.
pub fn png_file(data_home: &Path, size: u32) -> PathBuf {
    data_home.join(format!("icons/hicolor/{size}x{size}/apps")).join(format!("{APP_ID}.png"))
}

/// The sizes [`png_file`] is drawn at: GNOME's dock and app grid ask for up to 256 px at 2×.
pub const PNG_SIZES: [u32; 2] = [256, 512];

/// Whether the icon is a chosen one, the PNGs, rather than the default SVG.
pub fn chosen(data_home: &Path) -> bool {
    PNG_SIZES.iter().any(|&size| png_file(data_home, size).exists())
}

/// What the entry says it opens: magnet links and .torrent files.
const MIME_TYPES: &str = "x-scheme-handler/magnet;application/x-bittorrent;";

/// The entry for the GUI at `exe`, or `None` when the path isn't UTF-8, as a `.desktop` file
/// must be.
pub fn entry(exe: &Path) -> Option<String> {
    let exe = exe.to_str()?;
    Some(format!(
        "[Desktop Entry]
Type=Application
Name=Phantom
GenericName=BitTorrent Client
Comment=Download and share files over BitTorrent
Exec={exec} %u
TryExec={try_exec}
Icon={APP_ID}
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
#[derive(Debug, PartialEq, Eq)]
pub enum Wrote {
    /// Both files were already as they'd be written: nothing was touched.
    Nothing,
    /// One or both were missing or different, and are written now.
    Written,
}

/// Writes the entry for the GUI at `exe` and its icon under `data_home`, each only if it isn't
/// there as it would be written. A file is written beside its place and renamed into it, so the
/// desktop never reads half of one. While a chosen icon is there ([`chosen`]) the default one
/// isn't written: the App icon's own writer puts it back when the default is chosen again.
pub fn write(data_home: &Path, exe: &Path) -> io::Result<Wrote> {
    let entry = entry(exe).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("{} isn't UTF-8", exe.display())))?;
    let mut wrote = write_file(&desktop_file(data_home), entry.as_bytes())?;
    if !chosen(data_home) && write_file(&icon_file(data_home), ICON)? == Wrote::Written {
        wrote = Wrote::Written;
    }
    Ok(wrote)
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

    /// The window's app id names the entry, its X11 class and its icon, so the dock matches the
    /// window to the entry and shows its icon.
    #[test]
    fn the_entry_is_named_after_the_app_id() {
        let home = Path::new("/home/u/.local/share");
        assert_eq!(desktop_file(home), Path::new("/home/u/.local/share/applications/io.github.hugeletters.phantom.desktop"));
        assert_eq!(icon_file(home), Path::new("/home/u/.local/share/icons/hicolor/scalable/apps/io.github.hugeletters.phantom.svg"));
        let entry = entry(Path::new("/opt/phantom/phantom-gui")).unwrap();
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert_eq!(value(&entry, "StartupWMClass"), APP_ID);
        assert_eq!(value(&entry, "Icon"), APP_ID, "the icon theme's name, not a path");
        assert_eq!(value(&entry, "Exec"), "/opt/phantom/phantom-gui %u", "nothing to quote");
        assert_eq!(value(&entry, "TryExec"), "/opt/phantom/phantom-gui");
    }

    /// A folder with spaces and the characters the spec reserves stays one argument: quoted,
    /// escaped inside the quotes, `%` doubled; then, as every string value, backslashes doubled.
    /// `TryExec` is a plain string: only that last step.
    #[test]
    fn exec_quotes_the_path_and_escapes_what_the_spec_reserves() {
        let entry = entry(Path::new("/home/u/My Apps/50% \"off\" $x `y` a\\b/phantom-gui")).unwrap();
        assert_eq!(value(&entry, "Exec"), r#""/home/u/My Apps/50%% \\"off\\" \\$x \\`y\\` a\\\\b/phantom-gui" %u"#);
        assert_eq!(value(&entry, "TryExec"), r#"/home/u/My Apps/50% "off" $x `y` a\\b/phantom-gui"#);
        let entry = super::entry(Path::new("/opt/100%/phantom-gui")).unwrap();
        assert_eq!(value(&entry, "Exec"), "/opt/100%%/phantom-gui %u", "unquoted, `%` still doubled");
        let entry = super::entry(Path::new("/tmp/a\nb/phantom-gui")).unwrap();
        assert_eq!(value(&entry, "TryExec"), "/tmp/a\\nb/phantom-gui", "a line break can't end the line");
    }

    /// The desktop lists Phantom for magnet links and .torrent files, one link or file per launch
    /// (`%u`), and Phantom claims nothing: no default is set by what it writes.
    #[test]
    fn the_entry_is_offered_for_magnet_links_and_torrent_files_and_sets_no_default() {
        let entry = entry(Path::new("/opt/phantom/phantom-gui")).unwrap();
        assert_eq!(value(&entry, "MimeType"), "x-scheme-handler/magnet;application/x-bittorrent;");
        assert!(value(&entry, "Exec").ends_with(" %u"), "one link or file per launch");
        assert!(!entry.contains("%U") && !entry.contains("%f") && !entry.contains("%F"));
        // A default is `mimeapps.list`'s, which `xdg-mime default` writes: nothing here does, and
        // nothing in what the app writes names one.
        let src = include_str!("desktop_entry.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for forbidden in ["xdg-mime", "mimeapps", "gio\"", "\"mime\""] {
            assert!(!code.contains(forbidden), "{forbidden}");
        }
        let home = tempfile::tempdir().unwrap();
        write(home.path(), Path::new("/opt/phantom/phantom-gui")).unwrap();
        let apps: Vec<_> = std::fs::read_dir(home.path().join("applications")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(apps, [desktop_file(home.path()).file_name().unwrap()], "no mimeapps.list beside the entry");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_isnt_utf8_has_no_entry() {
        use std::os::unix::ffi::OsStrExt;
        let exe = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff/phantom-gui"));
        assert_eq!(entry(exe), None);
        let home = tempfile::tempdir().unwrap();
        assert!(write(home.path(), exe).is_err());
        assert!(!desktop_file(home.path()).exists(), "nothing written");
    }

    /// A launch from where the entry points touches nothing; one from elsewhere points it there.
    #[test]
    fn the_entry_is_rewritten_only_when_the_executable_moved() {
        let home = tempfile::tempdir().unwrap();
        let (desktop, icon) = (desktop_file(home.path()), icon_file(home.path()));
        let first = Path::new("/home/u/Downloads/phantom-0.1.0/phantom-gui");
        assert_eq!(write(home.path(), first).unwrap(), Wrote::Written);
        assert_eq!(std::fs::read_to_string(&desktop).unwrap(), entry(first).unwrap());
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

    /// While a chosen App icon's PNGs are there, a launch doesn't put the default SVG back over them.
    #[test]
    fn a_chosen_icon_keeps_the_default_one_away() {
        let home = tempfile::tempdir().unwrap();
        let png = png_file(home.path(), 256);
        std::fs::create_dir_all(png.parent().unwrap()).unwrap();
        std::fs::write(&png, b"a chosen icon").unwrap();
        assert_eq!(write(home.path(), Path::new("/opt/phantom/phantom-gui")).unwrap(), Wrote::Written);
        assert!(desktop_file(home.path()).exists());
        assert!(!icon_file(home.path()).exists());
        assert_eq!(write(home.path(), Path::new("/opt/phantom/phantom-gui")).unwrap(), Wrote::Nothing);
    }
}

//! Windows: the default app is the program the shell says opens the file's extension. It's a player if it's one known to play
//! a URL it's started with, or says so itself: `UseUrl`, or `http` among its `SupportedProtocols`, under its name in `App
//! Paths`. A Store app (Media Player) has no program to start, so its files are opened as any file is. The link is on the
//! player's command line, which only this user and administrators can read.

use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};

use proto::StreamUrl;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::UI::Shell::{ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_EXECUTABLE, AssocQueryStringW};

use super::{Kind, Native, Player};

/// Players that take a URL and don't all say so.
const KNOWN: [&str; 2] = ["vlc.exe", "mpv.exe"];

pub struct Registry;

impl Native for Registry {
    fn default_for(path: &Path) -> Option<Player> {
        let mut extension = std::ffi::OsString::from(".");
        extension.push(path.extension()?);
        let app = opens(&extension)?;
        let name = app.file_name()?;
        let known = KNOWN.iter().any(|known| name.eq_ignore_ascii_case(known));
        (known || says_http(name)).then(|| Player { kind: Kind::Http, app, command: Vec::new() })
    }

    fn start(player: &Player, url: &StreamUrl) -> Result<(), String> {
        Command::new(&player.app).arg(url.as_str()).spawn().map(drop).map_err(|e| e.to_string())
    }
}

/// The program that opens files of `extension` (`.mkv`), if one does.
fn opens(extension: &OsStr) -> Option<PathBuf> {
    let extension = wide(extension);
    let mut program = [0u16; 1024];
    let mut len = program.len() as u32;
    // SAFETY: a name that ends in a zero, and a buffer of the length told.
    let told = unsafe {
        AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_EXECUTABLE, extension.as_ptr(), null(), program.as_mut_ptr(), &mut len)
    };
    // By a bare name Windows would look for it in other folders.
    (told >= 0).then(|| PathBuf::from(text(&program))).filter(|program| program.is_absolute())
}

/// Whether the program called `name` says in `App Paths` that it takes an `http` URL.
fn says_http(name: &OsStr) -> bool {
    let key = [OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\App Paths\"), name].map(OsStrExt::encode_wide);
    let key: Vec<u16> = key.into_iter().flatten().chain([0]).collect();
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| {
        let value = |name: &str, kind: u32, into: &mut [u16]| {
            let mut bytes = size_of_val(into) as u32;
            let name = wide(name.as_ref());
            // SAFETY: names that end in a zero, and a buffer of the length told.
            unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), kind, null_mut(), into.as_mut_ptr().cast(), &mut bytes) == 0 }
        };
        let (mut uses_url, mut protocols) = ([0u16; 2], [0u16; 512]);
        value("UseUrl", RRF_RT_REG_DWORD, &mut uses_url) && uses_url[0] == 1
            || value("SupportedProtocols", RRF_RT_REG_SZ, &mut protocols)
                && text(&protocols).to_string_lossy().split(':').any(|p| p == "*" || p.eq_ignore_ascii_case("http"))
    })
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// What's in `buffer` up to its zero.
fn text(buffer: &[u16]) -> std::ffi::OsString {
    std::ffi::OsString::from_wide(buffer.split(|c| *c == 0).next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};

    use super::*;

    /// A key of this user's own, gone once dropped.
    struct Key(Vec<u16>);

    impl Key {
        fn with(path: &str, name: &str, kind: u32, value: &[u16]) -> Self {
            let (key, name) = (wide(path.as_ref()), wide(name.as_ref()));
            let bytes = size_of_val(value) as u32;
            // SAFETY: names that end in a zero, and a value of the length told.
            let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), kind, value.as_ptr().cast(), bytes) };
            assert_eq!(done, ERROR_SUCCESS, "{path}");
            Self(key)
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: a name that ends in a zero.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, self.0.as_ptr()) };
        }
    }

    #[test]
    fn a_files_default_app_is_a_player_if_its_known_or_says_it_takes_a_url() {
        let text = |t: &str| wide(t.as_ref());
        // Windows names no program that isn't there.
        let dir = tempfile::Builder::new().prefix("some apps").tempdir().unwrap();
        let [vlc, plays] = ["VLC.exe", "phantom-test-plays.exe"].map(|name| dir.path().join(name));
        for program in [&vlc, &plays] {
            std::fs::write(program, "").unwrap();
        }
        let command = |program: &Path| text(&format!("\"{}\" --one \"%1\"", program.display()));
        let _app = [
            Key::with(r"Software\Classes\.phantomtest1", "", REG_SZ, &text("PhantomTest.1")),
            Key::with(r"Software\Classes\PhantomTest.1", "", REG_SZ, &text("Video")),
            Key::with(r"Software\Classes\PhantomTest.1\shell\open\command", "", REG_SZ, &command(&vlc)),
            Key::with(r"Software\Classes\.phantomtest2", "", REG_SZ, &text("PhantomTest.2")),
            Key::with(r"Software\Classes\PhantomTest.2", "", REG_SZ, &text("Video")),
            Key::with(r"Software\Classes\PhantomTest.2\shell\open\command", "", REG_SZ, &command(&plays)),
        ];
        let app = |file: &str| Registry::default_for(Path::new(file)).map(|player| player.app);
        assert_eq!(app(r"C:\a b.phantomtest1"), Some(vlc));
        assert_eq!(app(r"C:\a.phantomtest2"), None, "it says nothing of URLs");
        let paths = r"Software\Microsoft\Windows\CurrentVersion\App Paths\phantom-test-plays.exe";
        let plays = Some(plays);
        {
            let _says = Key::with(paths, "UseUrl", REG_DWORD, &[1, 0]);
            assert_eq!(app(r"C:\a.phantomtest2"), plays);
        }
        {
            let _says = Key::with(paths, "SupportedProtocols", REG_SZ, &text("rtsp:http:"));
            assert_eq!(app(r"C:\a.phantomtest2"), plays);
        }
        assert_eq!(app(r"C:\a.phantomtest3"), None, "nothing opens it");
        assert_eq!(app(r"C:\none"), None);
    }
}

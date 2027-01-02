//! Linux only: the commands that hand a path to the file manager, as data: `xdg-open` and
//! FreeDesktop's `ShowItems`. (Windows: `explorer`; the Mac: `open`.) Building them is a pure function
//! ([`commands`]); running them, with the fallback to the next when one fails, is [`run`], over a
//! [`Launch`] a test can fake.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::Show;
use super::launch_args::file_uri;

/// A program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub program: &'static str,
    pub args: Vec<OsString>,
}

impl Cmd {
    fn new(program: &'static str, args: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        Self { program, args: args.into_iter().map(Into::into).collect() }
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(self.program);
        command.args(&self.args);
        command
    }
}

/// The commands that show `path` as `how`, to try in order until one works. `is_dir`: `path` is a
/// folder (a folder torrent's location).
///
/// - Open: `xdg-open path`.
/// - Reveal: FreeDesktop's `FileManager1.ShowItems` through `gdbus`, which highlights the
///   item itself, a folder too, in its parent; then, if that fails, `xdg-open` on the item's
///   folder (the folder itself when that is the item).
pub fn commands(path: &Path, how: Show, is_dir: bool) -> Vec<Cmd> {
    match how {
        Show::Open => vec![Cmd::new("xdg-open", [path])],
        Show::Reveal => {
            let folder = if is_dir { Some(path) } else { path.parent() };
            std::iter::once(show_items(&[path])).chain(folder.map(|f| Cmd::new("xdg-open", [f]))).collect()
        }
    }
}

/// FreeDesktop's `FileManager1.ShowItems` through `gdbus`, for every path in one call: it takes a
/// list, so the file manager selects items that share a folder in one window.
pub fn show_items(paths: &[&Path]) -> Cmd {
    let uris: Vec<String> = paths.iter().map(|path| format!("'{}'", file_uri(path))).collect();
    Cmd::new(
        "gdbus",
        [
            "call",
            "--session",
            "--timeout",
            "5",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
            "--method",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("[{}]", uris.join(", ")),
            "",
        ],
    )
}

/// How a command is run: to its end, `Err` with why if it couldn't start or didn't succeed.
pub trait Launch {
    fn launch(&mut self, cmd: &Cmd) -> Result<(), String>;
}

/// Runs the processes.
pub struct Processes;

impl Launch for Processes {
    fn launch(&mut self, cmd: &Cmd) -> Result<(), String> {
        let out = cmd.command().output().map_err(|e| format!("{}: {e}", cmd.program))?;
        if out.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&out.stderr);
        let said = said.trim();
        Err(if said.is_empty() { format!("{} {}", cmd.program, out.status) } else { said.to_owned() })
    }
}

/// Shows `path` as `how`; `Err` is the last command's reason.
pub fn show(path: &Path, how: Show) -> Result<(), String> {
    run(&commands(path, how, path.is_dir()), &mut Processes)
}

/// Shows `paths` selected, in one `ShowItems` call; the ones that couldn't be, and why.
pub fn reveal_together(paths: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let all: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    if run(&[show_items(&all)], &mut Processes).is_ok() {
        return Vec::new();
    }
    // No `ShowItems`: each on its own, with its folder opened in its place.
    paths.iter().filter_map(|path| Some((path.clone(), show(path, Show::Reveal).err()?))).collect()
}

/// Tries `commands` in order and stops at the first that works; `Err` is the last one's reason.
pub fn run(commands: &[Cmd], with: &mut impl Launch) -> Result<(), String> {
    let mut why = String::from("nothing to run");
    for cmd in commands {
        match with.launch(cmd) {
            Ok(()) => return Ok(()),
            Err(e) => why = e,
        }
    }
    Err(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(cmd: &Cmd) -> Vec<String> {
        cmd.args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// The `ShowItems` call, written out: the one `gdbus` line Nautilus answers.
    fn show_items_call(uri_list: &str) -> Cmd {
        Cmd::new(
            "gdbus",
            [
                "call",
                "--session",
                "--timeout",
                "5",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowItems",
                uri_list,
                "",
            ],
        )
    }

    /// Show in Files highlights the item through `ShowItems`, with `xdg-open` on its folder to
    /// fall back on; a folder torrent is highlighted itself, and falls back to opening it.
    #[test]
    fn linux_shows_a_file_or_a_folder_through_the_file_manager_and_falls_back_to_its_folder() {
        let file = Path::new("/home/me/Downloads/Film/film.mkv");
        assert_eq!(
            commands(file, Show::Reveal, false),
            [show_items_call("['file:///home/me/Downloads/Film/film.mkv']"), Cmd::new("xdg-open", ["/home/me/Downloads/Film"])]
        );
        let folder = Path::new("/home/me/Downloads/Film");
        assert_eq!(
            commands(folder, Show::Reveal, true),
            [show_items_call("['file:///home/me/Downloads/Film']"), Cmd::new("xdg-open", ["/home/me/Downloads/Film"])]
        );
    }

    /// Several items are one `ShowItems` call with a list.
    #[test]
    fn several_items_are_revealed_in_one_show_items_call() {
        let (a, b) = (Path::new("/home/me/Downloads/a.mkv"), Path::new("/home/me/Downloads/b.mkv"));
        assert_eq!(show_items(&[a, b]), show_items_call("['file:///home/me/Downloads/a.mkv', 'file:///home/me/Downloads/b.mkv']"));
    }

    /// Open is `xdg-open` of the path, for a file or a folder.
    #[test]
    fn linux_opens_a_path_with_xdg_open() {
        for is_dir in [false, true] {
            assert_eq!(commands(Path::new("/srv/a.iso"), Show::Open, is_dir), [Cmd::new("xdg-open", ["/srv/a.iso"])]);
        }
    }

    /// Spaces, quotes and Unicode are percent-encoded in the URI (so the GVariant text can't be
    /// broken out of) and reach `xdg-open` as they are, as one argument.
    #[test]
    fn a_path_with_spaces_quotes_and_unicode_is_one_argument_and_a_safe_uri() {
        let path = Path::new("/home/me/Мои торренты/it's #1 (ü).mkv");
        let cmds = commands(path, Show::Reveal, false);
        assert_eq!(
            args(&cmds[0]).last_chunk::<2>().unwrap()[0],
            "['file:///home/me/%D0%9C%D0%BE%D0%B8%20%D1%82%D0%BE%D1%80%D1%80%D0%B5%D0%BD%D1%82%D1%8B/it%27s%20%231%20%28%C3%BC%29.mkv']"
        );
        assert_eq!(args(&cmds[1]), ["/home/me/Мои торренты"]);
        assert_eq!(args(&commands(path, Show::Open, false)[0]), ["/home/me/Мои торренты/it's #1 (ü).mkv"]);
    }

    /// Records what it ran; the commands named in `failing` fail.
    #[derive(Default)]
    struct Fake {
        ran: Vec<&'static str>,
        failing: Vec<&'static str>,
    }

    impl Launch for Fake {
        fn launch(&mut self, cmd: &Cmd) -> Result<(), String> {
            self.ran.push(cmd.program);
            if self.failing.contains(&cmd.program) { Err(format!("{} failed", cmd.program)) } else { Ok(()) }
        }
    }

    /// The folder is opened only when `ShowItems` failed; and a failure of every command is the
    /// last one's reason.
    #[test]
    fn the_folder_is_opened_only_when_showing_the_item_failed() {
        let cmds = commands(Path::new("/a/b.mkv"), Show::Reveal, false);
        let mut works = Fake::default();
        assert_eq!(run(&cmds, &mut works), Ok(()));
        assert_eq!(works.ran, ["gdbus"], "the first that works is the last");

        let mut no_file_manager = Fake { failing: vec!["gdbus"], ..Fake::default() };
        assert_eq!(run(&cmds, &mut no_file_manager), Ok(()));
        assert_eq!(no_file_manager.ran, ["gdbus", "xdg-open"]);

        let mut nothing = Fake { failing: vec!["gdbus", "xdg-open"], ..Fake::default() };
        assert_eq!(run(&cmds, &mut nothing), Err("xdg-open failed".into()));
    }
}

//! Linux's players (#126): the default app for a file as the FreeDesktop specs name it, and its `Exec` run by argv.
//!
//! - **The file's type** is the best match among the shared MIME database's globs (`mime/globs2`), by the name
//!   alone: an unfinished file has holes, so its bytes say nothing.
//! - **The default app** is the first usable one of `mimeapps.list`'s defaults, its added associations and
//!   `mimeinfo.cache`, as the Mime Apps spec orders them. Everything is read from files, so nothing waits for a
//!   program (`xdg-mime`, `gio`) that may be missing or hung, and Open never freezes the window.
//! - **A player** is that app if it can be given a link: its `Exec` has `%u` or `%U` to put one in, and it declares
//!   `http`, in `MimeType` as `x-scheme-handler/http` or in `X-KDE-Protocols`. A `%u`/`%U` alone says only that
//!   the app takes locations, as every editor does, and apps that take no `http` (Totem, Showtime) would be given a
//!   link they may not read.
//! - **Running it:** the parsed `Exec` as an argv, never through a shell, in a process group of its own with no
//!   standard streams, no `PHANTOM_*` or `RUNE_*` variables and nothing of the launch that started Phantom, so it
//!   outlives Phantom. The link is on its command line, as a `.desktop` file's `Exec` has it: other users of the
//!   machine can read it in `/proc` where that isn't hidden (the Mac hands it over through AppKit instead).

use std::ffi::{OsStr, OsString};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proto::StreamUrl;

use super::{Kind, Native, Player};

/// Linux's side: the specs' default app, and its `Exec`.
pub struct FreeDesktop;

impl Native for FreeDesktop {
    fn default_for(path: &Path) -> Option<Player> {
        Dirs::from_env().default_for(path)
    }

    fn start(player: &Player, url: &StreamUrl) -> Result<(), String> {
        start(player, url)
    }
}

/// Where the specs look, in order of precedence.
#[derive(Debug, Clone, Default)]
pub struct Dirs {
    /// `XDG_CONFIG_HOME`, then `XDG_CONFIG_DIRS`.
    pub config: Vec<PathBuf>,
    /// `XDG_DATA_HOME`, then `XDG_DATA_DIRS`.
    pub data: Vec<PathBuf>,
    /// `XDG_CURRENT_DESKTOP`, lowercased: each has its own `mimeapps.list`.
    pub desktops: Vec<String>,
    /// `PATH`, for `TryExec`.
    pub path: Vec<PathBuf>,
}

impl Dirs {
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        let home = var("HOME").map(PathBuf::from);
        // Relative entries are ignored, as the spec has it.
        let list = |home_var: &str, home_default: &str, dirs_var: &str, dirs_default: &str| {
            let first = var(home_var).map(PathBuf::from).or_else(|| Some(home.as_ref()?.join(home_default)));
            let dirs = var(dirs_var).unwrap_or_else(|| dirs_default.into());
            first.into_iter().chain(std::env::split_paths(&dirs)).filter(|p| p.is_absolute()).collect()
        };
        Self {
            config: list("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg"),
            data: proto::platform::data_home()
                .into_iter()
                .chain(std::env::split_paths(&var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into())))
                .filter(|p| p.is_absolute())
                .collect(),
            desktops: var("XDG_CURRENT_DESKTOP")
                .map(|d| d.to_string_lossy().to_lowercase().split(':').map(str::to_owned).collect())
                .unwrap_or_default(),
            path: var("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default(),
        }
    }

    /// The player that opens the file at `path`, if its default app can be given a link.
    pub fn default_for(&self, path: &Path) -> Option<Player> {
        let mime = self.mime_of(path)?;
        let (file, entry) = self.default_app(&mime)?;
        if !entry.takes_links() {
            return None;
        }
        let command = entry.command(&file)?;
        Some(Player { kind: Kind::Http, app: file, command })
    }

    /// The file's type from the name's glob (`*.mkv`, `*.tar.gz`, a whole name): the heaviest, then the longest.
    pub fn mime_of(&self, path: &Path) -> Option<String> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let mut best: Option<(u32, usize, String)> = None;
        for dir in &self.data {
            let lines = match std::fs::read_to_string(dir.join("mime/globs2")) {
                Ok(text) => text,
                // The old format has no weight: `mime:glob`, each at 50.
                Err(_) => std::fs::read_to_string(dir.join("mime/globs"))
                    .map(|text| text.lines().filter_map(|l| l.split_once(':')).map(|(m, g)| format!("50:{m}:{g}\n")).collect())
                    .unwrap_or_default(),
            };
            for line in lines.lines().filter(|l| !l.starts_with('#')) {
                let mut parts = line.splitn(4, ':');
                let (Some(weight), Some(mime), Some(glob)) = (parts.next(), parts.next(), parts.next()) else { continue };
                let case_sensitive = parts.next().is_some_and(|flags| flags.split(',').any(|f| f == "cs"));
                let Ok(weight) = weight.parse::<u32>() else { continue };
                let (name, glob) = if case_sensitive { (&name, glob.to_owned()) } else { (&lower, glob.to_lowercase()) };
                let matches = match glob.strip_prefix('*') {
                    Some(suffix) if !suffix.contains(['*', '?', '[']) => name.ends_with(suffix),
                    Some(_) => false,
                    None => !glob.contains(['*', '?', '[']) && *name == glob,
                };
                if matches && best.as_ref().is_none_or(|(w, len, _)| (weight, glob.len()) > (*w, *len)) {
                    best = Some((weight, glob.len(), mime.to_owned()));
                }
            }
        }
        best.map(|(.., mime)| mime)
    }

    /// The `mimeapps.list` files, highest precedence first.
    fn lists(&self) -> Vec<PathBuf> {
        let in_dir = |dir: PathBuf| {
            let names = self.desktops.iter().map(|d| format!("{d}-mimeapps.list")).chain(["mimeapps.list".to_owned()]);
            names.map(|n| dir.join(n)).collect::<Vec<_>>()
        };
        let config = self.config.iter().cloned().flat_map(in_dir);
        let data = self.data.iter().map(|d| d.join("applications")).flat_map(in_dir);
        config.chain(data).collect()
    }

    /// The app that opens files of type `mime`: the first of the candidates that's installed and usable. What a
    /// person chose comes first, whatever they removed; then what's associated and not removed; then what
    /// `mimeinfo.cache` says the installed apps declare.
    pub fn default_app(&self, mime: &str) -> Option<(PathBuf, Entry)> {
        let files: Vec<Vec<Group>> =
            self.lists().iter().filter_map(|f| std::fs::read_to_string(f).ok()).map(|text| groups(&text)).collect();
        let ids_of = |files: &[Vec<Group>], group: &str| -> Vec<String> {
            let keys = files.iter().flatten().filter(|g| g.name == group).flat_map(|g| &g.keys);
            keys.filter(|(k, _)| k == mime).flat_map(|(_, v)| apps(v)).collect()
        };
        let removed = ids_of(&files, "Removed Associations");
        let caches: Vec<Vec<Group>> = self
            .data
            .iter()
            .filter_map(|d| std::fs::read_to_string(d.join("applications/mimeinfo.cache")).ok())
            .map(|text| groups(&text))
            .collect();
        let associated = ids_of(&files, "Added Associations").into_iter().chain(ids_of(&caches, "MIME Cache"));
        let candidates = ids_of(&files, "Default Applications").into_iter().chain(associated.filter(|id| !removed.contains(id)));
        candidates.into_iter().find_map(|id| self.app(&id))
    }

    /// The installed app whose desktop file id is `id`, if it's one to run: `a-b.desktop` may be `a/b.desktop`.
    fn app(&self, id: &str) -> Option<(PathBuf, Entry)> {
        let dashes = id.matches('-').count();
        for dir in &self.data {
            for slashes in 0..=dashes {
                let file = dir.join("applications").join(id.replacen('-', "/", slashes));
                let Ok(text) = std::fs::read_to_string(&file) else { continue };
                let entry = Entry::parse(&text).filter(|e| self.usable(e))?;
                return Some((file, entry));
            }
        }
        None
    }

    /// An application, not hidden (deleted), whose `TryExec` is there.
    fn usable(&self, entry: &Entry) -> bool {
        entry.application && !entry.hidden && entry.try_exec.as_ref().is_none_or(|exe| self.installed(exe))
    }

    fn installed(&self, exe: &str) -> bool {
        match Path::new(exe).is_absolute() {
            true => Path::new(exe).is_file(),
            false => self.path.iter().any(|dir| dir.join(exe).is_file()),
        }
    }
}

/// A `[Group]` and its `key=value` lines.
struct Group {
    name: String,
    keys: Vec<(String, String)>,
}

/// The ids in a `;`-separated list.
fn apps(value: &str) -> impl Iterator<Item = String> {
    value.split(';').filter(|id| !id.is_empty()).map(str::to_owned)
}

/// A file's groups, in order; comments and blank lines left out.
fn groups(text: &str) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            groups.push(Group { name: name.to_owned(), keys: Vec::new() });
        } else if let (Some(group), Some((key, value))) = (groups.last_mut(), line.split_once('=')) {
            group.keys.push((key.trim().to_owned(), value.trim().to_owned()));
        }
    }
    groups
}

/// What of an app's `[Desktop Entry]` matters here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    application: bool,
    hidden: bool,
    terminal: bool,
    exec: String,
    try_exec: Option<String>,
    name: String,
    icon: Option<String>,
    mime: Vec<String>,
    protocols: Vec<String>,
}

impl Entry {
    /// The `[Desktop Entry]` group of a desktop file; none if it has no `Exec`.
    pub fn parse(text: &str) -> Option<Self> {
        let all = groups(text);
        let keys = &all.iter().find(|g| g.name == "Desktop Entry")?.keys;
        let get = |key: &str| keys.iter().find(|(k, _)| k == key).map(|(_, v)| unescape(v));
        let list =
            |key: &str| get(key).map(|v| v.split([';', ',']).filter(|s| !s.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
        let truth = |key: &str| get(key).is_some_and(|v| v == "true");
        Some(Self {
            application: get("Type").is_some_and(|t| t == "Application"),
            hidden: truth("Hidden"),
            terminal: truth("Terminal"),
            exec: get("Exec")?,
            try_exec: get("TryExec").filter(|t| !t.is_empty()),
            name: get("Name").unwrap_or_default(),
            icon: get("Icon").filter(|i| !i.is_empty()),
            mime: list("MimeType"),
            protocols: list("X-KDE-Protocols"),
        })
    }

    /// Whether it can be given an `http` link: it declares `http`, and runs without a terminal.
    pub fn takes_links(&self) -> bool {
        let declares = self.mime.iter().any(|m| m.eq_ignore_ascii_case("x-scheme-handler/http"))
            || self.protocols.iter().any(|p| p.eq_ignore_ascii_case("http"));
        declares && !self.terminal
    }

    /// Its `Exec` as an argv with `%u` where the link goes; none if there's no place for a link or the line isn't one.
    /// The other field codes are filled as the spec says (`%i`, `%c`, `%k`) or dropped (`%f`, `%F`, the deprecated).
    pub fn command(&self, file: &Path) -> Option<Vec<String>> {
        let escaped = |text: &str| text.replace('%', "%%");
        let mut url = false;
        let mut argv = Vec::new();
        for token in split_exec(&self.exec)? {
            if token == "%i" {
                if let Some(icon) = &self.icon {
                    argv.extend(["--icon".to_owned(), escaped(icon)]);
                }
                continue;
            }
            let (mut arg, mut dropped) = (String::new(), false);
            let mut chars = token.chars();
            while let Some(c) = chars.next() {
                if c != '%' {
                    arg.push(c);
                    continue;
                }
                match chars.next()? {
                    '%' => arg.push_str("%%"),
                    'u' | 'U' => {
                        url = true;
                        arg.push_str("%u");
                    }
                    'f' | 'F' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' | 'i' => dropped = true,
                    'c' => arg.push_str(&escaped(&self.name)),
                    'k' => arg.push_str(&escaped(&file.to_string_lossy())),
                    _ => return None,
                }
            }
            if !(dropped && arg.is_empty()) {
                argv.push(arg);
            }
        }
        (url && !argv.is_empty()).then_some(argv)
    }
}

/// A string value's escapes: `\s` a space, `\n`, `\t`, `\r`, `\\`; any other backslash stays.
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// An `Exec` line's arguments: split at spaces outside double quotes, in which a backslash escapes `"`, `` ` ``, `$`
/// and `\`. None for a quote left open.
fn split_exec(line: &str) -> Option<Vec<String>> {
    let (mut args, mut arg, mut started, mut quoted) = (Vec::new(), String::new(), false, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', _) => {
                quoted = !quoted;
                started = true;
            }
            ('\\', true) => match chars.next()? {
                escaped @ ('"' | '`' | '$' | '\\') => arg.push(escaped),
                other => {
                    arg.push('\\');
                    arg.push(other);
                }
            },
            (' ' | '\t', false) => {
                if started {
                    args.push(std::mem::take(&mut arg));
                    started = false;
                }
            }
            (c, _) => {
                arg.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if started {
        args.push(arg);
    }
    Some(args)
}

/// `command` with the link in: `%u` is it, `%%` a percent sign. The link is put in, never read again.
fn fill(command: &[String], url: &str) -> Vec<String> {
    command
        .iter()
        .map(|arg| {
            let mut out = String::new();
            let mut chars = arg.chars().peekable();
            while let Some(c) = chars.next() {
                match (c, chars.peek()) {
                    ('%', Some('u')) => {
                        chars.next();
                        out.push_str(url);
                    }
                    ('%', Some('%')) => {
                        chars.next();
                        out.push('%');
                    }
                    _ => out.push(c),
                }
            }
            out
        })
        .collect()
}

/// Variables that are Phantom's, or its launch's: a player is no part of either.
fn is_ours(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    ["PHANTOM_", "RUNE_", "LISTEN_", "XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID", "NOTIFY_SOCKET"].iter().any(|p| name.starts_with(p))
}

/// Takes `command` out of Phantom: its own process group, no standard streams, in `/`, and none of `vars` that are
/// ours.
fn detach(command: &mut Command, vars: impl IntoIterator<Item = OsString>) {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir("/").process_group(0);
    for var in vars.into_iter().filter(|v| is_ours(v)) {
        command.env_remove(var);
    }
}

fn start(player: &Player, url: &StreamUrl) -> Result<(), String> {
    let argv = fill(&player.command, url.as_str());
    let (program, args) = argv.split_first().ok_or("an empty Exec")?;
    let mut command = Command::new(program);
    command.args(args);
    detach(&mut command, std::env::vars_os().map(|(name, _)| name));
    // Never the link in a reason: it's the way in to the file.
    let mut child = command.spawn().map_err(|e| format!("{program}: {e}"))?;
    // The player outlives Phantom, but while Phantom runs it's waited for, so it never lingers as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
#[path = "freedesktop/tests.rs"]
mod tests;

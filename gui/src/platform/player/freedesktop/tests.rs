//! The Linux players over fake `.desktop` files, `mimeapps.list` and MIME globs in temp dirs, with the real
//! entries of the players Open meets (trimmed to the keys that matter). No player is started but a script that
//! writes down how it was run.

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::*;

const URL: &str = "http://127.0.0.1:51414/0a1b2c/A%20film.mkv";

// What the upstreams ship, as read from their repositories (the MIME lists trimmed to what shows the point).
const VLC: &str = "[Desktop Entry]\nVersion=1.0\nExec=/usr/bin/vlc --started-from-file %U\nTryExec=/usr/bin/vlc\nIcon=vlc\nTerminal=false\nType=Application\nName=VLC media player\nMimeType=video/x-matroska;video/mp4;x-scheme-handler/mms;x-scheme-handler/rtsp;x-scheme-handler/icy;\nX-KDE-Protocols=ftp,http,https,mms,rtmp,rtsp,sftp,smb\n";
const MPV: &str = "[Desktop Entry]\nType=Application\nName=mpv Media Player\nIcon=mpv\nTryExec=mpv\nExec=mpv --player-operation-mode=pseudo-gui -- %U\nTerminal=false\nMimeType=video/x-matroska;video/mp4;application/x-cue;\nX-KDE-Protocols=appending,file,ftp,hls,http,https,mms,mpv,rist,rtmp,rtmps,rtmpt,rtmpts,rtp,rtsp,rtsps,sftp,smb,srt,srtp,webdav,webdavs\n";
const CELLULOID: &str = "[Desktop Entry]\nVersion=1.0\nName=Celluloid\nExec=celluloid %U\nIcon=io.github.celluloid_player.Celluloid\nTerminal=false\nType=Application\nDBusActivatable=true\nMimeType=video/x-matroska;video/mp4;x-scheme-handler/mms;x-scheme-handler/mmsh;x-scheme-handler/rtmp;x-scheme-handler/rtp;x-scheme-handler/rtsp;\nX-KDE-Protocols=ftp,http,https,mms,rtmp,rtsp,sftp,smb\n";
const TOTEM: &str = "[Desktop Entry]\nName=Videos\nExec=totem %U\nTerminal=false\nType=Application\nMimeType=video/x-matroska;video/mp4;x-scheme-handler/pnm;x-scheme-handler/mms;x-scheme-handler/net;x-scheme-handler/rtp;x-scheme-handler/rtmp;x-scheme-handler/rtsp;x-scheme-handler/mmsh;x-scheme-handler/uvox;x-scheme-handler/icy;x-scheme-handler/icyx;\n";
const SHOWTIME: &str = "[Desktop Entry]\nName=Video Player\nExec=showtime %U\nTerminal=false\nType=Application\nMimeType=video/x-matroska;video/mp4;video/webm;\n";
const HARUNA: &str = "[Desktop Entry]\nName=Haruna\nExec=haruna %U\nIcon=haruna\nType=Application\nTerminal=false\nMimeType=video/x-matroska;video/mp4;x-scheme-handler/mms;x-scheme-handler/rtmp;x-scheme-handler/rtsp;x-scheme-handler/srt;\nX-KDE-Protocols=ftp,http,https,mms,rtmp,rtsp,sftp,srt\n";
// Flatpak's export: its own Exec, and no X-KDE-Protocols.
const FLATPAK_VLC: &str = "[Desktop Entry]\nName=VLC\nExec=/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=vlc --file-forwarding org.videolan.VLC --started-from-file @@u %U @@\nType=Application\nTerminal=false\nMimeType=video/x-matroska;x-scheme-handler/http;x-scheme-handler/https;\n";
const EDITOR: &str = "[Desktop Entry]\nName=Text Editor\nExec=gedit %U\nType=Application\nMimeType=text/plain;video/x-matroska;\n";

/// A machine's data and config folders in a temp dir.
struct World {
    dir: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self { dir: tempfile::tempdir().unwrap() };
        world.write("share/mime/globs2", "# Generated\n50:video/x-matroska:*.mkv\n50:video/mp4:*.mp4\n50:text/plain:*.txt\n50:application/gzip:*.gz\n80:application/x-compressed-tar:*.tar.gz\n");
        world
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.path(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// An installed app.
    fn app(&self, id: &str, text: &str) {
        self.write(&format!("share/applications/{id}"), text);
    }

    fn dirs(&self) -> Dirs {
        Dirs {
            config: vec![self.path("config"), self.path("etc")],
            data: vec![self.path("home-share"), self.path("share")],
            desktops: vec![],
            path: vec![],
        }
    }

    /// The player for a file called `name`, as its argv with the link in.
    fn argv(&self, name: &str) -> Option<Vec<String>> {
        self.dirs().default_for(Path::new(name)).map(|p| fill(&p.command, URL))
    }
}

fn words(args: &[&str]) -> Option<Vec<String>> {
    Some(args.iter().map(|a| (*a).to_owned()).collect())
}

/// Each player Open meets, as its default, gets the link or doesn't: by declaring `http`, not by taking `%U`.
#[test]
fn the_players_that_declare_http_are_given_the_link_and_the_others_get_the_file() {
    let accepted = [
        ("vlc.desktop", VLC, words(&["/usr/bin/vlc", "--started-from-file", URL])),
        ("mpv.desktop", MPV, words(&["mpv", "--player-operation-mode=pseudo-gui", "--", URL])),
        ("celluloid.desktop", CELLULOID, words(&["celluloid", URL])),
        ("haruna.desktop", HARUNA, words(&["haruna", URL])),
        (
            "flatpak-vlc.desktop",
            FLATPAK_VLC,
            words(&[
                "/usr/bin/flatpak",
                "run",
                "--branch=stable",
                "--arch=x86_64",
                "--command=vlc",
                "--file-forwarding",
                "org.videolan.VLC",
                "--started-from-file",
                "@@u",
                URL,
                "@@",
            ]),
        ),
        // Declared nowhere: only locations.
        ("totem.desktop", TOTEM, None),
        ("showtime.desktop", SHOWTIME, None),
        ("editor.desktop", EDITOR, None),
    ];
    for (id, text, expected) in accepted {
        let world = World::new();
        // Their programs are on this machine: no TryExec to fail.
        let text: String = text.lines().filter(|l| !l.starts_with("TryExec=")).map(|l| format!("{l}\n")).collect();
        world.app(id, &text);
        world.write("config/mimeapps.list", &format!("[Default Applications]\nvideo/x-matroska={id};\n"));
        let player = world.dirs().default_for(Path::new("A film.mkv")).map(|p| fill(&p.command, URL));
        assert_eq!(player, expected, "{id}");
    }
}

/// A `%U` that no `http` goes with is the case that decides the rule: every app that takes locations has it.
#[test]
fn a_u_alone_is_no_player() {
    let world = World::new();
    world.app("editor.desktop", EDITOR);
    world.write("config/mimeapps.list", "[Default Applications]\nvideo/x-matroska=editor.desktop;\n");
    assert_eq!(world.argv("a.mkv"), None);
}

/// A declared `http` with nowhere to put a link (`%f`) is no player either.
#[test]
fn http_declared_but_no_u_is_no_player() {
    let world = World::new();
    world.app("f.desktop", "[Desktop Entry]\nType=Application\nName=F\nExec=viewer %f\nMimeType=video/x-matroska;x-scheme-handler/http;\n");
    world.write("config/mimeapps.list", "[Default Applications]\nvideo/x-matroska=f.desktop;\n");
    assert_eq!(world.argv("a.mkv"), None);
}

/// `x-scheme-handler/http` in `MimeType` does as `X-KDE-Protocols`; `https` alone doesn't, the link being `http`.
#[test]
fn a_mime_scheme_handler_for_http_counts_and_https_alone_doesnt() {
    let app = |mime: &str, protocols: &str| {
        format!("[Desktop Entry]\nType=Application\nName=P\nExec=p %u\nMimeType=video/x-matroska;{mime}\n{protocols}")
    };
    for (mime, protocols, takes) in [
        ("x-scheme-handler/http;", "", true),
        ("X-Scheme-Handler/HTTP;", "", true),
        ("x-scheme-handler/https;", "", false),
        ("", "X-KDE-Protocols=https,ftp\n", false),
        ("", "X-KDE-Protocols=ftp,HTTP\n", true),
        ("", "X-KDE-Protocols=httpx\n", false),
    ] {
        let world = World::new();
        world.app("p.desktop", &app(mime, protocols));
        world.write("config/mimeapps.list", "[Default Applications]\nvideo/x-matroska=p.desktop;\n");
        assert_eq!(world.argv("a.mkv").is_some(), takes, "{mime} {protocols}");
    }
}

/// An app that runs in a terminal, one that's hidden (deleted) and one whose `TryExec` isn't there can't be given a link.
#[test]
fn a_terminal_app_a_hidden_one_and_a_missing_program_are_no_players() {
    for extra in ["Terminal=true", "Hidden=true", "TryExec=/nonexistent/player", "Type=Link"] {
        let kind = if extra.starts_with("Type=") { "" } else { "Type=Application\n" };
        let world = World::new();
        world.app("p.desktop", &format!("[Desktop Entry]\n{kind}Name=P\nExec=p %u\nX-KDE-Protocols=http\n{extra}\n"));
        world.write("config/mimeapps.list", "[Default Applications]\nvideo/x-matroska=p.desktop;\n");
        assert_eq!(world.argv("a.mkv"), None, "{extra}");
    }
}

/// A `TryExec` that is there is no hindrance: by an absolute path, or on `PATH`.
#[test]
fn a_tryexec_that_is_there_is_fine() {
    let world = World::new();
    world.write("bin/p", "");
    world.app(
        "p.desktop",
        &format!("[Desktop Entry]\nType=Application\nName=P\nExec=p %u\nTryExec={}\nX-KDE-Protocols=http\n", world.path("bin/p").display()),
    );
    world.app("q.desktop", "[Desktop Entry]\nType=Application\nName=Q\nExec=q %u\nTryExec=q\nX-KDE-Protocols=http\n");
    let mut dirs = world.dirs();
    dirs.path = vec![world.path("bin")];
    world.write("config/mimeapps.list", "[Default Applications]\nvideo/x-matroska=p.desktop;\nvideo/mp4=q.desktop;\n");
    assert!(dirs.default_for(Path::new("a.mkv")).is_some());
    assert!(dirs.default_for(Path::new("a.mp4")).is_none(), "q isn't on PATH");
    world.write("bin/q", "");
    assert!(dirs.default_for(Path::new("a.mp4")).is_some());
}

/// The type is the heaviest, then the longest, glob that matches, without regard to case unless the glob says so.
#[test]
fn a_files_type_is_its_names_best_glob() {
    let world = World::new();
    let dirs = world.dirs();
    let mime = |name: &str| dirs.mime_of(Path::new(name));
    assert_eq!(mime("Film.MKV").as_deref(), Some("video/x-matroska"));
    assert_eq!(mime("/srv/a b/film.mp4").as_deref(), Some("video/mp4"));
    assert_eq!(mime("src.tar.gz").as_deref(), Some("application/x-compressed-tar"));
    assert_eq!(mime("src.gz").as_deref(), Some("application/gzip"));
    assert_eq!(mime("film"), None);
    assert_eq!(mime("film.xyz"), None);
    world.write("home-share/mime/globs2", "90:video/x-special:*.mkv\n60:text/x-readme:README:cs\n");
    assert_eq!(dirs.mime_of(Path::new("a.mkv")).as_deref(), Some("video/x-special"), "the user's own database, heavier");
    assert_eq!(dirs.mime_of(Path::new("README")).as_deref(), Some("text/x-readme"));
    assert_eq!(dirs.mime_of(Path::new("readme")), None, "case-sensitive");
}

/// The default is what a person chose, before what's merely associated, before what an app declares; a chosen app
/// that isn't installed gives way to the next; a removed association is never the default.
#[test]
fn the_default_app_is_chosen_as_the_mime_apps_spec_orders_it() {
    let world = World::new();
    world.app("vlc.desktop", VLC.replace("TryExec=/usr/bin/vlc\n", "").as_str());
    world.app("mpv.desktop", MPV.replace("TryExec=mpv\n", "").as_str());
    world.app("celluloid.desktop", CELLULOID);
    let program = |world: &World| world.argv("a.mkv").map(|argv| argv[0].clone());
    // Only what apps declare: the cache says vlc first.
    world.write("share/applications/mimeinfo.cache", "[MIME Cache]\nvideo/x-matroska=vlc.desktop;mpv.desktop;\n");
    assert_eq!(program(&world).as_deref(), Some("/usr/bin/vlc"));
    // Added by hand comes before the cache.
    world.write("config/mimeapps.list", "[Added Associations]\nvideo/x-matroska=celluloid.desktop;\n");
    assert_eq!(program(&world).as_deref(), Some("celluloid"));
    // Removed, it goes to the next.
    world.write("config/mimeapps.list", "[Added Associations]\nvideo/x-matroska=celluloid.desktop;\n[Removed Associations]\nvideo/x-matroska=celluloid.desktop;vlc.desktop;\n");
    assert_eq!(program(&world).as_deref(), Some("mpv"));
    // A chosen default is first, even where something removed it elsewhere; the choice of an app that isn't there gives way.
    world.write(
        "config/mimeapps.list",
        "[Default Applications]\nvideo/x-matroska=gone.desktop;mpv.desktop;\n[Removed Associations]\nvideo/x-matroska=mpv.desktop;\n",
    );
    assert_eq!(program(&world).as_deref(), Some("mpv"));
    // The user's file before the system's.
    world.write("etc/mimeapps.list", "[Default Applications]\nvideo/x-matroska=vlc.desktop;\n");
    assert_eq!(program(&world).as_deref(), Some("mpv"));
    // The desktop's own file before the plain one.
    world.write("config/gnome-mimeapps.list", "[Default Applications]\nvideo/x-matroska=celluloid.desktop;\n");
    let mut dirs = world.dirs();
    dirs.desktops = vec!["ubuntu".into(), "gnome".into()];
    assert_eq!(dirs.default_for(Path::new("a.mkv")).map(|p| p.command[0].clone()).as_deref(), Some("celluloid"));
    // Another type has none.
    assert_eq!(dirs.default_for(Path::new("a.mp4")).map(|_| ()), None);
}

/// A desktop file id with a dash may be in a folder (`kde-haruna.desktop` is `kde/haruna.desktop`).
#[test]
fn an_id_with_a_dash_may_be_a_file_in_a_folder() {
    let world = World::new();
    world.write("share/applications/kde/p.desktop", "[Desktop Entry]\nType=Application\nName=P\nExec=p %u\nX-KDE-Protocols=http\n");
    world.write("config/mimeapps.list", "[Default Applications]\nvideo/x-matroska=kde-p.desktop;\n");
    assert_eq!(world.argv("a.mkv"), words(&["p", URL]));
}

/// `Exec` as the spec reads it: quotes, escapes, `%%`, the field codes of an app and the file ones dropped.
#[test]
fn exec_is_parsed_as_the_desktop_entry_spec_has_it() {
    let argv = |exec: &str| {
        let text = format!("[Desktop Entry]\nType=Application\nName=My 100% Player\nIcon=pic\nExec={exec}\n");
        Entry::parse(&text).unwrap().command(Path::new("/usr/share/applications/p.desktop")).map(|c| fill(&c, URL))
    };
    assert_eq!(argv(r#""/opt/My Player/p" --name "a \"b\" \\\\ \$" %u"#), words(&["/opt/My Player/p", "--name", r#"a "b" \ $"#, URL]));
    assert_eq!(argv("p %f %F %u %d %n"), words(&["p", URL]));
    assert_eq!(argv("p --x=%u"), words(&["p", &format!("--x={URL}")]));
    assert_eq!(argv("p %U"), words(&["p", URL]));
    assert_eq!(
        argv("p 100%% %i %c %k %u"),
        words(&["p", "100%", "--icon", "pic", "My 100% Player", "/usr/share/applications/p.desktop", URL])
    );
    assert_eq!(argv(r#"p "" %u"#), words(&["p", "", URL]), "an empty argument stays");
    assert_eq!(argv("p"), None, "nowhere to put a link");
    assert_eq!(argv("p %z %u"), None, "an unknown field code");
    assert_eq!(argv(r#"p "a %u"#), None, "a quote left open");
    assert_eq!(argv("p %"), None);
    // A shell's characters are only characters.
    assert_eq!(argv("p ; rm -rf ~ $(x) `y` && %u"), words(&["p", ";", "rm", "-rf", "~", "$(x)", "`y`", "&&", URL]));
}

/// The link is put in once and never read for codes: its own `%20` and `%u` stay.
#[test]
fn a_link_with_percent_in_it_is_put_in_as_it_is() {
    let command = vec!["p".to_owned(), "100%%".to_owned(), "%u".to_owned()];
    assert_eq!(fill(&command, "http://h/%u/%%/%20"), ["p", "100%", "http://h/%u/%%/%20"]);
}

/// Wait for `path` to hold something, up to 20 s.
fn read_when_written(path: &Path) -> String {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        match std::fs::read_to_string(path) {
            Ok(text) if !text.is_empty() => return text,
            _ if Instant::now() > until => panic!("{} never written", path.display()),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// The player is run by argv with the link as one argument, in a process group of its own, with no standard streams, no
/// Phantom variables and no handle of Phantom's.
#[test]
fn a_player_is_run_by_argv_alone_with_nothing_of_phantoms() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("player.sh");
    let out = dir.path().join("out");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n{{ echo \"args=$#\"; echo \"first=$1\"; echo \"second=$2\"; echo \"group=$(cut -d' ' -f5 /proc/$$/stat) self=$$\"; \
             echo \"phantom=$(env | grep -c '^PHANTOM_\\|^RUNE_\\|^LISTEN_')\"; echo \"pwd=$(pwd)\"; \
             echo \"handles=$(ls -l /proc/$$/fd | grep -c held)\"; echo \"streams=$(readlink /proc/$$/fd/0) $(readlink /proc/$$/fd/2)\"; }} > {0}.tmp; mv {0}.tmp {0}\n",
            out.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A file of Phantom's, open while the player runs.
    let _held = std::fs::File::create(dir.path().join("held")).unwrap();
    let player = Player {
        kind: Kind::Http,
        app: PathBuf::from("p.desktop"),
        command: vec![script.display().to_string(), "a b; touch pwned".into(), "%u".into()],
    };
    let mut command = Command::new(&script);
    command.args(fill(&player.command, URL).split_off(1));
    // The launch's variables, as Phantom would have: ours are taken out, the rest stay.
    command.env("PHANTOM_DATA_DIR", "/x").env("RUNE_X", "1").env("LISTEN_FDS", "3").env("KEEP", "1");
    let ours = ["PHANTOM_DATA_DIR", "RUNE_X", "LISTEN_FDS", "KEEP"].map(OsString::from);
    detach(&mut command, std::env::vars_os().map(|(name, _)| name).chain(ours));
    command.spawn().unwrap().wait().unwrap();
    let said = read_when_written(&out);
    assert!(said.contains("args=2"), "{said}");
    assert!(said.contains("first=a b; touch pwned"), "{said}");
    assert!(said.contains(&format!("second={URL}")), "{said}");
    assert!(said.contains("phantom=0"), "{said}");
    assert!(said.contains("pwd=/\n"), "{said}");
    assert!(!dir.path().join("pwned").exists());
    let group = said.lines().find(|l| l.starts_with("group=")).unwrap();
    let (group_id, own_id) = group.trim_start_matches("group=").split_once(" self=").unwrap();
    assert_eq!(group_id, own_id, "its own process group");
    assert!(said.contains("handles=0"), "a file Phantom has open is not the player's: {said}");
    assert!(said.contains("streams=/dev/null /dev/null"), "stdin and stderr are /dev/null: {said}");
    // And the real start: the same script through `start`, with the link.
    std::fs::remove_file(&out).unwrap();
    start(&player, &StreamUrl::new(URL.into())).unwrap();
    let said = read_when_written(&out);
    assert!(said.contains(&format!("second={URL}")) && said.contains("phantom=0"), "{said}");
}

/// A program that isn't there, or no program, is a failure Open answers by opening the file.
#[test]
fn a_player_that_cant_start_is_a_failure_that_keeps_the_link_to_itself() {
    let url = StreamUrl::new(URL.into());
    let gone = Player { kind: Kind::Http, app: PathBuf::from("p.desktop"), command: vec!["/nonexistent/player".into(), "%u".into()] };
    let why = start(&gone, &url).unwrap_err();
    assert!(why.starts_with("/nonexistent/player: "), "{why}");
    assert!(!why.contains("127.0.0.1"), "{why}");
    let none = Player { command: vec![], ..gone };
    assert!(start(&none, &url).is_err());
}

/// Which variables are Phantom's, or its launch's.
#[test]
fn phantoms_and_its_launchs_variables_are_ours() {
    for ours in [
        "PHANTOM_DATA_DIR",
        "PHANTOM_DOWNLOAD_DIR",
        "RUNE_LINUX_FRAME",
        "LISTEN_FDS",
        "LISTEN_PID",
        "NOTIFY_SOCKET",
        "XDG_ACTIVATION_TOKEN",
        "DESKTOP_STARTUP_ID",
    ] {
        assert!(is_ours(OsStr::new(ours)), "{ours}");
    }
    for theirs in ["PATH", "HOME", "DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "XDG_DATA_DIRS"] {
        assert!(!is_ours(OsStr::new(theirs)), "{theirs}");
    }
}

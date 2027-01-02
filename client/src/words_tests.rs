//! The words a connection that fails shows, pinned (#780): the CLI's error and the app's hover over
//! "Disconnected" or "An older Phantom service won't stop", each from a real cause on a real
//! socket in a temp data dir. The CLI prints `Error: ` and the same words; the hover makes them a
//! sentence.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use proto::files::socket_path;
use proto::platform::testing::Listener;
use proto::{Request, Response};

use super::*;
use crate::connection::{Event, Lost, Step, TellRefusal, decide};
use crate::display::connection_why;

/// The hover once the system couldn't end the service.
const CANT_END: &str = if cfg!(target_os = "macos") {
    "Couldn't stop it. Restart your Mac, then press Try again"
} else {
    "Couldn't stop it. Restart your computer, then press Try again"
};

/// The system's words for a file that isn't there.
const NO_FILE: &str =
    if cfg!(windows) { "The system cannot find the file specified. (os error 2)" } else { "No such file or directory (os error 2)" };

/// The system's words for a file with nothing it can run, as this test writes one.
const NOT_RUN: &str = if cfg!(windows) { "%1 is not a valid Win32 application. (os error 193)" } else { "Permission denied (os error 13)" };

/// The hover over the status bar once `what` is seen while connecting: lost, with why.
fn lost_with(what: Observed) -> String {
    let state = decide(&State::Connecting, &Event::Observed { what, at: Instant::now() }).unwrap();
    assert!(matches!(state, State::Lost { .. }), "{state:?}");
    connection_why(&state).unwrap().to_string()
}

/// Answers every hello on the socket as `build`.
fn serve(build: &'static str) {
    let listener = Listener::bind(&socket_path()).unwrap();
    std::thread::spawn(move || {
        loop {
            let stream = listener.accept().unwrap();
            std::thread::spawn(move || {
                let mut writer = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines() {
                    let Ok(Request::Hello) = serde_json::from_str::<Request>(&line.unwrap()) else { break };
                    let hello = Response::Hello { build_id: build.into(), service_version: "x".into() };
                    writeln!(writer, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
                }
            });
        }
    });
}

fn set_data_dir(dir: &Path) {
    // SAFETY: the only test of this process's environment (a test of its own per nextest).
    unsafe { std::env::set_var("PHANTOM_DATA_DIR", dir) };
}

#[test]
fn each_way_a_connection_fails_says_why() {
    for (state, said) in [
        (Lost::OldDidNotStop, "The old service didn't stop"),
        (Lost::NotAnswering, "The Phantom service isn't answering"),
        (Lost::DidNotStart, "The service didn't start; see service.log in the data dir"),
        (Lost::StoppedEarly, "The service stopped right after it started; see service.log in the data dir"),
        (Lost::Taken, "A service of another build started instead"),
        (Lost::StillRunning, "A Phantom service of another build is still running: it didn't stop when asked, nor when told to quit. End phantom-service, then try again"),
        (Lost::Outdated, "Phantom was updated: restart the app"),
    ]
    .map(|(why, said)| (State::Lost { why, retry_at: Instant::now() }, said))
    .into_iter()
    .chain([
        (State::Outdated, "Phantom was updated: restart the app"),
        (State::Stuck { refused: None, cant_end: Some(Cant::End) }, CANT_END),
        (State::Silent { look_at: Instant::now(), cant_end: Some(Cant::End) }, CANT_END),
        // Restarting the computer is only for what the system can't end: anything else says what it is.
        (
            State::Silent { look_at: Instant::now(), cant_end: Some(Cant::Tell(TellRefusal::AnotherUser { pid: 7 })) },
            "Couldn't stop it: the service's socket belongs to another user's process (7)",
        ),
        (
            State::Stuck { refused: None, cant_end: Some(Cant::Changing("/A/phantom-service".into())) },
            "Couldn't stop it: /A/phantom-service is changing",
        ),
    ]) {
        assert_eq!(connection_why(&state).as_ref().map(crate::display::Sentence::as_str), Some(said), "{state:?}");
    }
    // Their own words and the button beside them say it all.
    assert_eq!(connection_why(&State::Stuck { refused: None, cant_end: None }), None);
    assert_eq!(connection_why(&State::Silent { look_at: Instant::now(), cant_end: None }), None);
}

/// One test: the environment and our build's id are the process's, so the causes come in turn, the
/// one that needs our build unread first.
#[test]
fn each_cause_on_the_socket_says_why() {
    let dir = std::env::temp_dir().join(format!("phantom-words-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    set_data_dir(&data);
    let exe = dir.join("phantom-service");
    let mut socket = Socket::new(&exe);

    // Our own build can't be read: the CLI's error, and the hover.
    let missing = format!("can't read {}: {NO_FILE}", exe.display());
    let cli = Client::connect_or_spawn(&exe).err().expect("no service to reach");
    assert_eq!(cli.to_string(), missing);
    assert_eq!(format!("{cli:#}"), missing);
    assert_eq!(lost_with(socket.run(&Do::Hello)), display::sentence(&missing));

    std::fs::write(&exe, "ours").unwrap();
    // Nobody may run it.
    #[cfg(unix)]
    std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let ours = proto::files::exe_id(&exe).unwrap();

    // The data dir's lock can't be read (root reads it anyway).
    // Windows has no such rights to take from a file.
    // SAFETY: geteuid has no preconditions.
    #[cfg(unix)]
    if unsafe { libc::geteuid() } != 0 {
        use std::os::unix::fs::PermissionsExt;
        let lock = proto::files::lock_path();
        std::fs::write(&lock, "").unwrap();
        std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(lost_with(socket.run(&Do::Hello)), format!("Can't read {}: Permission denied (os error 13)", lock.display()));
        std::fs::remove_file(&lock).unwrap();
    }

    // Starting it fails: it can't be run, or the data dir can't be made.
    assert_eq!(lost_with(socket.run(&Do::Spawn)), format!("Failed to start {}: {NOT_RUN}", exe.display()));
    let file = dir.join("a-file");
    std::fs::write(&file, "").unwrap();
    set_data_dir(&file.join("data"));
    let no_dir = std::fs::create_dir_all(file.join("data")).unwrap_err();
    assert_eq!(lost_with(socket.run(&Do::Spawn)), no_dir.to_string());
    set_data_dir(&data);

    serve("another");
    // `phantom stop` meets another build (it says only "service is not running").
    let other = Client::connect_to_build_of(&exe).err().expect("another build");
    assert_eq!(other.to_string(), format!("the running service is build another; this Phantom starts build {ours}"));

    // Told to quit, the process on the socket isn't a phantom-service: this test is.
    let at = Instant::now();
    let telling = State::Terminating { deadline: at + connection::TERMINATE_WITHIN, step: Step::Act };
    let what = socket.run(&Do::Signal { force: false });
    let stuck = decide(&telling, &Event::Observed { what, at }).unwrap();
    assert!(matches!(stuck, State::Stuck { .. }), "{stuck:?}");
    // The window has a button for it; the technical reason is the CLI's.
    assert_eq!(connection_why(&stuck), None);
    let State::Stuck { refused, .. } = stuck else { unreachable!() };
    let said = Failure::Stuck { refused }.to_string();
    let (start, end) = (
        format!(
            "A Phantom service of another build is still running: it didn't stop when asked, and couldn't be told to quit (the process on the service's socket ({}) is ",
            std::process::id()
        ),
        ", not phantom-service). End phantom-service, then try again",
    );
    assert!(said.starts_with(&start) && said.ends_with(end), "{said}");

    // Our build changes as it's looked at: being installed, or gone.
    std::fs::write(&exe, "changing").unwrap();
    assert_eq!(lost_with(socket.run(&Do::Hello)), format!("{} is changing", exe.display()));
    std::fs::remove_file(&exe).unwrap();
    assert_eq!(lost_with(socket.run(&Do::Hello)), format!("Can't read {}: {NO_FILE}", exe.display()));
    let _ = std::fs::remove_dir_all(&dir);
}

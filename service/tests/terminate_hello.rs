//! A Terminate says hello first on a real socket and is told by the answer: a service that
//! refuses the hello (stopping) or doesn't answer in time is signalled, and one that answers as
//! the build installed since keeps its connection, unsignalled.
//!
//! The service is this test's own binary, copied as `phantom-service` and run as a stand-in
//! (`stand_in`): the real service can't be made to refuse or stay silent on demand.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use client::Socket;
use client::connection::{Build, Do, Observed, World};
use proto::files::socket_path;
use proto::platform::testing::{Listener, wait_until_listening};
use proto::{Refusal, Response};

mod fake;

/// Windows: the window the service is asked to quit through, which the stand-in has too.
#[cfg(windows)]
#[path = "../src/platform/windows/window.rs"]
#[allow(dead_code, reason = "the drives it hears of too")]
mod window;

const SIGTERM: i32 = 15;

/// Waits to be told to quit, and ends as one told is: on Unix by the signal's default action.
fn until_told(waits: impl FnOnce()) {
    waits();
    std::process::exit(SIGTERM);
}

/// Whether `status` is that of a stand-in told to quit.
fn was_told(status: std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    return std::os::unix::process::ExitStatusExt::signal(&status) == Some(SIGTERM);
    #[cfg(windows)]
    return status.code() == Some(SIGTERM);
}

/// What the stand-in does with a hello, from `STAND_IN` (and `STAND_IN_BUILD` for `build`).
#[test]
fn stand_in() {
    let Ok(mode) = std::env::var("STAND_IN") else { return };
    // Before it listens, as the service does.
    #[cfg(windows)]
    let runtime = tokio::runtime::Runtime::new().unwrap();
    #[cfg(windows)]
    let mut quit = runtime.block_on(async { window::Quit::watch().unwrap() });
    let listener = Listener::bind(&socket_path()).unwrap();
    let stream = listener.accept().unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut lines = BufReader::new(stream).lines();
    match mode.as_str() {
        "refuse" => {
            lines.next();
            writeln!(writer, "{}", serde_json::to_string(&Response::Refused(Refusal::Stopping)).unwrap()).unwrap();
        }
        "build" => {
            lines.next();
            let build_id = std::env::var("STAND_IN_BUILD").unwrap();
            let hello = Response::Hello { build_id, service_version: "x".into() };
            writeln!(writer, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
        }
        _ => {} // silent
    }
    #[cfg(unix)]
    until_told(|| std::thread::sleep(Duration::from_secs(60)));
    #[cfg(windows)]
    until_told(|| {
        runtime.block_on(quit.asked());
    });
}

fn start(copy: &std::path::Path, mode: &str, build: &str) -> Child {
    #[cfg(unix)]
    let _ = std::fs::remove_file(socket_path());
    let child = Command::new(copy)
        .args(["stand_in", "--exact", "--nocapture"])
        .env("STAND_IN", mode)
        .env("STAND_IN_BUILD", build)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    wait_until_listening(&socket_path());
    child
}

fn wait_for(mut child: Child) -> std::process::ExitStatus {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < until, "it was never told to quit");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_hello_refused_or_unanswered_is_told_to_quit_and_an_updated_build_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let copy = dir.path().join(proto::platform::SERVICE_EXE);
    std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
    // The client's own build, then the build installed since: only the hash counts.
    let exe = dir.path().join("installed");
    std::fs::write(&exe, "ours").unwrap();

    for mode in ["refuse", "silent"] {
        let mut socket = Socket::new(&exe);
        let child = start(&copy, mode, "");
        assert_eq!(socket.run(&Do::Signal { force: false }), Observed::Signalled, "{mode}");
        assert!(was_told(wait_for(child)), "{mode}: told to quit");
    }

    std::fs::write(&exe, "installed since").unwrap();
    let updated = proto::files::exe_id(&exe).unwrap();
    let mut child = start(&copy, "build", &updated);
    let mut socket = Socket::new(&exe);
    assert_eq!(socket.run(&Do::Signal { force: false }), Observed::Hello { build: Build::Updated });
    assert!(socket.take().is_some(), "its connection is kept");
    assert!(child.try_wait().unwrap().is_none(), "it's still running: not signalled");
    child.kill().unwrap();
    child.wait().unwrap();
}

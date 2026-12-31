//! A Shutdown while the engine's first start is held (a big record, a slow disk) is decided at
//! once (#1308): its connection closes, a hello meets a service that's going, and once the start
//! returns the service stops and exits. Before, it waited unread until the engine was back.
//! The start is held by `undo.json` made a FIFO: the engine's read of it waits for a writer.

#![cfg(unix)] // Windows has no FIFO in a folder to hold the start by; what's decided is the same code there

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use proto::files::socket_path;

mod fake;

#[test]
fn a_shutdown_during_a_held_engine_start_is_decided_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let data = dir.path().join("data");
    let undo = data.join("undo.json");
    let path = std::ffi::CString::new(undo.to_str().unwrap()).unwrap();
    // SAFETY: a valid C string; mkfifo has no other preconditions.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0, "{}", std::io::Error::last_os_error());
    let out = std::fs::File::create(data.join("service.log")).unwrap();
    let mut service = Killed(
        Command::new(env!("CARGO_BIN_EXE_phantom-service"))
            .stdin(Stdio::null())
            .stdout(out.try_clone().unwrap())
            .stderr(out)
            .spawn()
            .unwrap(),
    );
    let until = Instant::now() + Duration::from_secs(15);
    let wait = |what: &str| {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    };
    while !socket_path().exists() {
        wait("the service never bound its socket");
    }

    // The engine's start waits on the FIFO from now until a writer comes: the service is in it.
    let mut asking = UnixStream::connect(socket_path()).unwrap();
    asking.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut line = serde_json::to_vec(&proto::Request::Shutdown).unwrap();
    line.push(b'\n');
    asking.write_all(&line).unwrap();
    let mut rest = Vec::new();
    asking.read_to_end(&mut rest).expect("the Shutdown's connection closed, the engine still starting");

    let mut hello = UnixStream::connect(socket_path()).unwrap();
    let mut line = serde_json::to_vec(&proto::Request::Hello).unwrap();
    line.push(b'\n');
    hello.write_all(&line).unwrap();
    let mut answer = String::new();
    BufReader::new(hello).read_line(&mut answer).unwrap();
    assert!(
        matches!(serde_json::from_str(&answer).unwrap(), proto::Response::Stopping { .. }),
        "a hello meets a service that's going: {answer}"
    );

    // The start goes on: a writer opens the FIFO (once the engine reads it), and closes it empty.
    let writer = loop {
        match std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&undo) {
            Ok(writer) => break writer,
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => wait("the engine's start never read undo.json"),
            Err(e) => panic!("{e}"),
        }
    };
    drop(writer);
    let status = loop {
        if let Some(status) = service.0.try_wait().unwrap() {
            break status;
        }
        wait("the service never exited");
    };
    assert!(status.success(), "{status}");
}

/// The service, killed if the test ends before it exits: a start held for good never ends by itself.
struct Killed(std::process::Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

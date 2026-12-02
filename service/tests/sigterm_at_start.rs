//! A SIGTERM the moment the service's socket appears (a link may tell it to quit as soon as it's
//! on the socket) stops it as any SIGTERM does: handled, never the default action that ends it
//! without its stop.

#![cfg(unix)]

use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use proto::files::socket_path;

mod fake;

#[test]
fn a_sigterm_as_the_socket_appears_is_handled() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let log = dir.path().join("service.log");
    let out = std::fs::File::create(&log).unwrap();
    let mut service = Command::new(env!("CARGO_BIN_EXE_phantom-service"))
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while !socket_path().exists() {
        assert!(Instant::now() < until, "the service never bound its socket");
        std::thread::sleep(Duration::from_micros(200));
    }
    // SAFETY: kill has no memory preconditions; the pid is our child's, not yet waited for.
    assert_eq!(unsafe { libc::kill(service.id() as libc::pid_t, libc::SIGTERM) }, 0);
    let status = service.wait().unwrap();
    assert_eq!(status.signal(), None, "ended by the SIGTERM's default action: {status}");
    assert!(status.success(), "{status}");
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(log.contains("SIGTERM"), "{log}");
}

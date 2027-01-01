//! A SIGTERM the moment the service's socket appears (a link may tell it to quit as soon as it's
//! on the socket) stops it as any SIGTERM does: handled, never the default action that ends it
//! without its stop. On Windows the same of `taskkill`, which asks through the service's window.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use proto::files::socket_path;
use proto::platform::testing::listening;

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
    while !listening(&socket_path()) {
        assert!(Instant::now() < until, "the service never bound its socket");
        std::thread::sleep(Duration::from_micros(200));
    }
    let pid = service.id().to_string();
    let args: &[&str] = if cfg!(windows) { &["taskkill", "/PID", &pid] } else { &["kill", "-TERM", &pid] };
    let told = Command::new(args[0]).args(&args[1..]).output().unwrap();
    assert!(told.status.success(), "{told:?}");
    let status = service.wait().unwrap();
    assert!(status.success(), "ended without its stop: {status}");
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(log.contains(fake::TOLD), "{log}");
}

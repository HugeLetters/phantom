//! The service as `phantom` starts, meets and stops it, each command a process of its own.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use proto::platform::testing::{connect, listening, server_pid, wait_until_listening};

/// A data folder of its own, and the folder its commands are run in.
struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("run-in")).unwrap();
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn socket(&self) -> PathBuf {
        proto::files::socket_in(&self.path("data"))
    }

    /// Runs `phantom` and reads all it prints: that ends only once nothing else holds its output, a service it started say.
    fn phantom(&self, args: &[&str]) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_phantom"))
            .args(args)
            .current_dir(self.path("run-in"))
            .env("PHANTOM_DATA_DIR", self.path("data"))
            .env("PHANTOM_DOWNLOAD_DIR", self.path("downloads"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}\n{}", self.log());
        String::from_utf8(out.stdout).unwrap()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.path("data").join("service.log")).unwrap_or_default()
    }

    /// Waits until no service has the data folder.
    fn exited(&self) {
        let lock = std::fs::File::open(self.path("data").join("service.lock")).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while lock.try_lock().is_err() {
            assert!(Instant::now() < until, "the service never exited: {}", self.log());
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Place {
    /// Leaves no service behind, however the test ended.
    fn drop(&mut self) {
        if listening(&self.socket())
            && let Ok(pid) = server_pid(&self.socket())
        {
            let _ = end(pid);
        }
    }
}

/// Ends a process with no word to it, as a crash would.
fn end(pid: u32) -> Output {
    let pid = pid.to_string();
    let args: &[&str] = if cfg!(windows) { &["taskkill", "/F", "/PID", &pid] } else { &["kill", "-9", &pid] };
    Command::new(args[0]).args(&args[1..]).output().unwrap()
}

#[test]
fn a_command_starts_the_service_and_leaves_it_running_on_its_own() {
    let place = Place::new();
    assert!(place.phantom(&["stop"]).contains("not running"));
    place.phantom(&["list"]);
    // Kept from stopping by itself.
    let _held = connect(&place.socket()).unwrap();
    let pid = server_pid(&place.socket()).unwrap();
    place.phantom(&["list"]);
    assert_eq!(server_pid(&place.socket()).unwrap(), pid, "met, not started again");
    // The folder the command was run in isn't the service's to hold.
    std::fs::rename(place.path("run-in"), place.path("renamed")).unwrap();
    std::fs::create_dir(place.path("run-in")).unwrap();

    place.phantom(&["stop"]);
    place.exited();
    assert!(place.phantom(&["service", "status"]).contains("not running"));
}

#[test]
fn each_data_folder_has_a_service_of_its_own() {
    let (one, other) = (Place::new(), Place::new());
    for place in [&one, &other] {
        place.phantom(&["list"]);
    }
    let _held = [&one, &other].map(|place| connect(&place.socket()).unwrap());
    assert_ne!(server_pid(&one.socket()).unwrap(), server_pid(&other.socket()).unwrap());
    one.phantom(&["stop"]);
    one.exited();
    assert!(!other.phantom(&["service", "status"]).contains("not running"));
}

/// The clients' connections to the one that's gone, still open, don't keep the next from its place.
#[test]
fn a_service_that_was_ended_is_replaced_by_the_next_command() {
    let place = Place::new();
    place.phantom(&["list"]);
    let _held = connect(&place.socket()).unwrap();
    let pid = server_pid(&place.socket()).unwrap();
    let ended = end(pid);
    assert!(ended.status.success(), "{ended:?}");
    place.exited();
    place.phantom(&["list"]);
    let _held_too = connect(&place.socket()).unwrap();
    assert_ne!(server_pid(&place.socket()).unwrap(), pid);
}

/// Started twice at once, by hand say, one serves and the other goes.
#[test]
fn many_commands_at_once_share_one_service() {
    let place = Place::new();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| place.phantom(&["list"]));
        }
    });
    wait_until_listening(&place.socket());
    assert_eq!(place.log().matches("service listening").count(), 1, "{}", place.log());
}

/// A person gets no further than being told, until it's finished there.
#[cfg(windows)]
#[test]
fn a_person_on_windows_is_told_it_isnt_finished() {
    use std::path::Path;
    let dir = tempfile::tempdir().unwrap();
    let service = Path::new(env!("CARGO_BIN_EXE_phantom")).with_file_name(proto::platform::SERVICE_EXE);
    for (program, args) in [(Path::new(env!("CARGO_BIN_EXE_phantom")), &["list"][..]), (&service, &[])] {
        let out = Command::new(program)
            .args(args)
            .env("PHANTOM_DATA_DIR", dir.path().join("data"))
            .env("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"))
            .env_remove("PHANTOM_UNFINISHED_WINDOWS")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("unsupported on Windows"), "{out:?}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "it made files");
    }
}

/// A service that says nothing (#1915): `phantom stop` and `status` say so, where they waited for ever, and end nothing.
#[cfg(unix)]
#[test]
fn a_silent_service_is_said_so() {
    let place = Place::new();
    place.phantom(&["list"]);
    let pid = server_pid(&place.socket()).unwrap().to_string();
    let signal = |signal: &str| assert!(Command::new("kill").args([signal, &pid]).status().unwrap().success());
    signal("-STOP");
    while !Command::new("ps").args(["-o", "state=", "-p", &pid]).output().unwrap().stdout.trim_ascii().starts_with(b"T") {
        std::thread::sleep(Duration::from_millis(5));
    }
    for args in [&["stop"][..], &["service", "status"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_phantom"))
            .args(args)
            .env("PHANTOM_DATA_DIR", place.path("data"))
            .env("PHANTOM_DOWNLOAD_DIR", place.path("downloads"))
            // CI sets it, and the error would end in a stack trace.
            .env("RUST_BACKTRACE", "0")
            .output()
            .unwrap();
        assert!(!out.status.success(), "{args:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        assert_eq!(said, "Error: the Phantom service isn't answering. End phantom-service, then try again\n", "{args:?}");
    }
    signal("-CONT");
    place.phantom(&["stop"]);
    place.exited();
}

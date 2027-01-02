//! Windows: `phantom quit`, which an installer runs before it replaces Phantom's files: the real programs, copied to a folder as
//! they're installed, and replaced there after.
#![cfg(windows)]

use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use proto::platform::testing::{connect, listening, server_pid, wait_until_listening};

const PROGRAMS: [&str; 3] = ["phantom-gui.exe", "phantom-service.exe", "phantom.exe"];

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: *mut std::ffi::c_void) -> i32;
    fn NtResumeProcess(process: *mut std::ffi::c_void) -> i32;
}

/// Phantom installed in a folder of the test's own, with its data beside it.
struct Installed {
    dir: tempfile::TempDir,
}

impl Installed {
    fn new(programs: &[&str]) -> Self {
        let installed = Self { dir: tempfile::tempdir().unwrap() };
        std::fs::create_dir(installed.path("programs")).unwrap();
        // The pipe's name is made from the folder as it's found on disk.
        std::fs::create_dir(installed.path("data")).unwrap();
        for program in programs {
            let built = Path::new(env!("CARGO_BIN_EXE_phantom-gui")).with_file_name(program);
            std::fs::copy(built, installed.program(program)).unwrap();
        }
        installed
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn program(&self, name: &str) -> PathBuf {
        self.path("programs").join(name)
    }

    fn socket(&self) -> PathBuf {
        proto::files::socket_in(&self.path("data"))
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(self.program(program));
        command
            .env("PHANTOM_DATA_DIR", self.path("data"))
            .env("PHANTOM_DOWNLOAD_DIR", self.path("downloads"))
            .env("PHANTOM_UNFINISHED_WINDOWS", "1");
        command
    }

    fn start(&self, program: &str) -> Started {
        Started(self.command(program).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap())
    }

    fn quit(&self, within: &str) -> Output {
        self.command("phantom.exe").args(["quit", "--within", within]).output().unwrap()
    }

    /// Quits, and then does what an installer does.
    fn quit_and_replace(&self) {
        let out = self.quit("60");
        assert!(out.status.success(), "{out:?}\n{}", self.log());
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
        for program in PROGRAMS.map(|name| self.program(name)).iter().filter(|program| program.exists()) {
            std::fs::write(program, "the next version").unwrap_or_else(|e| panic!("{}: {e}", program.display()));
        }
        assert!(!listening(&self.socket()), "a service runs");
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.path("data").join("service.log")).unwrap_or_default()
    }
}

/// Ended with the test, passed or not.
struct Started(Child);

impl Started {
    fn ended_well(&mut self) {
        let status = self.0.try_wait().unwrap();
        assert!(status.is_some_and(|status| status.success()), "{status:?}");
    }

    fn suspend(&self) {
        // SAFETY: a child's open process.
        assert_eq!(unsafe { NtSuspendProcess(self.0.as_raw_handle()) }, 0);
    }

    fn resume(&self) {
        // SAFETY: as above.
        assert_eq!(unsafe { NtResumeProcess(self.0.as_raw_handle()) }, 0);
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The service an app started is ended with the test too, if `quit` failed it.
struct ItsService<'a>(&'a Installed);

impl Drop for ItsService<'_> {
    fn drop(&mut self) {
        if listening(&self.0.socket())
            && let Ok(pid) = server_pid(&self.0.socket())
        {
            let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
        }
    }
}

#[test]
fn with_nothing_running_it_returns_at_once() {
    let installed = Installed::new(&PROGRAMS);
    installed.quit_and_replace();
    assert_eq!(std::fs::read_dir(installed.path("data")).unwrap().count(), 0, "it started something");
}

/// The app is asked first: it starts a service that stops again.
#[test]
fn the_app_and_its_service_quit_and_their_files_can_be_replaced() {
    let installed = Installed::new(&PROGRAMS);
    let mut app = installed.start("phantom-gui.exe");
    let _service = ItsService(&installed);
    wait_until_listening(&installed.socket());
    installed.quit_and_replace();
    app.ended_well();
    let log = installed.log();
    assert!(log.contains("stopped"), "the service was cut short: {log}");
    assert_eq!(log.matches("service listening").count(), 1, "the app started it again: {log}");
}

/// The app alone: where its service can't start, say.
#[test]
fn the_app_alone_quits() {
    let installed = Installed::new(&["phantom-gui.exe", "phantom.exe"]);
    let mut app = installed.start("phantom-gui.exe");
    installed.quit_and_replace();
    app.ended_well();
}

/// A client that holds the service, and a `phantom` that follows it, don't keep it.
#[test]
fn the_service_alone_stops_and_whoever_follows_it_ends() {
    let installed = Installed::new(&PROGRAMS);
    let mut service = installed.start("phantom-service.exe");
    wait_until_listening(&installed.socket());
    let _held = connect(&installed.socket()).unwrap();
    let _follows = Started(installed.command("phantom.exe").arg("keepalive").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    installed.quit_and_replace();
    service.ended_well();
}

/// A service that answers nothing isn't ended by force: it's named, and the files are left to the next try.
#[test]
fn a_service_that_hangs_is_named_once_the_time_is_up() {
    let installed = Installed::new(&PROGRAMS);
    let mut service = installed.start("phantom-service.exe");
    wait_until_listening(&installed.socket());
    let _held = connect(&installed.socket()).unwrap();
    service.suspend();
    let asked = Instant::now();
    let out = installed.quit("2");
    assert!(asked.elapsed() >= Duration::from_secs(2), "it gave up early");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(said.contains(&format!("still running after 2 s: phantom-service.exe (process {})", service.0.id())), "{said}");
    let refused = std::fs::write(installed.program("phantom-service.exe"), "").map_err(|e: io::Error| e.raw_os_error());
    assert!(refused.is_err(), "its file is still in use");

    service.resume();
    installed.quit_and_replace();
    service.ended_well();
}

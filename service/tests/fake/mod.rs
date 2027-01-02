//! A stand-in for a service that's on its way out, for the tests that connect while one stops: it
//! holds the data dir's lock as a service does, and answers on the socket as `answer` says.

// Each test binary uses one of the answers.
#![allow(dead_code)]

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv6Addr, TcpListener};
use std::num::NonZeroU16;
use std::path::Path;
use std::thread;
use std::time::Duration;

use proto::files::socket_path;
use proto::platform::testing::Listener;
use proto::{Request, Response};

/// The data and download dirs in `dir`, for the only test in a binary. A service it starts logs
/// its commands and state changes (`service=debug`) unless `RUST_LOG` says otherwise.
///
/// Keep what it returns until the test ends, declared after the temp dir: on drop it prints
/// `service.log` to stderr, which nextest shows for a failing test and hides for a passing one,
/// before the dir and the log go.
#[must_use = "dropped at once, it prints the log before the test ran"]
pub fn isolate(dir: &Path) -> ServiceLog {
    // SAFETY: each binary holds one test, so nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var("PHANTOM_DATA_DIR", dir.join("data"));
        std::env::set_var("PHANTOM_DOWNLOAD_DIR", dir.join("downloads"));
        if std::env::var_os("RUST_LOG").is_none() {
            std::env::set_var("RUST_LOG", "info,librqbit=warn,librqbit_dht=warn,service=debug");
        }
    }
    std::fs::create_dir_all(dir.join("data")).unwrap();
    ServiceLog(dir.join("data").join("service.log"))
}

/// Prints the service's log when the test is over (see [`isolate`]).
pub struct ServiceLog(std::path::PathBuf);

impl Drop for ServiceLog {
    fn drop(&mut self) {
        if let Ok(log) = std::fs::read_to_string(&self.0) {
            eprintln!("--- service.log ---\n{log}--- end of service.log ---");
        }
    }
}

/// Ports for a test to have its service listen on. They're below the ranges the system gives
/// connections and port-0 listeners (32768 up on Linux, 49152 up on macOS), so none of those takes
/// one while the service isn't listening on it, and no other run of these tests gets them until
/// this is dropped.
pub struct Ports {
    untaken: std::ops::Range<u16>,
    _lock: File,
}

impl Ports {
    /// The first block of 100 that no other process has locked.
    pub fn reserve() -> Self {
        for first in (20_000..30_000u16).step_by(100) {
            let lock = File::create(std::env::temp_dir().join(format!("phantom-test-ports-{first}.lock"))).unwrap();
            if lock.try_lock().is_ok() {
                return Self { untaken: first..first + 100, _lock: lock };
            }
        }
        panic!("every block of test ports is locked");
    }

    /// The block's next port that nothing listens on.
    pub fn take(&mut self) -> NonZeroU16 {
        let port = self.untaken.by_ref().find(|&port| TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).is_ok());
        NonZeroU16::new(port.expect("a free port in the block")).unwrap()
    }
}

/// Waits until the service, told to shut down, is gone, its files closed: it holds the data dir's lock
/// until then. Its connections close sooner, as its stop begins.
pub fn exited() {
    let lock = File::open(proto::files::lock_path()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while lock.try_lock().is_err() {
        assert!(std::time::Instant::now() < deadline, "the service never exited");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the service, told to shut down, is still there for a client to meet: its socket goes last. Windows' pipe goes with the
/// process, so there it's the lock's to say.
pub fn serving() -> bool {
    if cfg!(windows) {
        return File::open(proto::files::lock_path()).is_ok_and(|lock| lock.try_lock().is_err());
    }
    socket_path().exists()
}

/// How the service's log says it was told to quit as a client tells one of another build.
pub const TOLD: &str = if cfg!(windows) { "WM_CLOSE" } else { "SIGTERM" };

/// Suspends process `pid`, or has it run again, and waits until that's so.
#[cfg(unix)]
pub fn suspend(pid: u32, suspended: bool) {
    use std::process::Command;
    let pid = pid.to_string();
    let signal = if suspended { "-STOP" } else { "-CONT" };
    assert!(Command::new("kill").args([signal, &pid]).status().unwrap().success());
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let is = || Command::new("ps").args(["-o", "state=", "-p", &pid]).output().unwrap().stdout.trim_ascii().starts_with(b"T");
    while is() != suspended {
        assert!(std::time::Instant::now() < until, "{signal} never took");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Suspends process `pid`, as Resource Monitor does, or has it run again.
#[cfg(windows)]
pub fn suspend(pid: u32, suspended: bool) {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(process: RawHandle) -> i32;
        fn NtResumeProcess(process: RawHandle) -> i32;
    }
    // SAFETY: takes no pointer.
    let process = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid) };
    assert!(!process.is_null(), "{}", std::io::Error::last_os_error());
    // SAFETY: just opened, and nobody else's.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    // SAFETY: an open process.
    let status = unsafe { if suspended { NtSuspendProcess(process.as_raw_handle()) } else { NtResumeProcess(process.as_raw_handle()) } };
    assert_eq!(status, 0);
}

/// What the fake does with a request.
pub enum Answer {
    /// Closes the connection unanswered, as a service exiting does, `times` times: then it's gone.
    /// More than once, so a client that meets it tries again rather than starting one.
    Close { times: usize },
    /// Answers `Hello` as a service of another build; `Shutdown` removes the socket at once and
    /// keeps the lock for `stopping`, as a build that takes that long to stop.
    OtherBuild { stopping: Duration },
}

/// Serves `answer` until it's done (or for `serving` at most), then removes the socket and lets the
/// lock go after `stopping`.
pub fn service(answer: Answer, serving: Duration) {
    let lock = File::create(proto::files::lock_path()).unwrap();
    lock.try_lock().unwrap();
    let listener = Listener::bind(&socket_path()).unwrap();
    thread::spawn(move || {
        let until = std::time::Instant::now() + serving;
        let (mut stopping, mut closed) = (None, 0);
        while std::time::Instant::now() < until && stopping.is_none() && !matches!(answer, Answer::Close { times } if closed == times) {
            let Some(stream) = listener.accept_by(until).unwrap() else { break };
            let mut writer = stream.try_clone().unwrap();
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                match (&answer, serde_json::from_str::<Request>(&line).unwrap()) {
                    (Answer::Close { .. }, _) => {
                        closed += 1;
                        break;
                    }
                    (Answer::OtherBuild { .. }, Request::Hello) => {
                        let hello = Response::Hello { build_id: "another-build".into(), service_version: "old".into() };
                        writeln!(writer, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
                    }
                    (Answer::OtherBuild { stopping: d }, Request::Shutdown) => {
                        stopping = Some(*d);
                        break;
                    }
                    (_, other) => panic!("unexpected {other:?}"),
                }
            }
        }
        drop(listener);
        // The scenario's own time: longer than a new service waits for the lock.
        thread::sleep(stopping.unwrap_or_default());
        drop(lock);
    });
}

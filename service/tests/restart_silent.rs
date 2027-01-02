//! A service that's silent when a client starts (#1915), here a real one stopped by `SIGSTOP`: the client says so and leaves it
//! alone. The person's Restart service ends that process and no other, and a new service starts.
#![cfg(unix)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use client::connection::{self, Cant, Do, Event, Observed, State, TellRefusal, World};
use client::{Client, Socket};
use proto::files::{data_dir, lock_path, socket_path};

mod fake;

const EXE: &str = env!("CARGO_BIN_EXE_phantom-service");

/// A service a test started, ended with it however the test ends: a suspended one would stay for ever.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl std::ops::Deref for Started {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl std::ops::DerefMut for Started {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

/// The service of `exe`, answering, then suspended.
fn suspended(exe: &Path) -> Started {
    let log = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("service.log")).unwrap();
    let service = Command::new(exe).stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap();
    proto::platform::testing::wait_until_listening(&socket_path());
    let service = Started(service);
    signal(&service, "-STOP");
    service
}

fn signal(service: &Child, signal: &str) {
    fake::suspend(service.id(), signal);
}

/// The connection in `state`, looked after until `done`.
fn until(mut state: State, socket: &mut Socket, done: impl Fn(&State) -> bool) -> State {
    let until = Instant::now() + Duration::from_secs(20);
    while !done(&state) {
        assert!(Instant::now() < until, "still {state:?}");
        let Some(act) = connection::next(&state, socket.now()) else { panic!("nothing more to do in {state:?}") };
        let what = socket.run(&act);
        state = connection::turn(&state, socket, &Event::Observed { what, at: socket.now() });
    }
    state
}

fn connected(state: &State) -> bool {
    matches!(state, State::Connected { .. })
}

fn ended_by_force(service: &mut Child) -> bool {
    std::os::unix::process::ExitStatusExt::signal(&service.wait().unwrap()) == Some(9)
}

#[test]
fn a_silent_service_that_answers_again_is_connected_to_and_never_ended() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let exe = Path::new(EXE);

    // It answers again: connected by itself, and the same process.
    let mut service = suspended(exe);
    let mut socket = Socket::new(exe);
    let silent = connection::settle(State::Connecting, &mut socket);
    assert!(matches!(silent, State::Silent { cant_end: false, .. }), "{silent:?}");
    signal(&service, "-CONT");
    until(silent, &mut socket, connected);
    assert!(service.try_wait().unwrap().is_none(), "nothing was done to it");

    // Silent, then it answers just before the press: it isn't ended.
    drop(socket);
    signal(&service, "-STOP");
    let mut socket = Socket::new(exe);
    assert_eq!(socket.run(&Do::Hello), Observed::Silent);
    signal(&service, "-CONT");
    // Awake once it answers another client, which came after.
    drop(Client::connect().unwrap());
    assert_eq!(socket.run(&Do::End), Observed::Hello { build: connection::Build::Ours });
    assert!(service.try_wait().unwrap().is_none(), "it had woken");
}

#[test]
fn a_silent_service_is_ended_only_by_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let exe = Path::new(EXE);

    // Another data folder's service, suspended as well: whatever is done below, it stays.
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let other = Command::new(exe)
        .env("PHANTOM_DATA_DIR", &elsewhere)
        .env("PHANTOM_DOWNLOAD_DIR", elsewhere.join("downloads"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut other = Started(other);
    let there = Instant::now() + Duration::from_secs(20);
    while !elsewhere.join(lock_path().file_name().unwrap()).exists() {
        assert!(Instant::now() < there, "the other service never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    signal(&other, "-STOP");

    let mut service = suspended(exe);
    let mut socket = Socket::new(exe);
    let silent = connection::settle(State::Connecting, &mut socket);
    assert!(matches!(silent, State::Silent { cant_end: false, .. }), "{silent:?}");
    let pressed = Instant::now();
    let state = connection::turn(&silent, &mut socket, &Event::Command(connection::Command::Restart { at: pressed }));
    until(state, &mut socket, connected);
    eprintln!("connected {:?} after the press", pressed.elapsed());
    assert!(ended_by_force(&mut service));
    // The new one is whole, with the settings the old one left.
    let mut client = socket.take().expect("connected through a hello");
    client.settings().unwrap();
    client.shutdown().unwrap();
    drop(client);
    fake::exited();

    assert!(other.try_wait().unwrap().is_none(), "another data folder's service");
}

#[test]
fn only_the_service_the_client_met_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let exe = Path::new(EXE);

    // The same file by another name isn't a phantom-service: it's left alone, though it holds this data folder.
    let renamed = dir.path().join("not-phantom");
    std::fs::copy(exe, &renamed).unwrap();
    let mut service = suspended(&renamed);
    let mut socket = Socket::new(exe);
    assert_eq!(socket.run(&Do::Hello), Observed::Silent);
    let refused = socket.run(&Do::End);
    assert!(matches!(&refused, Observed::Failed(Cant::Tell(TellRefusal::NotPhantomService { .. }))), "{refused:?}");
    assert!(service.try_wait().unwrap().is_none());

    // It went by itself before the press, and another took its place: the one the connection was to isn't there to be ended, and
    // the new one isn't touched.
    service.kill().unwrap();
    service.wait().unwrap();
    let _ = std::fs::remove_file(socket_path());
    let mut next = suspended(exe);
    assert_eq!(socket.run(&Do::End), Observed::Going { progress: None });
    assert!(next.try_wait().unwrap().is_none(), "the one that came since");
}

/// What `phantom stop` and `phantom service status` meet, which waited for ever: told so, and nothing is ended.
#[test]
fn a_client_that_only_connects_says_it_isnt_answering() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let mut service = suspended(Path::new(EXE));
    let error = Client::connect().err().expect("it's silent");
    assert_eq!(error.to_string(), "the Phantom service isn't answering");
    assert!(service.try_wait().unwrap().is_none());
}

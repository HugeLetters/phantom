//! The connection thread against a stand-in for a service of another build, over a real socket in a
//! temp data dir.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::time::Duration;

use client::connection::{Cant, TellRefusal};
use proto::files::socket_path;
use proto::{Request, Response};

use super::*;

/// The data and download dirs in `dir`, and what the thread would start: any file, as only its hash
/// is ours (it can't be run, so a start fails, which is past what these tests look at).
fn isolate(dir: &std::path::Path) -> std::path::PathBuf {
    // SAFETY: nextest runs each test in a process of its own, so nothing else reads the
    // environment meanwhile.
    unsafe {
        std::env::set_var("PHANTOM_DATA_DIR", dir.join("data"));
        std::env::set_var("PHANTOM_DOWNLOAD_DIR", dir.join("downloads"));
    }
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let ours = dir.join("phantom-service");
    std::fs::write(&ours, "our build").unwrap();
    ours
}

/// Holds the data dir as a service of another build does: answers every `Hello` with a foreign
/// id, and tells `told` when it's asked to shut down, then goes (the socket, then the lock).
fn other_build_service(told: mpsc::Sender<()>) {
    let lock = File::create(proto::files::lock_path()).unwrap();
    lock.try_lock().unwrap();
    let listener = UnixListener::bind(socket_path()).unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let mut writer = stream.try_clone().unwrap();
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                match serde_json::from_str::<Request>(&line).unwrap() {
                    Request::Hello => {
                        let hello = Response::Hello { build_id: "another-build".into(), service_version: "old".into() };
                        let _ = writeln!(writer, "{}", serde_json::to_string(&hello).unwrap());
                    }
                    Request::Shutdown => {
                        std::fs::remove_file(socket_path()).unwrap();
                        drop(lock);
                        let _ = told.send(());
                        return;
                    }
                    other => panic!("unexpected {other:?}"),
                }
            }
        }
    });
}

/// The app's connection thread meets a service of another build: it asks that service to stop, on the
/// connection its hello came through, rather than dropping that connection first and asking
/// nobody (the app stuck on "Restarting the service…" until the deadline, again and again).
#[test]
fn the_link_asks_a_service_of_another_build_to_stop() {
    let dir = tempfile::tempdir().unwrap();
    let ours = isolate(dir.path());

    let (told, shutdown) = mpsc::channel();
    other_build_service(told);
    let service = SocketService::spawn(|| {}, |_| ConnectionThread::new(State::Connecting, Socket::new(&ours)));

    shutdown.recv_timeout(Duration::from_secs(10)).expect("the service of another build was asked to stop");
    drop(service);
}

/// Try again reaches the connection thread: a stuck connection connects anew (and, with nothing on the socket,
/// goes on to start a service).
#[test]
fn try_again_takes_the_link_out_of_stuck() {
    let dir = tempfile::tempdir().unwrap();
    let ours = isolate(dir.path());
    let stuck = State::Stuck { refused: None, cant_end: Some(client::connection::Cant::End) };
    let mut service = SocketService::spawn(|| {}, |_| ConnectionThread::new(stuck.clone(), Socket::new(&ours)));
    let states = |service: &mut SocketService| -> Vec<State> {
        service
            .poll(0.0)
            .into_iter()
            .filter_map(|incoming| match incoming {
                Incoming::Live(Live::Connection(state)) => Some(state),
                Incoming::Live(Live::Snapshot(_)) | Incoming::Answer(_) => None,
            })
            .collect()
    };
    let until = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    while !seen.contains(&stuck) {
        assert!(Instant::now() < until, "the thread never showed stuck: {seen:?}");
        seen.extend(states(&mut service));
        thread::sleep(Duration::from_millis(10));
    }
    service.retry();
    while !seen.iter().skip_while(|s| **s == stuck).any(|s| *s != stuck) {
        assert!(Instant::now() < until, "still stuck after Try again: {seen:?}");
        seen.extend(states(&mut service));
        thread::sleep(Duration::from_millis(10));
    }
}

/// A service that says nothing (#1915): the app is told so, and a command meanwhile fails at once, so it never happens once the
/// service wakes. Restart service reaches the connection thread, which here finds that this test isn't a phantom-service.
#[test]
fn a_silent_service_is_told_of_and_a_command_to_it_fails() {
    let dir = tempfile::tempdir().unwrap();
    let ours = isolate(dir.path());
    let _never_accepts = UnixListener::bind(socket_path()).unwrap();
    let mut service = SocketService::spawn(|| {}, |_| ConnectionThread::new(State::Connecting, Socket::new(&ours)));
    let until = Instant::now() + Duration::from_secs(20);
    let wait = |service: &mut SocketService, done: &dyn Fn(&Incoming) -> bool| {
        while !service.poll(0.0).iter().any(done) {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(10));
        }
    };
    wait(&mut service, &|incoming| matches!(incoming, Incoming::Live(Live::Connection(State::Silent { cant_end: None, .. }))));
    service.command(&[1], TorrentCommand::Pause, Box::new(|_, _, _| ()));
    wait(&mut service, &|incoming| matches!(incoming, Incoming::Answer(_)));
    service.restart();
    wait(&mut service, &|incoming| {
        matches!(
            incoming,
            Incoming::Live(Live::Connection(State::Silent { cant_end: Some(Cant::Tell(TellRefusal::NotPhantomService { .. })), .. }))
        )
    });
}

/// A request refused while the connection is lost says why, as the app's notices show it
/// (pinned: #780).
#[test]
fn a_request_refused_while_lost_says_why() {
    for (why, said) in [
        (Lost::DidNotStart, "the service didn't start; see service.log in the data dir"),
        (Lost::StoppedEarly, "the service stopped right after it started; see service.log in the data dir"),
        (Lost::Outdated, "Phantom was updated: restart the app"),
        (Lost::NotAnswering, "the Phantom service isn't answering"),
        (
            Lost::StillRunning,
            "a Phantom service of another build is still running: it didn't stop when asked, nor when told to quit. End phantom-service, then try again",
        ),
    ] {
        let failure = lost(&why);
        assert_eq!(failure.to_string(), said);
        assert_eq!(format!("{failure:#}"), said);
        assert_eq!(client::display::add_failure(&failure), client::display::sentence(said).as_str());
    }
}

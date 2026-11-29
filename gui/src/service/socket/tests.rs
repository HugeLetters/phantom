//! The link thread against a stand-in for a service of another build, over a real socket in a
//! temp data dir.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::time::Duration;

use proto::{Request, Response, socket_path};

use super::*;

/// Holds the data dir as a service of another build does: answers every `Hello` with a foreign
/// id, and tells `told` when it's asked to shut down, then goes (the socket, then the lock).
fn other_build_service(told: mpsc::Sender<()>) {
    let lock = File::create(proto::lock_path()).unwrap();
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

/// The app's link meets a service of another build: it asks that service to stop, on the
/// connection its hello came through, rather than dropping that connection first and asking
/// nobody (the app stuck on "Restarting the service…" until the deadline, again and again).
#[test]
fn the_link_asks_a_service_of_another_build_to_stop() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: nextest runs each test in a process of its own, so nothing else reads the
    // environment meanwhile.
    unsafe {
        std::env::set_var("PHANTOM_DATA_DIR", dir.path().join("data"));
        std::env::set_var("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"));
    }
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    // What the link would start: any file, as only its hash is ours (it can't be run, so the
    // start that follows fails, which is past what this test looks at).
    let ours = dir.path().join("phantom-service");
    std::fs::write(&ours, "our build").unwrap();

    let (told, shutdown) = mpsc::channel();
    other_build_service(told);
    let service = SocketService::link(|| {}, |_| Link::new(State::Connecting, Socket::new(&ours)));

    shutdown.recv_timeout(Duration::from_secs(10)).expect("the service of another build was asked to stop");
    drop(service);
}

//! A Terminate on a real socket whose target can't be named: the hello still decides, and the
//! target's failure only counts when it's the one to be told.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};

use proto::files::socket_path;
use proto::{Request, Response};

use super::*;
use crate::connection::TellRefusal;
use crate::peer::Error;

/// Answers every hello on the socket with whatever `build` holds (`None`: closes unanswered).
fn serve(build: &Arc<Mutex<Option<String>>>) {
    let listener = UnixListener::bind(socket_path()).unwrap();
    let build = Arc::clone(build);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let build = Arc::clone(&build);
            std::thread::spawn(move || {
                let stream = stream.unwrap();
                let mut writer = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines() {
                    let Ok(Request::Hello) = serde_json::from_str::<Request>(&line.unwrap()) else { break };
                    let Some(build_id) = build.lock().unwrap().clone() else { break };
                    let hello = Response::Hello { build_id, service_version: "x".into() };
                    writeln!(writer, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
                }
            });
        }
    });
}

/// One test: the environment and our build's id are the process's, so cases run in turn.
#[test]
fn a_target_that_cant_be_named_waits_for_the_hello() {
    let dir = std::env::temp_dir().join(format!("phantom-terminate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: the only test of this process's environment (a test of its own per nextest).
    unsafe { std::env::set_var("PHANTOM_DATA_DIR", &dir) };
    let exe = dir.join("phantom-service");
    let write = |bytes: &str| {
        std::fs::write(&exe, bytes).unwrap();
        proto::files::exe_id(&exe).unwrap()
    };
    let ours = write("ours");
    let mut socket = Socket::new(&exe);
    let build = Arc::new(Mutex::new(Some(ours.clone())));
    serve(&build);
    let refused = || Err::<peer::Target, _>(Error::Refused(TellRefusal::UnsupportedHere));

    // Ours: kept, never told, whatever couldn't be named.
    assert_eq!(socket.terminate_target(|_| refused()), Observed::Hello { build: Build::Ours });
    assert!(socket.take().is_some(), "its connection is kept");

    // Another build: told, so the failure counts.
    *build.lock().unwrap() = Some("another".into());
    assert_eq!(socket.terminate_target(|_| refused()), Observed::Failed(Cant::Tell(TellRefusal::UnsupportedHere)));
    // Gone since: as a hello finds it (no lock held).
    assert_eq!(socket.terminate_target(|_| Err(Error::Gone)), Observed::Gone);

    // The build installed since: kept, never told.
    let updated = write("updated");
    *build.lock().unwrap() = Some(updated);
    assert_eq!(socket.terminate_target(|_| refused()), Observed::Hello { build: Build::Updated });
    assert!(socket.take().is_some(), "its connection is kept");

    // A build being installed (neither ours nor the one answering): looked at again, not stuck;
    // the look fails the same, so the connection is Lost, which retries.
    write("changing");
    *build.lock().unwrap() = Some("another".into());
    assert_eq!(socket.terminate_target(|_| refused()), Observed::Going { progress: None });
    let at = Instant::now();
    let state = State::Terminating { deadline: at + connection::TERMINATE_WITHIN, step: connection::Step::Act };
    assert!(matches!(connection::settle(state, &mut socket), State::Lost { why: connection::Lost::Failed(_), .. }));
    let _ = std::fs::remove_dir_all(&dir);
}

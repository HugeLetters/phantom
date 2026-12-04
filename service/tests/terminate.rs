//! A client tells the service to quit (SIGTERM) only once it's certain the process on the socket is a
//! `phantom-service` of another build: anything else is left alone, and the client says why.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use client::Socket;
use client::connection::{Build, Cant, Do, Observed, TellRefusal, World};
use proto::files::socket_path;
use proto::{Request, Response};

mod fake;

/// Says hello on the socket until `seen` is what comes of it.
fn until(socket: &mut Socket, seen: Observed) {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let now = socket.run(&Do::Hello);
        if now == seen {
            return;
        }
        assert!(Instant::now() < until, "still {now:?}, waiting for {seen:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Once the service that answered has started its engine: a request that needs it is answered
/// then. It answers as soon as it holds the data dir, and one told to quit while its engine starts
/// stops only once it has (#746): a running service is what's told here.
fn started(socket: &mut Socket) {
    socket.take().expect("it answered").settings().unwrap();
}

/// The service at `exe`, on the test's data dir, its log in `log`.
fn start(exe: &Path, log: &Path) -> Child {
    let log = std::fs::File::create(log).unwrap();
    Command::new(exe).stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap()
}

/// Told, it goes: its log says it heard the SIGTERM.
fn told_and_gone(socket: &mut Socket, mut service: Child, log: &Path) {
    assert_eq!(socket.run(&Do::Terminate), Observed::Signalled);
    until(socket, Observed::Gone);
    assert!(service.wait().unwrap().success(), "it stopped as it does when told");
    let log = std::fs::read_to_string(log).unwrap();
    assert!(log.contains("SIGTERM"), "{log}");
}

#[test]
fn only_a_phantom_service_of_another_build_is_told_to_quit() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let exe = Path::new(env!("CARGO_BIN_EXE_phantom-service"));
    // The client's own build is another: any file, as only its hash counts.
    let ours = dir.path().join("ours");
    std::fs::write(&ours, "our build").unwrap();
    let mut socket = Socket::new(&ours);

    // This test's own process on the socket, answering as another build: not a phantom-service,
    // so not signalled.
    let listener = UnixListener::bind(socket_path()).unwrap();
    let answering = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        for line in BufReader::new(stream).lines() {
            let Ok(Request::Hello) = serde_json::from_str::<Request>(&line.unwrap()) else { break };
            let hello = Response::Hello { build_id: "another-build".into(), service_version: "old".into() };
            writeln!(writer, "{}", serde_json::to_string(&hello).unwrap()).unwrap();
        }
    });
    let told = socket.run(&Do::Terminate);
    assert!(matches!(&told, Observed::Failed(Cant::Tell(TellRefusal::NotPhantomService { .. }))), "{told:?}");
    answering.join().unwrap();
    std::fs::remove_file(socket_path()).unwrap();

    // Nothing on the socket: nothing to tell, as a hello finds it.
    assert_eq!(socket.run(&Do::Terminate), Observed::Gone);

    // A real one, of another build.
    let log = dir.path().join("service.log");
    let service = start(exe, &log);
    until(&mut socket, Observed::Hello { build: Build::Other });
    started(&mut socket);
    told_and_gone(&mut socket, service, &log);

    // Linux: one whose executable was deleted since it started is still a phantom-service.
    #[cfg(target_os = "linux")]
    {
        let copy = dir.path().join("bin/phantom-service");
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::copy(exe, &copy).unwrap();
        let log = dir.path().join("deleted.log");
        let service = start(&copy, &log);
        until(&mut socket, Observed::Hello { build: Build::Other });
        started(&mut socket);
        std::fs::remove_file(&copy).unwrap();
        told_and_gone(&mut socket, service, &log);
    }
}

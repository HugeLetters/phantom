//! A link tells the service to quit (SIGTERM) only once it's certain the process on the socket is a
//! `phantom-service`: anything else is left alone, and the link says why.

use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

use client::Socket;
use client::machine::{Do, Observed, World};
use proto::socket_path;

mod fake;

#[test]
fn only_a_phantom_service_is_told_to_quit() {
    let dir = tempfile::tempdir().unwrap();
    fake::isolate(dir.path());
    let exe = env!("CARGO_BIN_EXE_phantom-service");
    let mut socket = Socket::new(exe.as_ref());

    // This test's own process on the socket: not a phantom-service, so not signalled.
    let listener = UnixListener::bind(socket_path()).unwrap();
    let told = socket.run(&Do::Terminate);
    assert!(matches!(&told, Observed::Failed(why) if why.contains("not phantom-service")), "{told:?}");
    drop(listener);
    std::fs::remove_file(socket_path()).unwrap();

    // Nothing on the socket: nothing to tell, as a hello finds it.
    assert_eq!(socket.run(&Do::Terminate), Observed::Gone);

    let client = client::Client::connect_or_spawn(exe.as_ref()).unwrap();
    assert_eq!(socket.run(&Do::Terminate), Observed::Signalled);
    let until = Instant::now() + Duration::from_secs(15);
    while socket.run(&Do::Hello) != Observed::Gone {
        assert!(Instant::now() < until, "the service didn't quit when told to");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(client);
    let log = std::fs::read_to_string(proto::data_dir().join("service.log")).unwrap();
    assert!(log.contains("SIGTERM"), "{log}");
}

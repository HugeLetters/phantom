//! A service of the client's own build, met when it would tell the old one to quit (one started in
//! the moment since its last look), is connected to, never told to quit.

#![cfg(unix)]

use std::path::Path;

use client::Socket;
use client::connection::{Build, Do, Observed, World};

mod fake;

#[test]
fn a_service_of_our_build_is_not_told_to_quit() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let exe = Path::new(env!("CARGO_BIN_EXE_phantom-service"));
    let mut client = client::Client::connect_or_spawn(exe).unwrap();

    let mut socket = Socket::new(exe);
    assert_eq!(socket.run(&Do::Terminate), Observed::Hello { build: Build::Ours });
    assert!(socket.take().is_some(), "its connection is kept, as a hello's is");
    assert_eq!(socket.run(&Do::Hello), Observed::Hello { build: Build::Ours }, "it's still there");
    client.shutdown().unwrap();
}

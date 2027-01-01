//! A data folder whose path leaves no room for the service's socket in a Unix socket's address
//! (about 90 bytes on a Mac, 94 on Linux) said "the service didn't start" and nothing else useful (#1157,
//! T8): the log now says why.

#![cfg(unix)] // a Windows pipe's name is as long whatever the folder's

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn a_data_dir_too_long_for_the_socket_is_said_so_in_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = dir.path().to_path_buf();
    while data.as_os_str().len() < 130 {
        data.push("a-folder-with-a-longish-name");
    }
    std::fs::create_dir_all(&data).unwrap();
    let log = dir.path().join("service.log");
    let out = std::fs::File::create(&log).unwrap();
    let mut service = Command::new(env!("CARGO_BIN_EXE_phantom-service"))
        .env("PHANTOM_DATA_DIR", &data)
        .env("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"))
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = service.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > until {
            service.kill().unwrap();
            panic!("the service neither started nor stopped");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let log = std::fs::read_to_string(&log).unwrap();
    assert!(!status.success(), "{status}: {log}");
    assert!(log.contains("too long"), "{log}");
}

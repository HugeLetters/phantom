//! What the service found wrong at its start, as `phantom list` and `phantom settings` tell it: all
//! three, through a real service (the one beside `phantom`, built with the workspace).
#![cfg(unix)] // the service is Unix-only (docs/platform-parity.md, Windows gaps)

use std::path::Path;
use std::process::Command;

use client::Client;

fn phantom(dir: &Path, command: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_phantom"))
        .arg(command)
        .env("PHANTOM_DATA_DIR", dir.join("data"))
        .env("PHANTOM_DOWNLOAD_DIR", dir.join("downloads"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn list_and_settings_say_what_the_service_found_wrong_at_its_start() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    // SAFETY: this binary holds one test, so nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var("PHANTOM_DATA_DIR", &data);
        std::env::set_var("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"));
    }
    let service = Path::new(env!("CARGO_BIN_EXE_phantom")).with_file_name("phantom-service");
    // A first start makes the database; a record no start can read is then put there by hand.
    let mut client = Client::connect_or_spawn(&service).unwrap();
    client.shutdown().unwrap();
    client.wait_closed().unwrap();
    exited();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let conn = libsql::Builder::new_local(data.join("records.db")).build().await.unwrap().connect().unwrap();
        let insert = "INSERT INTO torrents (info_hash, record) VALUES ('aa', ?1)";
        conn.execute(insert, [r#"{"name": "Album", "id": "not a number"}"#]).await.unwrap();
    });
    std::fs::write(data.join("settings.json"), r#"{"upnp": "perhaps"}"#).unwrap();

    // Held open, so the commands ask the run that found them.
    let mut client = Client::connect_or_spawn(&service).unwrap();
    for command in ["list", "settings"] {
        let told = phantom(dir.path(), command);
        assert!(told.contains("1 setting was reset to its default: UPnP"), "{command}: {told}");
        let unreadable = "warning: Couldn't read \"Album\", so it's no longer in the list. Its files weren't touched.";
        assert!(told.contains(unreadable), "{command}: {told}");
    }
    client.shutdown().unwrap();
    client.wait_closed().unwrap();
    exited();

    // A database that isn't one.
    std::fs::write(data.join("records.db"), b"not a database").unwrap();
    let mut client = Client::connect_or_spawn(&service).unwrap();
    for command in ["list", "settings"] {
        let told = phantom(dir.path(), command);
        assert!(told.contains("warning: Phantom started with an empty list."), "{command}: {told}");
        assert!(told.contains("records.invalid.db"), "{command}: {told}");
    }
    client.shutdown().unwrap();
}

/// Waits until the service, told to shut down, is gone: it holds the data dir's lock until then.
fn exited() {
    let lock = std::fs::File::open(proto::files::lock_path()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while lock.try_lock().is_err() {
        assert!(std::time::Instant::now() < deadline, "the service never exited");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

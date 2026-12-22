//! Torrents whose saved record the service couldn't read: each is left out of the list and its row
//! moved into `records.unreadable.json` (nothing lost), and every client connected during that run is
//! told each one's name (`None` when the name can't be read either), through a real service and
//! its socket; the next start finds none and tells nobody. Nothing under the download dir changes.
#![cfg(unix)] // the service is Unix-only (docs/platform-parity.md, Windows gaps)

mod fake;

use client::Client;

#[test]
fn torrents_whose_record_cant_be_read_are_reported_by_name_once_and_their_rows_kept_aside_with_the_files_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let service = env!("CARGO_BIN_EXE_phantom-service");
    // A first start makes the database; its rows are then put there by hand.
    let mut client = Client::connect_or_spawn(service.as_ref()).unwrap();
    client.shutdown().unwrap();
    client.wait_closed().unwrap();
    fake::exited();
    let files = dir.path().join("downloads").join("Album");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("a.flac"), b"the person's bytes").unwrap();

    let database = dir.path().join("data").join("records.db");
    let rows = [("aa", r#"{"name": "Album", "id": "not a number"}"#), ("bb", r#"{"name": ""}"#), ("cc", "not json")];
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let conn = libsql::Builder::new_local(&database).build().await.unwrap().connect().unwrap();
        for (hash, record) in rows {
            conn.execute("INSERT INTO torrents (info_hash, record) VALUES (?1, ?2)", (hash, record)).await.unwrap();
        }
    });

    for start in 0..2 {
        let mut client = Client::connect_or_spawn(service.as_ref()).unwrap();
        for _ in 0..2 {
            let first = Client::open().unwrap().subscribe(Vec::new()).unwrap().receive().unwrap();
            let mut names = first.start.records_unreadable.clone();
            names.sort();
            let told = if start == 0 { vec![None, None, Some("Album".to_owned())] } else { Vec::new() };
            assert_eq!(names, told, "told to each client in the run that found them, and in none after (start {start})");
            assert!(first.torrents.is_empty(), "and out of the list");
        }
        client.shutdown().unwrap();
        client.wait_closed().unwrap();
        fake::exited();
    }

    assert_eq!(std::fs::read(files.join("a.flac")).unwrap(), b"the person's bytes");
    let left = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let conn = libsql::Builder::new_local(&database).build().await.unwrap().connect().unwrap();
        let mut found = conn.query("SELECT info_hash FROM torrents", ()).await.unwrap();
        found.next().await.unwrap().is_some()
    });
    assert!(!left, "no row left in the database");
    let kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("data").join("records.unreadable.json")).unwrap()).unwrap();
    let mut kept: Vec<_> =
        kept.as_array().unwrap().iter().map(|r| (r["info_hash"].as_str().unwrap(), r["record"].as_str().unwrap())).collect();
    kept.sort();
    assert_eq!(kept, rows, "every row as it was, in a file of its own");
}

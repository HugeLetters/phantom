//! Torrents whose saved record the service couldn't read: each is left out of the list, its row
//! kept as it was, and every client connected during that run is told each one's name (`None`
//! when the name can't be read either), through a real service and its socket; the next start
//! tells the same again, since the rows are still there. Nothing under the download dir changes.
#![cfg(unix)] // the service is Unix-only (docs/platform-parity.md, Windows gaps)

mod fake;

use client::Client;

#[test]
fn torrents_whose_record_cant_be_read_are_reported_by_name_to_every_client_and_their_rows_and_files_stay() {
    let dir = tempfile::tempdir().unwrap();
    let _log = fake::isolate(dir.path());
    let service = env!("CARGO_BIN_EXE_phantom-service");
    // A first start makes the database; its rows are then put there by hand.
    let mut client = Client::connect_or_spawn(service.as_ref()).unwrap();
    client.shutdown().unwrap();
    client.wait_closed().unwrap();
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
            let mut names = first.records_unreadable.clone();
            names.sort();
            assert_eq!(names, vec![None, None, Some("Album".to_owned())], "told to each client, start {start}");
            assert!(first.torrents.is_empty(), "and out of the list");
        }
        client.shutdown().unwrap();
        client.wait_closed().unwrap();
    }

    assert_eq!(std::fs::read(files.join("a.flac")).unwrap(), b"the person's bytes");
    let kept = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let conn = libsql::Builder::new_local(&database).build().await.unwrap().connect().unwrap();
        let mut found = conn.query("SELECT info_hash, record FROM torrents ORDER BY info_hash", ()).await.unwrap();
        let mut kept = Vec::new();
        while let Some(row) = found.next().await.unwrap() {
            kept.push((row.get::<String>(0).unwrap(), row.get::<String>(1).unwrap()));
        }
        kept
    });
    let rows: Vec<_> = rows.into_iter().map(|(h, r)| (h.to_owned(), r.to_owned())).collect();
    assert_eq!(kept, rows, "every row as it was");
}

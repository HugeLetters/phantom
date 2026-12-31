//! Streaming a file end to end through `client` (#126): the URL asked for plays, over a restart of the engine too,
//! and ends with its torrent and with the service, which never logs it. An example rather than generated: it's
//! the real service and its socket; the engine's tests read generated ranges.

mod fake;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use client::{Client, Failure};
use proto::{AddSource, Refusal, Setting, TorrentCommand, TorrentRefusal};

#[test]
fn a_url_plays_until_its_torrent_or_the_service_goes() {
    let dir = tempfile::tempdir().unwrap();
    // Everything that could log it.
    // SAFETY: the only test in this binary, so nothing else reads the environment meanwhile.
    unsafe { std::env::set_var("RUST_LOG", "trace") };
    let _log = fake::isolate(dir.path());
    let service = env!("CARGO_BIN_EXE_phantom-service");
    let mut client = Client::connect_or_spawn(service.as_ref()).unwrap();

    let destination = client::absolute(dir.path()).unwrap();
    let film = client.add(film(), true, Some(destination)).unwrap().id;
    let none = client.stream(film + 1, 0);
    assert!(matches!(none, Err(Failure::Refused(Refusal::Torrent { why: TorrentRefusal::NotInList, .. }))), "{none:?}");
    let url = url_of(&mut client, film);
    assert_eq!(url_of(&mut client, film), url, "the same one each time");
    let mut player = play(&url);

    // A restart of the engine ends what's played; the same URL plays on.
    let upnp = client.settings().unwrap().upnp;
    client.set_setting(Setting::Upnp(Some(!upnp))).unwrap();
    assert_eq!(player.read_to_end(&mut Vec::new()).unwrap_or(0), 0, "ended");
    assert_eq!(url_of(&mut client, film), url);
    let mut player = play(&url);

    client.command(film, TorrentCommand::Remove).unwrap();
    assert_eq!(player.read_to_end(&mut Vec::new()).unwrap_or(0), 0, "ended");
    until_closed(&url);

    // The service stops in the middle of one.
    client.undo().unwrap();
    let last = url_of(&mut client, film);
    let mut player = play(&last);
    let stopping = Instant::now();
    client.shutdown().unwrap();
    assert_eq!(player.read_to_end(&mut Vec::new()).unwrap_or(0), 0, "ended");
    until_closed(&last);
    while fake::serving() {
        assert!(stopping.elapsed() < Duration::from_secs(20), "the service goes on");
        std::thread::sleep(Duration::from_millis(20));
    }

    let log = std::fs::read_to_string(dir.path().join("data/service.log")).unwrap();
    assert!(log.contains("Stream"), "the request is logged");
    for url in [&url, &last] {
        assert!(!log.contains(token(url)), "a URL is never logged");
    }
    fake::exited();
    assert_eq!(files_with(dir.path(), token(&url)), Vec::<std::path::PathBuf>::new(), "nor saved");
}

/// The files under `folder` that hold `text`.
fn files_with(folder: &std::path::Path, text: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for item in std::fs::read_dir(folder).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            found.extend(files_with(&path, text));
        } else if path.is_file() && std::fs::read(&path).unwrap().windows(text.len()).any(|at| at == text.as_bytes()) {
            found.push(path);
        }
    }
    found
}

/// A .torrent of one 16 KiB video that nobody seeds.
fn film() -> AddSource {
    let mut file = b"d4:infod6:lengthi16384e4:name8:film.mp412:piece lengthi16384e6:pieces20:".to_vec();
    file.extend([7; 20]);
    file.extend(b"ee");
    AddSource::TorrentFile(file)
}

/// The URL of torrent `id`'s file, once it's one to stream: checked, once it's added or back.
fn url_of(client: &mut Client, id: u64) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match client.stream(id, 0) {
            Ok(Some(url)) => return url.as_str().to_owned(),
            Ok(None) | Err(Failure::Refused(Refusal::Torrent { why: TorrentRefusal::NoInfoYet, .. })) => {}
            Err(e) => panic!("{e:?}"),
        }
        assert!(Instant::now() < deadline, "never streamed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn at(url: &str) -> SocketAddr {
    url.strip_prefix("http://").unwrap().split('/').next().unwrap().parse().unwrap()
}

/// The secret in `url`.
fn token(url: &str) -> &str {
    let token = url.split('/').nth(3).unwrap();
    assert_eq!(token.len(), 32, "{url}");
    token
}

/// A player that asked for what's at `url` and got its head, its bytes still to come.
fn play(url: &str) -> TcpStream {
    let mut player = TcpStream::connect(at(url)).unwrap();
    player.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let path = url.strip_prefix(&format!("http://{}", at(url))).unwrap();
    write!(player, "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n", at(url)).unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        assert_eq!(player.read(&mut byte).unwrap(), 1, "{}", String::from_utf8_lossy(&head));
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap().to_lowercase();
    assert!(head.starts_with("http/1.1 200 ") && head.contains("content-length: 16384"), "{head}");
    player
}

fn until_closed(url: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect(at(url)).is_ok() {
        assert!(Instant::now() < deadline, "still listening");
        std::thread::sleep(Duration::from_millis(20));
    }
}

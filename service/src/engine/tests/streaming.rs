//! #126: streaming a file to a player while it downloads: the stream server (`crate::streaming`) over a
//! real engine, asked over HTTP as a player asks.

use std::net::SocketAddr;

use proptest::prelude::*;
use reqwest::StatusCode;

use super::*;
use crate::engine::Source;
use crate::streaming::{Files, Streaming};

impl Files for Engine {
    async fn file(&self, id: u64, file: usize) -> Result<Option<Source>, Failure> {
        self.stream(id, file).await
    }
}

/// An engine, with what serves its files.
struct Server {
    engine: Arc<Engine>,
    streaming: Streaming,
    http: reqwest::Client,
}

impl Server {
    fn of(engine: Engine) -> Self {
        Self::streaming(engine, Streaming::default())
    }

    fn streaming(engine: Engine, streaming: Streaming) -> Self {
        Self { engine: Arc::new(engine), streaming, http: reqwest::Client::builder().no_proxy().build().unwrap() }
    }

    async fn url(&self, id: u64, file: usize) -> Option<String> {
        self.streaming.url(&self.engine, id, file).await.unwrap().map(|url| url.as_str().to_owned())
    }

    async fn get(&self, url: &str, range: Option<&str>) -> reqwest::Response {
        let request = self.http.get(url);
        let request = range.into_iter().fold(request, |request, range| request.header("Range", range));
        tokio::time::timeout(STATUS_WITHIN, request.send()).await.expect("answered").unwrap()
    }

    /// Waits until `n` streams are open.
    async fn streams(&self, n: usize) {
        let mut open = 0;
        for _ in 0..2000 {
            open = self.engine.inspect(|a| a.streams_open()).await;
            if open == n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{open} streams, not {n}");
    }
}

/// What a wait for the end of `read` comes to.
async fn within<T>(read: impl Future<Output = T>) -> T {
    tokio::time::timeout(STATUS_WITHIN, read).await.expect("it ended")
}

/// Where a URL's server listens.
fn address(url: &str) -> SocketAddr {
    url.strip_prefix("http://").unwrap().split('/').next().unwrap().parse().unwrap()
}

/// Whether nothing listens at `at`.
async fn closed(at: SocketAddr) -> bool {
    for _ in 0..2000 {
        if tokio::net::TcpStream::connect(at).await.is_err() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    false
}

/// How much of `film.mkv` is there as [`half`] adds it.
const THERE: usize = 4 * PIECE;

/// A torrent of `film.mkv`, whose bytes these are, and `notes.txt`, that nobody seeds: in `destination` the
/// notes are whole, and the film's there up to [`THERE`], and zeros from there.
async fn half(dir: &Path, destination: &Path) -> (AddSource, Vec<u8>) {
    let film = super::checks::bytes(8 * PIECE, 3);
    let (whole, part) = (dir.join("whole/pack"), destination.join("pack"));
    for folder in [&whole, &part] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("notes.txt"), super::checks::bytes(PIECE, 5)).unwrap();
    }
    std::fs::write(whole.join("film.mkv"), &film).unwrap();
    let mut had = film[..THERE].to_vec();
    had.resize(film.len(), 0);
    std::fs::write(part.join("film.mkv"), had).unwrap();
    let options = librqbit::CreateTorrentOptions {
        name: None,
        trackers: vec!["http://127.0.0.1:1/announce".into()],
        piece_length: Some(PIECE as u32),
    };
    let created = librqbit::create_torrent(&whole, options, &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
    (AddSource::TorrentFile(created.as_bytes().unwrap().to_vec()), film)
}

/// [`half`]'s torrent, added stopped in `engine`'s download dir: what serves it, its id, the film's index,
/// URL and bytes.
async fn half_added(dir: &Path, engine: Engine) -> (Server, u64, usize, String, Vec<u8>) {
    let downloads = dir.join("downloads");
    let (source, film) = half(dir, &downloads).await;
    let id = add(&engine, &downloads, source, true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let index = index_of(&engine, id, "film.mkv").await;
    let server = Server::of(engine);
    let url = server.url(id, index).await.expect("not whole: streamed");
    (server, id, index, url, film)
}

/// A request of a player's: the range it names, and whether it's sent before the torrent runs.
#[derive(Debug, Clone)]
struct Ask {
    range: Range,
    at_once: bool,
}

/// Of a file of some length, in thousandths of it (past its end too).
#[derive(Debug, Clone, Copy)]
enum Range {
    Whole,
    From(u64),
    Part(u64, u64),
    Last(u64),
}

impl Range {
    /// Its header, and which bytes of a file of `len` it names; none: none the file has.
    fn of(self, len: u64) -> (Option<String>, Option<std::ops::Range<u64>>) {
        let at = |thousandths: u64| len * thousandths / 1000;
        match self {
            Range::Whole => (None, Some(0..len)),
            Range::From(first) => (Some(format!("bytes={}-", at(first))), (at(first) < len).then(|| at(first)..len)),
            Range::Part(first, more) => {
                let (first, last) = (at(first), at(first) + at(more));
                (Some(format!("bytes={first}-{last}")), (first < len).then(|| first..len.min(last + 1)))
            }
            Range::Last(last) => {
                let last = at(last);
                (Some(format!("bytes=-{last}")), (last > 0).then(|| len.saturating_sub(last)..len))
            }
        }
    }
}

fn asks() -> impl Strategy<Value = Ask> {
    let range = prop_oneof![
        Just(Range::Whole),
        (0u64..1050).prop_map(Range::From),
        (0u64..1050, 0u64..400).prop_map(|(first, more)| Range::Part(first, more)),
        (0u64..1050).prop_map(Range::Last),
    ];
    (range, any::<bool>()).prop_map(|(range, at_once)| Ask { range, at_once })
}

/// Asks for `range` of the film at `url`, whose bytes are `film`: they're what comes.
async fn answered(http: reqwest::Client, url: String, film: Arc<Vec<u8>>, range: Range) {
    let len = film.len() as u64;
    let (header, named) = range.of(len);
    let request = header.iter().fold(http.get(&url), |request, range| request.header("Range", range));
    let answer = within(request.send()).await.unwrap();
    let header_of = |answer: &reqwest::Response, name: &str| answer.headers().get(name).map(|v| v.to_str().unwrap().to_owned());
    let content_range = header_of(&answer, "Content-Range");
    let Some(named) = named else {
        assert_eq!((answer.status(), content_range), (StatusCode::RANGE_NOT_SATISFIABLE, Some(format!("bytes */{len}"))), "{range:?}");
        return;
    };
    let (status, expected) = match header {
        None => (StatusCode::OK, None),
        Some(_) => (StatusCode::PARTIAL_CONTENT, Some(format!("bytes {}-{}/{len}", named.start, named.end - 1))),
    };
    assert_eq!((answer.status(), content_range), (status, expected), "{range:?}");
    assert_eq!(header_of(&answer, "Content-Length"), Some((named.end - named.start).to_string()), "{range:?}");
    let bytes = within(answer.bytes()).await.unwrap();
    assert!(bytes == film[named.start as usize..named.end as usize], "{range:?}: not the film's bytes");
}

cases::proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    /// Any range read through the server is the file's bytes, asked for before any of it is there, as it
    /// downloads or after; many at once, with the torrent paused and resumed meanwhile, and whatever files
    /// share the film's first and last pieces.
    #[test]
    fn any_range_read_is_the_files_bytes(
        lens in (1usize..100_000, 1usize..700_000, 1usize..100_000),
        piece in proptest::sample::select(vec![16u32 << 10, 32 << 10, 128 << 10]),
        asked in proptest::collection::vec(asks(), 1..14),
        pauses in 0usize..3,
    ) {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let dir = temp();
            let pack = dir.path().join("seed/pack");
            std::fs::create_dir_all(&pack).unwrap();
            let film = Arc::new(super::checks::bytes(lens.1, 3));
            for (name, bytes) in [("a.bin", super::checks::bytes(lens.0, 5)), ("film.mkv", film.to_vec()), ("z.bin", super::checks::bytes(lens.2, 7))] {
                std::fs::write(pack.join(name), bytes).unwrap();
            }
            let (_seeder, torrent, _, _) = seed(dir.path(), &pack, piece).await;
            let engine = engine(dir.path()).await;
            let id = add_made(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), true).await.unwrap().id;
            wait_for(&engine, id, Status::Paused).await;
            let index = index_of(&engine, id, "film.mkv").await;
            let server = Server::of(engine);
            let url = server.url(id, index).await.expect("none of it is there: streamed");
            let mut answers = tokio::task::JoinSet::new();
            let mut ask = |range| answers.spawn(answered(server.http.clone(), url.clone(), film.clone(), range));
            asked.iter().filter(|a| a.at_once).for_each(|a| drop(ask(a.range)));
            server.engine.command(id, TorrentCommand::Resume).await.unwrap();
            asked.iter().filter(|a| !a.at_once).for_each(|a| drop(ask(a.range)));
            for _ in 0..pauses {
                server.engine.command(id, TorrentCommand::Pause).await.unwrap();
                server.engine.command(id, TorrentCommand::Resume).await.unwrap();
            }
            while let Some(answered) = answers.join_next().await {
                answered.unwrap();
            }
            wait_for(&server.engine, id, Status::Seeding).await;
            assert_eq!(server.url(id, index).await, None, "whole: Open opens it from the disk");
            for a in &asked {
                answered(server.http.clone(), url.clone(), film.clone(), a.range).await;
            }
            server.streams(0).await;
            server.engine.stop().await;
        });
    }
}

/// A torrent that's paused stays so: what it has plays, and the rest waits; the player gone, nothing is
/// streamed any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_paused_torrents_film_plays_as_far_as_its_there() {
    let dir = temp();
    let (server, id, index, url, film) = half_added(dir.path(), engine(dir.path()).await).await;
    assert_eq!(server.url(id, index).await.as_ref(), Some(&url), "the same one each time");
    assert!(address(&url).ip().is_loopback(), "{url}");

    let part = within(server.get(&url, Some(&format!("bytes=100-{}", THERE - 1))).await.bytes()).await.unwrap();
    assert!(part == film[100..THERE]);
    let mut whole = server.get(&url, None).await;
    let mut came = Vec::new();
    while came.len() < THERE {
        came.extend(within(whole.chunk()).await.unwrap().expect("more"));
    }
    assert!(came == film[..came.len()]);
    server.streams(1).await;
    settled(&server.engine).await;
    assert_eq!(find(&server.engine, id).await.status, Status::Paused, "never resumed for it");
    assert!(!librqbit_live(&server.engine, id).await);
    drop(whole);
    server.streams(0).await;
    server.engine.stop().await;
}

/// Asked for something else than a file to stream: no URL, and why when there's no such file.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_video_thats_there_to_stream_has_a_url() {
    let dir = temp();
    let (server, id, index, _, _) = half_added(dir.path(), engine(dir.path()).await).await;
    let notes = index_of(&server.engine, id, "notes.txt").await;
    assert_eq!(server.url(id, notes).await, None, "not a video");
    let nowhere = server.streaming.url(&server.engine, id, 9).await;
    assert_eq!(refusal(nowhere), (id, TorrentRefusal::NoFile { index: 9 }));
    let nobody = server.streaming.url(&server.engine, 99, index).await;
    assert_eq!(refusal(nobody), (99, TorrentRefusal::NotInList));
    server.engine.stop().await;
}

/// A stop ends every stream first, one that waits for a piece too: librqbit's torrent goes, with the files it
/// has open, and what it has is saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_the_streams() {
    let dir = temp();
    let (server, id, _, url, film) = half_added(dir.path(), engine(dir.path()).await).await;
    let waiting = server.get(&url, None).await;
    let more = server.get(&url, Some("bytes=-10")).await;
    server.streams(2).await;
    let torrent = server.engine.inspect(move |a| Arc::downgrade(a.torrents[&id].lib.torrent().unwrap())).await;
    let had = find(&server.engine, id).await.content.unwrap().progress_bytes.unwrap();
    within(server.engine.stop()).await;
    assert_eq!(torrent.strong_count(), 0, "nothing holds librqbit's torrent");
    assert!(within(waiting.bytes()).await.is_err(), "cut short");
    assert!(within(more.bytes()).await.is_err(), "cut short");
    assert_eq!(server.get(&url, None).await.status(), StatusCode::NOT_FOUND);

    let again = engine(dir.path()).await;
    sampled(&again, id).await;
    wait_for(&again, id, Status::Paused).await;
    assert_eq!(find(&again, id).await.content.unwrap().progress_bytes, Some(had), "of {}", film.len());
    again.stop().await;
}

/// A torrent taken off the list takes its streams and its URL with it; the last URL gone, nothing listens.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_ends_the_streams_and_the_url() {
    let dir = temp();
    let (server, id, index, url, _) = half_added(dir.path(), engine(dir.path()).await).await;
    let waiting = server.get(&url, None).await;
    server.streams(1).await;
    server.engine.command(id, TorrentCommand::Remove).await.unwrap();
    assert!(within(waiting.bytes()).await.is_err(), "cut short");
    server.streams(0).await;
    assert_eq!(server.get(&url, None).await.status(), StatusCode::NOT_FOUND);
    server.streaming.keep(|id| server.engine.subscribe().borrow().lists(id));
    assert!(closed(address(&url)).await, "nothing is streamed");

    // Back by an Undo, its file is another URL's.
    server.engine.undo().await.unwrap();
    sampled(&server.engine, id).await;
    wait_for(&server.engine, id, Status::Paused).await;
    let again = server.url(id, index).await.expect("streamed again");
    let token = |url: &str| url.split('/').nth(3).unwrap().to_owned();
    assert_ne!(token(&again), token(&url));
    server.streaming.keep(|id| server.engine.subscribe().borrow().lists(id));
    assert_eq!(server.get(&again, Some("bytes=0-9")).await.status(), StatusCode::PARTIAL_CONTENT);
    server.engine.stop().await;
}

/// A check ends the streams, and none is opened during it; once it's over the same URL plays on.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_ends_the_streams_and_the_url_plays_on_after() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (server, id, index, url, film) = half_added(dir.path(), engine_gated(dir.path(), &gate).await).await;
    let waiting = server.get(&url, Some("bytes=-10")).await;
    server.streams(1).await;
    gate.hold(true);
    server.engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&server.engine, id, Status::Checking).await;
    assert!(within(waiting.bytes()).await.is_err(), "cut short");
    server.streams(0).await;
    assert_eq!(server.get(&url, None).await.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(server.url(id, index).await, None, "Open opens it from the disk");
    gate.hold(false);
    wait_for(&server.engine, id, Status::Paused).await;
    let part = within(server.get(&url, Some("bytes=0-99")).await.bytes()).await.unwrap();
    assert!(part == film[..100]);
    server.engine.stop().await;
}

/// A read of a disk that doesn't answer holds up neither a command nor a stop, each of which ends the stream
/// it's for.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_hangs_holds_up_nothing() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (server, id, _, url, _) = half_added(dir.path(), engine_gated(dir.path(), &gate).await).await;
    gate.hold(true);
    let reading = server.get(&url, Some("bytes=0-9")).await;
    server.streams(1).await;
    assert!(eventually(20, || gate.waiting()).await);
    // Run, and stopped in the middle of the read.
    within(server.engine.command(id, TorrentCommand::Resume)).await.unwrap();
    within(server.engine.command(id, TorrentCommand::Pause)).await.unwrap();
    within(server.engine.command(id, TorrentCommand::Check)).await.unwrap();
    assert_eq!(find(&server.engine, id).await.status, Status::Checking);
    within(server.engine.stop()).await;
    assert!(gate.waiting(), "still reading");
    gate.hold(false);
    assert!(within(reading.bytes()).await.is_err(), "cut short");
}

/// #1116: a read of a running torrent that its disk never answers, the file in hand, holds up no Pause.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_under_way_that_hangs_holds_up_no_pause() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_gated_at(dir.path(), super::super::files::At::Reading, &gate).await;
    let (server, id, _, url, _) = half_added(dir.path(), engine).await;
    server.engine.command(id, TorrentCommand::Resume).await.unwrap();
    granted(&server.engine, id).await;
    gate.hold(true);
    let _reading = server.get(&url, Some("bytes=0-9")).await;
    assert!(eventually(20, || gate.waiting()).await);
    let soon = Duration::from_secs(15);
    tokio::time::timeout(soon, server.engine.command(id, TorrentCommand::Pause)).await.expect("answered").unwrap();
    wait_for(&server.engine, id, Status::Paused).await;
    // Its drive stops answering altogether: shown so (#835), taken out, and back.
    let patience = super::super::drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(1) };
    let downloads = dir.path().join("downloads");
    server.engine.command(id, TorrentCommand::Resume).await.unwrap();
    let silence = silenced(&downloads, patience).await;
    let path = proto::AbsolutePath::new(&downloads).unwrap();
    wait_for(&server.engine, id, Status::DestinationUnavailable { reason: proto::Unavailable::CantOpen { path } }).await;
    assert!(gate.waiting(), "still reading");
    silence.answers(true);
    gate.hold(false);
    until(&server.engine, id, |s| !matches!(s, Status::DestinationUnavailable { .. })).await;
    server.engine.stop().await;
}

/// #1116: nor does it hold up what moves, deletes or trashes the files, a Check, or a stop.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_under_way_that_hangs_holds_up_nothing_that_acts_on_the_files() {
    let name = proto::FileName::new("movie").unwrap();
    let path = proto::FilePath::new("sub/film.mkv").unwrap();
    type Of = Box<dyn Fn(usize, &Path) -> TorrentCommand + Send>;
    let commands: Vec<Option<Of>> = vec![
        Some(Box::new(|_, to| super::moving::move_to(to))),
        Some(Box::new(move |_, _| TorrentCommand::Rename { name: name.clone(), clash: None })),
        Some(Box::new(move |film, _| TorrentCommand::PlaceFiles { to: [(film, path.clone())].into(), clash: None })),
        Some(Box::new(|film, _| TorrentCommand::TrashFiles { files: vec![film] })),
        Some(Box::new(|_, _| TorrentCommand::Delete)),
        Some(Box::new(|_, _| TorrentCommand::Remove)),
        Some(Box::new(|_, _| TorrentCommand::Check)),
        None,
    ];
    side_by_side(4, commands, |command| async move {
        let dir = temp();
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let engine = engine_gated_at(dir.path(), super::super::files::At::Reading, &gate).await;
        let (server, id, index, url, _) = half_added(dir.path(), engine).await;
        let (to, film) = (dir.path().join("to"), dir.path().join("downloads/pack/film.mkv"));
        std::fs::create_dir_all(&to).unwrap();
        gate.hold(true);
        let _reading = server.get(&url, Some("bytes=0-9")).await;
        assert!(eventually(20, || gate.waiting()).await);
        let moves = command.as_ref().is_some_and(|c| !matches!(c(index, &to), TorrentCommand::Remove | TorrentCommand::Check));
        match &command {
            Some(command) => within(server.engine.command(id, command(index, &to))).await.unwrap(),
            None => within(server.engine.stop()).await,
        }
        assert!(gate.waiting(), "still reading");
        assert_eq!(film.exists(), !moves, "gone from its path, and nowhere else");
        gate.hold(false);
        server.engine.stop().await;
    })
    .await;
}

/// #1135: as many reads as librqbit makes at once on one drive, which never answers them, hold up nothing on
/// another: a torrent there is added, checked and seeds.
#[tokio::test(flavor = "multi_thread")]
async fn reads_that_hang_on_a_drive_hold_up_no_other_drive() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    // The torrent whose reads hang, and how many do.
    let (of, stuck) = (Arc::new(Mutex::new(String::new())), Arc::new(AtomicUsize::new(0)));
    let (at, hash, count) = (gate.clone(), of.clone(), stuck.clone());
    let reads_of = move |torrent: &str, _: &dyn Fn() -> bool| {
        if at.is_held() && *hash.lock().unwrap() == torrent {
            count.fetch_add(1, Ordering::SeqCst);
            at.wait();
        }
    };
    let factory = super::super::files::Factory::default().holding_reads_of(Arc::new(reads_of));
    let (server, id, _, url, _) = half_added(dir.path(), engine_factory(dir.path(), factory).await).await;
    *of.lock().unwrap() = find(&server.engine, id).await.info_hash;
    gate.hold(true);
    let mut reading = Vec::new();
    for _ in 0..8 {
        reading.push(server.get(&url, Some("bytes=0-9")).await);
    }
    assert!(eventually(20, || stuck.load(Ordering::SeqCst) == 8).await, "{stuck:?} of them");

    let other = complete_torrent_in(dir.path(), "other", 1).await;
    let other = add_to(&server.engine, other, false, &dir.path().join("other")).await.unwrap().id;
    wait_for(&server.engine, other, Status::Seeding).await;
    assert!(gate.waiting(), "still reading");
    gate.hold(false);
    for read in reading {
        within(read.bytes()).await.unwrap();
    }
    server.engine.stop().await;
}

/// A file set Off isn't streamed (rule 6), and what streams it ends as it's set: librqbit would download it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_is_not_streamed() {
    let dir = temp();
    let (server, id, index, url, film) = half_added(dir.path(), engine(dir.path()).await).await;
    let set = |priority| TorrentCommand::SetPriority { files: vec![index], priority };
    let waiting = server.get(&url, Some("bytes=-10")).await;
    server.streams(1).await;
    server.engine.command(id, set(Priority::Off)).await.unwrap();
    assert!(within(waiting.bytes()).await.is_err(), "cut short");
    server.streams(0).await;
    assert_eq!(server.get(&url, Some("bytes=0-9")).await.status(), StatusCode::SERVICE_UNAVAILABLE, "nor what's there of it");
    assert_eq!(server.url(id, index).await, None);
    server.engine.command(id, set(Priority::Low)).await.unwrap();
    wait_for(&server.engine, id, Status::Paused).await;
    let part = within(server.get(&url, Some("bytes=0-99")).await.bytes()).await.unwrap();
    assert!(part == film[..100]);
    server.engine.stop().await;
}

/// A drive that goes away takes its streams with it: nothing of Phantom's has the file open, so the drive can be
/// ejected. Once it's back, the same URL plays on.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_goes_ends_the_streams_until_its_back() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let drive = elsewhere(dir.path());
    let (source, film) = half(dir.path(), &drive).await;
    let id = add_to(&engine, source, true, &drive).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let index = index_of(&engine, id, "film.mkv").await;
    let server = Server::of(engine);
    let url = server.url(id, index).await.unwrap();
    let open = super::super::storage::open_on(&drive.join("pack/film.mkv"));
    let waiting = server.get(&url, None).await;
    server.streams(1).await;

    take_away(&drive);
    wait_for(&server.engine, id, folder_gone(&drive)).await;
    assert!(within(waiting.bytes()).await.is_err(), "cut short");
    server.streams(0).await;
    assert_eq!(open(), 0, "nothing holds the drive");
    assert_eq!(server.get(&url, None).await.status(), StatusCode::SERVICE_UNAVAILABLE);

    bring_back(&drive);
    wait_for(&server.engine, id, Status::Paused).await;
    sampled(&server.engine, id).await;
    let part = within(server.get(&url, Some("bytes=0-99")).await.bytes()).await.unwrap();
    assert!(part == film[..100]);
    server.engine.stop().await;
}

/// A Move ends the streams and the same URL plays on from where the files are now; the film's the person's as
/// much as it was: streaming never changes a byte of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_ends_the_streams_and_the_url_plays_on_after() {
    let dir = temp();
    let (server, id, _, url, film) = half_added(dir.path(), engine(dir.path()).await).await;
    let was = std::fs::read(file(dir.path(), "film.mkv")).unwrap();
    let waiting = server.get(&url, None).await;
    server.streams(1).await;
    let to = elsewhere(dir.path());
    let command = server.engine.move_answering(id, AbsolutePath::new(&to).unwrap(), proto::Clash::Replace).await;
    server.engine.command(id, command).await.unwrap();
    assert!(within(waiting.bytes()).await.is_err(), "cut short");
    sampled(&server.engine, id).await;
    wait_for(&server.engine, id, Status::Paused).await;
    let part = within(server.get(&url, Some("bytes=0-99")).await.bytes()).await.unwrap();
    assert!(part == film[..100]);
    assert!(std::fs::read(to.join("pack/film.mkv")).unwrap() == was);
    server.engine.stop().await;
}

/// What a request gets that no player of ours makes: refused, and no page is let read it.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_isnt_a_players_is_refused() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = temp();
    let (server, _, _, url, _) = half_added(dir.path(), engine(dir.path()).await).await;
    let at = address(&url);
    let path = url.strip_prefix(&format!("http://{at}")).unwrap();
    let (_, token, name) = path.split_once('/').and_then(|(a, rest)| rest.split_once('/').map(|(t, n)| (a, t, n))).unwrap();
    assert_eq!((token.len(), name), (32, "film.mkv"), "{url}");
    let port = at.port();
    let ask = async |head: String| {
        let mut stream = tokio::net::TcpStream::connect(at).await.unwrap();
        stream.write_all(format!("{head}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        // A connection closed before all of the request is read may be reset, its answer read.
        let _ = within(stream.read_to_end(&mut answer)).await;
        let answer = String::from_utf8_lossy(&answer).to_lowercase();
        assert!(!answer.contains("access-control"), "no page may read it: {answer}");
        let status: u16 = answer.split(' ').nth(1).unwrap_or("0").parse().unwrap();
        (status, answer)
    };
    let host = format!("Host: {at}");
    for (status, head) in [
        (200, format!("HEAD {path} HTTP/1.1\r\n{host}")),
        // The name in it doesn't count: a player may encode it again.
        (200, format!("HEAD /{token}/anything%2520else HTTP/1.1\r\n{host}")),
        (200, format!("HEAD /{token} HTTP/1.1\r\n{host}")),
        // A HEAD has no range.
        (200, format!("HEAD {path} HTTP/1.1\r\n{host}\r\nRange: bytes=0-9")),
        (206, format!("GET {path} HTTP/1.1\r\n{host}\r\nRange: bytes=0-9\r\nOrigin: http://evil.example")),
        (403, format!("GET {path} HTTP/1.1\r\nHost: evil.example:{port}\r\nRange: bytes=0-9")),
        (403, format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nRange: bytes=0-9")),
        (403, format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-9")),
        (403, format!("GET {path} HTTP/1.1\r\n{host}\r\nHost: evil.example\r\nRange: bytes=0-9")),
        (403, format!("GET http://evil.example{path} HTTP/1.1\r\n{host}\r\nRange: bytes=0-9")),
        (403, format!("GET {path} HTTP/1.1\r\nRange: bytes=0-9")),
        (403, format!("GET {path} HTTP/1.0\r\nRange: bytes=0-9")),
        (404, format!("GET / HTTP/1.1\r\n{host}")),
        (404, format!("GET //{token}/film.mkv HTTP/1.1\r\n{host}")),
        (404, format!("GET /{}/film.mkv HTTP/1.1\r\n{host}", "0".repeat(32))),
        (404, format!("GET /{}/film.mkv HTTP/1.1\r\n{host}", &token[..31])),
        (405, format!("POST {path} HTTP/1.1\r\n{host}\r\nContent-Length: 0")),
        (405, format!("OPTIONS {path} HTTP/1.1\r\n{host}\r\nOrigin: http://evil.example")),
        (405, format!("DELETE {path} HTTP/1.1\r\n{host}")),
        (416, format!("GET {path} HTTP/1.1\r\n{host}\r\nRange: bytes=99999999-")),
    ] {
        let (got, answer) = ask(head.clone()).await;
        let shown: String = head.chars().take(120).collect();
        assert_eq!(got, status, "{shown}: {answer}");
        if got == 200 {
            assert!(
                answer.contains("\r\naccept-ranges: bytes\r\n") && answer.contains("\r\ncontent-type: video/x-matroska\r\n"),
                "{answer}"
            );
            assert!(answer.contains(&format!("\r\ncontent-length: {}\r\n", 8 * PIECE)), "{answer}");
            assert!(answer.contains("\r\ncache-control: no-store\r\n"), "{answer}");
        }
    }
    server.streams(0).await;
    // Elsewhere than 127.0.0.1, nothing: it's the only address it's bound to.
    assert!(tokio::net::TcpStream::connect(("::1", port)).await.is_err());
    server.engine.stop().await;
}

/// Nothing connected for long enough, every URL ends, and nothing listens; a player still connected keeps them.
#[tokio::test(flavor = "multi_thread")]
async fn urls_end_once_nothing_is_streamed_for_long() {
    let dir = temp();
    let (first, id, index, _, _) = half_added(dir.path(), engine(dir.path()).await).await;
    let engine = Arc::into_inner(first.engine).unwrap();
    let idle = Duration::from_millis(300);
    let server = Server::streaming(engine, Streaming::idle_after(idle));
    let url = server.url(id, index).await.unwrap();
    let connected = std::time::Instant::now();
    let waiting = server.get(&url, None).await;
    while connected.elapsed() < 3 * idle {
        server.streams(1).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server.url(id, index).await.as_ref(), Some(&url), "still connected");
    drop(waiting);
    // Nothing connects meanwhile, which would keep it.
    assert!(eventually(20, || !server.streaming.listening()).await);
    assert!(closed(address(&url)).await, "nothing listens");
    assert_ne!(server.url(id, index).await, Some(url), "another, when it's asked for");
    server.engine.stop().await;
}

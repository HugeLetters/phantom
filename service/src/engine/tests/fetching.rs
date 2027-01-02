//! A magnet link still fetching its info is a record like any: it outlasts a stop and a crash, under its id, with what
//! was chosen for it, and goes on fetching (#1979).

use super::*;

/// What a client sees of each torrent listed, in its order.
async fn seen(engine: &Engine) -> Vec<(TorrentId, Option<String>, String, Vec<String>, Status, Vec<Action>)> {
    let of = |t: TorrentInfo| {
        let offered = offered(&t);
        (t.id, t.name, t.info_hash, t.trackers, t.status, offered)
    };
    engine.listing().await.into_iter().map(of).collect()
}

/// Ends `engine`: stopped, or killed as a crash.
async fn end(engine: Engine, crash: bool) {
    if crash { engine.kill().await } else { engine.stop().await }
}

/// Several, one paused, one with no name and no tracker, each into a folder of its own, the paused one's gone by the next start:
/// all as they were, start after start. The same link added again is the one listed; one removed stays away.
#[tokio::test(flavor = "multi_thread")]
async fn links_fetching_info_outlast_a_stop_and_a_crash() {
    side_by_side(2, [false, true], |crash| async move {
        let temp = temp();
        let dir = temp.path();
        let first = engine(dir).await;
        let hash = |n: u8| format!("{n:040x}");
        let bare = AddSource::Magnet(format!("magnet:?xt=urn:btih:{}", hash(2)));
        add(&first, &dir.join("one"), magnet(&hash(1)), false).await.unwrap();
        add(&first, &dir.join("two"), bare, false).await.unwrap();
        let paused = add(&first, &dir.join("three"), magnet(&hash(3)), true).await.unwrap();
        let removed = add(&first, &dir.join("one"), magnet(&hash(4)), false).await.unwrap().id;
        // librqbit finds nobody to ask about the one with no tracker, offline.
        until(&first, 1, |s| matches!(s, Status::Error { .. })).await;
        first.command(removed, TorrentCommand::Remove).await.unwrap();
        let before = seen(&first).await;
        end(first, crash).await;
        std::fs::remove_dir(dir.join("three")).unwrap();

        for _ in 0..2 {
            let engine = engine(dir).await;
            until(&engine, 1, |s| matches!(s, Status::Error { .. })).await;
            assert_eq!(seen(&engine).await, before, "crash {crash}");
            let folders = engine.inspect(|a| a.torrents.values().map(|t| t.record.destination.to_path_buf()).collect::<Vec<_>>()).await;
            assert_eq!(folders, ["one", "two", "three"].map(|folder| dir.join(folder)));
            let again = add(&engine, &dir.join("one"), magnet(&hash(3)), false).await.unwrap();
            assert_eq!(again, Added { already_existed: true, ..paused.clone() });
            end(engine, crash).await;
        }

        let engine = engine(dir).await;
        engine.undo().await.unwrap();
        let back = find(&engine, removed).await;
        assert_eq!((back.status, back.info_hash), (Status::FetchingInfo, hash(4)), "the one removed comes back by its undo alone");
        engine.stop().await;
    })
    .await;
}

/// How far an add gets before its engine ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ends {
    /// Nothing of it has come.
    Fetching,
    /// librqbit has the torrent with its info, and the engine hasn't heard.
    Arrived,
}

/// An engine whose adds get as far as `ends` and no further; whether one has.
async fn engine_that_ends(dir: &Path, ends: Ends) -> (Engine, Arc<std::sync::atomic::AtomicBool>) {
    let there = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let says = there.clone();
    let add_into: super::super::actor::AddInto = Arc::new(move |session, id, add, destination, factory| {
        let says = says.clone();
        Box::pin(async move {
            if ends == Ends::Arrived {
                let _added = super::super::actor::add_into(session, id, add, destination, factory).await.unwrap();
            }
            says.store(true, std::sync::atomic::Ordering::SeqCst);
            std::future::pending().await
        })
    });
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: SIZE_CHECK_EVERY,
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.join("trash"), Default::default(), Default::default()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    (Engine::start_with(config, add_into, Default::default(), super::super::Probes::real()).await.unwrap(), there)
}

/// An add cut short, its info still to come or just there, goes on at the next start, into its folder: it runs, or waits
/// paused as it was asked to. One of a .torrent file keeps that file, and never shows Fetching info.
#[tokio::test(flavor = "multi_thread")]
async fn an_add_cut_short_goes_on_at_the_next_start() {
    let mut cases = Vec::new();
    for ends in [Ends::Fetching, Ends::Arrived] {
        for crash in [false, true] {
            cases.extend([(ends, crash, false, true), (ends, crash, true, true), (ends, crash, false, false)]);
        }
    }
    side_by_side(4, cases, |case| async move {
        let (ends, crash, paused, by_link) = case;
        let temp = temp();
        let dir = temp.path();
        let pack = dir.join("seed/pack");
        std::fs::create_dir_all(&pack).unwrap();
        for (name, byte) in [("a.bin", 1), ("b.bin", 2)] {
            std::fs::write(pack.join(name), vec![byte; 40_000]).unwrap();
        }
        let (_seeder, torrent, hash, port) = seed(dir, &pack, 16384).await;
        let source = match by_link {
            true => AddSource::Magnet(format!("magnet:?xt=urn:btih:{hash}&tr={}", tracker(port))),
            false => AddSource::TorrentFile(torrent),
        };
        let (first, there) = engine_that_ends(dir, ends).await;
        let chosen = dir.join("chosen");
        std::fs::create_dir_all(&chosen).unwrap();
        let id = first.add(super::super::fetched(source).await.unwrap(), paused, parsed(&chosen)).await.unwrap().id;
        for _ in 0..2000 {
            if there.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(there.load(std::sync::atomic::Ordering::SeqCst), "{case:?}: the add never got there");
        end(first, crash).await;

        let engine = engine(dir).await;
        let fetching = find(&engine, id).await.status == Status::FetchingInfo;
        assert!(!fetching || (by_link && ends == Ends::Fetching), "{case:?}: its info was there");
        wait_for(&engine, id, if paused { Status::Paused } else { Status::Seeding }).await;
        assert_eq!(engine.details(id).await.unwrap().files.len(), 2, "{case:?}");
        let there = ["a.bin", "b.bin"].map(|name| std::fs::read(chosen.join("pack").join(name)).ok());
        assert_eq!(there, [1, 2].map(|byte| (!paused).then(|| vec![byte; 40_000])), "{case:?}");
        engine.stop().await;
    })
    .await;
}

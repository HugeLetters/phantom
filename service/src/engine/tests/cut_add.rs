//! librqbit writes a torrent's `<info hash>.torrent` into its session folder as it adds it, and a
//! start reads that copy for a torrent whose record has no info yet (`store.rs`). A stop aborts an
//! add under way, and a crash ends one anywhere: wherever an add ends, the copy is whole or not
//! there, never part-written, which a start would list as an error.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Wake, Waker};

use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions, SessionPersistenceConfig};
use tokio::sync::Notify;

use super::*;

/// Wakes the test's own polling of a future.
struct Woken(Notify);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.notify_one();
    }
}

/// Polls `add` `polls` times, each once it's woken, and leaves it there: the add cut short at its
/// `polls`th wait, once its caller drops it. Whether it ended first.
async fn cut_after<F: Future>(mut add: Pin<&mut F>, polls: usize) -> bool {
    let woken = Arc::new(Woken(Notify::new()));
    let waker = Waker::from(woken.clone());
    for poll in 0..polls {
        if poll > 0 {
            tokio::time::timeout(Duration::from_secs(20), woken.0.notified()).await.expect("the add is woken");
        }
        if add.as_mut().poll(&mut Context::from_waker(&waker)).is_ready() {
            return true;
        }
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn an_add_cut_short_anywhere_leaves_librqbits_torrent_whole_or_not_there() {
    let dir = temp();
    let AddSource::TorrentFile(small) = torrent_file("a") else { unreachable!() };
    // A long comment in it, so writing its copy takes longer than looking for it.
    let bytes = [format!("d7:comment{}:", 8 << 20).into_bytes(), vec![b'x'; 8 << 20], small[1..].to_vec()].concat();
    for polls in 1.. {
        let folder = dir.path().join(format!("session{polls}"));
        let session = Session::new_with_opts(
            dir.path().join("downloads"),
            SessionOptions {
                fastresume: true,
                persistence: Some(SessionPersistenceConfig::Json { folder: Some(folder.clone()) }),
                dht: None,
                listen: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let options = AddTorrentOptions { paused: true, overwrite: true, ..Default::default() };
        let ended = {
            let add = std::pin::pin!(session.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(options)));
            cut_after(add, polls).await
        };
        // Cut short, its copy is there or never will be: a Remove drops one that's there, and none lands
        // after it, under a torrent of its hash added since (#773).
        let copied = || std::fs::read_dir(&folder).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".torrent"));
        let copied_then = copied();
        session.stop().await;
        assert_eq!(copied(), copied_then, "an add cut short at its wait {polls} wrote its copy afterwards");
        let leftovers =
            std::fs::read_dir(&folder).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".torrent.tmp")).count();
        assert_eq!(leftovers, 0, "an add cut short at its wait {polls} left its copy being written after the stop");
        let copies: Vec<Vec<u8>> = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".torrent"))
            .map(|e| std::fs::read(e.path()).unwrap())
            .collect();
        assert!(copies.iter().all(|c| *c == bytes), "an add cut short at its wait {polls} left a part-written .torrent");
        if ended {
            assert_eq!(copies.len(), 1, "an add that ended keeps the .torrent");
            break;
        }
    }
}

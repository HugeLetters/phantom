//! #773: the stop waits for an add it aborts to be over, before it stops the session. An add's
//! future, once aborted, may still hold work of librqbit's (its `<hash>.torrent` copy, written on a
//! blocking task): the session's stop waits for that only if the add is gone first, so a copy never
//! lands after the stop returned, and the next start reads the records without it.

use super::*;

/// What an add is held by: it says when it began, and its drop waits at `drop_gate`.
struct Held {
    started: Arc<std::sync::atomic::AtomicBool>,
    dropped: Arc<std::sync::atomic::AtomicBool>,
    drop_gate: Arc<super::super::files::Gate>,
}

/// Opens the drop gate when the test ends, however it ends.
struct Opens(Arc<super::super::files::Gate>);

impl Drop for Opens {
    fn drop(&mut self) {
        self.0.hold(false);
    }
}

struct SlowDrop(Arc<Held>);

impl Drop for SlowDrop {
    fn drop(&mut self) {
        self.0.drop_gate.wait();
        self.0.dropped.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A stop of the engine while an add is still under way and its drop is slow: it returns only once
/// the add is dropped, as the session's stop then waits for what the add left running.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_waits_for_the_add_it_aborts() {
    let dir = temp();
    let held = Arc::new(Held { started: Default::default(), dropped: Default::default(), drop_gate: Arc::new(Default::default()) });
    let config = Config {
        data_dir: dir.path().join("data"),
        download_dir: dir.path().join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: SIZE_CHECK_EVERY,
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto = {
        let held = held.clone();
        Arc::new(move |_session, _id, _add, _destination, _download_dir, _guard| {
            let held = held.clone();
            Box::pin(async move {
                let _slow = SlowDrop(held.clone());
                held.started.store(true, std::sync::atomic::Ordering::SeqCst);
                std::future::pending().await
            })
        })
    };
    let engine = Engine::start_with(config, add_into, super::super::files::Guard::default(), super::super::Probes::real()).await.unwrap();
    held.drop_gate.hold(true);
    let _opens = Opens(held.drop_gate.clone());
    add(&engine, &dir.path().join("downloads"), torrent_file("a"), false).await.unwrap();
    for _ in 0..2000 {
        if held.started.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(held.started.load(std::sync::atomic::Ordering::SeqCst), "the add began");
    let mut stopping = std::pin::pin!(engine.stop());
    let gate = held.drop_gate.clone();
    // The stop aborts the add, whose drop then waits at the gate; the stop has no more to do but
    // that wait and the session's stop, which a stop that didn't wait would finish in a moment.
    let mut ended = tokio::time::timeout(Duration::from_millis(50), &mut stopping).await.is_ok();
    for _ in 0..2000 {
        if ended || gate.waiting() {
            break;
        }
        ended = tokio::time::timeout(Duration::from_millis(10), &mut stopping).await.is_ok();
    }
    assert!(!ended, "the stop returned while the add it aborted was still being dropped");
    assert!(gate.waiting(), "the abort landed");
    ended = tokio::time::timeout(Duration::from_millis(300), &mut stopping).await.is_ok();
    assert!(!ended, "the stop returned while the add it aborted was still being dropped");
    gate.hold(false);
    stopping.await;
    assert!(held.dropped.load(std::sync::atomic::Ordering::SeqCst), "the add was dropped before the stop returned");
}

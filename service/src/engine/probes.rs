//! Looking at what lives on a disk without ever waiting for one (`statfs`, `read_dir` and `stat`
//! can hang on a network volume that stops answering): one watcher for every kind of probe
//! ([`super::space`] for each destination's disk, [`super::default_folder`] for the default
//! folder, `actor::letgo` for the missing files deleted by hand that librqbit has open).
//!
//! [`watch`] probes each key it's asked about every `every`, and at once when the keys change, at
//! most one probe at a time per key, and tells `report` what it found. A key's probes run on a
//! thread of its own, kept between probes that come close together ([`KEPT_FOR`]); with no key to
//! probe, nothing ticks. A probe that has taken longer than [`STALLED_AFTER`] is reported
//! [`Probed::Stalled`],
//! each tick, until it answers. A stalled report never overtakes the answer it's about: `report`
//! is called with the bookkeeping locked, by the tick and by the probe's task alike, so once a probe
//! has answered, nothing says it's stalled.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use tokio::sync::{oneshot, watch as channel};

use super::space::STALLED_AFTER;

/// What a probe came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probed<T> {
    Read(T),
    /// The probe has taken longer than [`STALLED_AFTER`], and is still going.
    Stalled,
}

/// What reads one watched thing `K` (with what's wanted of it, `I`), and says what it found, `T`.
pub type Probe<K, I, T> = Arc<dyn Fn(&K, &I) -> T + Send + Sync>;

/// Probes each key `wanted` says (with the input to probe with) as above. Ends when `wanted`'s
/// sender goes, or `report` says nobody's listening (`false`). `report` must not block.
pub fn watch<K, I, T>(
    probe: Probe<K, I, T>,
    mut wanted: channel::Receiver<BTreeMap<K, I>>,
    every: Duration,
    report: impl Fn(K, Probed<T>) -> bool + Send + Sync + 'static,
) where
    K: Ord + Clone + Send + Sync + 'static,
    I: Clone + Send + Sync + 'static,
    T: Send + 'static,
{
    let report = Arc::new(report);
    // The keys being probed, since when.
    let probing: Arc<Mutex<BTreeMap<K, Instant>>> = Arc::new(Mutex::new(BTreeMap::new()));
    tokio::spawn(async move {
        // Each key's thread, while the key is asked about.
        let mut threads: BTreeMap<K, Prober<I, T>> = BTreeMap::new();
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let idle = wanted.borrow().is_empty();
            tokio::select! {
                _ = tick.tick(), if !idle => {}
                changed = wanted.changed() => if changed.is_err() { return },
            }
            let now = wanted.borrow_and_update().clone();
            if idle {
                // Probed now: the next tick is a period away.
                tick.reset();
            }
            // A key no longer asked about: its thread ends once it's done with any probe.
            threads.retain(|key, _| now.contains_key(key));
            for (key, input) in now {
                let mut probing_now = probing.lock().unwrap();
                if let Some(since) = probing_now.get(&key).copied() {
                    if since.elapsed() >= STALLED_AFTER && !report(key, Probed::Stalled) {
                        return;
                    }
                    continue;
                }
                probing_now.insert(key.clone(), Instant::now());
                drop(probing_now);
                let (found, result) = oneshot::channel();
                let prober = threads.entry(key.clone()).or_insert_with(|| Prober::start(probe.clone(), key.clone()));
                if let Err(mpsc::SendError((input, found))) = prober.0.send((input, found)) {
                    // Its thread has ended (idle for [`KEPT_FOR`], or a probe panicked): a new one
                    // takes the probe.
                    *prober = Prober::start(probe.clone(), key.clone());
                    let _ = prober.0.send((input, found));
                }
                let (report, probing) = (report.clone(), probing.clone());
                tokio::spawn(async move {
                    let result = result.await;
                    // Under the lock the tick reports stalled by: it's over, then it's said.
                    let mut probing = probing.lock().unwrap();
                    probing.remove(&key);
                    if let Ok(found) = result {
                        report(key, Probed::Read(found));
                    }
                });
            }
        }
    });
}

/// How long a key's thread waits for its next probe before it ends. A key probed every 2 s, as
/// each disk is ([`super::space_every`]), keeps one thread; one probed seldom, as each torrent in
/// librqbit is by `actor::letgo` (every 5 s), leaves none parked between probes.
const KEPT_FOR: Duration = Duration::from_secs(3);

/// A key's thread: probes with each input it's sent, and sends back what it found. Not tokio's
/// blocking pool: a probe that never returns mustn't hold up its shutdown.
struct Prober<I, T>(mpsc::Sender<(I, oneshot::Sender<T>)>);

impl<I: Send + 'static, T: Send + 'static> Prober<I, T> {
    fn start<K: Send + Sync + 'static>(probe: Probe<K, I, T>, key: K) -> Self {
        let (inputs, asked) = mpsc::channel::<(I, oneshot::Sender<T>)>();
        std::thread::spawn(move || {
            // Ends once the key is no longer asked about, or none comes for a while.
            while let Ok((input, found)) = asked.recv_timeout(KEPT_FOR) {
                let _ = found.send(probe(&key, &input));
            }
        });
        Self(inputs)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::thread::ThreadId;

    use tokio::sync::mpsc as tokio_mpsc;

    use super::*;

    /// Sent the thread's id as a thread that probed ends: a thread-local's drop runs as its thread does.
    struct Ends(tokio_mpsc::UnboundedSender<ThreadId>, ThreadId);

    impl Drop for Ends {
        fn drop(&mut self) {
            let _ = self.0.send(self.1);
        }
    }

    thread_local! {
        static ENDS: std::cell::RefCell<Option<Ends>> = const { std::cell::RefCell::new(None) };
    }

    /// A watch of `wanted` whose probe answers with the thread it ran on, what it reported, and
    /// the threads that ended.
    fn watching(
        wanted: channel::Receiver<BTreeMap<u32, ()>>,
        every: Duration,
    ) -> (tokio_mpsc::UnboundedReceiver<(u32, ThreadId)>, tokio_mpsc::UnboundedReceiver<ThreadId>) {
        let (ends, ended) = tokio_mpsc::unbounded_channel();
        let probe: Probe<u32, (), ThreadId> = Arc::new(move |_, _| {
            let thread = std::thread::current().id();
            ENDS.with(|e| {
                e.borrow_mut().get_or_insert_with(|| Ends(ends.clone(), thread));
            });
            thread
        });
        let (reports, reported) = tokio_mpsc::unbounded_channel();
        watch(probe.clone(), wanted, every, move |key, found| {
            if let Probed::Read(thread) = found {
                let _ = reports.send((key, thread));
            }
            true
        });
        (reported, ended)
    }

    /// A key probed seldom leaves no thread waiting for its next probe.
    #[tokio::test]
    async fn a_key_probed_seldom_keeps_no_thread() {
        let (_wanted, asked) = channel::channel(BTreeMap::from([(1, ())]));
        let (mut reported, mut ended) = watching(asked, Duration::from_secs(60));
        let (_, thread) = tokio::time::timeout(Duration::from_secs(20), reported.recv()).await.unwrap().unwrap();
        let gone = tokio::time::timeout(Duration::from_secs(20), ended.recv()).await.expect("the key's thread stayed").unwrap();
        assert_eq!(gone, thread);
    }

    /// With no key to probe, the watch sleeps until it's given one: the runtime doesn't wake for it
    /// while a minute goes by, then probes the key it's given at once.
    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn a_watch_with_nothing_to_probe_sleeps() {
        let (wanted, asked) = channel::channel(BTreeMap::new());
        let (mut reported, _ended) = watching(asked, Duration::from_millis(500));
        tokio::task::yield_now().await;
        let metrics = tokio::runtime::Handle::current().metrics();
        let parked = metrics.worker_park_count(0);
        tokio::time::sleep(Duration::from_secs(60)).await;
        let woken = metrics.worker_park_count(0) - parked;
        // The timer wheel wakes a few times on the way to a minute; a ticking watch, over a hundred.
        assert!(woken <= 10, "woke {woken} times with nothing to probe");
        // The probe runs on a thread of its own: a paused clock would run out the wait for it.
        tokio::time::resume();
        wanted.send_replace(BTreeMap::from([(1, ())]));
        let (key, _) = tokio::time::timeout(Duration::from_secs(20), reported.recv()).await.unwrap().unwrap();
        assert_eq!(key, 1);
    }

    /// A key is probed again at once when `wanted` is sent as it was (`send_modify`), well before its
    /// tick: how the actor has a disk probed when it knows its free space moved (#932). The tick is an
    /// hour away, so a second report within the wait is the one asked for.
    #[tokio::test]
    async fn a_key_touched_again_is_probed_at_once() {
        let (wanted, asked) = channel::channel(BTreeMap::from([(1, ())]));
        let (mut reported, _ended) = watching(asked, Duration::from_secs(3600));
        tokio::time::timeout(Duration::from_secs(20), reported.recv()).await.unwrap().unwrap();
        wanted.send_modify(|_| {});
        tokio::time::timeout(Duration::from_secs(20), reported.recv()).await.expect("the second probe waited for its tick").unwrap();
    }

    /// Each key's probes run on one thread of its own, which ends once the key isn't asked about.
    #[tokio::test]
    async fn each_key_is_probed_on_a_thread_of_its_own_while_asked_about() {
        let (wanted, asked) = channel::channel(BTreeMap::from([(1, ()), (2, ())]));
        let (mut reported, mut ended) = watching(asked, Duration::from_millis(5));
        let mut threads: BTreeMap<u32, HashSet<ThreadId>> = BTreeMap::new();
        for _ in 0..10 {
            let (key, thread) = tokio::time::timeout(Duration::from_secs(20), reported.recv()).await.unwrap().unwrap();
            threads.entry(key).or_default().insert(thread);
        }
        assert_eq!(threads.len(), 2);
        assert!(threads.values().all(|t| t.len() == 1), "a key probed on more than one thread: {threads:?}");
        assert_ne!(threads[&1], threads[&2]);
        wanted.send_replace(BTreeMap::new());
        let mut gone = HashSet::new();
        for _ in 0..2 {
            let thread = tokio::time::timeout(Duration::from_secs(20), ended.recv())
                .await
                .expect("a key no longer asked about left its thread behind")
                .unwrap();
            gone.insert(thread);
        }
        let probed: HashSet<ThreadId> = threads.values().flatten().copied().collect();
        assert_eq!(gone, probed, "the threads that ended are the ones that probed");
    }
}

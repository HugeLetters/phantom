//! Looking at what lives on a disk without ever waiting for one (`statfs`, `read_dir` and `stat`
//! can hang on a network volume that stops answering): one watcher for every kind of probe
//! ([`super::space`] for each destination's disk, [`super::default_folder`] for the default
//! folder, `actor::letgo` for the missing files deleted by hand that librqbit has open).
//!
//! [`watch`] probes each key it's asked about every `every`, and at once when the keys change, at
//! most one probe at a time per key, and tells `report` what it found if that's not what it last said of
//! the key: the polling stays here, and the actor hears only of changes (#478). What was said is forgotten
//! as the keys change, or are sent again, and what `report` didn't take isn't said. A key's probes run on a
//! thread of its own, kept between probes that come close together ([`KEPT_FOR`]); with no key to
//! probe, nothing ticks. A probe that has taken longer than [`STALLED_AFTER`] is reported
//! [`Probed::Stalled`]
//! until it answers. A stalled report never overtakes the answer it's about: `report`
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

/// The probes under way, since when, and what was last said of each key.
struct Known<K, T> {
    probing: BTreeMap<K, Instant>,
    said: BTreeMap<K, Probed<T>>,
}

impl<K: Ord + Clone, T: Clone + PartialEq> Known<K, T> {
    /// Tells `report` what was `found` of `key`, unless that's what was last said of it.
    fn say(&mut self, key: K, found: Probed<T>, report: &impl Fn(K, Probed<T>) -> bool) {
        if self.said.get(&key) != Some(&found) && report(key.clone(), found.clone()) {
            self.said.insert(key, found);
        }
    }
}

/// Probes each key `wanted` says (with the input to probe with) as above. Ends when `wanted`'s
/// sender goes. `report` says whether it was taken, and must not block.
pub fn watch<K, I, T>(
    probe: Probe<K, I, T>,
    mut wanted: channel::Receiver<BTreeMap<K, I>>,
    every: Duration,
    report: impl Fn(K, Probed<T>) -> bool + Send + Sync + 'static,
) where
    K: Ord + Clone + Send + Sync + 'static,
    I: Clone + Send + Sync + 'static,
    T: Clone + PartialEq + Send + 'static,
{
    let report = Arc::new(report);
    let known = Arc::new(Mutex::new(Known { probing: BTreeMap::new(), said: BTreeMap::new() }));
    tokio::spawn(async move {
        // Each key's thread, while the key is asked about.
        let mut threads: BTreeMap<K, Prober<I, T>> = BTreeMap::new();
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let idle = wanted.borrow().is_empty();
            let mut changed = false;
            tokio::select! {
                _ = tick.tick(), if !idle => {}
                sent = wanted.changed() => match sent {
                    Ok(()) => changed = true,
                    Err(_) => return,
                },
            }
            let now = {
                let now = wanted.borrow_and_update();
                changed |= now.has_changed();
                now.clone()
            };
            if changed {
                // Whoever listens may have forgotten a key that was gone for a moment.
                known.lock().unwrap().said.clear();
            }
            if idle {
                // Probed now: the next tick is a period away.
                tick.reset();
            }
            // A key no longer asked about: its thread ends once it's done with any probe.
            threads.retain(|key, _| now.contains_key(key));
            for (key, input) in now {
                let mut known_now = known.lock().unwrap();
                if let Some(since) = known_now.probing.get(&key).copied() {
                    if since.elapsed() >= STALLED_AFTER {
                        known_now.say(key, Probed::Stalled, &*report);
                    }
                    continue;
                }
                known_now.probing.insert(key.clone(), Instant::now());
                drop(known_now);
                let (found, result) = oneshot::channel();
                let prober = threads.entry(key.clone()).or_insert_with(|| Prober::start(probe.clone(), key.clone()));
                if let Err(mpsc::SendError((input, found))) = prober.0.send((input, found)) {
                    // Its thread has ended (idle for [`KEPT_FOR`], or a probe panicked): a new one
                    // takes the probe.
                    *prober = Prober::start(probe.clone(), key.clone());
                    let _ = prober.0.send((input, found));
                }
                let (report, known) = (report.clone(), known.clone());
                tokio::spawn(async move {
                    let result = result.await;
                    // Under the lock the tick reports stalled by: it's over, then it's said.
                    let mut known = known.lock().unwrap();
                    known.probing.remove(&key);
                    if let Ok(found) = result {
                        known.say(key, Probed::Read(found), &*report);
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
    use std::sync::Condvar;
    use std::sync::atomic::{AtomicUsize, Ordering};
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

    /// A disk whose keys all read as the same value, with how often each was probed. Key 1's probes wait while it's held.
    #[derive(Default)]
    struct Disk {
        value: AtomicUsize,
        probed: [AtomicUsize; 3],
        held: (Mutex<bool>, Condvar),
    }

    impl Disk {
        fn hold(&self, held: bool) {
            *self.held.0.lock().unwrap() = held;
            self.held.1.notify_all();
        }

        /// A watch of `wanted` on it, each report sent on, then taken if `takes` says so.
        fn watched(
            self: &Arc<Self>,
            wanted: channel::Receiver<BTreeMap<usize, ()>>,
            takes: impl Fn() -> bool + Send + Sync + 'static,
        ) -> tokio_mpsc::UnboundedReceiver<(usize, Probed<usize>)> {
            let disk = self.clone();
            let probe: Probe<usize, (), usize> = Arc::new(move |key, _| {
                disk.probed[*key].fetch_add(1, Ordering::SeqCst);
                if *key == 1 {
                    drop(disk.held.1.wait_while(disk.held.0.lock().unwrap(), |held| *held).unwrap());
                }
                disk.value.load(Ordering::SeqCst)
            });
            let (reports, reported) = tokio_mpsc::unbounded_channel();
            watch(probe, wanted, Duration::from_millis(5), move |key, found| {
                let _ = reports.send((key, found));
                takes()
            });
            reported
        }

        /// Returns once `key` was probed five times more: what the first four found has been said by then, if it was to be.
        async fn probes(&self, key: usize) {
            let done = self.probed[key].load(Ordering::SeqCst) + 5;
            let probed = async {
                while self.probed[key].load(Ordering::SeqCst) < done {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(20), probed).await.expect("no longer probed");
        }
    }

    async fn next<T>(reported: &mut tokio_mpsc::UnboundedReceiver<T>) -> T {
        tokio::time::timeout(Duration::from_secs(20), reported.recv()).await.expect("nothing was reported").unwrap()
    }

    /// Each probe's answer is reported only if it's another than the last, and one that wasn't taken as if it hadn't
    /// been said.
    #[tokio::test]
    async fn only_what_changed_is_reported_till_its_taken() {
        let disk = Arc::<Disk>::default();
        let (_wanted, asked) = channel::channel(BTreeMap::from([(0, ())]));
        let full = Arc::new(AtomicUsize::new(3));
        let left = full.clone();
        let takes = move || left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_err();
        let mut reported = disk.watched(asked, takes);
        for (value, refused) in [(0, 3), (7, 0), (8, 2)] {
            full.store(refused, Ordering::SeqCst);
            disk.value.store(value, Ordering::SeqCst);
            for _ in 0..=refused {
                assert_eq!(next(&mut reported).await, (0, Probed::Read(value)));
            }
            disk.probes(0).await;
            assert!(reported.try_recv().is_err(), "said again with nothing new");
        }
    }

    /// What was said of a key is said again once the keys were sent anew, though it's asked about again before the watch
    /// saw it gone: whoever listens forgot it.
    #[tokio::test]
    async fn a_key_asked_about_again_is_reported_again() {
        let disk = Arc::<Disk>::default();
        let keys = BTreeMap::from([(0, ())]);
        let (wanted, asked) = channel::channel(keys.clone());
        let mut reported = disk.watched(asked, || true);
        assert_eq!(next(&mut reported).await, (0, Probed::Read(0)));
        disk.probes(0).await;
        wanted.send_replace(BTreeMap::new());
        wanted.send_replace(keys);
        assert_eq!(next(&mut reported).await, (0, Probed::Read(0)));
    }

    /// A probe that doesn't answer is said to be stalled once, however many ticks go by, and no other is made of its key;
    /// its answer is then reported, though it's what was said before.
    #[tokio::test]
    async fn a_stalled_probe_is_reported_once_and_so_is_its_answer() {
        let disk = Arc::<Disk>::default();
        let (_wanted, asked) = channel::channel(BTreeMap::from([(1, ()), (2, ())]));
        let mut reported = disk.watched(asked, || true);
        let first = [next(&mut reported).await, next(&mut reported).await];
        assert!(first.contains(&(1, Probed::Read(0))) && first.contains(&(2, Probed::Read(0))), "{first:?}");
        disk.hold(true);
        assert_eq!(next(&mut reported).await, (1, Probed::Stalled));
        let probed = disk.probed[1].load(Ordering::SeqCst);
        // The other key's probes tell the ticks.
        disk.probes(2).await;
        assert!(reported.try_recv().is_err(), "said to be stalled again");
        assert_eq!(disk.probed[1].load(Ordering::SeqCst), probed, "probed again meanwhile");
        disk.hold(false);
        assert_eq!(next(&mut reported).await, (1, Probed::Read(0)));
    }

    /// A watch of `wanted` whose probe answers with the thread it ran on, each time anew, what it reported, and
    /// the threads that ended.
    fn watching(
        wanted: channel::Receiver<BTreeMap<u32, ()>>,
        every: Duration,
    ) -> (tokio_mpsc::UnboundedReceiver<(u32, ThreadId)>, tokio_mpsc::UnboundedReceiver<ThreadId>) {
        let (ends, ended) = tokio_mpsc::unbounded_channel();
        let probes = AtomicUsize::new(0);
        let probe: Probe<u32, (), (ThreadId, usize)> = Arc::new(move |_, _| {
            let thread = std::thread::current().id();
            ENDS.with(|e| {
                e.borrow_mut().get_or_insert_with(|| Ends(ends.clone(), thread));
            });
            (thread, probes.fetch_add(1, Ordering::SeqCst))
        });
        let (reports, reported) = tokio_mpsc::unbounded_channel();
        watch(probe.clone(), wanted, every, move |key, found| {
            if let Probed::Read((thread, _)) = found {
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

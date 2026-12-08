//! Looking at what lives on a disk without ever waiting for one (`statfs`, `read_dir` and `stat`
//! can hang on a network volume that stops answering): one watcher for every kind of probe
//! ([`super::space`] for each destination's disk, [`super::default_folder`] for the default
//! folder, `actor::letgo` for the missing files deleted by hand that librqbit has open).
//!
//! [`watch`] probes each key it's asked about every `every`, and at once when the keys change,
//! each probe in a thread of its own, at most one at a time per key, and tells `report` what it
//! found. A probe that has taken longer than [`STALLED_AFTER`] is reported [`Probed::Stalled`],
//! each tick, until it answers. A stalled report never overtakes the answer it's about: `report`
//! is called with the bookkeeping locked, by the tick and by the probe's task alike, so once a probe
//! has answered, nothing says it's stalled.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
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
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                changed = wanted.changed() => if changed.is_err() { return },
            }
            let now = wanted.borrow_and_update().clone();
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
                let (probe, at, with) = (probe.clone(), key.clone(), input);
                // Not tokio's blocking pool: a probe that never returns mustn't hold up its shutdown.
                std::thread::spawn(move || {
                    let _ = found.send(probe(&at, &with));
                });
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

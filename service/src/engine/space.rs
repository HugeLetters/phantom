//! Free space (#127): each disk's free space against what the torrents downloading to it still
//! need. A warning, never a block: nothing here refuses or stops anything.
//!
//! There's no machine: whether a disk or a torrent is short follows from the latest facts alone
//! ([`proto::Volume::short`], [`proto::Volume::too_big`]), with nothing remembered between them.
//!
//! Free space is what the system shows ([`crate::platform::disk`]: on the Mac Finder's, purgeable space counted),
//! and a disk is called by its own name
//! (`NSURLVolumeLocalizedNameKey`).
//!
//! The disks are read off the actor: `statfs`, Foundation and `stat` can hang on a network volume that stops
//! answering, and the actor must go on answering. [`watch`] probes each destination the actor
//! asks about ([`Wanted`]) in a thread of its own, at most one at a time per destination, and its
//! readings come back to the actor as messages ([`Report`]). One that takes longer than
//! [`STALLED_AFTER`] is reported stalled: its disk's free space is unknown until it answers.
//! Every snapshot then groups the torrents' needs by disk ([`volumes`]).
//!
//! What a torrent needs is what its files still have to take on disk: each file it's getting,
//! less what's already allocated to it ([`allocated`]), whatever librqbit says it has. librqbit
//! sets each file's length when it initialises a torrent, which takes the whole of it on HFS+ and
//! exFAT and nothing on APFS (sparse), so counting what's left of the download would count a
//! preallocated file twice: once as taken, once as needed. And a check reads the files without
//! writing them, so it never raises what a torrent needs.
//!
//! On APFS, the volumes of one container share its free space, and statfs says all of it for
//! each: torrents on two volumes of one container are each held against the whole, not together.
//! Rare (the startup disk's data is one volume), so not added up.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use std::time::Duration;

use proto::{AbsolutePath, Needs, TorrentId, Volume};
use tokio::sync::watch as channel;

use crate::platform::Fresh;
use crate::platform::fs::{self, MetadataExt};

/// How long a probe of a destination may take before its disk is taken to be stalled.
pub const STALLED_AFTER: Duration = Duration::from_secs(2);

/// What the actor knows of a destination's disk: where it's mounted, and what's free there unless
/// the last probe stalled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub mount: AbsolutePath,
    pub name: String,
    pub free_bytes: Option<u64>,
}

/// The destinations to probe, each with the files whose allocation counts there.
pub type Wanted = BTreeMap<AbsolutePath, Files>;

/// Files with the length each comes to (the longest, where two torrents have it). They're hashed, not sorted: this is
/// made at every publish, and sorting paths compares them part by part (#478).
pub type Files = HashMap<PathBuf, u64>;

/// What a probe found at a destination: its disk (`None` when statfs can't reach it, or when no file needs space on
/// it, so nobody asks what's free), and the bytes allocated to each file asked about (0 for one that isn't there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub disk: Option<crate::platform::Disk>,
    pub allocated: HashMap<PathBuf, u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Read(Reading),
    /// The probe has taken longer than [`STALLED_AFTER`], and is still going.
    Stalled,
}

/// A reading of one destination, for the actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub destination: AbsolutePath,
    pub found: Found,
}

/// How a destination is probed: [`probe`], or in tests one that stalls.
pub type Probe = Arc<dyn Fn(&Path, &Files) -> Reading + Send + Sync>;

/// Counts the moments a disk's free space is known to have moved (see [`moved`]).
static MOVED: AtomicU64 = AtomicU64::new(0);

/// Says free space moved now (a write failed for lack of space, a download completed, a check the
/// user asked for): the next probe of each destination reads its disk afresh, not what was kept.
pub fn moved() {
    MOVED.fetch_add(1, Ordering::SeqCst);
}

/// stat of each file, and statfs of the destination if one of them still needs space: Finder's figure costs about
/// 9 ms of processor time a call, which was nearly all a seeding service used (#478). A destination is read afresh the first time,
/// after its disk couldn't be reached (it may be another drive's now), and after each [`moved`];
/// otherwise a reading kept a moment will do ([`Fresh`]).
pub fn probe() -> Probe {
    // The [`moved`] count each destination was last read at; none for one new or not reached.
    let read_at: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());
    Arc::new(move |destination, files| {
        let mut taken: HashMap<PathBuf, u64> = files.keys().map(|f| (f.clone(), allocated(f))).collect();
        let growing: Vec<&PathBuf> = files.iter().filter(|(f, len)| taken[*f] < **len).map(|(f, _)| f).collect();
        if growing.is_empty() {
            read_at.lock().unwrap().remove(destination);
            return Reading { disk: None, allocated: taken };
        }
        let moved = MOVED.load(Ordering::SeqCst);
        let fresh = if read_at.lock().unwrap().get(destination) == Some(&moved) { Fresh::Recent } else { Fresh::Now };
        let disk = crate::platform::disk(destination, fresh);
        {
            let mut read_at = read_at.lock().unwrap();
            if disk.is_some() {
                read_at.insert(destination.to_path_buf(), moved);
            } else {
                read_at.remove(destination);
            }
        }
        // What's free, then what's taken: a file that grew in between needs less, never more than was free for it.
        for file in growing {
            taken.insert(file.clone(), allocated(file));
        }
        Reading { disk, allocated: taken }
    })
}

/// The bytes the file takes on disk: 0 when it isn't there, or a sparse file nothing was written
/// to yet.
pub fn allocated(file: &Path) -> u64 {
    fs::symlink_metadata(file).map_or(0, |m| m.blocks() * 512)
}

/// What a torrent still needs on its disk: each of its `files` (its length, what's allocated to
/// it) less what's taken, or `None` while one hasn't been probed.
pub fn needs(files: impl IntoIterator<Item = (u64, Option<u64>)>) -> Option<u64> {
    files.into_iter().map(|(len, allocated)| Some(len.saturating_sub(allocated?))).sum()
}

/// Probes each destination `wanted` says every `every`, and at once when it changes
/// ([`super::probes::watch`]), and tells `report` what it found, as it changes: while a probe has taken longer than
/// [`STALLED_AFTER`], that it's stalled.
pub fn watch(probe: Probe, wanted: channel::Receiver<Wanted>, every: Duration, report: impl Fn(Report) -> bool + Send + Sync + 'static) {
    let probe: super::probes::Probe<AbsolutePath, Files, Reading> = Arc::new(move |destination, files| probe(destination, files));
    super::probes::watch(probe, wanted, every, move |destination, found| {
        let found = match found {
            super::probes::Probed::Read(reading) => Found::Read(reading),
            super::probes::Probed::Stalled => Found::Stalled,
        };
        report(Report { destination, found })
    });
}

/// Each disk with the torrents that still need space on it, by mount: `needs` is each torrent's
/// destination and what it still needs, `disks` what's known of each destination. A torrent that
/// needs nothing, or whose destination isn't on a known disk, counts nowhere. A disk's free space
/// is unknown only when no destination on it says it.
pub fn volumes<'a>(
    needs: impl IntoIterator<Item = (TorrentId, &'a AbsolutePath, u64)>,
    disks: &BTreeMap<AbsolutePath, Known>,
) -> Vec<Volume> {
    let mut by_disk: BTreeMap<&AbsolutePath, Volume> = BTreeMap::new();
    for (id, destination, bytes) in needs {
        let Some(disk) = disks.get(destination).filter(|_| bytes > 0) else { continue };
        let volume = by_disk.entry(&disk.mount).or_insert_with(|| Volume {
            mount: disk.mount.clone(),
            name: disk.name.clone(),
            free_bytes: None,
            needs: Vec::new(),
        });
        volume.free_bytes = volume.free_bytes.or(disk.free_bytes);
        volume.needs.push(Needs { id, bytes });
    }
    let mut volumes: Vec<Volume> = by_disk.into_values().collect();
    for volume in &mut volumes {
        volume.needs.sort_by_key(|n| n.id);
    }
    volumes
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Destinations, spread over three disks.
    fn destination(i: usize) -> AbsolutePath {
        AbsolutePath::new(format!("/d{i}")).unwrap()
    }

    fn disks(free: [u64; 3], on: [usize; 5]) -> BTreeMap<AbsolutePath, Known> {
        (0..5)
            .map(|i| {
                let d = on[i];
                (
                    destination(i),
                    Known { mount: AbsolutePath::new(format!("/m{d}")).unwrap(), name: format!("Disk {d}"), free_bytes: Some(free[d]) },
                )
            })
            .collect()
    }

    proptest! {
        /// Every torrent that needs something is on its disk's volume with what it needs, and on no
        /// other; a disk is short exactly when its torrents' needs add up to more than is free, and
        /// a torrent too big exactly when it alone needs more.
        #[test]
        fn each_disk_has_its_torrents_needs_against_its_free_space(
            free in proptest::array::uniform3(0..100u64),
            on in proptest::array::uniform5(0..3usize),
            needs in proptest::collection::vec((0..5usize, 0..60u64), 0..12),
        ) {
            let disks = disks(free, on);
            let destinations: Vec<AbsolutePath> = (0..5).map(destination).collect();
            let volumes = volumes(needs.iter().enumerate().map(|(id, &(d, b))| (id as TorrentId, &destinations[d], b)), &disks);
            for (id, &(d, bytes)) in needs.iter().enumerate() {
                let holding: Vec<&Volume> = volumes.iter().filter(|v| v.needs.iter().any(|n| n.id == id as TorrentId)).collect();
                if bytes == 0 {
                    prop_assert!(holding.is_empty(), "torrent {} needs nothing", id);
                    continue;
                }
                prop_assert_eq!(holding.len(), 1);
                prop_assert_eq!(&holding[0].mount, &disks[&destinations[d]].mount);
                prop_assert_eq!(holding[0].too_big(id as TorrentId), (bytes > free[on[d]]).then_some(bytes));
            }
            #[expect(clippy::needless_range_loop, reason = "disk is a number too: a mount's name and a key of on")]
            for disk in 0..3 {
                let total: u64 = needs.iter().filter(|(d, _)| on[*d] == disk).map(|(_, b)| b).sum();
                let mount = AbsolutePath::new(format!("/m{disk}")).unwrap();
                let volume = volumes.iter().find(|v| v.mount == mount);
                prop_assert_eq!(volume.is_some(), total > 0, "a volume exactly for a disk that's needed");
                if let Some(volume) = volume {
                    prop_assert_eq!(volume.needs_bytes(), total);
                    prop_assert_eq!(volume.short(), total > free[disk]);
                }
            }
        }
    }

    proptest! {
        /// A torrent needs what its files still have to take: each one's length less what's
        /// allocated to it, never below nothing (a preallocated file needs nothing more, one with
        /// more blocks than bytes no less); unknown while one of them hasn't been probed.
        #[test]
        fn a_torrent_needs_its_files_less_what_they_take(files in proptest::collection::vec((0..1000u64, proptest::option::of(0..1200u64)), 0..6)) {
            let want = files.iter().all(|(_, a)| a.is_some()).then(|| files.iter().map(|(len, a)| len.saturating_sub(a.unwrap())).sum::<u64>());
            prop_assert_eq!(needs(files.iter().copied()), want);
        }

        /// A destination whose probe stalled leaves its disk's free space unknown, unless another
        /// destination on the same disk says it: then nothing there is short.
        #[test]
        fn a_disk_nobody_could_read_has_its_free_space_unknown(stalled in proptest::array::uniform5(any::<bool>()), on in proptest::array::uniform5(0..3usize)) {
            let mut disks = disks([1, 1, 1], on);
            for (i, &s) in stalled.iter().enumerate() {
                if s {
                    disks.get_mut(&destination(i)).unwrap().free_bytes = None;
                }
            }
            let destinations: Vec<AbsolutePath> = (0..5).map(destination).collect();
            let volumes = volumes((0..5).map(|i| (i as TorrentId, &destinations[i], 10)), &disks);
            for volume in volumes {
                let known = (0..5).any(|i| !stalled[i] && disks[&destinations[i]].mount == volume.mount);
                prop_assert_eq!(volume.free_bytes.is_some(), known);
                prop_assert_eq!(volume.short(), known);
            }
        }
    }

    /// A disk is asked what's free only while a file there needs space.
    #[test]
    fn a_disk_whose_files_are_whole_isnt_asked() {
        let dir = tempfile::tempdir().unwrap();
        crate::platform::fake_disk(dir.path(), 1 << 40, None);
        let file = dir.path().join("file");
        std::fs::write(&file, [1; 100_000]).unwrap();
        let read = |len: u64| probe()(dir.path(), &Files::from([(file.clone(), len)]));
        let whole = read(1);
        assert_eq!(whole.disk, None);
        assert_eq!(whole.allocated, HashMap::from([(file.clone(), allocated(&file))]));
        assert!(read(1 << 30).disk.is_some());
    }

    /// The issue's table, pinned as it's written: 5 free; 6 then 2 warns the 6 and the disk, 4 then 2 the disk only.
    #[test]
    fn the_issues_examples() {
        let disks = disks([5, 0, 0], [0; 5]);
        let at = destination(0);
        let big = volumes([(0, &at, 6), (1, &at, 2)], &disks).remove(0);
        assert_eq!((big.short(), big.too_big(0), big.too_big(1)), (true, Some(6), None));
        let small = volumes([(0, &at, 4), (1, &at, 2)], &disks).remove(0);
        assert_eq!((small.short(), small.too_big(0), small.too_big(1)), (true, None, None));
    }
}

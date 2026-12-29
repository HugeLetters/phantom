# Phantom's footprint: memory, idle CPU, wakeups, startup

The measuring half of [#478](https://github.com/HugeLetters/phantom/issues/478): what the service and the GUI cost while they run, and where that goes. The fixes are separate issues; nothing here changes code, but for the last part, [the service with nothing to do](#the-service-with-nothing-to-do-2026-12-28), which has its fixes with it.

Measured 2026-12-05 on master at `efe9fda4` (librqbit fork rev `2692848`, Rune rev `0e48b55`), release build (`cargo build --release --workspace`, so the GUI's default feature `headless` was on; what users install is built without it).

## Where and how

**The machine is Linux, not macOS:** the Linux laptop (Ubuntu, kernel 7.0, 16 cores, 14 GB, AMD Lucienne, btrfs home). The user's Mac was left alone. The laptop had no logged-in desktop, so the GUI ran in a headless `sway` (`WLR_BACKENDS=headless`, 1920×1080), with no GPU access: Rune painted on the CPU into Wayland shared memory, with lavapipe (Mesa's software Vulkan) loaded. Other agents' test runs shared the laptop (load 3–20 on 16 cores), so the CPU figures carry some noise. The wakeup counts and syscall traces barely depend on load.

Each run had its own temp `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR`. The GUI was started first, and it started the service. After 30 s to settle, the run took:

- **RSS, PSS, threads:** `/proc/<pid>/status` and `smaps_rollup`, at the start and end of a 60 s window.
- **CPU%:** `pidstat -u`, 1 s samples over 60 s.
- **Wakeups/s:** `pidstat -t -w`: voluntary context switches per second, summed over threads. Each one is a sleep that ended, so this stands in for `powermetrics`' idle wakeups.
- **Where the wakeups come from:** `strace -f -tt` for 20 s (sleep lengths, paths stat'ed and opened) and `perf record -g` for 20 s while downloading.
- **Startup:** wall time from `exec` to the GUI's window being in sway's tree (`swaymsg -t get_tree`), and of `phantom list` against a stopped service (the CLI spawns it and waits for its answer).

The states:

- **Idle:** 0 torrents.
- **10 seeding:** 10 single-file torrents of 200 MiB each (256 KiB pieces, random data, marked private, no tracker), added over files already on disk. All 10 seeding, with 0 peers.
- **1 downloading:** the Debian 13.8 netinst ISO (758 MiB, public swarm) with the download limit at 2 MiB/s, so it stayed downloading for the whole window (35–115 peers). Unthrottled it finished in about 15 s at 58 MiB/s. For CPU per MiB, the Ubuntu 24.04.3 desktop ISO (5.9 GiB) was also profiled unthrottled, at 31–55 MiB/s.

## The numbers

| State | Process | RSS (PSS) | CPU% | Wakeups/s | Threads |
|---|---|---|---|---|---|
| Idle, 0 torrents | service | 15.5 MB (15 MB) | 0.15 | 27 | 20 |
| | GUI | 244–262 MB (233 MB) | 0.00 | 4 | 55 |
| 10 seeding, 0 peers | service | 24 MB (21 MB) | 1.1 | 163 (+19 involuntary) | 20 |
| | GUI | 264 MB (251 MB) | 0.02 | 4 | 55 |
| 1 downloading, 2 MiB/s | service | 36–43 MB (34–40 MB) | 17–20 | 2,450–2,500 | 27–33 |
| | GUI | 249–263 MB | 0.9–1.2 | 18 | 54 |
| 1 downloading, unthrottled ~43 MiB/s | service | 57 MB | 109 (one core) | 10,800 | 58 |
| Just finished (758 MiB), seeding, 0 peers | service | 42–46 MB | 0.7 | 77 | 21 |

Startup (5 runs each, warm page cache):

| What | Time |
|---|---|
| `phantom list` with the service stopped: spawn, hello, answer | 0.11–0.13 s (0.28 s and 2.2 s on the first run after a fresh build, cold page cache) |
| GUI exec to window mapped | 0.13–0.33 s |
| GUI exec to the service process existing | 0.17–0.53 s |

Binary sizes (release, not stripped, no LTO): `phantom-gui` 61 MB (45.8 MB text), `phantom-service` 32 MB (22.4 MB text), `phantom` 3 MB.

What the figures say:

- **The service is lean in memory:** 15 MB idle, about 0.8 MB more per idle seeding torrent of 800 pieces, 36–57 MB while downloading. It is not lean in wakeups: 27/s with nothing to do, 163/s for 10 torrents that have no peers.
- **The GUI doesn't redraw while idle.** Its main thread slept through the whole idle and seeding windows. All 4 wakeups/s were two `zbus` worker threads (finding 11). While downloading it redraws about 10 times a second, once per snapshot.
- **The GUI's memory here is Linux software rendering**, and doesn't predict macOS. Of 262 MB: 140 MB is anonymous unnamed mappings (lavapipe's device memory and per-thread malloc arenas), 49 MB is `libLLVM.so` (lavapipe's JIT), 31 MB is the binary's own code, and 16 MB is the `rune-frame` memfd (the window's shared-memory frames). It stayed flat for 3 minutes idle. In one of two idle runs, RSS fell by itself to 96 MB (anonymous memory 11 MB) after about 90 s. A second 3-minute run didn't repeat it, but it suggests most of the 140 MB can be released.
- **A 2 MiB/s limit costs more CPU per byte than no limit:** 17–20% at 2 MiB/s (about 9% per MiB/s) against 109% at about 43 MiB/s (about 2.5% per MiB/s). The fixed part is the peers' tasks, the rate limiter (finding 6) and the file system (finding 7).
- **Fewer runtime threads cost no CPU.** With `TOKIO_WORKER_THREADS=2` (the service's `#[tokio::main]` reads it), seeding and downloading used the same CPU and wakeups as with 16 workers: 1.04% against 1.12%, and 17.3% against 17–20%. The service had 14 fewer threads and 1–5 MB less RSS.

## What wastes the most, ranked

Ranked by what an idle user pays: wakeups and CPU with torrents that do nothing come first, then downloading, then memory and size. "Gain" is measured where a run isolated it, and estimated otherwise (marked ≈).

### 1. Every poll size-checks every torrent, changed or not

Every 500 ms (`POLL_EVERY`, [service/src/engine/mod.rs:96](../../service/src/engine/mod.rs#L96)) the actor polls each torrent ([actor.rs:711](../../service/src/engine/actor.rs#L711), [actor.rs:2100](../../service/src/engine/actor.rs#L2100)). The poll sends `Event::Observed` through `event()`, and after `carry_out` that loop always evaluates `self.size_checked(id)`, even though it uses the result only when the phase moved ([actor.rs:1322](../../service/src/engine/actor.rs#L1322)):

```rust
match self.size_checked(id) {
    Some(seen) if moved => event = Event::Observed(seen),
    _ => return Ok(()),
}
```

`size_checked` calls `files::unavailable` twice, once directly and once through `files::seen`. That is a `read_dir` of the destination each time ([files.rs:144](../../service/src/engine/files.rs#L144)), plus one `lstat` per file. `carry_out` can add another full size check through `may_run` → `any_doesnt_match` ([actor.rs:2026](../../service/src/engine/actor.rs#L2026)). With 10 seeding torrents, strace counted, in 20 s, 1,040 opens of the destination folder (52/s) and 88 `statx` of each file (4.4/s each). The periodic size check alone would make 0.6 opens/s per torrent ([actor.rs:713](../../service/src/engine/actor.rs#L713), every 5 s).

The opens wake more than the actor. Each `opendir` of a watched folder is an `IN_OPEN` event for the file watcher (notify 8.2 watches `OPEN`), so the `notify-rs inotify` thread woke 32 times a second (finding 4).

**Fix:** size-check in `event()` only when the phase moved (`if moved { … }`). Separately, have `unavailable` `stat` the folder rather than open it, keeping `read_dir` for the reasons it must tell apart (permission). **Gain:** ≈50 opens/s and ≈40 stats/s less for 10 seeding torrents, and the 32 inotify wakeups/s they cause. That is ≈30% of the seeding service's wakeups, and the same share again per torrent added.

**Status (2026-12-10, [#927](https://github.com/HugeLetters/phantom/issues/927)): the first part is done.** At `0a7c191a` the tail of `event()` still size-checked every polled torrent; the poll was its only per-poll caller (`may_start` and `may_run` ask only when a start or a priority change is next). The result was thrown away unless the phase moved, so no file gone or cut short (rules 3 and 10) was noticed by it: those come from the 5 s tick, the watcher and commands, as before. `event()` now size-checks only once the phase moved. One thing the discarded check did was to ask each drive a question at every poll, which is how a drive that stops answering was found silent (#835) within 0.5 s, not at the next 5 s tick; `Actor::feel_drives` (since #1653 the drive watch, `drive_watch.rs`) keeps that with one `stat` per destination per poll (the 2 `stat`s/s added below). Same laptop, same 10 seeding torrents, release builds, temp `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR`, 20 s of `strace -f` and 30 s of `pidstat -w -t`:

| | before | after |
|---|---|---|
| opens of the destination | 55.9/s | 12.0/s |
| `statx` of the files | 43.9/s | 22.0/s |
| `stat` of the destination folder | 4.2/s | 6.2/s |
| voluntary wakeups/s (all threads) | 149 | 79 |

The second part (`stat` instead of `read_dir` in `unavailable`) is not worth it now. What's left of the opens is the 5 s tick (three per torrent) and the other watchers; the stats left are the disk probe's, two a second per file (finding 5). On macOS FSEvents doesn't report opens, so the opens cost no wakeups there, and the change risks which `Unavailable` reason a person sees (`a_destination_phantom_may_not_open_is_unavailable`). Findings 2 and 5 are what's left of the seeding service's wakeups.

### 2. librqbit samples each live torrent's speed every 100 ms

Each torrent librqbit runs has a `speed_estimator_updater` task: a snapshot of its counters, then `sleep(100 ms)`, for as long as the torrent lives. It doesn't stop while the torrent has no peers and nothing changes ([librqbit `torrent_state/live/mod.rs:308-333`](https://github.com/HugeLetters/rqbit/blob/df1a85297cf2d88f77c4fc0ca97f1d3014c74354/crates/librqbit/src/torrent_state/live/mod.rs#L308-L333)). For 10 seeding torrents that is 100 timer wakeups/s, which matches the four busiest runtime workers (31.7 + 30.7 + 30.7 + 21.5/s).

**Fix (our fork):** sample at 1 s, which is what Phantom shows. Better, park the task while the torrent has no live peers and wake it on the first connection. **Gain:** ≈90 wakeups/s for 10 idle seeds (≈9 per torrent), about 55% of the seeding service's wakeups. With finding 1, 10 idle seeds would cost about what 0 do.

**Status: done ([#928](https://github.com/HugeLetters/phantom/issues/928)).** The fork samples a torrent only while its counters can move, at the same 100 ms then ([librqbit.md](librqbit.md)).

### 3. The file watcher's debouncer ticks 16 times a second, always

`Watcher` uses `notify_debouncer_full::new_debouncer_opt(DEBOUNCE, None, …)` with a 250 ms timeout ([files.rs:57](../../service/src/engine/files.rs#L57), [files.rs:810](../../service/src/engine/files.rs#L810)). With no tick rate given, the debouncer's thread sleeps a quarter of that, 62.5 ms, in a loop, with or without events or watched folders (notify-debouncer-full 0.6.0 `lib.rs:643-668`). strace shows `clock_nanosleep(62500000)` back to back. That is 16 of the idle service's 27 wakeups/s, in every state.

**Fixed (#930):** the debouncer was made only while a folder is watched ([#943](https://github.com/HugeLetters/phantom/pull/943)), then dropped: `Watcher` takes notify's raw events, and a thread that sleeps until one comes reports the batch 250 ms after its first, as the debouncer did (the same paths; a report now comes 250 ms after the first event of a batch, where it came 250–312 ms after a path's last). Nothing was lost by it: the debouncer ran with `NoCache`, so it never paired a rename by file id (on macOS each half was reported as its own path before, and is now), and the only pairing left was inotify's cookie, whose two halves are both reported anyway. A path created and removed in a batch is now reported as removed (one more size check, never one fewer). Reads and closes, and off macOS writes, are not gathered, so they arm no timer. Measured 2026-12-10 on the laptop (release builds of master `0a7c191a` and of the fix, temp `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR`, one 4 MiB private torrent seeding with a client connected, 60 s of `pidstat -t -w` after 30 s): the service went from 47.1 to 32.7 voluntary context switches a second (the debouncer thread's 16.0 to none); with no torrents it is 3.9. What's left is findings 1 and 5 (`tokio-rt-worker`, 25/s), the drive thread (3/s) and notify's inotify thread (4/s, finding 4).

**Options considered:** pass `Some(DEBOUNCE)` as the tick rate (4/s; events then report up to 500 ms after they happen, not 312 ms). Or drop the debouncer: forward raw events to the actor and let it batch them on its own timer, armed only while events are pending, which costs 0/s idle. Create the watcher only once a torrent needs one. **Gain (both done):** 12–16 wakeups/s in every state, ≈60% of the idle service's.

### 4. The watcher hears opens and writes it then ignores (Linux)

notify 8.2's inotify backend watches `OPEN | MODIFY | CLOSE_WRITE | ATTRIB | CREATE | DELETE | MOVED_*` (notify `src/inotify.rs:427-434`). `goes` acts only on removals, renames and metadata changes ([files.rs:627](../../service/src/engine/files.rs#L627)). Every `pwrite` into a downloading file in a watched folder and every `opendir` of one (finding 1) still wakes the inotify thread and fills the debouncer's queue: 131 wakeups/s while downloading at 2 MiB/s and 32/s while seeding. At about 43 MiB/s the inotify thread took 5.7% of the service's CPU samples.

**Fixed (#931):** on Linux the watcher's folders are watched by `platform::Listener` (`platform/watch.rs`), which asks inotify for `CREATE | DELETE | MOVED_FROM | MOVED_TO | ATTRIB` (and `DELETE_SELF | MOVE_SELF` on a folder asked for) and nothing else; on macOS it is notify's FSEvents watcher, unchanged. It doesn't follow symbolic links to folders under a torrent's own folder (notify's did). Measured 2026-12-12 on the laptop, a debug test binary, a file written in 16 KiB pieces about 140 times a second and the folder opened 35 times a second for 10 s: notify's inotify thread had 140.8 voluntary context switches a second; ours, 0.1.

**Fix, as first written:** on Linux, watch with the mask `goes` needs: `DELETE | MOVED_FROM | MOVED_TO | DELETE_SELF | MOVE_SELF | ATTRIB`. That means the `inotify` crate directly, or a notify change upstream, since notify 8 can't narrow the mask. FSEvents on macOS doesn't report opens and coalesces writes per latency, so measure it there before acting. **Gain (Linux):** ≈130 wakeups/s and ≈5% of a core's samples while downloading, ≈32 wakeups/s while seeding (0 once finding 1 is fixed).

### 5. Fixed-period ticks with nothing to do

With 0 torrents, three separate 500 ms intervals fire out of phase: the actor's poll ([actor.rs:711](../../service/src/engine/actor.rs#L711)), and `probes::watch` for disk space ([actor.rs:550](../../service/src/engine/actor.rs#L550)) and for the default folder ([actor.rs:561](../../service/src/engine/actor.rs#L561)). Each `probes::watch` ticks even when it has no key to probe ([probes.rs:45](../../service/src/engine/probes.rs#L45)). Each timer wake then hands work across idle runtime workers. strace shows bursts of futex wakes at x.04, x.08 and x.09 every half second, about 11 wakeups/s across 4 workers.

While there are destinations, each probe tick spawns a new OS thread per key ([probes.rs:66](../../service/src/engine/probes.rs#L66)), 2 per second per destination disk and default folder (`clone3` 2.2/s while downloading). Each space probe also `statx`es every ancestor of the destination, up to `/`, twice a second.

**Done (#947, #932):** librqbit is polled only while a torrent is in librqbit, a `probes::watch` with an empty `wanted` doesn't tick, and a key keeps one probing thread. Free space is probed every 2 s (`engine::space_every`: 4 polls; the user's choice, 2026-12-11, over 5 s), and at once after a write fails for lack of space or a download completes (`Actor::probe_space_now`).

**Fix, as first written:** poll librqbit only while a torrent is in librqbit. Don't tick a `probes::watch` with an empty `wanted`. Probe space every 5 s, and at once after a write fails or a torrent completes. Keep one long-lived probing thread per key instead of a thread per probe. **Gain:** ≈10 wakeups/s idle. With finding 3, the idle service goes from 27 to ≈1 wakeup/s. Also 4 fewer thread creations/s and ≈8 fewer stats/s per destination while torrents exist.

### 6. A download limit makes every chunk wait on a second timer thread

With a speed limit set, librqbit asks `governor` for tokens on each 16 KiB chunk ([librqbit `limits.rs:34-37`](https://github.com/HugeLetters/rqbit/blob/df1a85297cf2d88f77c4fc0ca97f1d3014c74354/crates/librqbit/src/limits.rs#L34-L37)). governor sleeps with `futures-timer`, which runs its own thread outside tokio. At 2 MiB/s that thread had 6.9% of the service's CPU samples. Its wakes cross into the runtime: 51,050 `futex` calls in 15 s (3,400/s), and 3.5× the CPU per MiB of an unthrottled download.

**Fix (our fork):** acquire tokens per read rather than per chunk, and wait on tokio's timer, not `futures-timer`'s thread: a small token bucket on `tokio::time` in place of governor. **Gain:** ≈7% of a limited download's CPU directly, plus an unmeasured share of the futex traffic. Measure it again after the fix.

**Fixed ([#933](https://github.com/HugeLetters/phantom/issues/933)):** the fork's `limits.rs` is now a token bucket on `tokio::time`. Tokens are still taken per chunk; what changed is the wait. governor had every waiter sleep until the same moment and race, so all but one slept again. Now they queue, and only the one whose turn it is runs a timer. Measured 2026-12-11 as above, the Debian netinst at 2 MiB/s, without the GUI, three runs of master `7192c252` alternating with three of the fix (release builds; the laptop was busy, load 25–33):

| At 2 MiB/s | before | after |
|---|---|---|
| service CPU | 16–20% | 8.7–9.5% |
| `futures-timer` thread's share of samples | 12–13% | gone |
| `futex` calls in 15 s of `strace` | 19,300–20,300 | 7,500–8,800 |

Before that, the fork's first version of it (`81f29b06`) was compared with the old over local peers, a minute each: 100 KiB/s, 2 MiB/s and 20 MiB/s, one and several torrents, down and up. The average was within 0.2% of the limit, where governor let through 0.2% too much at 2 MiB/s and 1.5% at 20 MiB/s (it rounds a byte's share of a second to whole nanoseconds). Torrents and peers got more even shares, and a changed or removed limit took effect as soon. Two of its 20 MiB/s uploads stopped for a second or more while the laptop was busy (one ended the minute 6% short), and one of the old's nearly did; 27 more pairs, old beside new under load, had no pause in either. That version slowed a download whose limit it never reached (about 600 MiB/s, not 800), so in the final one nobody queues while the bucket has room: the two are level there, as far as a busy machine shows. **The final version, a minute each (2026-12-11, `98f21d10` against its parent `63859715`):** the fork's `Limits` driven directly, with no peers, from 1 or 8 tasks taking 16 KiB at a time on 2 runtime workers, old beside new, at 100 KiB/s, 2 MiB/s and 20 MiB/s, down and up, and 5 pairs each of 1 and 8 tasks at 20 MiB/s up. The laptop's load was 0.2–3 at the start of most runs (up to 12 in the first few). Neither version paused: the longest gap between two grants was 2–25 ms at 2 and 20 MiB/s and 161–170 ms at 100 KiB/s (a chunk's own 160 ms), the same in both. The average includes the bucket's one-second start, so it reads 1.7% over a limit in a minute.

| 60 s | average against the limit, before / after | CPU per MiB, before / after |
|---|---|---|
| 100 KiB/s | 101.6–101.7% / 101.6–101.7% | 6.4–13.6 ms / 7.7–10.0 ms (0.04–0.08 s in all: noise) |
| 2 MiB/s | 101.8–101.9% / 101.7% | 9.6–13.7 ms / 3.3–7.1 ms |
| 20 MiB/s, 12 runs each | 102.8–103.3% / 101.7% | 3.6–5.8 ms / 1.0–1.8 ms |

The old one keeps the 1.5% excess above; the new one is the same in every run. It has a quarter to a third of the CPU per MiB at 20 MiB/s. This is the limiter alone: it doesn't cover the sockets, the disk, or a limit set below what the peers send.

### 7. 16 KiB writes into sparse files (worst on btrfs)

librqbit writes each 16 KiB chunk as it arrives (`pwrite64` of 16,384 bytes, 190/s at 2 MiB/s) into a sparse file, and reads the whole piece back to hash it (`pread64`). On this laptop's btrfs, at 2 MiB/s, 36% of the service's samples were in the btrfs module, the top symbol being `steal_from_bitmap` (free-space allocation for each new extent). At 43 MiB/s that share drops to a few percent; there, `rep_movs` copying and SHA-1 lead.

**Fix (our fork):** keep a piece's chunks in memory and write the piece once, hashed as it's assembled; no read-back. This moves where a crash loses data from a chunk to a piece, so check it against [ADR 0014](../adr/0014-surprises-stop-check-decides.md) and what the engine assumes librqbit has written first. **Gain:** ≈30% of a slow download's CPU on btrfs; unknown on APFS, so measure on macOS before deciding.

**Measured on the Mac, not built ([#934](https://github.com/HugeLetters/phantom/issues/934)), 2026-12-11:** the gain is small, and pieces of 16 MiB lose as much as they gain. A prototype in the fork, a release build of librqbit alone (not Phantom's service) on the M3, downloaded 1 GiB of random bytes over loopback from 4 local peers; CPU is the downloading process's own, 2 or 3 runs each, with other agents' builds at the same time (load 10–18), so the milliseconds vary by a third between runs and the instructions by a few percent.

| | CPU as now | one write, hashed as it arrives | instructions per MiB |
|---|---|---|---|
| 2 MiB/s, 1 MiB pieces | 4.0–5.0% of a core | 3.3–3.5% | 18.9 M → 17.2 M |
| 43 MiB/s, 1 MiB pieces | 24–31% | 21–26% | 13.8 M → 11.5 M |
| 43 MiB/s, 16 MiB pieces | 18–28% | 23–31% | 13.9 M → 11.7 M |
| full speed, 1 MiB pieces | 3.0–3.3 ms per MiB | 2.3–2.7 ms | 10.9 M → 8.7 M |
| full speed, 16 MiB pieces | 3.2–3.4 ms per MiB | 2.6 ms | 12.2 M → 11.0 M |

- **The ceiling is low.** Writing nothing at all used 2.1–2.3 ms per MiB at full speed, about 1 ms less than now: that's all the disk costs on APFS. One write saves 0.5–0.7 ms of it, 2–3% of a core at 43 MiB/s. Most of the rest is the network.
- **Hashing as chunks arrive, still written 16 KiB at a time,** needs no memory, and saved nothing measurable: the read-back comes from the page cache.
- **Memory:** a peer fills a piece of its own, so 4 peers on 16 MiB pieces held 64 MiB, and 100 would hold 1.6 GB. It needs a budget (say 32 MiB for the session), and a piece that doesn't fit is written as now: both ways, and the choice between them, stay in the code.
- **Slower with 16 MiB pieces:** at full speed it took 3.2–3.6 s, not 2.0–3.2 s. macOS wrote all of it out at once (1,016 MiB counted as written by the time it ended, against 1 MiB as now).
- **Pause and stuck drives:** a pause waits 2 s for a write under way (#1136). 16 MiB on a drive at 5 MB/s takes 3 s, so a slow drive would count as one that doesn't answer, unless the piece is written in parts.
- **What a crash loses doesn't change:** a piece not yet hashed isn't counted today either. A start reads which pieces it has from the `.bitv`, and chunks short of a piece are got again; so are a pause's. Streaming reads only pieces it has, and a piece that doesn't hash would reach no file.

What it would take, about 200 lines in the fork by estimate: a buffer per piece being downloaded, within the budget; as the last chunk comes, hash it and write it in 1 MiB parts while it's still marked as hashing, then count it; drop the buffer when its piece goes back to the queue (a peer gone, a pause, a bad hash).

### 8. Choosing a piece walks every piece of the file

`ChunkTracker::iter_queued_pieces` builds the order (first piece, last piece, the rest) for each file from scratch and filters the whole range each time a peer reserves its next piece, collecting into a `Vec` ([librqbit `chunk_tracker.rs:236-249`](https://github.com/HugeLetters/rqbit/blob/df1a85297cf2d88f77c4fc0ca97f1d3014c74354/crates/librqbit/src/chunk_tracker.rs#L236-L249), [`file_info.rs:15-26`](https://github.com/HugeLetters/rqbit/blob/df1a85297cf2d88f77c4fc0ca97f1d3014c74354/crates/librqbit/src/file_info.rs#L15-L26)). On the 5.9 GiB ISO this was the top user-space symbol: 5.6% of all samples, plus 1.5% in the `Vec<ValidPieceIndex>` collect.

**Fix (our fork):** keep a cursor per file past the pieces already had or reserved, or a set of queued pieces, and don't allocate per reservation. **Gain:** ≈7% of a fast download's CPU; next to nothing for a slow one.

**Fixed ([#935](https://github.com/HugeLetters/phantom/issues/935)), 2026-12-11:** the fork stops at the first piece the peer has instead of collecting them all, and skips eight pieces at a time where none is queued. No cursor, so nothing to keep in step with priorities, selection or streams. One choice in a file of 23,600 pieces (the 5.9 GiB ISO at 256 KiB), on the laptop, release build, mean of 1,000 (load 4–10):

| Pieces already had | before | after | a peer that has none of those queued: before | after |
|---|---|---|---|---|
| 0 | 150 µs | 0.01 µs | 148 µs | 32 µs |
| 1,000 | 142 µs | 0.15 µs | 143 µs | 37 µs |
| 12,000 | 91 µs | 1.5 µs | 93 µs | 17 µs |
| 23,000 | 46 µs | 2.7 µs | 43 µs | 3.6 µs |

### 9. No release profile: no LTO, symbols kept

The workspace has no `[profile.release]`, and `scripts/package-mac.sh` builds with `cargo build --release --no-default-features`. That means 16 codegen units, no LTO, and symbols not stripped. The GUI binary is 61 MB, and 31 MB of its code was resident in the idle GUI. The service binary is 32 MB, with 14.7 MB resident.

**Fix:** `[profile.release]` with `lto = "fat"`, `codegen-units = 1` and `strip = "symbols"`, keeping symbols separately (dSYM) for crash reports. Weigh against the longer release build: packaging only, CI unaffected. **Gain:** ≈30–40% smaller binaries and ≈10 MB less resident code in the GUI. Measure it. Builds with `headless` off are already smaller, by an amount not measured here.

**Status: done ([#936](https://github.com/HugeLetters/phantom/issues/936)).** `[profile.release]` has fat LTO, one codegen unit and stripped symbols; `scripts/package-mac.sh` keeps the symbols in `dist/dSYMs/`.

### 10. 16 runtime workers for a service that needs 2

`#[tokio::main]` ([service/src/run.rs:222](../../service/src/run.rs#L222)) starts a worker per core: 16 here, 8 on the user's Mac. Measured with `TOKIO_WORKER_THREADS=2`: no change in CPU or wakeups, 14 fewer threads, 1–5 MB less RSS. At high download speeds, tokio's blocking pool grew the service to 58 threads; those idle out after 10 s.

**Fix:** `#[tokio::main(flavor = "multi_thread", worker_threads = 2)]`. Check the stalled-drive tests: the engine keeps blocking calls off the actor, but confirm none of them counts on a free worker. **Gain:** ≈3 MB RSS and 14 threads; no CPU.

**Status: done ([#937](https://github.com/HugeLetters/phantom/issues/937)).** The service runs 2 runtime workers (`service/src/run.rs`).

### 11. GUI: two `zbus` pool threads that never sleep for long (Linux)

The GUI's only idle wakeups, 2 + 2 per second, are the `blocking` crate's threads (`blocking-1`, `blocking-2`, pulled in by `zbus` for the Linux portal and accessibility). An idle thread waits 500 ms at a time and exits only when the pool is over its limit, so these two never exit (`blocking` 1.7.0 `lib.rs:261-309`). Not on macOS.

**Fix:** upstream (`blocking`: retire idle threads), or set `BLOCKING_MAX_THREADS` low at start. **Gain:** 4 wakeups/s, the whole of the Linux GUI's idle wakeups.

**Status: done ([#938](https://github.com/HugeLetters/phantom/issues/938)).** `gui/Cargo.toml` holds `blocking` at 1.6, whose idle threads exit; the pin goes once a release has smol-rs/blocking#84.

### 12. GUI: one redraw per snapshot while downloading

The service sends a changed snapshot at most every 100 ms (`proto::SNAPSHOTS_EVERY`, [proto/src/snapshot.rs:12](../../proto/src/snapshot.rs#L12); [service/src/run.rs:644](../../service/src/run.rs#L644)). While anything downloads, the GUI redraws about 10 times a second: 18 wakeups/s and 0.9–1.2% CPU with software painting. What changes on screen is speed, progress and ETA, which people read about once a second.

**Fix:** a user-visible choice (smoothness against cost), so it's for the user. 250 ms or 500 ms would keep the progress bar moving. Also, send nothing while no client's window is visible, which the GUI would have to tell the service. **Gain:** ≈60–80% of the GUI's CPU while downloading. On macOS with the GPU this is smaller in CPU and similar in wakeups.

**Status: not changing ([#939](https://github.com/HugeLetters/phantom/issues/939)).** Progress, speeds and ETA keep updating 10 times a second, by the user's choice.

### 13. GUI threads parked for good (lavapipe)

Of the GUI's 55 threads here, 16 are named `rune-gpu-warm`, one per core, parked with 0 wakeups, and 16 are `llvmpipe-*`. Both sets are lavapipe's (Mesa's software Vulkan): a Linux thread inherits its creator's name, and Rune starts one warm-up thread, which returns. This run had no GPU access; with one, the idle GUI on the same laptop had 16 threads in all. The 140 MB of anonymous memory likely comes from the same setup.

**Status: nothing to fix in Phantom or Rune ([#940](https://github.com/HugeLetters/phantom/issues/940)).** On macOS there's no lavapipe.

## What would differ on macOS

- **GUI memory** (measured since, below): Metal draws instead of the CPU painter and lavapipe. No `libLLVM` (49 MB), no `llvmpipe` threads, no shared-memory frames, and surfaces count as IOSurface/GPU memory in `phys_footprint`. Measure with `footprint` and `vmmap --summary`, not RSS.
- **File events:** FSEvents doesn't report opens, and it coalesces writes, so finding 4 shrinks or goes away. Finding 1's opens and stats stay as costs in themselves.
- **Disk writes:** APFS rather than btrfs, so finding 7's share is unknown.
- **Runtime size:** 8 workers rather than 16 on the user's Mac.
- **Timers:** macOS coalesces timers, which makes each wakeup cheaper than on Linux. The counts above still hold: the same timers fire.
- **GUI wakeups:** no `zbus`, so finding 11 doesn't apply, and the idle GUI should be at about 0.
- **Startup:** CoreText font loading and code signing checks add to the GUI's start. The service's start should be about the same.

## macOS: where the memory goes

Measured 2026-12-10 on the user's own Phantom, read-only: the installed release build on a MacBook Air (M3, 16 GB, macOS 27.2.1), 6 hours after launch, with 4 torrents. `footprint`, `vmmap`, `heap` and `top` need no restart. Sizes are MiB of physical footprint, what Activity Monitor calls Memory. They include compressed pages (170 MB of the GUI's), so RSS (34 MB) says little.

| Process | Footprint | Peak | CPU | Idle wakeups |
|---|---|---|---|---|
| GUI, window visible | 281 MB | 538 MB | 0.0% (0.25% over 6 h) | 0 |
| GUI, window covered | 250 MB, later 218 | | 0.0% | 0 |
| Service | 12 MB | 13 MB | 2.1–2.4% (2.5% over 6 h) | under 1/s |

Which of the two window states each GUI reading was taken in is inferred: the 31 MB between them is the kept frame below, which Rune drops when the window can't be seen. The later 218 MB had two drawables left, not three. What made the 538 MB peak wasn't found.

### The GUI's 281 MB

| What | MB | Whose | How sure |
|---|---|---|---|
| App icon pictures for Settings | 75 | Phantom | High: sizes and counts match, no backtrace |
| Window drawables (3) | 91 | Phantom's settings, Rune's surface | Measured (`vmmap` names them) |
| Rune's kept copy of the last frame | 32 | Rune | High: the size fits, and it goes when the window is covered |
| The Dock icon's bitmap | 32 | Phantom | Reproduced |
| Everything else | ≈51 | AppKit, Rune, Phantom | Not broken down |

- **App icon pictures:** `setup` in `gui/src/main.rs` runs when Settings' window is made, which on macOS is at launch, hidden. `load_images` (`gui/src/model/settings/app_icon.rs`) decodes all 14 shipped icons at 1024 px with mips and keeps them. The heap holds exactly 14 blocks of 4 MiB and 14 of 1 MiB. The picker draws them at 40 pt.
- **Drawables:** `wide` in `gui/src/main.rs` turns on `wide_color`, so a pixel is 8 bytes (`Rgba16Float`), not 4. Rune keeps 3 drawables by default. Two are 1920×2134 (32 MB each) and one, from an earlier window size, 1654×2134 (28 MB). They grow with the window's area. Rune frees them when a window is hidden or closed, not when it's only covered.
- **Kept frame:** one window-sized texture in the same 8-byte format, for partial redraws (`crates/rune/src/render/damaged.rs`).
- **Dock icon:** a drawn icon is a 1024 px PNG with no size in points, so AppKit takes it as 1024 pt and draws it at 2048×2048, 8 bytes a pixel. A small program that sets such a PNG as `applicationIconImage` gets the same 32 MB block: 8 MB at 512 pt, 0.5 MB at 128 pt. A shipped `.icns` costs 8 MB.
- **The rest** has the icons' `.icns` bytes, apparently held twice (3.2 MB each time). Fonts, glyph atlases and stacks aren't big: stacks are 0.7 MB.

The service has nothing worth trimming in memory. Its CPU is findings 1 to 8.

### What to do, ranked

Gains are estimates from the sizes above, except 1 and 2, which are built (below).

| | Change | Saves | Where | Would the user see it? | Sure? |
|---|---|---|---|---|---|
| 1 | **Built.** Decode the App icons at 256 px (`load_scaled`) | 77 MB measured | Phantom | No | High |
| 2 | **Built.** Give the Dock icon a size in points before setting it: 512 pt | 24 MB estimated | Phantom | No | High on size; the Dock itself not measured |
| 3 | `frame_latency(1)`: 2 drawables, not 3 | ≈32 MB | Phantom, one line | Maybe: a dropped frame in fast animation | High on size, untested on smoothness |
| 4 | 4-byte pixels: 10-bit P3, or wide color only while a P3 color is in use | ≈61 MB, ≈48 after 3 | Rune; the second may need a window remade | 10-bit: maybe, in translucency and gradients | Medium |
| 5 | Free drawables when the window is covered, not only hidden | 91 MB, while covered | Rune | Maybe: a late first frame | Medium |
| 6 | Read the icons' bytes when needed | ≈6 MB | Phantom | No | Medium |

1 and 2 take a visible GUI from 281 to about 180 MB (the measured 77 MB and the estimated 24 make 101); with 3, about 150; with 4, about 100. The few tens of MB in #478 isn't reachable with a window this size: two 4-byte drawables and the kept frame alone are 47 MB.

### What 1 and 2 changed

- **App icon pictures:** each is decoded with `load_scaled` at 128 pt × 2 = 256 px (`shown` in `gui/src/model/settings/app_icon.rs`), the size the Customize sheet's drawings already use. The largest place one is drawn is that sheet's 64 pt preview; Settings' zoom goes to 200% (`zoom::STEPS`) and macOS's largest display scale is 2, so 256 px is 1:1 there, and the 40 pt tiles need 160 px at most. A 1024 px picture was never shown at more than a quarter of its size. Rune's scaled decode keeps the gamut (an added Display P3 image stays P3, tested) and averages in linear light, as its mips do. The shipped `.icns` pictures are all sRGB. Measured on the Mac with `footprint` on a test process that does nothing else (isolated, no window): decoding the 14 icons adds 88 MB at 1024 px and 11 MB at 256 px. Stills of the icon sheet before and after differ by 80 dB PSNR (rounding). Off macOS the same 256 px is used: Linux and Windows scales above 2 would show it slightly softer there (not measured).
- **Dock icon:** a drawing's PNG is given 512 pt (its 1024 px at 2x) before it's set (`dock_picture` in `appkit.rs`), so AppKit draws it at 1024 px, not 2048. The Dock's largest tile with magnification is 128 pt, 256 px on a Retina display, a quarter of what's kept; the app switcher's is smaller; the pixels and their Display P3 tag are untouched (tested). The 24 MB isn't measured here: a process that sets the Dock icon would have to be a GUI app on the user's Dock, so it stays the estimate from the earlier reproduction (8 MB at 512 pt against 32 MB).

## The service with nothing to do (2026-12-28)

What the service costs with torrents that do nothing, on master at `d0409766`, what four fixes take off it, and [what three later ones do](#the-three-fixes-after-them). Laptop and Mac; release builds; `scripts/measure-service.py` makes the torrents (a folder of three files, 35 KB, private, no tracker), adds them and counts. Nothing leaves the machine: the service runs with only a loopback, UPnP off, and its DHT reaches nobody.

**How to repeat it:**

```
cargo build --release --workspace --bin phantom-service     # through scripts/heavy.sh; PHANTOM_HEAVY_WHERE=mac for a Mac binary
scripts/measure-service.py target/release                   # every state, 30 s each; --help for fewer
scripts/measure-service.py target/release --torrents 15 --watchers cli --json out.json
```

On the Mac, compare the instructions (`instructions_per_s` in the JSON). Two runs agree within about 2% whatever else the machine does; processor time swings by half. The wakeups there are the kernel's count of interrupts and timers. Wakeups of an idle processor read 0 or 1 a second. To profile with `sample`, add `--config 'profile.release.strip="none"'` to the build (release strips the names), and run it from the script's `--hold`.

### Before and after, on the Mac

M3, 20 s each, one `phantom watch` connected, load 5–9 from other work. "After" has all four fixes.

| Torrents | | Millions of instructions/s | CPU % | Wakeups/s | Memory | Written |
|---|---|---|---|---|---|---|
| 0 | before | 0.2 | 0.01 | 3 | 4.4 MB | 0 |
| | after | 0.2 | 0.02 | 3 | 4.7 MB | 0 |
| 15 seeding | before | 54.4 | 1.46 | 12 | 7.9 MB | 8 KB/s |
| | after | **7.3** | 0.34 | 14 | 7.0 MB | 0 |
| 15 paused | before | 5.1 | 0.20 | 8 | 7.8 MB | 0 |
| | after | 4.8 | 0.25 | 10 | 7.1 MB | 0 |
| 200 seeding | before | 221 | 3.8 | 88 | 22.6 MB | 74 KB/s |
| | after | **82** | 2.2 | 89 | 21.4 MB | about 0 |
| 200 paused | before | 83 | 1.4 | 54 | 19.4 MB | 0 |
| | after | **53** | 1.7 | 53 | 21.5 MB | 0 |
| 1,000 seeding | before | 1,812 | 14.0 | 282 | 78.8 MB | 350 KB/s |
| | after | **471** | 6.2 | 263 | 81.5 MB | 0 or 142 KB/s: once a minute, in a 20 s window or not |
| 1,000 paused | before | 982 | 8.8 | 168 | 62.9 MB | 0 |
| | after | **281** | 4.1 | 171 | 61.9 MB | 0 |

What a client watches makes no difference: a watcher of one torrent's details (as the app is) costs what `phantom watch` does, and nothing is sent to either while nothing changes.

### What was wasted, ranked

Each fix measured alone against the same master, in millions of instructions a second on the Mac.

| | Waste | Saves, 15 seeding | Saves, 1,000 seeding | Saves, 1,000 paused | |
|---|---|---|---|---|---|
| 1 | Finder's figure for free space, asked every 2 s though no file needs space: about 9 ms of processor time a call | 45 of 54 | about 48 | 0: paused, it isn't asked | Fixed |
| 2 | Which folders to watch: every folder compared with every other at each 5 s size check | 0.4 | 674 of 1,797 | 690 of 979 | Fixed |
| 3 | The files whose space is probed, sorted by path twice at every publish | 0.6 | 569 of 1,797 | 5 | Fixed |
| 4 | Every seeding torrent's record saved every 5 s, for the seconds it seeded | 8 KB/s of writes | 350 KB/s of writes | 0 | Fixed: once a minute, what it uploaded too |

Fix 1 was measured on top of the other three, so its figures are the difference it made to them.

### The three fixes after them

[#1625](https://github.com/HugeLetters/phantom/pull/1625) (librqbit's tasks have no 5 s trace timer), [#1626](https://github.com/HugeLetters/phantom/pull/1626) (the watcher says it lost events) and [#1627](https://github.com/HugeLetters/phantom/pull/1627) (seeding rounds saved once due; a probe reports only what's new), measured together: `72f9d503`, the parent of #1625's merge, against `1902fce4`. M3 on AC power, two rounds alternating the two builds, 20 s each, one `phantom watch` connected, load 3–8 from other work. Means of the two rounds.

| Torrents | Millions of instructions/s | Wakeups/s | CPU % | Memory |
|---|---|---|---|---|
| 0 | 0.20 → 0.20 | 3 → 3 | 0.03 → 0.03 | 4.5 → 4.5 MB |
| 15 seeding | 7.2 → **6.4** | 12 → **7** | 0.25 → 0.28 | 6.5 → 6.4 MB |
| 15 paused | 5.0 → 4.7 | 10 → **6** | 0.19 → 0.25 | 6.5 → 6.5 MB |
| 200 seeding | 83 → **76** | 86 → **7** | 2.07 → 1.65 | 22 → 21 MB |
| 200 paused | 58 → 56 | 54 → **6** | 1.57 → 1.34 | 22 → 22 MB |
| 1,000 seeding | 473 → **439** | 306 → **7** | 10.0 → 8.4 | 82 → 80 MB |
| 1,000 paused | 285 → 281 | 178 → **7** | 6.4 → 6.4 | 62 → 60 MB |

- **The wakeups are the gain:** about 7 a second however many torrents there are, where each torrent's tasks added their own. Which of the three gives what wasn't measured apart.
- **Instructions** fall by 12% at 15 seeding and 7% at 1,000 seeding, and hardly at all when paused.
- **Writes** are the same: 0.7 KB/s with 15 seeding (135 s) and 34 KB/s with 1,000 (330 s), before and after. Count them over minutes, as the saves come once a minute: a 135 s window of 1,000 read 31 before and 42 after, by which saves fell in it. With no peers nothing is uploaded, so the upload half of #1627 wasn't exercised.
- Processor time and memory moved by no more than two runs of one build do.

### What's left, not done

Each part's share of the service's instructions on `1902fce4`: a throwaway build that leaves the part out, run against itself with the part in. Repeats agree within about 3 points with 15 torrents and 1 with 1,000. The rows overlap (a look and a poll each end in a publish), so they don't add up. The last column is the share of the busy samples by processor time (`sample`, 15 s); with 15 torrents there are under 50 samples, too few.

| Part | 15, seeding / paused | 1,000, seeding / paused | Busy samples, 1,000 |
|---|---|---|---|
| Looks at each torrent's files every 5 s, their publishes included | 36% / 45% | 47% / 56% | 26% / 41% |
| … of that, asking whether the destination is there | 17% / 22% | 13% / 21% | 19% / 25% |
| The snapshot rebuilt and compared, after anything | 35% / 23% | 49% / 33% | 33% / 21% |
| The 500 ms poll, its publishes included | 43% / 39% | 38% / 38% | |
| … of that, the publishes after it | 24% / 16% | 23% / 16% | |

The probe of free space is another 7% of the busy samples with 1,000 seeding, none paused.

**A is done (#1653):** with 100 seeding on a Mac the service went from 40–41 to 25–26 million instructions/s, with 5 from 3.0–3.4 to 2.3–2.6. Wakeups stay: the poll still runs.

Two fixes were open. The figures are the most each could save: the build left the work out altogether, and the real thing still does some of it.

| Fix | 15, seeding / paused | 1,000, seeding / paused |
|---|---|---|
| Now, millions of instructions/s | 6.9 / 5.1 | 432 / 284 |
| **A:** a poll that found nothing new builds no snapshot | −1.6 / −0.8 | −99 / −46 |
| **B:** one answer per destination for a round of looks | −1.2 / −1.1 | −57 / −61 |
| Both | −3.0 / −2.0 | −144 / −105 |

- **15 torrents:** the service takes about 0.25% of a core, so both together are about 0.1% of one core, less than processor time can show.
- **1,000 torrents:** processor time was 9.8% seeding and 7.1% paused; with both left out, 6.6% and 3.9%.
- **A saves nothing while anything transfers:** one torrent with a peer changes at every poll, and the whole list's snapshot is built. Keeping each row until something of it changes would save then too, but a row that isn't refreshed is a wrong list, so it needs the engine model behind it.
- **B** changes how a drive that goes away in the middle of a round is noticed. Its figure assumes one destination for all the torrents, and drops both asks of a look, the one before the files and the one after.
- **Neither lowers the wakeups:** the poll and the looks still run.
- Asking whether the destination is there is nearly all opening the folder: 18.7% of the busy samples out of its 18.9% with 1,000 seeding.

### What isn't proven

- **The laptop shows no gain in processor time** from the four. Before and after swing as much between two runs as between builds (1,000 seeding: 50% and 72% before, 49% and 63% after), with other agents' runs at the same time. What it does show is the writes: 78 KB/s to 0.1 with 200 seeding. The free-space fix is the Mac's: Linux asks `statvfs`, which is cheap. Why 1,000 torrents cost 50% of a core there and 14% on the Mac wasn't looked into. The three later fixes weren't measured on the laptop.
- **The torrents are tiny and have no peers, no tracker and no DHT that answers.** A real seeding torrent announces and has peers, which cost more than any of this.
- **Instructions aren't time:** opening a folder is a larger share of processor time than of instructions.

## Not covered yet

From #478's list: the GUI with its window hidden or closed, growth over a session (one reading at 6 hours doesn't show it), the app bundle's size, and comparisons with other clients. On macOS also: what makes the peak, the ≈51 MB of everything else, no torrents, many torrents, downloading, and a minimal Rune app to compare with.

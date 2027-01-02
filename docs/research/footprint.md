# Phantom's footprint: memory, idle CPU, wakeups

What the service and the app cost while they run ([#478](https://github.com/HugeLetters/phantom/issues/478)): what was
fixed, what was turned down and why, and what's still open. Measured from 5 to 28 December 2026. The full measurements
are in this file's history: `git log -p -- docs/research/footprint.md`.

## Measure again

```
cargo build --release --workspace --bin phantom-service     # through scripts/heavy.sh; PHANTOM_HEAVY_WHERE=mac for a Mac binary
scripts/measure-service.py target/release                   # every state, 30 s each; --help for fewer
```

- **On the Mac, compare instructions** (`instructions_per_s` in the JSON): two runs agree within about 2% whatever else
  the machine does, while processor time swings by half.
- **Count writes over minutes:** the saves come once a minute.
- To profile with `sample`, build with `--config 'profile.release.strip="none"'` and run the service from the script's `--hold`.
- **The app's memory:** `footprint` and `vmmap --summary`, not RSS. On Linux without a graphics chip it says nothing about the Mac.

## The service today

On an M3, one client watching, tiny torrents with no peers (28 December 2026):

| Torrents | Millions of instructions/s | Wakeups/s | Memory |
|---|---|---|---|
| 0 | 0.2 | 3 | 4.5 MB |
| 15 seeding / paused | 6.4 / 4.7 | 7 / 6 | 6.5 MB |
| 200 seeding / paused | 76 / 56 | 7 / 6 | 21 MB |
| 1,000 seeding / paused | 439 / 281 | 7 / 7 | 80 / 60 MB |

These are from before #1653, which took about a third off 100 seeding torrents (40–41 to 25–26 million a second).

## The findings

| | What was wasted | |
|---|---|---|
| 1 | Every poll checked every torrent's files | Fixed (#927). **Turned down:** `stat` instead of opening the destination. It saves little, and may change which reason a person sees for a destination that's unavailable |
| 2 | librqbit sampled each torrent's speed 10 times a second | Fixed in the fork (#928) |
| 3 | The file watcher's debouncer woke 16 times a second | Fixed (#930): it's gone |
| 4 | On Linux the watcher heard opens and writes | Fixed (#931) |
| 5 | Timers ticked with nothing to do | Fixed (#932, #947). Free space is asked every 2 s, the user's choice over 5 s |
| 6 | A download limit woke a second thread for every chunk | Fixed in the fork (#933): half the processor time at 2 MiB/s |
| 7 | librqbit writes 16 KiB at a time and reads each piece back | **Turned down** (#934), below |
| 8 | Choosing a piece walked every piece of the file | Fixed in the fork (#935) |
| 9 | Release builds weren't optimized as a whole | Fixed (#936) |
| 10 | A runtime thread per core | Fixed (#937): 2 |
| 11 | On Linux, two idle threads that never ended | Fixed (#938) by holding `blocking` at 1.6, until a release has smol-rs/blocking#84 |
| 12 | The app redraws 10 times a second while downloading | **Stays** (#939): the user wants progress, speeds and ETA at that rate. Sending nothing while no window can be seen was also proposed, and never tried |
| 13 | Parked drawing threads | Nothing to fix (#940): they're the software renderer's |

**7, one write for each piece** (the user skipped it, 11 December 2026). A prototype saved 2–3% of a core at
43 MiB/s on the Mac, and was slower with 16 MiB pieces. A piece being downloaded would be held in memory (100 peers on 16 MiB pieces: 1.6 GB), so it needs a budget and
both ways of writing. A big piece can also take a slow drive longer than the 2 s a pause waits, so the drive would count as
not answering. Hashing chunks as they arrive, still written one by one, saved nothing: what's read back is in memory
already. Worth another look if a file system turns out to pay much more for small writes: on the laptop's
btrfs they were 36% of the processor time at 2 MiB/s.

## Open

**The app's memory on the Mac** was 281 MB with a window of 1920 × 2134 pixels. Two fixes are in (the App icons' pictures at 256
pixels, the Dock icon at 512 points), together about 100 MB. What's left, by size:

| Change | Saves | The risk |
|---|---|---|
| 4 bytes a pixel instead of 8: 10-bit color, or wide color only while it's used | about 61 MB | 10-bit may show in gradients; the other needs a change in Rune or the window made again |
| Free the window's pictures while it's covered, not only hidden | 91 MB while covered | In Rune; the first frame may come late |
| `frame_latency(1)`: 2 pictures of the window, not 3 | about 32 MB | Fast animations may drop a frame. Not tried |
| Read the App icons' files when they're needed | about 6 MB | none known |

A few tens of MB in all can't be reached with a window this size: two pictures of it and the kept frame are 47 MB at 4 bytes a pixel.

**The service with many torrents:** one answer for each destination in a round of looks at the files would save at most 13%
with 1,000 seeding, 21% with 1,000 paused, and about 1 million instructions a second with 15. It
changes how a drive that goes away in the middle of a round is noticed. Building only the list's rows that changed would save while something transfers too, but a row
missed is a wrong list, so it needs the engine's model behind it.

**Not measured:** the app with its window closed, growth over a long session, what made its 538 MB peak, and other clients.

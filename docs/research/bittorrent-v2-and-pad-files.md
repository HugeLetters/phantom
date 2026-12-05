# BitTorrent v2-only torrents and BEP 47 pad files

Checked 2026-12-04 against the pinned librqbit fork (rev 2692848, 9.1.0 + 3 commits) and the debug `phantom` CLI built from master.
Tests used a temp `PHANTOM_DATA_DIR` and `PHANTOM_DOWNLOAD_DIR` (in `/tmp`, because a data dir under the scratchpad is too long for the socket path: "path must be shorter than SUN_LEN"). No tool for making v2 torrents was installed (no mktorrent, transmission-create, torrenttools or libtorrent), so the `.torrent` files were hand-bencoded with Python.

## 1. v2-only torrent (BEP 52: `meta version 2`, `file tree`, no `pieces`)

**Result: clean, immediate error. Nothing is added, nothing hangs.**

```
$ phantom add --destination <dir> v2only.torrent
Error: <path>/v2only.torrent is a file here, read as a .torrent file

Caused by:
    not a valid .torrent file: missing field `pieces`
```

Exit code 1, and `phantom list` shows "no torrents".

- librqbit's `TorrentMetaV1Info` makes `pieces` required (`librqbit_core/src/torrent_metainfo.rs:88`), so the parse fails on serde's "missing field `pieces`".
- `librqbit_core/src/error.rs` declares `V2*` errors (`V2MissingFileTree`, `V2InvalidTorrent`, and others). Grep finds no use of them outside `error.rs`, so they are dead code in this rev. v2-only metadata is never parsed.
- Only the CLI was tried. The GUI add path wasn't run, and it probably shows the same text.
- Magnet links for v2-only torrents (`urn:btmh:`) were not tried.

Confusing part: "missing field `pieces`" is a parser detail. The person can't tell the file is fine but uses a format Phantom doesn't support.
**Suggested fix:** when the parse error is a missing `pieces`, or the bencode has `meta version` without `pieces`, say "This torrent uses BitTorrent v2 only, which Phantom doesn't support yet."

## 2. Pad files (BEP 47) in padded v1 and hybrid torrents

**Result: pads are never written to disk and never shown. They do leave a gap in the file indices.**

Test: a padded v1 torrent with `a.bin` (20000 B), a pad file (`.pad/12768`, attr `p`) and `b.bin` (10000 B), piece length 16384. Added with `phantom add`:

```
  0  downloading   0.0%   29.3 KiB  ... padded        # size = 30000 = the real files only
$ phantom files 0
INDEX     DONE        SIZE  PRIORITY  PATH
    0     0.0%    19.5 KiB  normal    a.bin
    2     0.0%     9.8 KiB  normal    b.bin
```

- `find` of the download folder showed only `padded/a.bin` (20000 B) and `padded/b.bin` (10000 B). No `.pad/` directory.
- With the real data copied in, `phantom check 0` gave 100.0% and status "done". The pad bytes still count toward piece hashes, but they are synthesized as zeros.
- Code that treats `attrs.padding` as "not on disk":
  - `librqbit_core/src/torrent_metainfo.rs:196, 224`: `b'p'` sets `padding`. The pad check also exempts pads from the unique-filename check (lines 343-356). Unit tests at lines 595-614 and 664-689 cover this, including the hybrid case.
  - `librqbit/src/storage/filesystem/fs.rs:136`: file creation skips them.
  - `librqbit/src/file_ops.rs:34, 288, 341`: read and write paths skip them.
  - `librqbit/src/chunk_tracker.rs:140`: they are left out of the wanted-bytes count.
  - `librqbit/src/torrent_state/initializing.rs:272`: the check skips them.
  - `librqbit/src/session.rs:1771`: delete skips them.
- Phantom's list and `files` output hide them, and the totals are right.
- Seeding a padded torrent to a peer was not run. The code paths read fine, but this was not exercised.
- Hybrid torrents were not run end to end. Only librqbit's unit test covers them, and it passes through the same `attrs.padding` check.

Confusing part: `files` shows indices 0 and 2, so index 1 looks missing. The `priority` command takes those indices.
**Suggested fix:** number the visible files 0, 1, 2 in the CLI and GUI, and map back to librqbit's index inside the service. Or note in `phantom files --help` that gaps are pad files.

## Cleanup
Test service stopped, `/tmp/phq` deleted. Scratch files (`mk.py`, test `.torrent` files) are in the session scratchpad. No code changed; only this file is new, uncommitted.

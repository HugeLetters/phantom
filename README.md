# Phantom

A BitTorrent client for macOS and Linux, written in Rust: a background service that runs the torrents,
the Phantom app and the `phantom` command line client. The torrent work is done by
[librqbit](https://github.com/ikatson/rqbit); the app is drawn with
[Rune](https://github.com/anomalyco/rune).

## Install

```sh
scripts/install-mac.sh
```

This builds a release and installs `~/Applications/Phantom.app`. Rerun it to update (a running Phantom is quit and reopened). Phantom
then opens magnet links clicked anywhere. Downloads go to `~/Downloads`; the service keeps its
state and log in `~/Library/Application Support/Phantom`.

On Linux:

```sh
scripts/install-linux.sh
```

This builds a release into `~/.local/lib/phantom/` and links the CLI as `~/.local/bin/phantom`.
Rerun it to update. Phantom adds itself to the desktop's app list
(`~/.local/share/applications/io.github.hugeletters.phantom.desktop`) at each launch, pointing at
wherever it runs from. The service keeps its state and log in `~/.local/share/phantom`.

## Sharing a build

```sh
scripts/package-mac.sh
```

This writes `dist/Phantom-<version>-mac-arm64.zip`, signed ad hoc (not by Apple), for friends.
It runs on Apple silicon only and needs macOS 13 or newer. Their steps:

1. Unzip it and drag `Phantom.app` to Applications.
2. Open it. macOS refuses, because the app isn't from an identified developer.
3. Open System Settings → Privacy & Security, click **Open Anyway** and confirm.

Each new version needs **Open Anyway** again. To update: quit Phantom, drag the new app over the
old one in Applications and open it; the new app replaces the old background service itself.

On Linux, with [Zig](https://ziglang.org/download/) and `cargo install cargo-zigbuild`:

```sh
scripts/package-linux.sh
```

This writes `dist/phantom-<version>-linux-x86_64.tar.gz`, built against glibc 2.31, so it runs on
Ubuntu 20.04, Debian 11 and newer. Unpacked, `./phantom-gui` run once puts Phantom in the app
menu; the `README.txt` inside says how to update and remove it.

## Command line

`cargo build` puts `phantom` in `target/debug/`. A program run from there (Cargo's build folder) refuses to
start, exit 2, unless `PHANTOM_DATA_DIR` names the folder it may keep its data in, so a build under test never
opens your own torrents: `export PHANTOM_DATA_DIR=$(mktemp -d)`, or point it at your real data folder on purpose
(`~/Library/Application Support/Phantom` on macOS, `~/.local/share/phantom` on Linux). The installed app and
the unpacked tarball never ask. The CLI starts the service if needed:

```sh
phantom add 'magnet:?xt=urn:btih:…'   # or a .torrent file or URL
phantom watch                          # the list, refreshed every second
phantom pause 0 / resume 0
phantom remove 0                       # keeps its files; `delete 0` sends them to the Trash too
phantom files 0                        # its files, with their progress and priority
phantom priority 0 off 2 3             # don't download files 2 and 3; `normal` to again, `high` first, `low` last
phantom move-files 0 'Season 1' 2 3    # files 2 and 3 into a folder inside the torrent's; `undo` moves them back
phantom rename-file 0 2 Pilot.mkv      # file 2 under a new name, where it is
phantom service status                 # whether it runs, and whether peers can connect to it
phantom keepalive                      # keep the service running with no app open
phantom stop
```

## Developing

See [ARCHITECTURE.md](ARCHITECTURE.md) for the map of the code and [GLOSSARY.md](GLOSSARY.md)
(with one per domain, linked from it) for the words it uses. `cargo test` runs the tests. To run the
app itself from source: `PHANTOM_DATA_DIR=$(mktemp -d) cargo run -p gui` (the same variable for `-p service` and `-p cli`).

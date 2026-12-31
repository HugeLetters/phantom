# Phantom

A BitTorrent client for macOS and Linux, written in Rust: a background service that runs the torrents,
the Phantom app and the `phantom` command line client. The torrent work is done by
[librqbit](https://github.com/ikatson/rqbit); the app is drawn with
[Rune](https://github.com/anomalyco/rune).

## Install

Download Phantom from the [releases page](https://github.com/HugeLetters/phantom/releases).

### Mac

For Apple silicon, macOS 13 or newer. The app isn't notarized by Apple, so macOS blocks it the first time:

1. Unzip `Phantom-<version>-mac-arm64.zip` and drag **Phantom** to **Applications**.
2. Open Phantom. macOS says it can't verify the app. Click **Done**, not **Move to Trash**.
3. Open **System Settings → Privacy & Security**, scroll to **Security** and click **Open Anyway**. The button is there for about an hour after step 2; if it's gone, open Phantom again.
4. Enter your login password.

On macOS 13 or 14, instead of steps 2 to 4, Control-click Phantom in Applications, choose **Open** and confirm.

When macOS asks to let Phantom find devices on your local network, allow it: Phantom asks your router to open its port to other peers.

**Update:** quit Phantom (⌘Q), drag the new app over the old one and open it. Each new version needs **Open Anyway** again.

**Remove:** quit Phantom and move it to the Trash. Your list of torrents stays in `~/Library/Application Support/Phantom` (delete it to forget them), and downloaded files stay where they are.

### Linux

For x86_64 with glibc 2.31 or newer: Ubuntu 20.04, Debian 11 and newer.

```sh
tar -xzf Phantom-<version>-linux-x86_64.tar.gz
cd Phantom-<version>-linux-x86_64
./phantom-gui
```

Keep the folder where you want Phantom to live. The first run adds Phantom to the app menu (`~/.local/share/applications/io.github.hugeletters.phantom.desktop`, with its icon under `~/.local/share/icons/hicolor/`). Phantom keeps its list of torrents, settings and log in `~/.local/share/phantom`, and downloads to your Downloads folder.

It needs Vulkan with a driver for your graphics card, libxkbcommon, fontconfig, and Wayland or X11 libraries. A desktop install usually has them all. On Ubuntu and Debian:

```sh
sudo apt install libvulkan1 mesa-vulkan-drivers libfontconfig1 libxkbcommon0 libwayland-client0 libxcb1 libxkbcommon-x11-0
```

**Update:** quit Phantom (Ctrl+Q), unpack the new version and run its `./phantom-gui` once, then delete the old folder.

**Remove:** quit Phantom, run `./phantom stop`, then delete the folder, the menu entry and its icons:

```sh
rm ~/.local/share/applications/io.github.hugeletters.phantom.desktop
rm -f ~/.local/share/icons/hicolor/*/apps/io.github.hugeletters.phantom*
```

`~/.local/share/phantom` holds your list of torrents: delete it too to forget them. Downloaded files stay where they are.

## Build from source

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

## Packaging

`scripts/package-mac.sh` writes `dist/Phantom-<version>-mac-arm64.zip`, and `scripts/package-linux.sh`, which needs
[Zig](https://ziglang.org/download/) and `cargo install cargo-zigbuild`, writes
`dist/Phantom-<version>-linux-x86_64.tar.gz`. A pushed tag `v<version>` on master builds both and drafts a release with
them ([release.yml](.github/workflows/release.yml)).
Both packages carry `LICENSE` and `THIRD-PARTY-NOTICES.txt`, which needs `cargo install cargo-about --version 0.9.3 --locked --features cli`.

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

## License

Copyright (C) 2026 Evgenii Perminov

Phantom is free software under the GNU General Public License, version 3: see [LICENSE](LICENSE). The fonts, icons and
libraries it includes keep their own licenses.

## Persona themes

Phantom's Persona themes are fan work: Phantom isn't made, approved or supported by Atlus or Sega, and *Persona* is their trademark. All drawings are Phantom's own.

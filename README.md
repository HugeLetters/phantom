# Phantom

A BitTorrent client for macOS and Linux, written in Rust: a background service that runs the torrents,
the Phantom app and the `phantom` command line client. The torrent work is done by
[librqbit](https://github.com/ikatson/rqbit); the app is drawn with
[Rune](https://github.com/anomalyco/rune).

## Install

Download Phantom from the [releases page](https://github.com/HugeLetters/phantom/releases).

### Mac

For Apple silicon (**Apple menu → About This Mac** names an Apple chip, not Intel), macOS 13 or newer. On the
releases page, under **Assets**, download `Phantom-<version>-mac-arm64.zip`; the "Source code" files aren't the app.

The app isn't notarized by Apple, so macOS blocks it the first time:

1. Open the zip in Downloads (Safari may have unzipped it already) and drag **Phantom** to **Applications**.
2. Open Phantom from Applications. macOS says it can't verify the app. Click **Done**, not **Move to Trash**.
3. Open **System Settings → Privacy & Security**, scroll to **Security** and click **Open Anyway**. The button is there for about an hour after step 2; if it's gone, open Phantom again.
4. Confirm with **Open Anyway** and enter your login password or use Touch ID.

On macOS 13 or 14, instead of steps 2 to 4, Control-click Phantom in Applications, choose **Open** and confirm.

When macOS asks to let Phantom find devices on your local network, allow it: Phantom asks your router to open its port to other peers.

Phantom asks where to save each torrent, starting at your Downloads folder. To stop being asked, set a default folder in Settings.

**Update:** quit Phantom (⌘Q), drag the new app over the old one and open it. Each new version needs **Open Anyway** again.

**Remove:** quit Phantom and move it to the Trash. Your list of torrents stays in `~/Library/Application Support/Phantom` (delete it to forget them), and downloaded files stay where they are.

### Linux

For x86_64 (Intel or AMD) with glibc 2.31 or newer: Ubuntu 20.04, Debian 11 and newer. On the releases page,
under **Assets**, download `Phantom-<version>-linux-x86_64.tar.gz`; the "Source code" files aren't the app.

Phantom needs Vulkan with a driver for your graphics card, libxkbcommon, fontconfig, and Wayland or X11
libraries. A desktop install usually has them all. On Ubuntu and Debian, this installs any that are missing:

```sh
sudo apt install libvulkan1 mesa-vulkan-drivers libfontconfig1 libxkbcommon0 libwayland-client0 libxcb1 libxkbcommon-x11-0
```

Then, in a terminal, with `<version>` replaced by the number in the file's name:

```sh
mkdir -p ~/Apps
tar -xzf ~/Downloads/Phantom-<version>-linux-x86_64.tar.gz -C ~/Apps
~/Apps/Phantom-<version>-linux-x86_64/phantom-gui
```

The folder is where Phantom lives, so keep it. The first run adds Phantom to the app menu (`~/.local/share/applications/io.github.hugeletters.phantom.desktop`, with its icon under `~/.local/share/icons/hicolor/`). Closing the terminal closes this first window, so quit Phantom (Ctrl+Q) and start it from the app menu from then on.

Phantom keeps its list of torrents, settings and log in `~/.local/share/phantom`.

Phantom asks where to save each torrent, starting at your Downloads folder. To stop being asked, set a default folder in Settings.

**Update:** quit Phantom (Ctrl+Q), unpack the new version and run its `./phantom-gui` once, then delete the old folder.

**Remove:** quit Phantom, run `./phantom stop`, then delete the folder, the menu entry and its icons:

```sh
rm ~/.local/share/applications/io.github.hugeletters.phantom.desktop
rm -f ~/.local/share/icons/hicolor/*/apps/io.github.hugeletters.phantom*
```

`~/.local/share/phantom` holds your list of torrents: delete it too to forget them. Downloaded files stay where they are.

### Windows

**Not released yet:** the releases page has no Windows download so far.

For 64-bit Windows 10 or 11 on Intel or AMD. On the releases page, under **Assets**, download
`Phantom-<version>-windows-x86_64-setup.exe`; the "Source code" files aren't the app.

Phantom isn't signed. Windows 11's Smart App Control, where it's on, blocks unsigned apps and can't make an exception for one:
Phantom doesn't run there. Otherwise Windows warns about setup the first time, and it can warn again at each update:

1. Open the downloaded file. If Edge holds it back, click **⋯** beside it, **Keep**, the small arrow beside the blue **Delete**,
   then **Keep anyway**.
2. Windows may say "Windows protected your PC". If so, click **More info**, then **Run anyway**.
3. Go through setup. It installs Phantom for you alone, without an administrator's password. Its last page can open Windows'
   Settings, where you choose the app for magnet links and .torrent files. Another client you have keeps them, or Windows asks you
   which to use the next time you open one. Beside an older client that Settings doesn't list, Phantom isn't offered there for magnet
   links.
4. At Phantom's first start, Windows' firewall asks about it, this once only. **Allow** takes an administrator's password. After
   **Cancel**, Phantom still downloads, but others can't connect to you. To allow it later, open **Windows Security → Firewall &
   network protection → Allow an app through firewall**, with an administrator's password, and tick **Phantom service**.

Phantom asks where to save each torrent, starting at your Downloads folder. To stop being asked, set a default folder in Settings.

If you left the command line's box ticked, `phantom` works in any terminal opened after setup.

**Update:** run the new version's setup. It closes Phantom, and your torrents carry on where they were.

**Remove:** in Windows' **Settings → Apps → Installed apps**, find Phantom and choose **Uninstall**. Downloaded
files stay where they are, half-finished ones too. So do your list of torrents and your settings, in case you install Phantom again:
tick **Also remove my list of torrents and my settings** to remove them too, with the log, from `%LOCALAPPDATA%\Phantom`. Anything
there that isn't Phantom's stays. Two firewall rules for Phantom stay either way.

## Build from source

```sh
scripts/install-mac.sh
```

This builds a release and installs `~/Applications/Phantom.app`. Rerun it to update (a running Phantom is quit and reopened). Phantom
then opens magnet links clicked anywhere. The service keeps its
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
`dist/Phantom-<version>-linux-x86_64.tar.gz`. On Windows, in Git's bash, `scripts/package-windows.sh` writes
`dist/Phantom-<version>-windows-x86_64-setup.exe` with [Inno Setup](https://jrsoftware.org/isinfo.php) 6.7 or newer. A pushed tag `v<version>` on master builds all three and drafts a release with
the first two ([release.yml](.github/workflows/release.yml)).
All packages carry `LICENSE` and `THIRD-PARTY-NOTICES.txt`, which needs `cargo install cargo-about --version 0.9.3 --locked --features cli`.

## Command line

`cargo build` puts `phantom` in `target/debug/`. A program run from there (Cargo's build folder) refuses to
start, exit 2, unless `PHANTOM_DATA_DIR` names the folder it may keep its data in, so a build under test never
opens your own torrents: `export PHANTOM_DATA_DIR=$(mktemp -d)`, or point it at your real data folder on purpose
(`~/Library/Application Support/Phantom` on macOS, `~/.local/share/phantom` on Linux). The installed app and
the unpacked tarball never ask. The Linux download has `phantom` in its folder (`./phantom`); the Mac download
has no command line client. The CLI starts the service if needed:

```sh
phantom settings set default-destination ~/Downloads   # once: or give each add --destination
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

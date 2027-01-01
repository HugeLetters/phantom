#!/usr/bin/env bash
# Usage: scripts/package-linux.sh
#
# Builds Phantom for x86-64 Linux against glibc 2.31, so it runs on Ubuntu 20.04, Debian 11 and
# newer, and writes dist/Phantom-<version>-linux-x86_64.tar.gz to send to friends: the GUI,
# phantom-service and the CLI side by side, the App icons in icons/, a README, LICENSE and
# THIRD-PARTY-NOTICES.txt. Installs nothing; the GUI adds itself to the app menu when it's first run
# (gui/src/platform/desktop_entry.rs).
#
# Runs on Linux (GNU tar, objdump). Needs jq and cargo-about (scripts/notices.sh), and `zig` and
# `cargo-zigbuild` (`cargo install cargo-zigbuild`) on PATH: Zig's linker targets the older glibc.
# Honours CARGO_TARGET_DIR; run it under `nice` on a busy machine.
set -euo pipefail
cd "$(dirname "$0")/.."

GLIBC=2.31
TRIPLE=x86_64-unknown-linux-gnu
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TARGET="${CARGO_TARGET_DIR:-target}"
NAME="Phantom-$VERSION-linux-x86_64"

# Rune links libxkbcommon for code Phantom never calls (its layer shell), so the linker drops it
# (`--as-needed`) but still wants to read it, and Zig doesn't search the system's library folders.
# An empty stub stands in, so no -dev package is needed; a symbol really used from it would fail
# the link rather than tie the build to this machine's library.
stubs="$TARGET/zigbuild-stubs"
mkdir -p "$stubs"
: > "$stubs/empty.c"
zig cc -target "x86_64-linux-gnu.$GLIBC" -shared -o "$stubs/libxkbcommon.so" "$stubs/empty.c"

# Before the build: a license that isn't accepted fails at once.
mkdir -p dist
scripts/notices.sh "$TRIPLE" dist/THIRD-PARTY-NOTICES.txt

CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-L native=$(cd "$stubs" && pwd)" \
  cargo zigbuild --release --no-default-features --target "$TRIPLE.$GLIBC" --bin phantom-gui --bin phantom-service --bin phantom
out="$TARGET/$TRIPLE/release"

# A symbol from a newer glibc would make it refuse to start on the older systems.
for bin in phantom-gui phantom-service phantom; do
  newest=$(objdump -T "$out/$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
  if [[ "$(printf '%s\n' "$newest" "$GLIBC" | sort -V | tail -1)" != "$GLIBC" ]]; then
    echo "$bin needs glibc $newest, newer than $GLIBC" >&2
    exit 1
  fi
done

stage=$(mktemp -d dist/.package.XXXXXX)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$NAME"
# Every client finds the service next to its own executable (client::sibling_service_exe).
cp "$out/phantom-gui" "$out/phantom-service" "$out/phantom" "$stage/$NAME/"
# The App icons the user can choose and their manifest, which the GUI looks for beside itself
# (gui/src/platform/app_icon/mod.rs, manifest_dir_of).
mkdir "$stage/$NAME/icons"
cp design/icons/app/* "$stage/$NAME/icons/"
cp LICENSE dist/THIRD-PARTY-NOTICES.txt "$stage/$NAME/"
cat > "$stage/$NAME/README.txt" <<EOF
Phantom $VERSION, a BitTorrent client, for 64-bit Linux (Ubuntu 20.04, Debian 11 or newer).

It needs
  Vulkan with a driver for your graphics card, libxkbcommon, fontconfig, and Wayland or X11
  libraries. A desktop install usually has them. On Ubuntu and Debian:
      sudo apt install libvulkan1 mesa-vulkan-drivers libfontconfig1 libxkbcommon0 libwayland-client0 libxcb1 libxkbcommon-x11-0

Run it
  Keep this folder where you want Phantom to live (~/Apps/phantom, say), then, in a terminal
  in it, run
      ./phantom-gui
  once. Phantom adds itself to the app menu. Closing the terminal closes this first
  window, so quit Phantom (Ctrl+Q) and from then on start it from the menu, or pin it
  to the dock.

  Closing the window leaves Phantom running in the background; start it again from the menu
  to bring the window back. Ctrl+Q quits it.

Other window frames
  Phantom draws its own window buttons only where the desktop leaves them to the app (GNOME on
  Wayland). Elsewhere (KDE, sway, X11) the system's title bar stays above Phantom's top band.
  To see that on GNOME, run, in this folder, either of:
      RUNE_LINUX_FRAME=0 ./phantom-gui          the system's title bar, on Wayland
      env -u WAYLAND_DISPLAY ./phantom-gui      as an X11 app (through Xwayland), with the
                                                window manager's frame

Trying other desktops
  Log out, pick the session at the login screen (the cog or session menu by the Sign in
  button), log in, run ./phantom-gui. Hyprland, sway and niri start with little on screen; to
  get out again:
      Hyprland    Super+M
      sway        Super+Shift+E (then confirm)
      niri        Super+Shift+E (then confirm)
  Close Phantom with Ctrl+Q or the ☰ menu's Quit before you do.

The command line
  ./phantom is the command-line client (./phantom --help). To have it everywhere:
      ln -s "\$PWD/phantom" ~/.local/bin/phantom

Update
  Quit Phantom (Ctrl+Q), replace this folder's contents with the new version's and run
  ./phantom-gui again. Your torrents carry on where they were. A new version unpacked
  somewhere else works too: run it once, and the menu entry points at it.

Remove
  Quit Phantom and run ./phantom stop, then delete this folder, the menu entry and its icon:
      rm ~/.local/share/applications/io.github.hugeletters.phantom.desktop
      rm -f ~/.local/share/icons/hicolor/*/apps/io.github.hugeletters.phantom*
  ~/.local/share/phantom holds Phantom's list of torrents: delete it too to forget them.
  Downloaded files stay where they are.
EOF
chmod 755 "$stage/$NAME"

tarball="dist/$NAME.tar.gz"
tar -C "$stage" -czf "$tarball.new" --owner=0 --group=0 "$NAME"
mv "$tarball.new" "$tarball"
echo "Wrote $tarball ($(du -h "$tarball" | cut -f1))"

# Smoke test, unpacked as a friend would: its CLI starts its service on a throwaway data dir and
# Downloads, which answers, then stops. (Its GUI has no headless run to try: #778.)
smoke=$(mktemp -d)
trap 'rm -rf "$smoke"' EXIT
tar -C "$smoke" -xzf "$tarball"
export PHANTOM_DATA_DIR="$smoke/data" PHANTOM_DOWNLOAD_DIR="$smoke/downloads"
"$smoke/$NAME/phantom" list
"$smoke/$NAME/phantom" stop
echo "Smoke test: its service started, answered and stopped"

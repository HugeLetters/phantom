#!/usr/bin/env bash
# Builds Phantom in release mode and installs it for the current user on Linux:
#   ~/.local/lib/phantom/                      phantom-gui, phantom-service, phantom (the CLI), the icon
#   ~/.local/bin/phantom                       a link to the CLI
#   ~/.local/share/applications/io.github.hugeletters.phantom.desktop
#                                              the launcher the desktop's app list shows, named
#                                              after the app id the windows report
#                                              (gui/src/platform/instance.rs), so the dock
#                                              matches them to it
# Rerun to update: a running Phantom (and its service) is stopped, replaced and reopened. Torrents
# resume where they were; the service saves its state. The data dir (~/.local/share/phantom) is
# never touched. Honours CARGO_TARGET_DIR; run it under `nice` on a busy machine.
set -euo pipefail
cd "$(dirname "$0")/.."

LIB="$HOME/.local/lib/phantom"
BIN="$HOME/.local/bin"
APPS="$HOME/.local/share/applications"
TARGET="${CARGO_TARGET_DIR:-target}"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

cargo build --release

# Assemble the new folder beside the old one, so a failed build or copy never leaves no app at all.
mkdir -p "$(dirname "$LIB")"
stage=$(mktemp -d "$LIB.new.XXXXXX")
trap 'rm -rf "$stage"' EXIT
# Every client finds the service next to its own executable (client::sibling_service_exe), so the
# three stay together; the CLI's link resolves to here, as /proc/self/exe does.
cp "$TARGET/release/phantom-gui" "$TARGET/release/phantom-service" "$TARGET/release/phantom" "$stage/"
# The default App icon (design/icons/README.md, "App icons"), as the launcher's.
cp design/icons/picks/phantom.png "$stage/phantom.png"
chmod 755 "$stage"

# Stop the running app and the service it started, so the new versions take over. Matched by
# path, so nothing else that happens to be called phantom is touched.
gui="$LIB/phantom-gui"
service="$LIB/phantom-service"
was_running=false
if pgrep -f "^$gui( |$)" >/dev/null; then
  was_running=true
  pkill -TERM -f "^$gui( |$)" || true
fi
pkill -TERM -f "^$service( |$)" || true
for _ in $(seq 100); do
  pgrep -f "^$gui( |$)" >/dev/null || pgrep -f "^$service( |$)" >/dev/null || break
  sleep 0.1
done
if pgrep -f "^$service( |$)" >/dev/null; then
  echo "phantom-service is still stopping after 10 s; rerun once it's gone" >&2
  exit 1
fi

rm -rf "$LIB"
mv "$stage" "$LIB"
trap - EXIT

mkdir -p "$BIN" "$APPS"
ln -sfn "$LIB/phantom" "$BIN/phantom"
APP_ID=io.github.hugeletters.phantom
# The launcher's old name, from before it took the app id's.
rm -f "$APPS/phantom.desktop"
cat > "$APPS/$APP_ID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Phantom
GenericName=BitTorrent Client
Comment=Download and share files over BitTorrent
Exec=$LIB/phantom-gui
TryExec=$LIB/phantom-gui
Icon=$LIB/phantom.png
Terminal=false
Categories=Network;FileTransfer;P2P;
Keywords=torrent;bittorrent;magnet;
StartupNotify=true
StartupWMClass=$APP_ID
EOF
# Tell the desktop now rather than whenever it next scans (the tool is optional).
command -v update-desktop-database >/dev/null && update-desktop-database "$APPS" || true

echo "Installed $LIB ($VERSION)"
case ":$PATH:" in
  *":$BIN:"*) ;;
  *) echo "Add $BIN to PATH to run \`phantom\` (Ubuntu's ~/.profile does once it exists, at the next login)" ;;
esac
if $was_running; then
  setsid -f "$gui" </dev/null >/dev/null 2>&1
fi

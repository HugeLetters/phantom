#!/usr/bin/env bash
# Builds Phantom in release mode and installs it as ~/Applications/Phantom.app, where Finder,
# Spotlight and Raycast find it. Rerun to update: a running Phantom is quit and reopened. Its
# service, if running, is replaced by the new Phantom itself when it starts (the build ids differ).
# Torrents resume where they were; the service saves its state.
set -euo pipefail
cd "$(dirname "$0")/.."

APP_DIR="$HOME/Applications"
APP="$APP_DIR/Phantom.app"
BUNDLE_ID="io.github.hugeletters.phantom"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

scripts/package-mac.sh --app-only

# Quit the running app, so the new version takes over. Matched by path, so nothing else that
# happens to be called Phantom is touched. A graceful quit first, TERM if it doesn't quit in 10 s.
gui="$APP/Contents/MacOS/Phantom"
was_running=false
if pgrep -qf "$gui"; then
  was_running=true
  osascript -e "quit app id \"$BUNDLE_ID\"" || true
  for _ in $(seq 100); do
    pgrep -qf "$gui" || break
    sleep 0.1
  done
  pkill -TERM -f "$gui" || true
fi

mkdir -p "$APP_DIR"
rm -rf "$APP"
mv dist/Phantom.app "$APP"
# Tell Launch Services now rather than whenever it next scans, so launchers see it at once.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$APP"

echo "Installed $APP ($VERSION)"
if $was_running; then
  open "$APP"
fi

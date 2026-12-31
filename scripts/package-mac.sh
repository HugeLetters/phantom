#!/usr/bin/env bash
# Usage: scripts/package-mac.sh [--app-only]
#
# Builds Phantom in release mode and writes the ad hoc signed dist/Phantom.app, then (unless
# --app-only) zips it as dist/Phantom-<version>-mac-<arch>.zip, to send to friends. What's sent
# carries LICENSE and THIRD-PARTY-NOTICES.txt in Contents/Resources, which needs jq and
# cargo-about (scripts/notices.sh); an --app-only build, for this Mac, has neither. Installs
# nothing: scripts/install-mac.sh runs this with --app-only and installs the app. `ditto` keeps
# the signature intact; plain `zip` breaks it.
#
# The binaries are stripped (`[profile.release]`); their symbols go to dist/dSYMs/, which is what a
# crash report of this build is symbolicated with. The next run replaces them.
set -euo pipefail
cd "$(dirname "$0")/.."

app_only=false
case "${1:-}" in
  "") ;;
  --app-only) app_only=true ;;
  *) echo "usage: $0 [--app-only]" >&2; exit 2 ;;
esac

BUNDLE_ID="io.github.hugeletters.phantom"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# Before the build: a license that isn't accepted fails at once.
mkdir -p dist
$app_only || scripts/notices.sh "$(rustc -vV | sed -n 's/^host: //p')" dist/THIRD-PARTY-NOTICES.txt

# Without the `headless` feature (#778): no fake service, demo scenes or `--snap`, `--tree` and
# `--script` in what users install.
# Line tables go to a dSYM beside each binary before it's stripped.
CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=packed \
  cargo build --release --no-default-features

# Assemble the bundle in dist/, so a failed build never touches an installed app.
stage=dist
rm -rf "$stage/Phantom.app"
contents="$stage/Phantom.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
rm -rf "$stage/dSYMs"
mkdir "$stage/dSYMs"
# Cargo leaves each dSYM as a link into its build folder: copy what it points to.
for bin in phantom-gui phantom-service; do
  cp -RL "target/release/$bin.dSYM" "$stage/dSYMs/"
done
# The GUI finds the service next to its own executable.
cp target/release/phantom-gui "$contents/MacOS/Phantom"
cp target/release/phantom-service "$contents/MacOS/phantom-service"
# The Dock tile plugin (#71): the Dock loads it, named by NSDockTilePlugIn in the app's Info.plist,
# even while Phantom isn't running, and it shows the App icon the user chose on a pinned tile.
plugin="$contents/PlugIns/Phantom.docktileplugin"
mkdir -p "$plugin/Contents/MacOS"
cp target/release/libdocktile.dylib "$plugin/Contents/MacOS/PhantomDockTile"
cat > "$plugin/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Phantom Dock Tile</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID.docktile</string>
  <key>CFBundleExecutable</key><string>PhantomDockTile</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>NSPrincipalClass</key><string>PhantomDockTilePlugIn</string>
</dict>
</plist>
EOF
# The App icons the user can choose and their manifest (design/icons/README.md, "App icons").
# The default, phantom.icns, is also the bundle's own icon.
cp design/icons/app/*.icns design/icons/app/app-icons.json "$contents/Resources/"
# Inside the app, so the zip still holds the app alone, to drag to Applications.
$app_only || cp LICENSE dist/THIRD-PARTY-NOTICES.txt "$contents/Resources/"
cat > "$contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Phantom</string>
  <key>CFBundleDisplayName</key><string>Phantom</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>Phantom</string>
  <key>CFBundleIconFile</key><string>phantom</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- The Dock tile plugin in Contents/PlugIns: a pinned tile shows the chosen App icon while Phantom isn't running. -->
  <key>NSDockTilePlugIn</key><string>Phantom.docktileplugin</string>
  <!-- Local Network privacy (macOS 15+, Apple's TN3179): the alert macOS shows the first time
       Phantom reaches the local network gives this reason. The service the app starts asks the
       router to forward the peer port (UPnP's multicast search) and connects to peers on the
       network; macOS counts both as the app's, its responsible code. No NSBonjourServices: Phantom
       uses no Bonjour. -->
  <key>NSLocalNetworkUsageDescription</key>
  <string>Phantom asks your router to open its port to other peers, and connects to peers on your network.</string>
  <!-- Magnet links clicked in a browser or anywhere else open in Phantom. -->
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>Magnet link</string>
      <key>CFBundleURLSchemes</key><array><string>magnet</string></array>
    </dict>
  </array>
  <!-- .torrent files opened from Finder or dropped on the Dock icon open in Phantom. -->
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Torrent file</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Default</string>
      <key>LSItemContentTypes</key><array><string>org.bittorrent.torrent</string></array>
    </dict>
  </array>
  <!-- macOS only knows the type when another torrent app declared it; an app that exports it wins. -->
  <key>UTImportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>org.bittorrent.torrent</string>
      <key>UTTypeDescription</key><string>Torrent file</string>
      <key>UTTypeConformsTo</key><array><string>public.data</string></array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key><array><string>torrent</string></array>
        <key>public.mime-type</key><array><string>application/x-bittorrent</string></array>
      </dict>
    </dict>
  </array>
</dict>
</plist>
EOF
# Icon detritus (Finder info, resource forks) fails the signature's strict check. The new bundle
# has no custom icon of its own (the app sets it again at launch, see
# gui/src/platform/app_icon/appkit.rs), but `cp` carries over the files' extended attributes.
xattr -cr "$stage/Phantom.app"
# Ad hoc signature: enough to run locally (Apple silicon refuses unsigned code). The service runs as
# its own responsible process (client/src/spawn.rs), and Local Network privacy matches ad hoc code by
# signing identifier: a fixed one keeps the person's Allow across updates, where the linker's default
# changes with every build and is silently blocked (docs/research/launch-agent.md).
codesign --force --sign - -i "$BUNDLE_ID.service" "$contents/MacOS/phantom-service"
codesign --force --sign - "$plugin"
codesign --force --sign - "$stage/Phantom.app"
scripts/check-mac-bundle.sh "$stage/Phantom.app"

$app_only && exit 0
zip="dist/Phantom-$VERSION-mac-$(uname -m).zip"
rm -f "$zip"
ditto -c -k --keepParent dist/Phantom.app "$zip"
echo "Wrote $zip"

#!/bin/bash
# Usage: scripts/check-mac-bundle.sh <Phantom.app>
#
# Fails when a Phantom bundle (as scripts/package-mac.sh builds it) is missing its Dock tile plugin
# (#71): the app's NSDockTilePlugIn names a plugin in Contents/PlugIns whose Info.plist names its
# executable and principal class, the executable exists and holds that class, and the signature,
# plugin included, verifies. package-mac.sh runs it last.
set -euo pipefail
app=${1:?usage: $0 <Phantom.app>}
plist() { /usr/libexec/PlistBuddy -c "Print :$2" "$1"; }

name=$(plist "$app/Contents/Info.plist" NSDockTilePlugIn)
plugin="$app/Contents/PlugIns/$name"
[[ $name == *.docktileplugin && -d $plugin ]] || { echo "check-mac-bundle: NSDockTilePlugIn '$name' isn't a plugin in Contents/PlugIns" >&2; exit 1; }
exe="$plugin/Contents/MacOS/$(plist "$plugin/Contents/Info.plist" CFBundleExecutable)"
[[ -x $exe ]] || { echo "check-mac-bundle: no executable $exe" >&2; exit 1; }
class=$(plist "$plugin/Contents/Info.plist" NSPrincipalClass)
# The Objective-C class is registered by name when the library loads: its name is in the binary.
# grep reads to the end: with -q it leaves early, and pipefail takes the failed write of strings for no match.
strings -a "$exe" | grep -x "$class" >/dev/null || { echo "check-mac-bundle: $exe holds no class $class" >&2; exit 1; }
[[ $(plist "$plugin/Contents/Info.plist" CFBundlePackageType) == BNDL ]] || { echo "check-mac-bundle: the plugin isn't a BNDL" >&2; exit 1; }
codesign --verify --deep --strict "$app" || { echo "check-mac-bundle: the signature doesn't verify" >&2; exit 1; }
echo "bundle ok: $name ($class)"

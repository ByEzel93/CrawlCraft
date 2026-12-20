#!/bin/sh
# Wraps a built desktop binary in CrawlCraft.app, so macOS shows the name "CrawlCraft" and the app
# icon in the Dock and the app switcher (a bare binary shows its file name).
#
# Usage: scripts/macos-bundle.sh [debug|release] [binary] [version]
#   With only a profile, wraps target/<profile>/crawlcraft into target/<profile>/CrawlCraft.app.
#   With a binary (for example a universal one made with lipo), the bundle goes beside it.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
profile=${1:-debug}
bin=${2:-"$root/target/$profile/crawlcraft"}
version=${3:-}
app="$(dirname "$bin")/CrawlCraft.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/apps/crawlcraft/macos/Info.plist" "$app/Contents/Info.plist"
cp "$root/assets/app-icon/crawlcraft.icns" "$app/Contents/Resources/crawlcraft.icns"
cp "$root/NOTICE" "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$app/Contents/Resources/"
cp "$bin" "$app/Contents/MacOS/crawlcraft"
if [ -n "$version" ]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" -c "Set :CFBundleVersion $version" "$app/Contents/Info.plist"
fi
# An ad-hoc signature: Apple silicon runs only signed code, and the bundle's resources join it.
codesign --force --sign - "$app" >/dev/null || { echo "macos-bundle.sh: codesign failed for $app" >&2; exit 1; }
echo "$app"

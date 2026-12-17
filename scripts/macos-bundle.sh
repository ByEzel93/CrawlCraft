#!/bin/sh
# Wraps the built desktop binary in target/<profile>/CrawlCraft.app, so macOS shows the name
# "CrawlCraft" and the app icon in the Dock and the app switcher (a bare binary shows its file name).
# Usage: scripts/macos-bundle.sh [debug|release]
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
profile=${1:-debug}
app="$root/target/$profile/CrawlCraft.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/apps/crawlcraft/macos/Info.plist" "$app/Contents/Info.plist"
cp "$root/assets/app-icon/crawlcraft.icns" "$app/Contents/Resources/crawlcraft.icns"
cp "$root/target/$profile/crawlcraft" "$app/Contents/MacOS/crawlcraft"
echo "$app"

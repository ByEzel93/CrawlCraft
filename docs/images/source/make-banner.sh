#!/bin/sh
# Draws ../banner.png from banner.html with an installed Chrome (macOS).
# The toad is taken from the app icon, without its tile.
set -eu
cd "$(dirname "$0")"
trap 'rm -f toad.svg' EXIT
{
  echo '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 100 460 412">'
  grep '^<path' ../../../assets/app-icon/crawlcraft.svg
  echo '</svg>'
} > toad.svg
"${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}" --headless=new \
  --allow-file-access-from-files --hide-scrollbars --force-device-scale-factor=1.5 \
  --default-background-color=00000000 --window-size=1280,480 \
  --screenshot="$PWD/../banner.png" "file://$PWD/banner.html"

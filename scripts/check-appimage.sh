#!/bin/sh
# Starts an AppImage in a virtual X11 screen and checks that it shows its window. Meant for a bare
# system (a container of ubuntu:22.04), where the libraries an AppImage has to carry aren't installed.
#
# Usage: scripts/check-appimage.sh <file.AppImage> [picture.png]
# Needs Xvfb, xwininfo and Mesa's drivers; with a second argument also ImageMagick's import.
set -eu
file=$(realpath "$1")
picture=${2:-}
# Installed here, they would hide that the AppImage lacks them.
for so in libxkbcommon-x11.so.0 libXcursor.so.1; do
  if ldconfig -p | grep -qF "$so"; then echo "$so is installed here: this checks nothing" >&2; exit 2; fi
done
work=$(mktemp -d)
pids=""
trap 'kill $pids 2>/dev/null || true; rm -rf "$work"' EXIT
chmod +x "$file"
(cd "$work" && "$file" --appimage-extract >/dev/null)
Xvfb :77 -screen 0 1280x800x24 -nolisten tcp >"$work/x.log" 2>&1 &
pids=$!
export DISPLAY=:77 HOME="$work/home"
unset WAYLAND_DISPLAY
mkdir -p "$HOME"
n=0
until xwininfo -root >/dev/null 2>&1; do
  n=$((n + 1)); [ $n -lt 30 ] || { cat "$work/x.log" >&2; exit 1; }
  sleep 1
done
"$work/squashfs-root/AppRun" >"$work/app.log" 2>&1 &
app=$!
pids="$pids $app"
n=0
until xwininfo -root -tree | grep -q '"CrawlCraft'; do
  n=$((n + 1))
  if [ $n -ge 30 ] || ! kill -0 $app 2>/dev/null; then echo "No window:" >&2; cat "$work/app.log" >&2; exit 1; fi
  sleep 1
done
# It must stay open, not only appear.
sleep 5
kill -0 $app 2>/dev/null || { echo "It quit after showing its window:" >&2; cat "$work/app.log" >&2; exit 1; }
[ -z "$picture" ] || import -window root "$picture"
echo "The window opened."

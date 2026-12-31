#!/bin/sh
# Builds libxkbcommon and libxkbcommon-x11 (keyboard layouts and accents) for the AppImage to carry. The version of
# AlmaLinux 8, where the Linux build runs, is too old to read the accent tables of today's systems.
#
# Usage: scripts/build-xkbcommon.sh <out>   (the two libraries are put there)
# Needs curl, gcc, bison, meson, ninja and the headers of libxcb. Later versions need a newer bison than AlmaLinux 8's.
# With another version, change its SHA-256 and its licence text in packaging/linux/appimage-libraries.txt too.
set -eu
version=1.9.2
sha256=8d68a8b45796f34f7cace357b9f89b8c92b158557274fef5889b03648b55fe59
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -sSfL -o source.tar.gz "https://github.com/xkbcommon/libxkbcommon/archive/refs/tags/xkbcommon-$version.tar.gz"
echo "$sha256  source.tar.gz" | sha256sum -c -
tar -xzf source.tar.gz
# The layouts and accent tables stay the system's own.
meson setup build "libxkbcommon-xkbcommon-$version" --buildtype=release --prefix=/usr --libdir=lib \
  -Denable-x11=true -Denable-wayland=false -Denable-docs=false -Denable-tools=false -Denable-xkbregistry=false -Denable-bash-completion=false
ninja -C build
for so in libxkbcommon.so.0 libxkbcommon-x11.so.0; do
  install -m755 "$(realpath "build/$so")" "$out/$so"
  strip "$out/$so"
done

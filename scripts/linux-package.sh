#!/bin/sh
# Packages built Linux binaries for every kind of distribution:
#   CrawlCraft-<v>-linux-<arch>.AppImage  runs on any distribution without installing
#   CrawlCraft-<v>-linux-<arch>.deb       Debian, Ubuntu, Mint, Pop!_OS...
#   CrawlCraft-<v>-linux-<arch>.rpm       Fedora, RHEL and its rebuilds, openSUSE...
#   CrawlCraft-<v>-linux-<arch>.tar.gz    anything else (Arch...): bin/ and share/ for /usr/local
#
# Usage: scripts/linux-package.sh <folder with crawlcraft and crawlcraft-cli> <version> <x86_64|aarch64> <out>
# Needs dpkg-deb, rpmbuild and, in $APPIMAGETOOL, appimagetool; $APPIMAGE_RUNTIME, if set, is the
# AppImage runtime to use instead of the one appimagetool would download. The AppImage also needs patchelf, the
# packages libXcursor and libXi, and in $XKBCOMMON the folder that scripts/build-xkbcommon.sh filled.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
bins=$1
version=$2
arch=$3
out=$4
id=io.github.byezel93.crawlcraft
name="CrawlCraft-$version-linux-$arch"
case "$arch" in
  x86_64) deb_arch=amd64 ;;
  aarch64) deb_arch=arm64 ;;
  *) echo "Unknown architecture: $arch" >&2; exit 1 ;;
esac
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The installed tree, under a prefix: bin/, the desktop entry, icons, AppStream data, the saved
# crawl file type and the documents.
tree() {
  p=$1
  install -Dm755 "$bins/crawlcraft" "$p/bin/crawlcraft"
  install -Dm755 "$bins/crawlcraft-cli" "$p/bin/crawlcraft-cli"
  strip "$p/bin/crawlcraft" "$p/bin/crawlcraft-cli"
  install -Dm644 "$root/packaging/linux/$id.desktop" "$p/share/applications/$id.desktop"
  install -Dm644 "$root/packaging/linux/$id.metainfo.xml" "$p/share/metainfo/$id.metainfo.xml"
  install -Dm644 "$root/packaging/linux/$id.mime.xml" "$p/share/mime/packages/$id.xml"
  for d in "$root"/assets/app-icon/hicolor/*/; do
    size=$(basename "$d")
    install -Dm644 "$d/apps/crawlcraft.png" "$p/share/icons/hicolor/$size/apps/$id.png"
  done
  install -Dm644 "$root/assets/app-icon/crawlcraft.svg" "$p/share/icons/hicolor/scalable/apps/$id.svg"
  for f in README.md LICENSE-MIT LICENSE-APACHE NOTICE; do
    install -Dm644 "$root/$f" "$p/share/doc/crawlcraft/$f"
  done
}

# tar.gz: one folder with bin/ and share/, to unpack into /usr/local (or anywhere).
tree "$work/$name"
tar -C "$work" -czf "$out/$name.tar.gz" "$name"

# .deb
deb="$work/deb"
tree "$deb/usr"
# Debian's copyright file goes where lintian looks for it: a DEP-5 header, then the NOTICE and licence texts.
copyright="$deb/usr/share/doc/crawlcraft/copyright"
cat > "$copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: CrawlCraft
Source: https://github.com/ByEzel93/CrawlCraft

Files: *
Copyright: CrawlCraft contributors
License: MIT OR Apache-2.0

The full texts of the NOTICE file and the licences follow.
EOF
for f in NOTICE LICENSE-MIT LICENSE-APACHE; do
  printf '\n----- %s -----\n' "$f" >> "$copyright"
  cat "$root/$f" >> "$copyright"
done
size=$(du -sk "$deb/usr" | cut -f1)
mkdir -p "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<EOF
Package: crawlcraft
Version: $(echo "$version" | tr '-' '~')
Architecture: $deb_arch
Maintainer: CrawlCraft contributors <https://github.com/ByEzel93/CrawlCraft/issues>
Installed-Size: $size
Depends: libc6 (>= 2.28), libgcc-s1 | libgcc1
Recommends: libxkbcommon0, libxkbcommon-x11-0, libegl1, libgl1, libwayland-client0, libwayland-egl1, xdg-desktop-portal
Section: web
Priority: optional
Homepage: https://github.com/ByEzel93/CrawlCraft
Description: Website crawler and on-page SEO audit tool
 CrawlCraft follows a site's links and reports response codes, titles, meta
 descriptions, headings, canonicals, redirects and broken links, with filters,
 an overview of issues and CSV export. Includes the crawlcraft-cli command.
EOF
dpkg-deb --root-owner-group --build "$deb" "$out/$name.deb" >/dev/null

# .rpm, from the same tree (the files are already built; rpmbuild only packs them). Library needs
# are named by soname, which every rpm distribution understands.
rpmtop="$work/rpm"
mkdir -p "$rpmtop/SPECS" "$rpmtop/staged"
tree "$rpmtop/staged/usr"
cat > "$rpmtop/SPECS/crawlcraft.spec" <<EOF
%define debug_package %{nil}
# No /usr/lib/.build-id links: they would clash with any other package holding the same build.
%define _build_id_links none
%define __strip /bin/true
Name: crawlcraft
Version: $(echo "$version" | tr '-' '~')
Release: 1
Summary: Website crawler and on-page SEO audit tool
License: MIT OR Apache-2.0
URL: https://github.com/ByEzel93/CrawlCraft
Recommends: libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit), libEGL.so.1()(64bit), libwayland-client.so.0()(64bit)
AutoReqProv: no
Requires: libc.so.6()(64bit), libgcc_s.so.1()(64bit)

%description
CrawlCraft follows a site's links and reports response codes, titles, meta
descriptions, headings, canonicals, redirects and broken links, with filters,
an overview of issues and CSV export. Includes the crawlcraft-cli command.

%install
mkdir -p %{buildroot}
cp -a $rpmtop/staged/usr %{buildroot}/

%files
/usr/bin/crawlcraft
/usr/bin/crawlcraft-cli
/usr/share/applications/$id.desktop
/usr/share/metainfo/$id.metainfo.xml
/usr/share/mime/packages/$id.xml
/usr/share/icons/hicolor/*/apps/$id.*
/usr/share/doc/crawlcraft
EOF
rpmbuild --quiet -bb --target "$arch" --define "_topdir $rpmtop" "$rpmtop/SPECS/crawlcraft.spec"
cp "$rpmtop"/RPMS/"$arch"/crawlcraft-*.rpm "$out/$name.rpm"

# AppImage: the same tree under usr/, with the desktop entry and icon at the top as the format asks.
app="$work/CrawlCraft.AppDir"
tree "$app/usr"
cp "$root/packaging/linux/$id.desktop" "$app/$id.desktop"
cp "$root/assets/app-icon/hicolor/256x256/apps/crawlcraft.png" "$app/$id.png"
ln -s usr/bin/crawlcraft "$app/AppRun"
# The window loads these while it runs, and not every desktop has them. The graphics driver's libraries, libX11,
# libxcb (with its libXau) and libwayland-client must be the system's own (AppImage's excludelist): not carried.
# libxkbcommon and libxkbcommon-x11 share their inner structures: always both, from the same version.
carried="libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1 libXcursor.so.1 libXrender.so.1 libXfixes.so.3 libXi.so.6 libXext.so.6"
system="libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 libX11.so.6 libxcb.so.1 libXau.so.6 ld-linux-aarch64.so.1 ld-linux-x86-64.so.2"
mkdir -p "$app/usr/lib"
# Their licences ask that the texts go with them.
install -m644 "$root/packaging/linux/appimage-libraries.txt" "$app/usr/share/doc/crawlcraft/"
for so in $carried; do
  case "$so" in libxkbcommon*) from=$XKBCOMMON ;; *) from=/usr/lib64 ;; esac
  install -m755 "$from/$so" "$app/usr/lib/$so"
  # Found through the files themselves, not LD_LIBRARY_PATH, which Chrome and other programs we start would get too.
  patchelf --set-rpath '$ORIGIN' "$app/usr/lib/$so"
  for need in $(patchelf --print-needed "$app/usr/lib/$so"); do
    case " $carried $system " in
      *" $need "*) ;;
      *) echo "$so needs $need, which the AppImage doesn't carry" >&2; exit 1 ;;
    esac
  done
done
patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/crawlcraft"
# appimagetool is itself an AppImage; unpacking it to run needs no FUSE (as in a container).
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$arch" "$APPIMAGETOOL" --no-appstream ${APPIMAGE_RUNTIME:+--runtime-file "$APPIMAGE_RUNTIME"} "$app" "$out/$name.AppImage" >/dev/null
echo "$out"

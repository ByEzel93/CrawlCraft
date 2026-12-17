#!/bin/sh
# Prints the version a release build is for: the tag's (v1.2.3 → 1.2.3) when building a tag,
# otherwise Cargo.toml's. Fails when a tag doesn't match Cargo.toml: the app compares its own
# version with the release's, and an installed update would keep offering itself.
set -eu
cargo_v=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
case "${GITHUB_REF:-}" in
  refs/tags/v*) v=${GITHUB_REF_NAME#v} ;;
  *) v=$cargo_v ;;
esac
if [ "$v" != "$cargo_v" ]; then
  echo "::error::Tag v$v doesn't match Cargo.toml version $cargo_v" >&2
  exit 1
fi
echo "$v"

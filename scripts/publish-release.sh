#!/usr/bin/env bash
# Signs the draft release of a tag and publishes it:  scripts/publish-release.sh v0.2.0
#
# Read the draft first. The app installs only updates whose checksums carry this signature, so don't publish a
# release by hand. It asks for the signing key's password (scripts/release-key.sh makes the key).
set -euo pipefail
cd "$(dirname "$0")/.."
tag="${1:?Usage: scripts/publish-release.sh v0.2.0}"
key="${CRAWLCRAFT_SIGNING_KEY:-$HOME/.crawlcraft-release/signing-key.pem}"
keys="crates/ui-egui/assets/release-keys.txt"

[ -f "$key" ] || { echo "There is no signing key at $key (see scripts/release-key.sh)." >&2; exit 1; }
[ "$(gh release view "$tag" --json isDraft -q .isDraft)" = "true" ] || { echo "$tag isn't a draft release." >&2; exit 1; }

# The draft's files as they are now. The release workflow replaces them when it runs again.
files() {
  gh release view "$tag" --json assets \
    -q '[.assets[] | select(.name != "SHA256SUMS.txt.sig") | "\(.name) \(.digest) \(.updatedAt)"] | sort | .[]'
}

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
before=$(files)
echo "Downloading the files of $tag..."
gh release download "$tag" -D "$dir"
rm -f "$dir/SHA256SUMS.txt.sig"
# Every file is in the sums and fits them.
(cd "$dir" && shasum -a 256 -c SHA256SUMS.txt)
for f in "$dir"/*; do
  name=$(basename "$f")
  [ "$name" = SHA256SUMS.txt ] || sed 's/^[0-9a-f]* [ *]//' "$dir/SHA256SUMS.txt" | grep -xF -- "$name" > /dev/null || { echo "$name isn't in SHA256SUMS.txt." >&2; exit 1; }
done

scripts/sign-file.sh "$key" "$keys" "$dir/SHA256SUMS.txt"
read -r -p "Publish $tag for everyone? [y/N] " answer
[ "$answer" = y ] || { echo "Nothing was changed on GitHub."; exit 1; }
gh release upload "$tag" "$dir/SHA256SUMS.txt.sig" --clobber
[ "$(files)" = "$before" ] || { echo "The files of $tag changed meanwhile: it stays a draft. Read it and run this again." >&2; exit 1; }
gh release edit "$tag" --draft=false

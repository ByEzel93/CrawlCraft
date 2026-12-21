#!/usr/bin/env bash
# Makes the key releases are signed with. Run it once, in a terminal: it asks for a password.
#
# The private key stays on this computer, locked with that password; keep a copy of the file and the password in a
# password manager. Never commit it or put it on GitHub. The public key goes to
# crates/ui-egui/assets/release-keys.txt, which the app checks updates with, and is to be committed.
#
# With a key in that file already, the new one is added below it: release once with both, signed with the old key,
# and take the old line out in a later version.
set -euo pipefail
cd "$(dirname "$0")/.."
key="${CRAWLCRAFT_SIGNING_KEY:-$HOME/.crawlcraft-release/signing-key.pem}"
keys="${CRAWLCRAFT_RELEASE_KEYS:-crates/ui-egui/assets/release-keys.txt}"

openssl version | grep -qE '^OpenSSL ([3-9]|[1-9][0-9])' || { echo "This needs OpenSSL 3 or later (brew install openssl)." >&2; exit 1; }
if [ -e "$key" ]; then
  echo "$key is there already and is left as it is." >&2
  exit 1
fi
umask 077
mkdir -p "$(dirname "$key")"
trap 'rm -f "$key.new" "$key.pub"' EXIT
echo "Choose a password for the key (twice), then type it once more."
openssl genpkey -algorithm ed25519 -aes-256-cbc -out "$key.new"
openssl pkey -in "$key.new" -pubout -outform DER -out "$key.pub"
mv "$key.new" "$key"
# On a line of its own, also after a file that doesn't end with one.
[ -z "$(tail -c 1 "$keys" 2>/dev/null)" ] || echo >> "$keys"
# The last 32 bytes are the key itself.
tail -c 32 "$key.pub" | openssl base64 -A >> "$keys"
echo >> "$keys"
echo "The private key is in $key: put a copy of it and its password in your password manager."
echo "The public key was added to $keys: commit that file."

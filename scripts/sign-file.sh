#!/usr/bin/env bash
# Signs a file as <file>.sig (Ed25519, Base64) and checks that a key the app knows opens it:
#   scripts/sign-file.sh <private-key.pem> <release-keys.txt> <file>
set -euo pipefail
key="$1" keys="$2" file="$3"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
openssl pkeyutl -sign -rawin -inkey "$key" -in "$file" -out "$tmp/sig"
while read -r public || [ -n "$public" ]; do
  # What comes before the 32 bytes of an Ed25519 key in a key file.
  { printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'; echo "$public" | openssl base64 -d -A; } > "$tmp/public.der"
  if openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$tmp/public.der" -sigfile "$tmp/sig" -in "$file" > /dev/null 2>&1; then
    { openssl base64 -A -in "$tmp/sig"; echo; } > "$file.sig"
    echo "Signed $(basename "$file")."
    exit 0
  fi
done < "$keys"
echo "The app doesn't know this key: its public half isn't in $keys." >&2
exit 1

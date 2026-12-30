#!/usr/bin/env bash
# Signs a package, for the Kindles that fetch it, and checks that they will accept it.
# Usage: KEY=<private key, as openssl writes it> sign.sh <file of package.sh>
set -euo pipefail

file=$1
here=$(dirname "$0")
work=$(mktemp --directory)
trap 'rm --recursive --force "$work"' EXIT

if [ -z "${KEY:-}" ]; then
  echo "There is no key to sign with." >&2
  exit 1
fi
printf '%s\n' "$KEY" > "$work/key.pem"
openssl pkeyutl -sign -rawin -inkey "$work/key.pem" -in "$file" -out "$file.sig"
# What comes before the 32 bytes of any Ed25519 key.
{
  printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'
  cat "$here/release.pub"
} > "$work/key.der"
openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$work/key.der" -in "$file" -sigfile "$file.sig"

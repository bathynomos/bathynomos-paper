#!/usr/bin/env bash
# Builds BathynomOS Paper for a Kindle, and packs what is to be copied to it.
# Usage: package.sh <directory of dependencies.sh> <file to make>
set -euo pipefail

root=$(realpath "$(dirname "$0")/../..")
fbink=$(realpath "$1")
file=$(realpath --canonicalize-missing "$2")
work=$(mktemp --directory)
trap 'rm --recursive --force "$work"' EXIT

cd "$root"
target=armv7-unknown-linux-musleabihf
export CARGO_PROFILE_RELEASE_STRIP=true
# What Rust brings is static, so that the libraries of the firmware do not matter.
FBINK_SOURCE="$fbink" cargo zigbuild --release --locked --target "$target" \
  --package bathynomos-paper-kindle
# The program that draws a PDF, from the same revision of the applications as the library
# that runs it.
pdf=$(cargo metadata --locked --format-version 1 | python3 -c '
import json, sys
packages = json.load(sys.stdin)["packages"]
print(next(it["manifest_path"] for it in packages if it["name"] == "bathynomos-reader-pdf"))')
cargo zigbuild --release --locked --target "$target" --target-dir target --manifest-path "$pdf"

cargo xtask bundle --fbink "$fbink" "$work/drive"

mkdir --parents "$(dirname "$file")"
rm --force "$file"
(cd "$work/drive" && zip --quiet --recurse-paths "$file" .)
cp "$work/drive/extensions/bathynomos-paper/licenses/sources.txt" "$file.sources.txt"

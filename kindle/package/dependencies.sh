#!/usr/bin/env bash
# Fetches the sources that the program is built with: FBInk, which has the ink of a Kindle
# follow what is drawn, and FFmpeg, which decodes what Symphonia does not.
# Usage: dependencies.sh <directory to make>
set -euo pipefail

directory=$1

fetch() {
  git init --quiet "$directory/$1"
  git -C "$directory/$1" fetch --quiet --depth 1 "$2" "$3"
  git -C "$directory/$1" checkout --quiet FETCH_HEAD
}

fetch fbink https://github.com/NiLuJe/FBInk c5235d1ba7d6b939924cca2508ec91f2e15eec03
# 9.1
fetch ffmpeg https://github.com/FFmpeg/FFmpeg 74e4393595cf2b5857f0da925c4e0dd74ea306e5

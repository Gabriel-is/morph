#!/usr/bin/env bash
# Download the filter lists Grab uses (EasyList + EasyPrivacy). The bundler
# compiles them into the app (crates/bundle/src/filters.rs):
#   ./scripts/fetch-filters.sh            -> .cef/lists/
#   cargo run -p morph-bundle
# Lists are downloaded, never committed (EasyList: GPLv3 / CC BY-SA 3.0).
set -euo pipefail
cd "$(dirname "$0")/.."
dir="${1:-.cef/lists}"
mkdir -p "$dir"
for name in easylist easyprivacy; do
  curl -fsSL "https://easylist.to/easylist/${name}.txt" -o "$dir/${name}.txt.part"
  mv "$dir/${name}.txt.part" "$dir/${name}.txt"
  echo "$dir/${name}.txt: $(wc -l < "$dir/${name}.txt") lines"
done

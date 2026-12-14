#!/usr/bin/env bash
# Download the filter lists Grab uses (EasyList + EasyPrivacy) for local use:
#   ./scripts/fetch-filters.sh            -> .cef/lists/
#   morph --adblock-lists=.cef/lists ...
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

#!/usr/bin/env bash
# Browse with sweater mode on. Opens a normal Morph window on its own profile.
#   ./lab/sweater-mode/try.sh                       the demo site is Wikipedia
#   ./lab/sweater-mode/try.sh https://example.com   any other site
# The sites listed below wear it on every visit; "Show original" is bottom right.
set -euo pipefail
cd "$(dirname "$0")/../.."
url="${1:-https://en.wikipedia.org/wiki/Knitting}"
profile="${TMPDIR:-/tmp}/morph-sweater-try"
[ -x target/bundle/morph.app/Contents/MacOS/morph ] || cargo run -q -p morph-bundle
mkdir -p "$profile/lenses"
host="$(printf '%s' "$url" | sed -E 's#^https?://([^/?\#]+).*#\1#' | tr 'A-Z' 'a-z')"
for site in "$host" en.wikipedia.org uk.wikipedia.org www.bbc.com news.ycombinator.com developer.mozilla.org www.youtube.com www.ikea.com meta.discourse.org; do
  printf '{"version":1,"site":"%s","calls":[{"theme":"sweater"}]}\n' "$site" > "$profile/lenses/${site//:/+}.json"
done
exec target/bundle/morph.app/Contents/MacOS/morph --headed --profile-dir="$profile" --url="$url"

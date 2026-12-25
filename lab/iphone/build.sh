#!/usr/bin/env bash
# Converts the tracker lists and makes the Xcode project. Needs xcodegen and
# the lists from ../../scripts/fetch-filters.sh (LISTS=<dir> to say where).
set -euo pipefail
cd "$(dirname "$0")"
lists="${LISTS:-../../.cef/lists}"
(cd rules && cargo run --release -q -- ../App/Rules ../../../crates/shell/src/tracker-floor.txt "$(cd .. && cd "$lists" && pwd)"/{easylist,easyprivacy}.txt)
xcodegen generate --quiet

#!/usr/bin/env bash
# Convert the tracker lists and make the Xcode project (needs xcodegen).
set -euo pipefail
cd "$(dirname "$0")/.."
command -v xcodegen >/dev/null || { echo "ios: xcodegen is missing (brew install xcodegen)" >&2; exit 1; }
[ -f .cef/lists/easyprivacy.txt ] || ./scripts/fetch-filters.sh
cargo run -q -p morph-bundle -- --ios-rules ios/App/Rules
cd ios && xcodegen generate --quiet

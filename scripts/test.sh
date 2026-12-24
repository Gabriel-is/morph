#!/usr/bin/env bash
# Build the Morph bundle and run the headless end-to-end suite. CDP is only
# ever on Morph's private unix socket (plus --cdp-loopback for Playwright).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --workspace
cargo test -q --workspace
[ -f .cef/lists/easyprivacy.txt ] || ./scripts/fetch-filters.sh
cargo run -q -p morph-bundle
# Its Keychain test uses a throwaway Keychain, never yours (31-keychain.test.js).
export MORPH_TEST_KEYCHAIN="${MORPH_TEST_KEYCHAIN-1}"
cd tests
[ -d node_modules ] || npm ci --silent
npm test

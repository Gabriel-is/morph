#!/usr/bin/env bash
# Build the Morph bundle and run the headless end-to-end suite.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --workspace
cargo run -q -p morph-bundle
cd tests
[ -d node_modules ] || npm ci --silent
npm test

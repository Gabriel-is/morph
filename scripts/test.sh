#!/usr/bin/env bash
# Build the Morph bundle and run the headless end-to-end suite, then run the
# agent-tool suites again over the private unix-socket transport (no TCP port).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --workspace
cargo run -q -p morph-bundle
cd tests
[ -d node_modules ] || npm ci --silent
npm test
echo "--- agent tools over the unix socket (no TCP port) ---"
MORPH_TRANSPORT=socket node --test --test-concurrency=1 --test-reporter=spec \
  e2e/02-bridge.test.js e2e/04-actions.test.js e2e/05-diff.test.js e2e/07-hardening.test.js

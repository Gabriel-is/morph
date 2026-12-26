#!/usr/bin/env bash
# Lab: does iroh work inside an iPhone app? Simulator and this Mac only.
set -euo pipefail
cd "$(dirname "$0")"
(cd link && nice cargo build -q -j4 --release --features mac && nice cargo build -q -j4 --release --lib --target aarch64-apple-ios-sim)
mkdir -p phone/build
link/target/release/mac self | tail -2
link/target/release/mac >phone/build/mac & mac=$!
trap 'kill $mac 2>/dev/null || true' EXIT
for _ in $(seq 100); do [ "$(wc -l <phone/build/mac)" -ge 3 ] && break; sleep 0.1; done
line() { sed -n "${1}p" phone/build/mac; }
cd phone && xcodegen generate --quiet
if TEST_RUNNER_LINK_ID="$(cd .. && line 1)" TEST_RUNNER_LINK_DIRECT="$(cd .. && line 2)" TEST_RUNNER_LINK_RELAY="$(cd .. && line 3)" \
  xcodebuild test -project Link.xcodeproj -scheme Link -destination "platform=iOS Simulator,name=${1:-iPhone 17}" -derivedDataPath build -parallel-testing-enabled NO >build/test.log 2>&1; then ok=1; else ok=0; fi
grep -E "^Test Case.*(passed|failed)|error:|measured:|\*\* TEST" build/test.log || true
[ $ok = 1 ]

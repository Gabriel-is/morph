#!/usr/bin/env bash
# Run the iPhone app's tests in a simulator: ios/test.sh ["iPhone 17"]
# The whole log is in ios/build/test.log.
set -euo pipefail
cd "$(dirname "$0")"
./build.sh sim
mkdir -p build
: >build/port # not the last run's
node Tests/server.mjs >build/port & server=$!
trap 'kill $server 2>/dev/null || true' EXIT
for _ in $(seq 50); do [ -s build/port ] && break; sleep 0.1; done
[ -s build/port ] || { echo "ios: the fixture server didn't start" >&2; exit 1; }
# xcodebuild hands TEST_RUNNER_ variables to the tests, without the prefix.
if TEST_RUNNER_MORPH_PORT="$(cat build/port)" xcodebuild test -project Morph.xcodeproj -scheme Morph \
  -destination "platform=iOS Simulator,name=${1:-iPhone 17}" -derivedDataPath build -parallel-testing-enabled NO >build/test.log 2>&1; then ok=1; else ok=0; fi
grep -v ProcessSuspension build/test.log | grep -E "^Test Case.*(passed|failed)|error:|measured:|\*\* TEST" || true
[ $ok = 1 ] || { tail -30 build/test.log; exit 1; }
# Passing without running anything would mean nothing.
grep -q "^Test Case.*passed" build/test.log || { echo "ios: no tests ran" >&2; exit 1; }

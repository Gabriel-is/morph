#!/usr/bin/env bash
# Runs the tests in a simulator: ./test.sh ["iPhone 17"]
set -euo pipefail
cd "$(dirname "$0")"
node Tests/server.mjs & server=$!
trap 'kill $server' EXIT
xcodebuild test -project MorphPhone.xcodeproj -scheme MorphPhone -destination "platform=iOS Simulator,name=${1:-iPhone 17}" -derivedDataPath "${DERIVED:-build}" -parallel-testing-enabled NO 2>&1 \
  | grep -v ProcessSuspension | grep -E "^Test Case.*(passed|failed)|error:|morph:|\*\* TEST|measured" 

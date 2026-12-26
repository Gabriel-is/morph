#!/usr/bin/env bash
# Convert the tracker lists, build Morph's Rust code and make the Xcode project
# (needs xcodegen).
#   build.sh sim|phone    for the simulator, or a real iPhone
set -euo pipefail
cd "$(dirname "$0")/.."
command -v xcodegen >/dev/null || { echo "ios: xcodegen is missing (brew install xcodegen)" >&2; exit 1; }
[ -f .cef/lists/easyprivacy.txt ] || ./scripts/fetch-filters.sh
cargo run -q -p morph-bundle -- --ios-rules ios/App/Rules
case "${1:-sim}" in sim) target=aarch64-apple-ios-sim ;; phone) target=aarch64-apple-ios ;; *) echo "ios: sim or phone?" >&2; exit 1 ;; esac
rustup target list --installed | grep -qx "$target" || rustup target add "$target"
IPHONEOS_DEPLOYMENT_TARGET=18.0 cargo build -q --release -p morph-phone --target "$target"
cd ios && xcodegen generate --quiet

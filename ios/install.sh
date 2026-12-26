#!/usr/bin/env bash
# Build Morph and put it on the iPhone that's plugged in.
# The signing team comes from your "Apple Development" certificate, so it's
# never in the repo; MORPH_TEAM overrides it.
set -euo pipefail
cd "$(dirname "$0")"
team="${MORPH_TEAM:-$(security find-certificate -c "Apple Development" -p | openssl x509 -noout -subject -nameopt sep_multiline | sed -n 's/^ *OU=//p' | head -1 || true)}"
[ -n "$team" ] || { echo "ios: no Apple Development certificate (Xcode > Settings > Accounts)" >&2; exit 1; }
phones="$(mktemp)"
trap 'rm -f "$phones"' EXIT
xcrun devicectl list devices --json-output "$phones" >/dev/null
phone="$(node -e '
  const { devices } = JSON.parse(require("fs").readFileSync(process.argv[1])).result;
  const d = devices.find((d) => d.hardwareProperties?.reality !== "simulated" && d.hardwareProperties?.platform === "iOS" && d.connectionProperties?.pairingState === "paired" && d.connectionProperties?.tunnelState !== "unavailable");
  if (d) console.log(d.hardwareProperties.udid);
' "$phones")"
[ -n "$phone" ] || { echo "ios: no iPhone found. Plug it in, unlock it and trust this Mac." >&2; exit 1; }
./build.sh phone
mkdir -p build
xcodebuild build -project Morph.xcodeproj -scheme Morph -configuration Release -destination "id=$phone" -derivedDataPath build \
  -allowProvisioningUpdates DEVELOPMENT_TEAM="$team" >build/install.log 2>&1 || { grep -E "error:" build/install.log || tail -30 build/install.log; exit 1; }
xcrun devicectl device install app --device "$phone" build/Build/Products/Release-iphoneos/Morph.app >/dev/null
echo "Morph is on the iPhone."
xcrun devicectl device process launch --device "$phone" ai.my2b.morph >/dev/null 2>&1 || echo "Unlock it and tap Morph to open it."

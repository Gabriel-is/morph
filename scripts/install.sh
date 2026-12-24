#!/usr/bin/env bash
# Build Morph, sign it, and put it in your Applications folder.
#
#   ./scripts/install.sh            ~/Applications/Morph.app
#   ./scripts/install.sh <folder>   <folder>/Morph.app
#
# Signed with your "Apple Development" certificate if you have one, so macOS
# remembers "Always Allow" for Morph's Keychain key across updates. Your
# profile isn't touched, and neither is your default browser.
set -euo pipefail
cd "$(dirname "$0")/.."
into="${1:-$HOME/Applications}"
app="$into/Morph.app"

not_running() {
  if pgrep -qf "^$app/Contents/MacOS/morph"; then
    echo "install: Morph is running from $app; quit it first" >&2
    exit 1
  fi
}
not_running
if [ -e "$app" ] && [ "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist" 2>/dev/null)" != ai.my2b.morph ]; then
  echo "install: $app is some other app; not replacing it" >&2
  exit 1
fi

if [ -z "${MORPH_SIGN_IDENTITY:-}" ]; then
  MORPH_SIGN_IDENTITY="$(security find-identity -v -p codesigning | awk '/"Apple Development/ { print $2; exit }')"
  if [ -z "$MORPH_SIGN_IDENTITY" ]; then
    MORPH_SIGN_IDENTITY=-
    echo "install: no Apple Development certificate, so macOS will ask about the Keychain after every update"
  fi
fi
export MORPH_SIGN_IDENTITY

[ -f .cef/lists/easyprivacy.txt ] || ./scripts/fetch-filters.sh
# Built next to the final place, then swapped in, so a failed build changes nothing.
mkdir -p "$into"
new="$(mktemp -d "$into/.morph-install-XXXXXX")"
trap 'rm -rf "$new"' EXIT
cargo run -q -p morph-bundle -- "$new"
not_running # again: it may have been opened during the build
[ ! -e "$app" ] || mv "$app" "$new/old.app"
if ! mv "$new/morph.app" "$app"; then
  [ ! -e "$new/old.app" ] || mv "$new/old.app" "$app"
  echo "install: couldn't put the new Morph in place; the old one is back" >&2
  exit 1
fi
echo "install: $app is ready"

#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="${1:-native/target/release/zparty-native}"
arch="${2:-$(uname -m)}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
app="$stage/ZParty.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" release
install -m 755 "$binary" "$app/Contents/MacOS/zparty"
cp native/packaging/icons/icon.icns "$app/Contents/Resources/icon.icns"
cp native/packaging/Info.plist "$app/Contents/"
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
ln -s /Applications "$stage/Applications"
out="release/ZParty-mac-$arch.dmg"
hdiutil create -quiet -ov -format UDZO -volname "ZParty" -srcfolder "$stage" "$out"
# Disk arbitration can briefly hold a new image open on macOS runners.
# Only retry a busy image. A checksum or format error must fail the release.
for delay in 0 2 4 8 16; do
  sleep "$delay"
  if LC_ALL=C hdiutil verify "$out" > /dev/null 2>"$stage/verify.log"; then
    exit 0
  fi
  cat "$stage/verify.log" >&2
  grep -Eiq 'Resource temporarily unavailable|Resource busy' "$stage/verify.log" || exit 1
done
exit 1

#!/usr/bin/env bash
# Puts the built app in a DMG for Apple Silicon. Run `npm run tauri build -- --bundles app` first.
# Usage: scripts/package-macos.sh <version> <output folder>
set -euo pipefail

version="$1"
output="$2"
app="src-tauri/target/release/bundle/macos/MedRed Simplified.app"

# macOS does not open an app on Apple Silicon if its signature is damaged.
codesign --verify --deep --strict "$app"

# The app must not promise to run on a version of macOS that PDFium does not support.
minimum() { otool -l "$1" | sed -n '/LC_BUILD_VERSION/,/minos/s/.*minos //p'; }
promised="$(plutil -extract LSMinimumSystemVersion raw "$app/Contents/Info.plist")"
needed="$(minimum "$app/Contents/Resources/libpdfium.dylib")"
if [[ "$(printf '%s\n' "$promised" "$needed" | sort -V | tail -1)" != "$promised" ]]; then
  echo "The app promises macOS $promised, but PDFium needs $needed" >&2
  exit 1
fi

folder="$(mktemp -d)"
trap 'rm -rf "$folder"' EXIT
ditto "$app" "$folder/MedRed Simplified.app"
ln -s /Applications "$folder/Applications"
mkdir -p "$output"
hdiutil create -volname "MedRed Simplified" -srcfolder "$folder" -format UDZO -ov \
  "$output/MedRed-Simplified-$version-macos-arm64.dmg"

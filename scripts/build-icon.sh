#!/usr/bin/env bash
# Regenerate every app icon from a 1024x1024 source.
#
#   scripts/build-icon.sh                     # from src-tauri/icons/icon.svg
#   scripts/build-icon.sh path/to/icon.png    # from a hand-edited 1024 PNG
#   scripts/build-icon.sh --preview           # just render and open the PNG
#   scripts/build-icon.sh --install           # also rebuild + reinstall the app
#
# The source is expected to be a 1024x1024 image with a transparent
# background. The script writes the Tauri icon set, the document icon used by
# the .S2E file association, and the web favicon.
set -euo pipefail

cd "$(dirname "$0")/.."

install=0
preview=0
source_file="src-tauri/icons/icon.svg"
for arg in "$@"; do
  case "$arg" in
    --install) install=1 ;;
    --preview) preview=1 ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) source_file="$arg" ;;
  esac
done

if [ ! -f "$source_file" ]; then
  echo "icon source not found: $source_file" >&2
  exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

case "$source_file" in
  *.svg) rsvg-convert -w 1024 -h 1024 "$source_file" -o "$tmp/icon.png" ;;
  *) cp "$source_file" "$tmp/icon.png" ;;
esac

size=$(sips -g pixelWidth -g pixelHeight "$tmp/icon.png" | awk '/pixelWidth/ {w=$2} /pixelHeight/ {h=$2} END {print w "x" h}')
if [ "$size" != "1024x1024" ]; then
  echo "icon source must be 1024x1024, got $size" >&2
  exit 1
fi

if [ "$preview" = 1 ]; then
  out="${TMPDIR:-/tmp}/s2e-icon-preview.png"
  cp "$tmp/icon.png" "$out"
  open "$out"
  echo "preview: $out"
  exit 0
fi

if ! bunx tauri icon "$tmp/icon.png" >/dev/null 2>&1; then
  echo "tauri icon failed" >&2
  exit 1
fi
rm -rf src-tauri/icons/android src-tauri/icons/ios
cp src-tauri/icons/icon.icns src-tauri/icons/document.icns
cp src-tauri/icons/64x64.png crates/ui/assets/favicon.png
echo "icons regenerated from $source_file"

if [ "$install" = 1 ]; then
  target_dir=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
  bunx tauri build >/dev/null 2>&1
  app="$HOME/Applications/s2eUI.app"
  rm -rf "$app"
  ditto "$target_dir/release/bundle/macos/s2eUI.app" "$app"
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
  pkill -f 's2eUI.app/Contents/MacOS/s2e-app' || true
  killall Dock || true
  open -n "$app"
  echo "app rebuilt, reinstalled to $app and Dock refreshed"
fi

#!/usr/bin/env bash
set -euo pipefail

target="$1"
name="$2"
out="dist/release"
target_root="$(cargo metadata --format-version 1 --no-deps \
  | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
[ -n "$target_root" ] || { echo "cargo metadata gave no target directory" >&2; exit 1; }
target_dir="$target_root/$target/release"
mkdir -p "$out"

bin="$target_dir/s2e"
[[ "$target" == *windows* ]] && bin="$bin.exe"

stage="dist/stage/$name"
rm -rf "$stage"
mkdir -p "$stage"
cp "$bin" "$stage/"
cp -R dist/ocr "$stage/tesseract"
cp README.md LICENSE "$stage/"

if [[ "$target" == *windows* ]]; then
  powershell.exe -NoProfile -Command \
    "Compress-Archive -Path 'dist/stage/$name' -DestinationPath '$(cygpath -w "$out/$name.zip")' -Force"
else
  tar -C dist/stage -czf "$out/$name.tar.gz" "$name"
fi

if [[ -d "$target_dir/bundle/macos/s2eUI.app" ]]; then
  (cd "$target_dir/bundle/macos" && zip -qry "$OLDPWD/$out/$name-app.zip" "s2eUI.app")
fi

find "$target_dir/bundle" -maxdepth 2 -type f \
  \( -name '*.dmg' -o -name '*.msi' -o -name '*.exe' -o -name '*.deb' -o -name '*.AppImage' \) \
  -exec cp {} "$out/" \;

#!/usr/bin/env bash
set -euo pipefail

target="$1"
name="$2"
# Every artefact carries the version, so a folder full of downloads says which
# build each file is. `cargo pkgid` reads the workspace version the release
# command keeps in sync with the tag; the third argument overrides it.
version="${3:-}"
if [[ -z "$version" ]]; then
  version="$(cargo pkgid -p s2e | sed 's/.*@//')"
fi
[[ -n "$version" ]] || { echo "no version to stamp on the artefacts" >&2; exit 1; }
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
    "Compress-Archive -Path 'dist/stage/$name' -DestinationPath '$(cygpath -w "$out/$name-$version.zip")' -Force"

  # The app ships zipped: SmartScreen blocks an .exe download of a file it has
  # not seen often, and it does not look inside archives. The folder next to the
  # exe is the resource directory Tauri reports at run time, so tesseract/ has
  # to keep the layout it has inside the installed app.
  gui_bin=""
  for candidate in "$target_dir/s2eUI.exe" "$target_dir/s2e-app.exe"; do
    if [[ -f "$candidate" ]]; then
      gui_bin="$candidate"
      break
    fi
  done
  [ -n "$gui_bin" ] || { echo "no GUI binary in $target_dir" >&2; exit 1; }

  app_stage="dist/stage/$name-app"
  rm -rf "$app_stage"
  mkdir -p "$app_stage"
  cp "$gui_bin" "$app_stage/s2eUI.exe"
  cp -R dist/ocr "$app_stage/tesseract"
  cp README.md LICENSE "$app_stage/"
  cat > "$app_stage/START-HERE.txt" <<'EOF'
score2ebook (s2eUI) - portable build for Windows
================================================

1. Before extracting, right-click the downloaded .zip, choose Properties, tick
   "Unblock", then Apply. Without that step Windows marks every file inside as
   coming from the internet and keeps showing the SmartScreen prompt.

2. Extract the whole folder and keep it together. s2eUI.exe and the tesseract
   folder must stay side by side: the app looks for the OCR engine next to
   itself.

3. Run s2eUI.exe. If Windows says "Windows protected your PC", click
   "More info", then "Run anyway". The build carries no code signing
   certificate, so Windows cannot verify who published it.

Nothing is installed for all users: the app runs from this folder and keeps its
WebView state under %LOCALAPPDATA%. Delete the folder to remove it. Windows does
not learn the .S2E file type: open the app and pick the project there.

The CLI zip expects the same tesseract folder layout.
EOF
  powershell.exe -NoProfile -Command \
    "Compress-Archive -Path 'dist/stage/$name-app' -DestinationPath '$(cygpath -w "$out/$name-$version-app.zip")' -Force"
else
  tar -C dist/stage -czf "$out/$name-$version.tar.gz" "$name"
fi

if [[ -d "$target_dir/bundle/macos/s2eUI.app" ]]; then
  # macOS 15 removed the Control-click bypass and newer versions refuse the
  # launch outright, so the app only opens when the quarantine attribute is
  # gone *before* the first attempt. The note travels inside the archive: the
  # download is where the user reads it.
  app_dir="$target_dir/bundle/macos"
  cat > "$app_dir/START-HERE.txt" <<'EOF'
score2ebook (s2eUI) - macOS build
=================================

This build is signed ad-hoc, not notarised, so macOS blocks a downloaded copy
before it starts: the window never appears and the app looks hung. Remove the
quarantine attribute first, then open it.

1. Move s2eUI.app to /Applications (or keep it anywhere you like).
2. Run this in Terminal, replacing the path if the app lives elsewhere:

     xattr -dr com.apple.quarantine /Applications/s2eUI.app

3. Open the app normally.

The order matters. If the app was already opened once and hung, delete it,
unzip this archive again and run the command before the first launch.

The CLI in the .tar.gz has the same problem: run the same xattr command on the
extracted s2e binary.
EOF
  (cd "$app_dir" && zip -qry "$OLDPWD/$out/$name-$version-app.zip" "s2eUI.app" "START-HERE.txt")
  rm -f "$app_dir/START-HERE.txt"
fi

find "$target_dir/bundle" -maxdepth 2 -type f \
  \( -name '*.dmg' -o -name '*.msi' -o -name '*.exe' -o -name '*.deb' -o -name '*.AppImage' \) \
  -exec cp {} "$out/" \;

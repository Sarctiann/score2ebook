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

The CLI in s2e-windows-x86_64.zip expects the same tesseract folder layout.
EOF
  powershell.exe -NoProfile -Command \
    "Compress-Archive -Path 'dist/stage/$name-app' -DestinationPath '$(cygpath -w "$out/$name-app.zip")' -Force"
else
  tar -C dist/stage -czf "$out/$name.tar.gz" "$name"
fi

if [[ -d "$target_dir/bundle/macos/s2eUI.app" ]]; then
  (cd "$target_dir/bundle/macos" && zip -qry "$OLDPWD/$out/$name-app.zip" "s2eUI.app")
fi

find "$target_dir/bundle" -maxdepth 2 -type f \
  \( -name '*.dmg' -o -name '*.msi' -o -name '*.exe' -o -name '*.deb' -o -name '*.AppImage' \) \
  -exec cp {} "$out/" \;

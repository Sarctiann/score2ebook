#!/usr/bin/env bash
# Builds the browser client into `site/`. Every step fails loudly: a half-built
# site is worse than a failed build.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$ROOT/site"
TARGET="${TARGET_DIR:-$(cargo metadata --format-version 1 --no-deps >/dev/null 2>&1 && cargo metadata --format-version 1 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')}"

profile="release"
directory="release"
wasm="$TARGET/wasm32-unknown-unknown/release/score2ebook_web.wasm"
if [ "${S2E_WEB_DEBUG:-0}" = "1" ]; then
  profile="dev"
  directory="debug"
  wasm="$TARGET/wasm32-unknown-unknown/debug/score2ebook_web.wasm"
fi

echo "Building the wasm module ($profile)…"
cargo build -p score2ebook-web --target wasm32-unknown-unknown --profile "$profile"

rm -rf "$OUT"
mkdir -p "$OUT/pkg" "$OUT/assets" "$OUT/shell" "$OUT/vendor/mupdf"

echo "Generating the JS bindings…"
wasm-bindgen --target web --out-dir "$OUT/pkg" "$wasm"

echo "Copying the pages and their assets…"
cp "$ROOT"/crates/ui/assets/*.html "$OUT/assets/"
cp "$ROOT"/crates/ui/assets/*.css "$OUT/assets/"
cp "$ROOT"/crates/ui/assets/*.js "$OUT/assets/"
cp "$ROOT"/crates/ui/assets/*.png "$OUT/assets/"

echo "Copying the browser shell…"
cp "$ROOT"/crates/web/js/*.js "$OUT/shell/"
# The pages get the shell; the source assets stay untouched so the desktop app
# keeps serving exactly what it always served.
python3 - "$OUT" <<'PY'
import pathlib, sys
out = pathlib.Path(sys.argv[1]) / "assets"
tag = '<script type="module" src="/shell/main.js"></script>'
for name in ("start.html", "app.html"):
    path = out / name
    text = path.read_text()
    head, rest = text.split("</head>", 1)
    text = f"{head}  {tag}\n  </head>{rest}"
    # The page scripts must wait for the bridge, which is a module and therefore
    # runs after parsing. Deferring them keeps the order: shell, then page.
    for name in ("start.js", "app.js"):
        text = text.replace(f'<script src="/assets/{name}"></script>', f'<script defer src="/assets/{name}"></script>')
    path.write_text(text)
PY

# Static hosts (and Caddy's file_server) look for index.html at the root; the
# start page lives at /assets/start.html because /edit needs its own page.
cp "$OUT/assets/start.html" "$OUT/index.html"

echo "Vendoring Tesseract.js…"
mkdir -p "$OUT/vendor/tesseract"
cp "$ROOT"/node_modules/tesseract.js/dist/tesseract.esm.min.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js/dist/worker.min.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-simd-lstm.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-simd-lstm.wasm.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-simd-lstm.wasm "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-lstm.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-lstm.wasm.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-lstm.wasm "$OUT/vendor/tesseract/"
if [ ! -f "$ROOT/web/vendor/spa.traineddata.gz" ]; then
  echo "Downloading the Spanish traineddata…" >&2
  mkdir -p "$ROOT/web/vendor"
  curl -fsSL -o "$ROOT/web/vendor/spa.traineddata.gz" \
    "https://tessdata.projectnaptha.com/4.0.0/spa.traineddata.gz"
fi
cp "$ROOT/web/vendor/spa.traineddata.gz" "$OUT/vendor/tesseract/"

echo "Vendoring Tesseract.js…"
mkdir -p "$OUT/vendor/tesseract"
cp "$ROOT"/node_modules/tesseract.js/dist/tesseract.esm.min.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js/dist/worker.min.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-simd-lstm.wasm.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-simd-lstm.wasm "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-lstm.wasm.js "$OUT/vendor/tesseract/"
cp "$ROOT"/node_modules/tesseract.js-core/tesseract-core-lstm.wasm "$OUT/vendor/tesseract/"
# The Spanish model is large; keep one copy under web/vendor and fetch it once.
if [ ! -f "$ROOT/web/vendor/spa.traineddata.gz" ]; then
  echo "Fetching spa.traineddata.gz…"
  curl -fsSL -o "$ROOT/web/vendor/spa.traineddata.gz" \
    "https://tessdata.projectnaptha.com/4.0.0/spa.traineddata.gz"
fi
cp "$ROOT/web/vendor/spa.traineddata.gz" "$OUT/vendor/tesseract/"

echo "Vendoring MuPDF.js…"
cp "$ROOT"/node_modules/mupdf/dist/mupdf.js "$OUT/vendor/mupdf/"
cp "$ROOT"/node_modules/mupdf/dist/mupdf-wasm.js "$OUT/vendor/mupdf/"
cp "$ROOT"/node_modules/mupdf/dist/mupdf-wasm.wasm "$OUT/vendor/mupdf/"
for file in "$OUT"/pkg/snippets/*/js/engine.js; do
  # The snippet lives four levels deep: site/pkg/snippets/<crate>/js.
  python3 - "$file" <<'PY'
import pathlib, sys
path = pathlib.Path(sys.argv[1])
text = path.read_text()
if 'from "mupdf"' not in text:
    raise SystemExit(f"{path}: no mupdf import to rewrite")
path.write_text(text.replace('from "mupdf"', 'from "../../../../vendor/mupdf/mupdf.js"'))
PY
done

echo "Done: $OUT"

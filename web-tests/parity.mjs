// Compares the wasm engine shim with the native backend on the same fixtures.
//
// Run with: node web-tests/parity.mjs [fixture ...]

import { readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join, dirname } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const wasm = await import(join(here, "pkg", "score2ebook_web.js"));
await wasm.default({ module_or_path: readFileSync(join(here, "pkg", "score2ebook_web_bg.wasm")) });

const fixtures = JSON.parse(readFileSync(join(here, "fixtures.json"), "utf8"));
const names = process.argv.slice(2);
const selected = names.length > 0 ? names : Object.keys(fixtures);

let failures = 0;

function native(path, page) {
  const result = spawnSync(
    "cargo",
    ["run", "-q", "-p", "score2ebook-core", "--example", "dump_page", "--", path, String(page)],
    { encoding: "utf8" },
  );
  if (result.status !== 0) {
    throw new Error(`dump_page failed: ${result.stderr}`);
  }
  return JSON.parse(result.stdout);
}

function compare(name, page, nativeValue, wasmValue) {
  const differences = [];
  const check = (label, a, b) => {
    if (JSON.stringify(a) !== JSON.stringify(b)) {
      differences.push(`${label}\n  native: ${JSON.stringify(a)}\n  wasm:   ${JSON.stringify(b)}`);
    }
  };
  check("size", nativeValue.size, wasmValue.size);
  check("origin", nativeValue.origin, wasmValue.origin);
  check("rotation", nativeValue.rotation, wasmValue.rotation);
  check("image_dpi", nativeValue.image_dpi, wasmValue.image_dpi);
  check("image_cover", nativeValue.image_cover, wasmValue.image_cover);
  check("words", nativeValue.words, wasmValue.words);
  check("images", nativeValue.images, wasmValue.images);
  check(
    "drawings",
    nativeValue.drawings.map(({ rect, filled, stroked }) => ({ rect, filled, stroked })),
    wasmValue.drawings.map(({ rect, filled, stroked }) => ({ rect, filled, stroked })),
  );

  if (differences.length > 0) {
    failures += 1;
    console.log(`FAIL ${name} page ${page}`);
    for (const difference of differences) {
      console.log(`  ${difference}`);
    }
  } else {
    console.log(`ok   ${name} page ${page}`);
  }
}

for (const name of selected) {
  const bytes = Buffer.from(fixtures[name], "base64");
  const path = join(tmpdir(), `s2e-parity-${name}.pdf`);
  writeFileSync(path, bytes);
  const nativeValue = native(path, 0);
  const wasmValue = JSON.parse(wasm.debug_page_primitives(new Uint8Array(bytes), 0));
  compare(name, 0, nativeValue, wasmValue);
}

if (failures > 0) {
  console.log(`\n${failures} fixture(s) differ`);
  process.exit(1);
}
console.log("\nall fixtures agree");

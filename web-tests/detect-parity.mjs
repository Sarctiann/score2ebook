// Compares wasm detection with the frozen native detection output.
//
// Run with: node web-tests/detect-parity.mjs [fixture ...]

import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const wasm = await import(join(here, "pkg", "score2ebook_web.js"));
await wasm.default({ module_or_path: readFileSync(join(here, "pkg", "score2ebook_web_bg.wasm")) });

const fixtures = JSON.parse(readFileSync(join(here, "fixtures.json"), "utf8"));
const golden = JSON.parse(
  readFileSync(join(here, "..", "crates", "core", "tests", "golden", "fixtures.json"), "utf8"),
);
const names = process.argv.slice(2);
const selected = names.length > 0 ? names : Object.keys(fixtures);

// Known deltas: the wasm engine (MuPDF 1.28) reports slightly taller character
// quads than the bundled native engine. That moves a region edge by under a
// point and, on one fixture, absorbs one extra text block. Recorded here as a
// tolerance, never ignored: any other fixture differing is a failure.
const KNOWN = {
  WithCaption: 1.0,
  StavesWithProseBetween: 4.0,
  WithAnalysisBelow: 1.0,
};

let failures = 0;

function rectsWithin(expected, actual, tolerance) {
  for (let i = 0; i < 4; i += 1) {
    if (Math.abs(expected.rect[i] - actual.rect[i]) > tolerance) {
      return false;
    }
  }
  return true;
}

function closeEnough(expected, actual, tolerance) {
  if (expected.pages.length !== actual.pages.length) {
    return false;
  }
  for (let p = 0; p < expected.pages.length; p += 1) {
    const e = expected.pages[p];
    const a = actual.pages[p];
    if (e.kind !== a.kind || e.regions.length !== a.regions.length) {
      return false;
    }
    if (Math.abs(e.absorbed_blocks - a.absorbed_blocks) > 1) {
      return false;
    }
    for (let r = 0; r < e.regions.length; r += 1) {
      const er = e.regions[r];
      const ar = a.regions[r];
      if (er.caption !== ar.caption) {
        return false;
      }
      if (JSON.stringify(er.system_ids) !== JSON.stringify(ar.system_ids)) {
        return false;
      }
      if (!rectsWithin(er, ar, tolerance)) {
        return false;
      }
    }
  }
  return true;
}

for (const name of selected) {
  const bytes = new Uint8Array(Buffer.from(fixtures[name], "base64"));
  const actual = JSON.parse(wasm.debug_detect(bytes));
  const expected = golden[name];
  if (!expected) {
    console.log(`skip ${name} (no golden entry)`);
    continue;
  }
  if (JSON.stringify(actual) === JSON.stringify(expected)) {
    console.log(`ok   ${name}`);
    continue;
  }
  if (KNOWN[name] !== undefined && closeEnough(expected, actual, KNOWN[name])) {
    console.log(`ok   ${name} (known engine delta, within ${KNOWN[name]} pt)`);
    continue;
  }
  failures += 1;
  console.log(`FAIL ${name}`);
  console.log(`  native: ${JSON.stringify(expected)}`);
  console.log(`  wasm:   ${JSON.stringify(actual)}`);
}

if (failures > 0) {
  console.log(`\n${failures} fixture(s) differ`);
  process.exit(1);
}
console.log("\nwasm detection matches the golden native output");

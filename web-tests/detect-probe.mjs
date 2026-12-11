// Runs the whole Rust pre-pass in Node with a synthetic TSV: open, words, detect.
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const wasm = await import(join(here, "pkg", "score2ebook_web.js"));
await wasm.default({ module_or_path: readFileSync(join(here, "pkg", "score2ebook_web_bg.wasm")) });

const file = process.argv[2] ?? "fixtures-web/Scanned.pdf";
const bytes = new Uint8Array(readFileSync(join(here, "..", file)));
const client = new wasm.WebClient();
const opened = JSON.parse(client.open("Scanned.pdf", bytes, undefined));
console.log("open:", JSON.stringify(opened));

const tsv = [
  "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext",
  "5\t1\t1\t1\t1\t1\t100\t100\t300\t40\t90\tEjemplo",
  "5\t1\t1\t1\t1\t2\t420\t100\t120\t40\t90\t3-31",
].join("\n");

for (const page of opened.needingOcr) {
  const raster = client.ocr_raster(page);
  client.put_words(page, raster[2], tsv);
  console.log("words cached for", page);
}
try {
  const meta = JSON.parse(client.detect());
  console.log("detected:", JSON.stringify(meta.pages?.[0]?.regions));
} catch (error) {
  console.log("detect failed:", String(error));
}

// Calls WebClient::open from Node to inspect what the browser would plan.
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

const raster = client.ocr_raster(0);
console.log("raster:", raster[0], raster[1], raster[2], raster[3].length);

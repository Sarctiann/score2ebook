// Owns the wasm module and the single open document.
//
// The message handler is installed synchronously: the page posts its first
// request before the wasm module finishes instantiating, and a worker drops
// messages that arrive with no handler.
import init, { WebClient } from "../pkg/score2ebook_web.js";
import { setSink } from "./events.js";
import { recognize } from "./ocr.js";
import { getSession, putSession } from "./store.js";

let client = null;
let booting = null;

function ready() {
  if (!booting) {
    booting = init({
      module_or_path: new URL("../pkg/score2ebook_web_bg.wasm", import.meta.url),
    }).then(() => {
      client = new WebClient();
      setSink((done, total) => self.postMessage({ progress: { phase: "detect", done, total } }));
      return client;
    });
  }
  return booting;
}

// Scanning needs Tesseract, which is asynchronous; detection does not, so the
// two run in sequence: open, recognise every scanned page, then detect.
async function openAndDetect(message) {
  const opened = JSON.parse(
    client.open(message.name, message.bytes, message.pages ?? undefined),
  );
  const scanned = opened.restored ? [] : opened.needingOcr ?? [];
  for (let index = 0; index < scanned.length; index += 1) {
    const page = scanned[index];
    self.postMessage({
      progress: { phase: "ocr", done: index, total: scanned.length, page },
    });
    let raster;
    try {
      raster = client.ocr_raster(page);
    } catch (error) {
      throw new Error(`preparing page ${page}: ${error}`);
    }
    let tsv;
    try {
      tsv = await recognize(raster);
    } catch (error) {
      throw new Error(`recognising page ${page}: ${error}`);
    }
    try {
      client.put_words(page, raster[2], tsv);
    } catch (error) {
      throw new Error(`storing the words of page ${page}: ${error}`);
    }
  }
  if (!opened.restored) {
    try {
      client.detect();
    } catch (error) {
      throw new Error(`detecting after OCR of ${scanned.length} page(s): ${error}`);
    }
  }
  source = { name: message.name, bytes: message.bytes };
  await putSession({
    name: message.name,
    bytes: message.bytes,
    project: JSON.parse(client.project_json()),
  });
  return opened;
}

// Autosave: the editor serialises a project per edit; this drains the slot and
// writes it to IndexedDB. The source bytes come from the last open.
let source = null;

async function flushDraft() {
  const json = client.take_draft?.();
  if (!json || !source) {
    return;
  }
  await putSession({
    name: source.name,
    bytes: source.bytes,
    project: JSON.parse(json),
  });
}

self.postMessage({ ready: true });

// Handlers are serialised: a `boot` that awaits IndexedDB must finish before
// the next request runs, or the page sees an empty session.
let chain = Promise.resolve();

self.onmessage = (event) => {
  chain = chain.then(() => handle(event.data));
};

async function handle(message) {
  try {
    await ready();
    if (message.kind === "open") {
      const opened = await openAndDetect(message);
      self.postMessage({ id: message.id, ok: true, opened });
      return;
    }
    if (message.kind === "boot") {
      const stored = await getSession();
      let restored = false;
      if (stored) {
        client.restore(stored.name, stored.bytes, JSON.stringify(stored.project));
        source = { name: stored.name, bytes: stored.bytes };
        restored = true;
      }
      self.postMessage({ id: message.id, ok: true, restored });
      return;
    }
    const response = client.handle(
      message.method,
      message.path,
      message.body ?? new Uint8Array(),
    );
    await flushDraft();
    self.postMessage({ id: message.id, ok: true, ...response }, [response.body.buffer]);
  } catch (error) {
    self.postMessage({ id: message.id, ok: false, error: String(error) });
  }
}

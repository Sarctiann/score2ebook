// Owns the wasm module and the single open document.
//
// The message handler is installed synchronously: the page posts its first
// request before the wasm module finishes instantiating, and a worker drops
// messages that arrive with no handler.
import init, { WebClient } from "../pkg/score2ebook_web.js";
import { setSink } from "./events.js";
import { getSession, putSession } from "./store.js";

let client = null;
let booting = null;

function ready() {
  if (!booting) {
    booting = init({
      module_or_path: new URL("../pkg/score2ebook_web_bg.wasm", import.meta.url),
    }).then(() => {
      client = new WebClient();
      setSink((done, total) => self.postMessage({ progress: { done, total } }));
      return client;
    });
  }
  return booting;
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
      const opened = JSON.parse(
        client.open(message.name, message.bytes, message.pages ?? undefined),
      );
      await putSession({
        name: message.name,
        bytes: message.bytes,
        project: JSON.parse(client.project_json()),
      });
      self.postMessage({ id: message.id, ok: true, opened });
      return;
    }
    if (message.kind === "boot") {
      const stored = await getSession();
      let restored = false;
      if (stored) {
        client.restore(stored.name, stored.bytes, JSON.stringify(stored.project));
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
    self.postMessage({ id: message.id, ok: true, ...response }, [response.body.buffer]);
  } catch (error) {
    self.postMessage({ id: message.id, ok: false, error: String(error) });
  }
}

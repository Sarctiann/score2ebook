// Entry point for both pages: starts the worker and routes fetch to it.
import { install } from "./bridge.js";

// The pages ask for a path; the shell answers with a Blob URL built from the
// worker's bytes, because the document never exists on the network.
const urls = new Map();
window.s2eUrl = async (path) => {
  const response = await fetch(path);
  if (!response.ok) {
    throw new Error(`${path}: ${response.status}`);
  }
  const blob = await response.blob();
  const previous = urls.get(path);
  if (previous) {
    URL.revokeObjectURL(previous);
  }
  const url = URL.createObjectURL(blob);
  urls.set(path, url);
  return url;
};

if (window.Worker) {
  const worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  worker.onerror = (event) => console.error("[worker error]", event.message || event);
  worker.onmessageerror = () => console.error("[worker] message error");
  const bridge = install(worker);
  // The editor page picks up the session the start page stored; the start page
  // finds nothing and boots empty.
  // First call: the editor page picks up the session the start page stored;
  // the start page finds nothing. Queued calls follow in order.
  bridge.call({ kind: "boot" });
} else {
  document.body.insertAdjacentHTML(
    "afterbegin",
    '<p style="padding:1rem;color:#a33">This browser cannot run the converter.</p>',
  );
}

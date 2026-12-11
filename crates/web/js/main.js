// Entry point for both pages: starts the worker and routes fetch to it.
import { install } from "./bridge.js";

// The pages ask for a path; the shell answers with a Blob URL built from the
// worker's bytes, because the document never exists on the network.
const urls = new Map();

// A preview page is XHTML inside a Blob URL, so its own absolute paths would
// resolve against the Blob and never load. Rewrite them to Blob URLs too.
async function previewUrl(path) {
  const response = await fetch(path);
  if (!response.ok) {
    throw new Error(`${path}: ${response.status}`);
  }
  let html = await response.text();
  const assets = new Set(
    [...html.matchAll(/(?:src|href)="(\/[^"\/][^"]*)"/g)].map((match) => match[1]),
  );
  for (const asset of assets) {
    const url = await window.s2eUrl(asset);
    html = html.split(`"${asset}"`).join(`"${url}"`);
  }
  return URL.createObjectURL(new Blob([html], { type: "application/xhtml+xml" }));
}

window.s2eUrl = async (path) => {
  if (path.includes("/preview?")) {
    return previewUrl(path);
  }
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

// The worker reports how far OCR and detection are; the start screen has one
// status line, so it doubles as the progress bar.
window.addEventListener("s2e-progress", (event) => {
  const status = document.getElementById("status");
  if (!status) {
    return;
  }
  const { phase, done, total } = event.detail ?? {};
  if (phase === "ocr") {
    status.textContent =
      total > 0 ? `recognising scanned pages… ${Math.min(done + 1, total)}/${total}` : "recognising scanned pages…";
  } else if (phase === "detect") {
    status.textContent = "detecting…";
  }
});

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

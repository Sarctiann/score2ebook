// Entry point for both pages: starts the worker and routes fetch to it.
import { install } from "./bridge.js";

// The browser build has no desktop config file; the page keeps its own view
// state in localStorage.
window.s2eWebStorage = true;

// The pages ask for a path; the shell answers with a Blob URL built from the
// worker's bytes, because the document never exists on the network.
const urls = new Map();
const names = new Map();

// The page downloads by clicking a blob link whose name is empty, and the
// browser then invents a UUID. The response carries the real name, so keep it
// and put it on the link before the click runs.
function filenameOf(response) {
  const header = response.headers.get("Content-Disposition") || "";
  const match = header.match(/filename="([^"]+)"/);
  return match ? match[1] : "";
}

document.addEventListener(
  "click",
  (event) => {
    const link = event.target instanceof Element ? event.target.closest("a") : null;
    if (!link || link.download !== "" || !names.has(link.href)) {
      return;
    }
    link.download = names.get(link.href);
  },
  true,
);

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
    names.delete(previous);
  }
  const url = URL.createObjectURL(blob);
  const name = filenameOf(response);
  if (name) {
    names.set(url, name);
  }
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

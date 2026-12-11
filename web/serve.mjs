// Local server for the browser client: `site/` plus the two page routes.
//
// Run with: bun web/serve.mjs [port]

import { extname, join, normalize } from "node:path";
import { existsSync, statSync } from "node:fs";

const root = join(import.meta.dir, "..", "site");
const port = Number(process.argv[2] ?? 5173);

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".json": "application/json",
};

function resolve(pathname) {
  if (pathname === "/" || pathname === "/start") {
    return join(root, "assets", "start.html");
  }
  // `app.js` treats `/edit` as the editable view and any other path as the
  // preview, so the editor lives there in the browser.
  if (pathname === "/edit" || pathname === "/editor") {
    return join(root, "assets", "app.html");
  }
  const candidate = normalize(join(root, pathname));
  if (!candidate.startsWith(root)) {
    return null;
  }
  return existsSync(candidate) && statSync(candidate).isFile() ? candidate : null;
}

Bun.serve({
  port,
  async fetch(request) {
    const url = new URL(request.url);
    const file = resolve(url.pathname);
    if (!file) {
      return new Response("not found", { status: 404 });
    }
    const headers = {
      "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
      "Cache-Control": "no-store",
    };

    return new Response(Bun.file(file), { headers });
  },
});

console.log(`s2e web: http://localhost:${port}/`);
